//! SVG backend for the 2D draw-list (stage 3).

use crate::draw::{DrawCommand, DrawList, FillRule, PathSegment, Point2, TextAnchor};
use crate::error::Error;
use crate::render::build_draw_list_with_font;
use crate::scene::Scene;

/// Escape XML text and attribute values (`&`, `<`, `>`, `"`, `'`),
/// stripping control characters disallowed in XML 1.0.
pub fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(ch),
            c if c < '\u{20}' || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            _ => out.push(ch),
        }
    }
    out
}

/// Format a finite coordinate compactly (never emits NaN/Inf).
fn fmt_num(value: f64) -> String {
    if !value.is_finite() {
        return "0".to_string();
    }
    let rounded = if value == 0.0 { 0.0 } else { value };
    let s = format!("{rounded:.4}");
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-0" {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

fn write_common_paint(
    out: &mut impl std::fmt::Write,
    fill: &Option<String>,
    stroke: &Option<String>,
    stroke_width: f64,
) -> std::fmt::Result {
    match fill {
        Some(color) => write!(out, " fill=\"{}\"", escape_xml(color))?,
        None => write!(out, " fill=\"none\"")?,
    }
    if let Some(color) = stroke {
        if stroke_width > 0.0 {
            write!(
                out,
                " stroke=\"{}\" stroke-width=\"{}\" stroke-linejoin=\"round\" stroke-linecap=\"round\"",
                escape_xml(color),
                fmt_num(stroke_width)
            )?;
        }
    }
    Ok(())
}

fn path_data(segments: &[PathSegment]) -> String {
    let mut d = String::new();
    for (i, seg) in segments.iter().enumerate() {
        if i > 0 {
            d.push(' ');
        }
        match *seg {
            PathSegment::MoveTo(p) => {
                d.push_str(&format!("M {} {}", fmt_num(p.x), fmt_num(p.y)));
            }
            PathSegment::LineTo(p) => {
                d.push_str(&format!("L {} {}", fmt_num(p.x), fmt_num(p.y)));
            }
            PathSegment::QuadTo { ctrl, to } => {
                d.push_str(&format!(
                    "Q {} {} {} {}",
                    fmt_num(ctrl.x),
                    fmt_num(ctrl.y),
                    fmt_num(to.x),
                    fmt_num(to.y)
                ));
            }
            PathSegment::CubicTo { c1, c2, to } => {
                d.push_str(&format!(
                    "C {} {} {} {} {} {}",
                    fmt_num(c1.x),
                    fmt_num(c1.y),
                    fmt_num(c2.x),
                    fmt_num(c2.y),
                    fmt_num(to.x),
                    fmt_num(to.y)
                ));
            }
            PathSegment::Close => d.push('Z'),
        }
    }
    d
}

/// Serialize a `DrawList` as an SVG document.
pub fn write_svg(draw_list: &DrawList, out: &mut impl std::fmt::Write) -> std::fmt::Result {
    let width = fmt_num(draw_list.width);
    let height = fmt_num(draw_list.height);
    writeln!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\">"
    )?;

    let bg = draw_list.background.trim();
    if !bg.is_empty() && !bg.eq_ignore_ascii_case("transparent") {
        writeln!(
            out,
            "  <rect x=\"0\" y=\"0\" width=\"{width}\" height=\"{height}\" fill=\"{}\"/>",
            escape_xml(bg)
        )?;
    }

    for command in &draw_list.commands {
        match command {
            DrawCommand::Polygon {
                points,
                fill,
                stroke,
                stroke_width,
            } => {
                write!(out, "  <polygon points=\"")?;
                for (i, p) in points.iter().enumerate() {
                    if i > 0 {
                        write!(out, " ")?;
                    }
                    write!(out, "{},{}", fmt_num(p.x), fmt_num(p.y))?;
                }
                write!(out, "\"")?;
                write_common_paint(out, fill, stroke, *stroke_width)?;
                writeln!(out, "/>")?;
            }
            DrawCommand::Path {
                path,
                fill,
                stroke,
                stroke_width,
                fill_rule,
            } => {
                write!(out, "  <path d=\"{}\"", path_data(&path.segments))?;
                write_common_paint(out, fill, stroke, *stroke_width)?;
                if *fill_rule == FillRule::EvenOdd {
                    write!(out, " fill-rule=\"evenodd\"")?;
                }
                writeln!(out, "/>")?;
            }
            DrawCommand::Text {
                x,
                y,
                text,
                font_size,
                fill,
                font_family,
                anchor,
            } => {
                let anchor_attr = match anchor {
                    TextAnchor::Left => "start",
                    TextAnchor::Middle => "middle",
                    TextAnchor::Right => "end",
                };
                writeln!(
                    out,
                    "  <text x=\"{}\" y=\"{}\" font-family=\"{}\" font-size=\"{}\" fill=\"{}\" text-anchor=\"{}\" dominant-baseline=\"central\">{}</text>",
                    fmt_num(*x),
                    fmt_num(*y),
                    escape_xml(font_family),
                    fmt_num(*font_size),
                    escape_xml(fill),
                    anchor_attr,
                    escape_xml(text)
                )?;
            }
        }
    }

    writeln!(out, "</svg>")?;
    Ok(())
}

/// Build the draw list for `scene` and render it to an SVG string.
pub fn render_svg(scene: &Scene) -> Result<String, Error> {
    render_svg_with_font(scene, None)
}

/// Render `scene` to SVG with optional font bytes for `text_mode = "path"`.
pub fn render_svg_with_font(scene: &Scene, font_bytes: Option<&[u8]>) -> Result<String, Error> {
    let draw_list = build_draw_list_with_font(scene, font_bytes)?;
    let mut out = String::new();
    write_svg(&draw_list, &mut out)
        .map_err(|_| Error::InvalidScene("failed to serialize SVG".into()))?;
    Ok(out)
}

/// Helper used by backends/tests: convert a list of points to an SVG path
/// fragment (useful for future debug output).  Kept private-ish via this
/// small public utility rather than duplicating formatting logic.
pub fn points_to_svg_path(points: &[Point2], close: bool) -> String {
    let mut segments = Vec::new();
    for (i, &p) in points.iter().enumerate() {
        if i == 0 {
            segments.push(PathSegment::MoveTo(p));
        } else {
            segments.push(PathSegment::LineTo(p));
        }
    }
    if close && !points.is_empty() {
        segments.push(PathSegment::Close);
    }
    path_data(&segments)
}
