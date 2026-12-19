//! Font outline conversion for `text_mode = "path"` (stage 5).
//!
//! This module is I/O independent: callers pass the raw `.ttf` / `.otf` bytes
//! and the optional `text-path` feature enables the `ttf-parser` backend.

use crate::draw::DrawList;
use crate::error::Error;
use crate::scene::{Scene, TextMode};

/// Convert `DrawCommand::Text` entries in `draw` into outlined vector paths
/// when `scene.style.text_mode == TextMode::Path`.
pub fn convert_text_commands(
    draw: &mut DrawList,
    scene: &Scene,
    font_bytes: Option<&[u8]>,
) -> Result<(), Error> {
    if scene.style.text_mode != TextMode::Path {
        return Ok(());
    }
    convert_path_mode(draw, font_bytes)
}

#[cfg(not(feature = "text-path"))]
fn convert_path_mode(_draw: &mut DrawList, _font_bytes: Option<&[u8]>) -> Result<(), Error> {
    Err(Error::TextPathUnsupported)
}

#[cfg(feature = "text-path")]
fn convert_path_mode(draw: &mut DrawList, font_bytes: Option<&[u8]>) -> Result<(), Error> {
    let bytes = font_bytes.ok_or(Error::MissingFont)?;
    let outline_font = OutlineFont::parse(bytes)?;
    convert_draw_list_with_outline_font(draw, &outline_font)
}

/// Convert `DrawCommand::Text` entries in `draw` using a pre-parsed [`OutlineFont`]
/// when `scene.style.text_mode == TextMode::Path`, avoiding per-frame font re-parsing.
#[cfg(feature = "text-path")]
pub fn convert_text_commands_with_outline_font(
    draw: &mut DrawList,
    scene: &Scene,
    outline_font: Option<&OutlineFont<'_>>,
) -> Result<(), Error> {
    if scene.style.text_mode != TextMode::Path {
        return Ok(());
    }
    let font = outline_font.ok_or(Error::MissingFont)?;
    convert_draw_list_with_outline_font(draw, font)
}

#[cfg(feature = "text-path")]
fn convert_draw_list_with_outline_font(
    draw: &mut DrawList,
    outline_font: &OutlineFont<'_>,
) -> Result<(), Error> {
    use crate::draw::{DrawCommand, FillRule};

    let mut commands = Vec::with_capacity(draw.commands.len());
    for command in draw.commands.drain(..) {
        match command {
            DrawCommand::Text {
                x,
                y,
                text,
                font_size,
                fill,
                anchor,
                ..
            } => {
                let path = outline_font.outline_text(&text, x, y, font_size, anchor)?;
                if !path.segments.is_empty() {
                    commands.push(DrawCommand::Path {
                        path,
                        fill: Some(fill),
                        stroke: None,
                        stroke_width: 0.0,
                        fill_rule: FillRule::NonZero,
                    });
                }
            }
            other => commands.push(other),
        }
    }
    draw.commands = commands;
    Ok(())
}

#[cfg(feature = "text-path")]
use crate::draw::{Path, PathSegment, Point2, TextAnchor};

/// Parsed TrueType/OpenType face ready to outline simple horizontal text.
#[cfg(feature = "text-path")]
pub struct OutlineFont<'a> {
    face: ttf_parser::Face<'a>,
    units_per_em: f64,
}

#[cfg(feature = "text-path")]
impl<'a> OutlineFont<'a> {
    /// Parse font bytes (face index 0).
    pub fn parse(font_bytes: &'a [u8]) -> Result<Self, Error> {
        Self::parse_index(font_bytes, 0)
    }

    /// Parse font bytes at a specific face index (for `.ttc` TrueType Collections).
    pub fn parse_index(font_bytes: &'a [u8], face_index: u32) -> Result<Self, Error> {
        let face = ttf_parser::Face::parse(font_bytes, face_index)
            .map_err(|e| Error::InvalidFont(e.to_string()))?;
        let units_per_em = face.units_per_em() as f64;
        if !units_per_em.is_finite() || units_per_em <= 0.0 {
            return Err(Error::InvalidFont(
                "font has invalid units_per_em".to_string(),
            ));
        }
        Ok(Self {
            face,
            units_per_em,
        })
    }

    /// Return `true` if this font face contains a glyph for `ch`.
    pub fn has_glyph(&self, ch: char) -> bool {
        self.face.glyph_index(ch).is_some()
    }

    /// Outline simple horizontal text and center it on `(x, y)` using the
    /// overall glyph bounding box. Font coordinates are Y-up; SVG is Y-down.
    pub fn outline_text(
        &self,
        text: &str,
        x: f64,
        y: f64,
        font_size: f64,
        anchor: TextAnchor,
    ) -> Result<Path, Error> {
        if !font_size.is_finite() || font_size <= 0.0 {
            return Err(Error::InvalidFont(format!(
                "font_size ({font_size}) must be finite and > 0"
            )));
        }
        if !x.is_finite() || !y.is_finite() {
            return Err(Error::InvalidScene(
                "text position must be finite".to_string(),
            ));
        }
        let scale = font_size / self.units_per_em;

        let mut all_segments: Vec<PathSegment> = Vec::new();
        let mut all_points: Vec<Point2> = Vec::new();
        let mut pen_x = 0.0_f64;

        for ch in text.chars() {
            let Some(glyph_id) = self.face.glyph_index(ch) else {
                if ch.is_whitespace() {
                    pen_x += self.units_per_em * 0.25;
                    continue;
                }
                return Err(Error::MissingGlyph(ch));
            };

            let advance = self
                .face
                .glyph_hor_advance(glyph_id)
                .map(|a| a as f64)
                .unwrap_or(0.0);

            let mut builder = PathBuilder {
                pen_x,
                segments: Vec::new(),
                points: Vec::new(),
            };
            if self.face.outline_glyph(glyph_id, &mut builder).is_none() && !ch.is_whitespace() {
                return Err(Error::MissingGlyph(ch));
            }
            all_segments.extend(builder.segments);
            all_points.extend(builder.points);
            pen_x += advance;
        }

        if all_segments.is_empty() {
            return Ok(Path::new(Vec::new()));
        }

        let Some(bounds) = raw_bounds(&all_points) else {
            return Err(Error::InvalidFont(
                "glyph outline produced no points".to_string(),
            ));
        };

        let anchor_x = match anchor {
            TextAnchor::Left => bounds.min_x,
            TextAnchor::Middle => (bounds.min_x + bounds.max_x) * 0.5,
            TextAnchor::Right => bounds.max_x,
        };
        let center_y = (bounds.min_y + bounds.max_y) * 0.5;

        let transform = |p: Point2| {
            Point2::new(
                x + (p.x - anchor_x) * scale,
                y - (p.y - center_y) * scale,
            )
        };
        let path = Path::new(all_segments).map_points(transform);
        for p in path_points_iter(&path.segments) {
            if !p.x.is_finite() || !p.y.is_finite() {
                return Err(Error::InvalidFont(
                    "glyph outline produced non-finite coordinates".to_string(),
                ));
            }
        }
        Ok(path)
    }
}

#[cfg(feature = "text-path")]
struct Bounds {
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
}

#[cfg(feature = "text-path")]
fn raw_bounds(points: &[Point2]) -> Option<Bounds> {
    let first = *points.first()?;
    if !first.x.is_finite() || !first.y.is_finite() {
        return None;
    }
    let mut b = Bounds {
        min_x: first.x,
        min_y: first.y,
        max_x: first.x,
        max_y: first.y,
    };
    for p in &points[1..] {
        if !p.x.is_finite() || !p.y.is_finite() {
            return None;
        }
        b.min_x = b.min_x.min(p.x);
        b.min_y = b.min_y.min(p.y);
        b.max_x = b.max_x.max(p.x);
        b.max_y = b.max_y.max(p.y);
    }
    Some(b)
}

#[cfg(feature = "text-path")]
fn path_points_iter(segments: &[PathSegment]) -> Vec<Point2> {
    let mut pts = Vec::new();
    for seg in segments {
        match *seg {
            PathSegment::MoveTo(p) | PathSegment::LineTo(p) => pts.push(p),
            PathSegment::QuadTo { ctrl, to } => {
                pts.push(ctrl);
                pts.push(to);
            }
            PathSegment::CubicTo { c1, c2, to } => {
                pts.push(c1);
                pts.push(c2);
                pts.push(to);
            }
            PathSegment::Close => {}
        }
    }
    pts
}

#[cfg(feature = "text-path")]
struct PathBuilder {
    pen_x: f64,
    segments: Vec<PathSegment>,
    points: Vec<Point2>,
}

#[cfg(feature = "text-path")]
impl PathBuilder {
    fn point(&self, x: f32, y: f32) -> Point2 {
        Point2::new(x as f64 + self.pen_x, y as f64)
    }
}

#[cfg(feature = "text-path")]
impl ttf_parser::OutlineBuilder for PathBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.point(x, y);
        self.points.push(p);
        self.segments.push(PathSegment::MoveTo(p));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.point(x, y);
        self.points.push(p);
        self.segments.push(PathSegment::LineTo(p));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let ctrl = self.point(x1, y1);
        let to = self.point(x, y);
        self.points.push(ctrl);
        self.points.push(to);
        self.segments.push(PathSegment::QuadTo { ctrl, to });
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let c1 = self.point(x1, y1);
        let c2 = self.point(x2, y2);
        let to = self.point(x, y);
        self.points.push(c1);
        self.points.push(c2);
        self.points.push(to);
        self.segments
            .push(PathSegment::CubicTo { c1, c2, to });
    }

    fn close(&mut self) {
        self.segments.push(PathSegment::Close);
    }
}
