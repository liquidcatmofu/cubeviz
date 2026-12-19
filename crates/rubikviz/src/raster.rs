//! CPU raster backend based on `tiny-skia` (stage 7, `raster` feature).
//!
//! The rasterizer consumes the backend-neutral [`DrawList`] directly, without
//! going through SVG strings.  All geometry is drawn with anti-aliasing and
//! round line joins/caps for consistency with the SVG backend.
//!
//! `Rasterizer` owns a reusable `tiny_skia::Pixmap`; when the canvas size is
//! unchanged across frames it only clears and redraws into the existing buffer,
//! avoiding per-frame pixmap allocation for real-time use.

use tiny_skia::{
    Color, FillRule as SkiaFillRule, LineCap, LineJoin, Paint, Path as SkiaPath, PathBuilder,
    Pixmap, Stroke,
};

use crate::draw::{DrawCommand, DrawList, FillRule, PathSegment};
use crate::error::Error;
use crate::render::build_draw_list_with_font;
use crate::scene::Scene;

/// A finished frame in non-premultiplied (straight) RGBA8 byte order.
///
/// `data` is row-major, top-to-bottom, 4 bytes per pixel (`R, G, B, A`).
/// `tiny-skia` stores premultiplied RGBA internally; conversion to this
/// straight-alpha representation is performed when copying out of the pixmap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaFrame {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl RgbaFrame {
    /// Create an empty frame buffer (reusable with
    /// [`Rasterizer::rasterize_into`]).
    pub fn new(width: u32, height: u32) -> Self {
        let len = (width as usize)
            .checked_mul(height as usize)
            .and_then(|px| px.checked_mul(4))
            .expect("RgbaFrame dimensions overflow usize");
        Self {
            width,
            height,
            data: vec![0; len],
        }
    }
}

/// Reusable CPU rasterizer holding a `tiny-skia::Pixmap`.
#[derive(Debug, Default)]
pub struct Rasterizer {
    pixmap: Option<Pixmap>,
}

impl Rasterizer {
    pub fn new() -> Self {
        Self { pixmap: None }
    }

    /// Dimensions of the currently allocated pixmap, if any.
    pub fn size(&self) -> Option<(u32, u32)> {
        self.pixmap.as_ref().map(|p| (p.width(), p.height()))
    }

    fn prepare(&mut self, width: u32, height: u32) -> Result<&mut Pixmap, Error> {
        let needs_alloc = match &self.pixmap {
            Some(p) => p.width() != width || p.height() != height,
            None => true,
        };
        if needs_alloc {
            let pixmap = Pixmap::new(width, height).ok_or_else(|| {
                Error::Raster(format!("failed to allocate {width}x{height} pixmap"))
            })?;
            self.pixmap = Some(pixmap);
        }
        // `needs_alloc` guarantees `Some` here.
        Ok(self.pixmap.as_mut().expect("pixmap initialized"))
    }

    /// Clear the internal pixmap with the background color and draw every
    /// command in `draw_list` directly into it.
    pub fn draw(&mut self, draw_list: &DrawList) -> Result<(), Error> {
        if draw_list
            .commands
            .iter()
            .any(|cmd| matches!(cmd, DrawCommand::Text { .. }))
        {
            return Err(Error::RasterTextUnsupported);
        }
        let (width, height) = canvas_size(draw_list)?;
        let background = parse_color(&draw_list.background)?;
        let pixmap = self.prepare(width, height)?;
        pixmap.fill(background);
        paint_commands(pixmap, &draw_list.commands)?;
        Ok(())
    }

    /// Convert the currently drawn pixmap to a straight-alpha RGBA8 frame.
    pub fn to_rgba_frame(&self) -> Result<RgbaFrame, Error> {
        let pixmap = self
            .pixmap
            .as_ref()
            .ok_or_else(|| Error::Raster("no frame has been drawn yet".to_string()))?;
        let mut frame = RgbaFrame {
            width: pixmap.width(),
            height: pixmap.height(),
            data: Vec::new(),
        };
        copy_pixmap_to_frame(pixmap, &mut frame);
        Ok(frame)
    }

    /// Encode the currently drawn pixmap as PNG bytes.
    pub fn to_png(&self) -> Result<Vec<u8>, Error> {
        let pixmap = self
            .pixmap
            .as_ref()
            .ok_or_else(|| Error::Raster("no frame has been drawn yet".to_string()))?;
        pixmap
            .encode_png()
            .map_err(|e| Error::Raster(format!("PNG encoding failed: {e}")))
    }

    /// Draw `draw_list` and copy the result into `frame`, reusing the frame's
    /// `Vec<u8>` allocation when its dimensions already match.
    pub fn rasterize_into(
        &mut self,
        draw_list: &DrawList,
        frame: &mut RgbaFrame,
    ) -> Result<(), Error> {
        self.draw(draw_list)?;
        let pixmap = self.pixmap.as_ref().expect("pixmap initialized");
        copy_pixmap_to_frame(pixmap, frame);
        Ok(())
    }

    /// Draw `draw_list` and return a freshly allocated RGBA frame.
    pub fn rasterize_frame(&mut self, draw_list: &DrawList) -> Result<RgbaFrame, Error> {
        let mut frame = RgbaFrame {
            width: 0,
            height: 0,
            data: Vec::new(),
        };
        self.rasterize_into(draw_list, &mut frame)?;
        Ok(frame)
    }
}

/// Rasterize a single draw list using a fresh `Rasterizer`.
pub fn rasterize_draw_list(draw_list: &DrawList) -> Result<RgbaFrame, Error> {
    Rasterizer::new().rasterize_frame(draw_list)
}

/// Build the draw list for `scene` and rasterize it to a straight-alpha RGBA8
/// frame.
pub fn render_rgba(scene: &Scene, font_bytes: Option<&[u8]>) -> Result<RgbaFrame, Error> {
    let draw_list = build_draw_list_with_font(scene, font_bytes)?;
    rasterize_draw_list(&draw_list)
}

/// Build the draw list for `scene` and encode it as PNG bytes.
///
/// This is I/O independent: the caller receives the raw PNG byte stream.
pub fn render_png(scene: &Scene, font_bytes: Option<&[u8]>) -> Result<Vec<u8>, Error> {
    let draw_list = build_draw_list_with_font(scene, font_bytes)?;
    let mut rasterizer = Rasterizer::new();
    rasterizer.draw(&draw_list)?;
    rasterizer.to_png()
}

fn canvas_size(draw_list: &DrawList) -> Result<(u32, u32), Error> {
    let convert = |value: f64, name: &str| -> Result<u32, Error> {
        if !value.is_finite() || value <= 0.0 {
            return Err(Error::Raster(format!(
                "canvas {name} must be finite and > 0 (got {value})"
            )));
        }
        let rounded = value.round();
        if rounded > u32::MAX as f64 || rounded < 1.0 {
            return Err(Error::Raster(format!(
                "canvas {name} is out of range (got {value})"
            )));
        }
        Ok(rounded as u32)
    };
    let w = convert(draw_list.width, "width")?;
    let h = convert(draw_list.height, "height")?;
    if (w as usize)
        .checked_mul(h as usize)
        .and_then(|px| px.checked_mul(4))
        .is_none()
    {
        return Err(Error::Raster(format!(
            "canvas dimensions {w}x{h} overflow buffer size"
        )));
    }
    Ok((w, h))
}

/// Parse `"transparent"`, `#RGB`, `#RRGGBB`, or `#RRGGBBAA` into a
/// `tiny-skia` color.  An empty string is treated as transparent (matching
/// the SVG backend, which omits the background rect).
pub(crate) fn parse_color(input: &str) -> Result<Color, Error> {
    let s = input.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("transparent") {
        return Ok(Color::from_rgba8(0, 0, 0, 0));
    }
    if s.eq_ignore_ascii_case("white") {
        return Ok(Color::from_rgba8(255, 255, 255, 255));
    }
    if s.eq_ignore_ascii_case("black") {
        return Ok(Color::from_rgba8(0, 0, 0, 255));
    }
    let Some(hex) = s.strip_prefix('#') else {
        return Err(Error::InvalidColor(input.to_string()));
    };
    if !hex.is_ascii() {
        return Err(Error::InvalidColor(input.to_string()));
    }
    let nibble = |byte: u8| -> Result<u8, Error> {
        let c = byte as char;
        c.to_digit(16)
            .map(|v| v as u8)
            .ok_or_else(|| Error::InvalidColor(input.to_string()))
    };
    let byte = |i: usize| -> Result<u8, Error> {
        let hi = nibble(hex.as_bytes()[i])?;
        let lo = nibble(hex.as_bytes()[i + 1])?;
        Ok(hi * 16 + lo)
    };
    match hex.len() {
        3 => {
            let r = nibble(hex.as_bytes()[0])? * 17;
            let g = nibble(hex.as_bytes()[1])? * 17;
            let b = nibble(hex.as_bytes()[2])? * 17;
            Ok(Color::from_rgba8(r, g, b, 255))
        }
        6 => Ok(Color::from_rgba8(
            byte(0)?,
            byte(2)?,
            byte(4)?,
            255,
        )),
        8 => Ok(Color::from_rgba8(
            byte(0)?,
            byte(2)?,
            byte(4)?,
            byte(6)?,
        )),
        _ => Err(Error::InvalidColor(input.to_string())),
    }
}

fn paint_for(color: Color) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.anti_alias = true;
    paint.set_color(color);
    paint
}

fn stroke_style(width: f64) -> Option<Stroke> {
    if !width.is_finite() || width <= 0.0 {
        return None;
    }
    Some(Stroke {
        width: width as f32,
        miter_limit: 4.0,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        dash: None,
    })
}

fn build_polygon_path(points: &[crate::draw::Point2]) -> Option<SkiaPath> {
    if points.is_empty()
        || points
            .iter()
            .any(|p| !p.x.is_finite() || !p.y.is_finite())
    {
        return None;
    }
    let mut pb = PathBuilder::new();
    pb.move_to(points[0].x as f32, points[0].y as f32);
    for p in &points[1..] {
        pb.line_to(p.x as f32, p.y as f32);
    }
    if points.len() > 2 {
        pb.close();
    }
    pb.finish()
}

fn build_segment_path(segments: &[PathSegment]) -> Option<SkiaPath> {
    let finite = |p: crate::draw::Point2| p.x.is_finite() && p.y.is_finite();
    let mut pb = PathBuilder::new();
    let mut has_geometry = false;
    for seg in segments {
        match *seg {
            PathSegment::MoveTo(p) => {
                if !finite(p) {
                    return None;
                }
                pb.move_to(p.x as f32, p.y as f32);
            }
            PathSegment::LineTo(p) => {
                if !finite(p) {
                    return None;
                }
                pb.line_to(p.x as f32, p.y as f32);
                has_geometry = true;
            }
            PathSegment::QuadTo { ctrl, to } => {
                if !finite(ctrl) || !finite(to) {
                    return None;
                }
                pb.quad_to(ctrl.x as f32, ctrl.y as f32, to.x as f32, to.y as f32);
                has_geometry = true;
            }
            PathSegment::CubicTo { c1, c2, to } => {
                if !finite(c1) || !finite(c2) || !finite(to) {
                    return None;
                }
                pb.cubic_to(
                    c1.x as f32,
                    c1.y as f32,
                    c2.x as f32,
                    c2.y as f32,
                    to.x as f32,
                    to.y as f32,
                );
                has_geometry = true;
            }
            PathSegment::Close => pb.close(),
        }
    }
    if !has_geometry {
        return None;
    }
    pb.finish()
}

fn paint_commands(pixmap: &mut Pixmap, commands: &[DrawCommand]) -> Result<(), Error> {
    for command in commands {
        match command {
            DrawCommand::Polygon {
                points,
                fill,
                stroke,
                stroke_width,
            } => {
                let Some(path) = build_polygon_path(points) else {
                    continue;
                };
                if let Some(color) = fill {
                    let color = parse_color(color)?;
                    let paint = paint_for(color);
                    pixmap.fill_path(
                        &path,
                        &paint,
                        SkiaFillRule::Winding,
                        tiny_skia::Transform::identity(),
                        None,
                    );
                }
                if let Some(color) = stroke {
                    if let Some(style) = stroke_style(*stroke_width) {
                        let color = parse_color(color)?;
                        let paint = paint_for(color);
                        pixmap.stroke_path(
                            &path,
                            &paint,
                            &style,
                            tiny_skia::Transform::identity(),
                            None,
                        );
                    }
                }
            }
            DrawCommand::Path {
                path: draw_path,
                fill,
                stroke,
                stroke_width,
                fill_rule,
            } => {
                let Some(path) = build_segment_path(&draw_path.segments) else {
                    continue;
                };
                if let Some(color) = fill {
                    let color = parse_color(color)?;
                    let paint = paint_for(color);
                    let rule = match fill_rule {
                        FillRule::NonZero => SkiaFillRule::Winding,
                        FillRule::EvenOdd => SkiaFillRule::EvenOdd,
                    };
                    pixmap.fill_path(
                        &path,
                        &paint,
                        rule,
                        tiny_skia::Transform::identity(),
                        None,
                    );
                }
                if let Some(color) = stroke {
                    if let Some(style) = stroke_style(*stroke_width) {
                        let color = parse_color(color)?;
                        let paint = paint_for(color);
                        pixmap.stroke_path(
                            &path,
                            &paint,
                            &style,
                            tiny_skia::Transform::identity(),
                            None,
                        );
                    }
                }
            }
            DrawCommand::Text { .. } => return Err(Error::RasterTextUnsupported),
        }
    }
    Ok(())
}

/// Convert the premultiplied pixmap into straight-alpha RGBA8, reusing
/// `frame.data`'s allocation when possible.
fn copy_pixmap_to_frame(pixmap: &Pixmap, frame: &mut RgbaFrame) {
    let width = pixmap.width();
    let height = pixmap.height();
    let len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .expect("pixmap dimensions overflow usize");
    frame.width = width;
    frame.height = height;
    if frame.data.len() != len {
        frame.data.resize(len, 0);
    }
    for (dst, pixel) in frame.data.chunks_exact_mut(4).zip(pixmap.pixels()) {
        let alpha = pixel.alpha();
        if alpha == 255 {
            dst[0] = pixel.red();
            dst[1] = pixel.green();
            dst[2] = pixel.blue();
            dst[3] = 255;
        } else if alpha == 0 {
            dst[0] = 0;
            dst[1] = 0;
            dst[2] = 0;
            dst[3] = 0;
        } else {
            let c = pixel.demultiply();
            dst[0] = c.red();
            dst[1] = c.green();
            dst[2] = c.blue();
            dst[3] = alpha;
        }
    }
}
