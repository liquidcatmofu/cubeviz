#[cfg(feature = "text-path")]
use std::fs;
#[cfg(feature = "text-path")]
use std::path::{Path, PathBuf};

use rubikviz::*;

fn assert_svg_sane(svg: &str) {
    assert!(svg.starts_with("<svg"), "missing <svg> root: {svg}");
    assert!(svg.trim_end().ends_with("</svg>"), "missing closing </svg>");
    assert!(!svg.contains("NaN"));
    assert!(!svg.contains("Infinity"));
    assert!(!svg.contains("inf"));
}

fn assert_draw_finite_in_bounds(draw: &DrawList) {
    let check = |p: Point2| {
        assert!(p.x.is_finite() && p.y.is_finite(), "non-finite point {p:?}");
        assert!(
            p.x >= -0.01 && p.x <= draw.width + 0.01 && p.y >= -0.01 && p.y <= draw.height + 0.01,
            "point {p:?} outside {}x{}",
            draw.width,
            draw.height
        );
    };
    for cmd in &draw.commands {
        match cmd {
            DrawCommand::Polygon { points, .. } => points.iter().for_each(|&p| check(p)),
            DrawCommand::Path { path, .. } => {
                for seg in &path.segments {
                    match *seg {
                        PathSegment::MoveTo(p) | PathSegment::LineTo(p) => check(p),
                        PathSegment::QuadTo { ctrl, to } => {
                            check(ctrl);
                            check(to);
                        }
                        PathSegment::CubicTo { c1, c2, to } => {
                            check(c1);
                            check(c2);
                            check(to);
                        }
                        PathSegment::Close => {}
                    }
                }
            }
            DrawCommand::Text { x, y, .. } => check(Point2::new(*x, *y)),
        }
    }
}

fn is_overlay_command(cmd: &DrawCommand) -> bool {
    match cmd {
        DrawCommand::Path {
            fill: None,
            stroke: Some(stroke),
            ..
        } => stroke == "#FFFFFF" || stroke == "#111111",
        DrawCommand::Polygon {
            fill: Some(fill),
            stroke: Some(stroke),
            ..
        } => fill == "#111111" && stroke == "#FFFFFF",
        _ => false,
    }
}

fn assert_overlay_is_frontmost(draw: &DrawList) {
    let first = draw
        .commands
        .iter()
        .position(is_overlay_command)
        .expect("expected overlay arrow commands");
    assert!(first > 0, "overlay should come after body/stickers");
    assert!(
        draw.commands[first..].iter().all(is_overlay_command),
        "all overlay commands must be emitted after cube/sticker commands"
    );
    assert!(
        matches!(
            draw.commands.last(),
            Some(DrawCommand::Polygon {
                fill: Some(fill),
                stroke: Some(stroke),
                ..
            }) if fill == "#111111" && stroke == "#FFFFFF"
        ),
        "last command should be an arrowhead polygon"
    );
}

fn scene_with(mode: ViewMode, annotations: Vec<Annotation>) -> Scene {
    let mut scene = Scene::default();
    scene.view.mode = mode;
    scene.annotations = annotations;
    scene
}

#[test]
fn face_arrow_cw_and_ccw_3d_and_net2d() {
    for mode in [ViewMode::ThreeD, ViewMode::Net2D] {
        let base = build_draw_list(&scene_with(mode, Vec::new())).unwrap();
        assert!(base.commands.iter().all(|c| !is_overlay_command(c)));

        let cw = scene_with(
            mode,
            vec![Annotation::FaceArrow {
                face: Face::F,
                direction: ArrowDirection::Cw,
                label: None,
                color: None,
            }],
        );
        let ccw = scene_with(
            mode,
            vec![Annotation::FaceArrow {
                face: Face::F,
                direction: ArrowDirection::Ccw,
                label: None,
                color: None,
            }],
        );
        let half = scene_with(
            mode,
            vec![Annotation::FaceArrow {
                face: Face::F,
                direction: ArrowDirection::Half,
                label: None,
                color: None,
            }],
        );
        let cw_draw = build_draw_list(&cw).unwrap();
        let ccw_draw = build_draw_list(&ccw).unwrap();
        let half_draw = build_draw_list(&half).unwrap();
        assert_overlay_is_frontmost(&cw_draw);
        assert_overlay_is_frontmost(&ccw_draw);
        assert_overlay_is_frontmost(&half_draw);
        assert_ne!(cw_draw.commands, ccw_draw.commands);
        assert_ne!(cw_draw.commands, half_draw.commands);
        assert!(cw_draw.commands.len() > base.commands.len());
        assert_draw_finite_in_bounds(&cw_draw);
        assert_draw_finite_in_bounds(&ccw_draw);
        assert_draw_finite_in_bounds(&half_draw);

        let cw_svg = render_svg(&cw).unwrap();
        let ccw_svg = render_svg(&ccw).unwrap();
        let half_svg = render_svg(&half).unwrap();
        assert_svg_sane(&cw_svg);
        assert_svg_sane(&ccw_svg);
        assert_svg_sane(&half_svg);
        assert!(!cw_svg.contains("<text"));
        assert!(!ccw_svg.contains("<text"));
        assert!(!half_svg.contains("<text"));
    }

    // Hidden back face in 3D: no arrow overlay should be emitted.
    let hidden = scene_with(
        ViewMode::ThreeD,
        vec![Annotation::FaceArrow {
            face: Face::B,
            direction: ArrowDirection::Cw,
            label: None,
            color: None,
        }],
    );
    let base = Scene::default();
    assert_eq!(
        build_draw_list(&hidden).unwrap().commands,
        build_draw_list(&base).unwrap().commands
    );
}

#[test]
fn sticker_arrow_3d_and_net2d() {
    for mode in [ViewMode::ThreeD, ViewMode::Net2D] {
        let arrow_scene = scene_with(
            mode,
            vec![Annotation::StickerArrow {
                from: (Face::F, 0),
                to: (Face::F, 8),
                color: None,
            }],
        );
        let draw = build_draw_list(&arrow_scene).unwrap();
        assert_overlay_is_frontmost(&draw);
        assert_draw_finite_in_bounds(&draw);
        let svg = render_svg(&arrow_scene).unwrap();
        assert_svg_sane(&svg);
        assert!(!svg.contains("<text"));

        let crossing = scene_with(
            mode,
            vec![Annotation::StickerArrow {
                from: (Face::U, 6),
                to: (Face::R, 2),
                color: None,
            }],
        );
        let crossing_draw = build_draw_list(&crossing).unwrap();
        assert_overlay_is_frontmost(&crossing_draw);
        assert_draw_finite_in_bounds(&crossing_draw);
    }

    // Back-face sticker arrow in 3D is hidden.
    let hidden = scene_with(
        ViewMode::ThreeD,
        vec![Annotation::StickerArrow {
            from: (Face::B, 0),
            to: (Face::B, 8),
            color: None,
        }],
    );
    let base = Scene::default();
    assert_eq!(
        build_draw_list(&hidden).unwrap().commands,
        build_draw_list(&base).unwrap().commands
    );
}

#[test]
fn arrows_are_included_in_fit_bounds() {
    let mut scene = Scene::default();
    scene.view.mode = ViewMode::Net2D;
    // Large canvas padding stays; all arrow points must remain inside canvas.
    scene.annotations.push(Annotation::StickerArrow {
        from: (Face::U, 0),
        to: (Face::D, 8),
        color: None,
    });
    scene.annotations.push(Annotation::FaceArrow {
        face: Face::L,
        direction: ArrowDirection::Ccw,
        label: None,
        color: None,
    });
    let draw = build_draw_list(&scene).unwrap();
    assert_overlay_is_frontmost(&draw);
    assert_draw_finite_in_bounds(&draw);
}

#[test]
fn text_mode_path_without_font_is_an_error() {
    let mut scene = Scene::default();
    scene.style.text_mode = TextMode::Path;
    scene.annotations.push(Annotation::Label {
        face: Face::U,
        index: 4,
        text: "U".to_string(),
    });

    let err = build_draw_list_with_font(&scene, None).unwrap_err();
    #[cfg(not(feature = "text-path"))]
    assert!(matches!(err, Error::TextPathUnsupported), "got {err:?}");
    #[cfg(feature = "text-path")]
    assert!(matches!(err, Error::MissingFont), "got {err:?}");

    // Even with no labels, selecting path mode requires a usable font.
    let mut bare = Scene::default();
    bare.style.text_mode = TextMode::Path;
    assert!(build_draw_list_with_font(&bare, None).is_err());
    assert!(render_svg(&bare).is_err());
}

#[cfg(feature = "text-path")]
fn find_ttf() -> Option<Vec<u8>> {
    let preferred: Vec<PathBuf> = if cfg!(windows) {
        let fonts = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
            .join("Fonts");
        ["arial.ttf", "segoeui.ttf", "consola.ttf", "calibri.ttf"]
            .into_iter()
            .map(|n| fonts.join(n))
            .collect()
    } else if cfg!(target_os = "macos") {
        [
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/Library/Fonts/Arial.ttf",
        ]
        .into_iter()
        .map(PathBuf::from)
        .collect()
    } else {
        [
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
        ]
        .into_iter()
        .map(PathBuf::from)
        .collect()
    };
    for path in preferred {
        if let Ok(bytes) = fs::read(&path) {
            return Some(bytes);
        }
    }

    fn walk(dir: &Path, depth: u32) -> Option<PathBuf> {
        if depth == 0 {
            return None;
        }
        let mut subdirs = Vec::new();
        let entries = fs::read_dir(dir).ok()?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                subdirs.push(path);
            } else if path
                .extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| ext.eq_ignore_ascii_case("ttf"))
                .unwrap_or(false)
            {
                return Some(path);
            }
        }
        subdirs.sort();
        for sub in subdirs {
            if let Some(found) = walk(&sub, depth - 1) {
                return Some(found);
            }
        }
        None
    }

    let roots: Vec<PathBuf> = if cfg!(windows) {
        vec![std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
            .join("Fonts")]
    } else if cfg!(target_os = "macos") {
        vec![
            PathBuf::from("/System/Library/Fonts"),
            PathBuf::from("/Library/Fonts"),
        ]
    } else {
        vec![
            PathBuf::from("/usr/share/fonts"),
            PathBuf::from("/usr/local/share/fonts"),
        ]
    };
    for root in roots {
        if let Some(path) = walk(&root, 6) {
            if let Ok(bytes) = fs::read(path) {
                return Some(bytes);
            }
        }
    }
    None
}

#[cfg(feature = "text-path")]
#[test]
fn text_mode_path_outlines_font_glyphs() {
    let Some(font_bytes) = find_ttf() else {
        eprintln!("no system .ttf font found; skipping outline test");
        return;
    };

    let mut scene = Scene::default();
    scene.style.text_mode = TextMode::Path;
    scene.annotations.push(Annotation::Label {
        face: Face::U,
        index: 4,
        text: "R2 U'".to_string(),
    });

    let draw = build_draw_list_with_font(&scene, Some(&font_bytes)).unwrap();
    assert!(
        draw.commands
            .iter()
            .all(|cmd| !matches!(cmd, DrawCommand::Text { .. })),
        "path mode must not emit DrawCommand::Text"
    );
    assert_draw_finite_in_bounds(&draw);
    let outlined_count = draw
        .commands
        .iter()
        .filter(|cmd| {
            matches!(
                cmd,
                DrawCommand::Path {
                    fill: Some(fill),
                    stroke: None,
                    ..
                } if fill == "#1A1A1A"
            )
        })
        .count();
    assert!(outlined_count >= 1, "expected outlined label path commands");

    let svg = render_svg_with_font(&scene, Some(&font_bytes)).unwrap();
    assert_svg_sane(&svg);
    assert!(svg.contains("<path"), "outlined glyphs must use <path>");
    assert!(!svg.contains("<text"), "path mode must not emit <text>");

    let mut base = scene.clone();
    base.annotations.clear();
    let base_svg = render_svg_with_font(&base, Some(&font_bytes)).unwrap();
    assert!(
        svg.matches("<path").count() > base_svg.matches("<path").count(),
        "label should add glyph path commands"
    );
    assert_eq!(svg.matches("<text").count(), 0);

    // Missing glyph is an explicit error (use a Supplementary Private Use Area codepoint).
    scene.annotations = vec![Annotation::Label {
        face: Face::U,
        index: 4,
        text: "\u{10FFFD}".to_string(),
    }];
    let err = build_draw_list_with_font(&scene, Some(&font_bytes)).unwrap_err();
    assert!(matches!(err, Error::MissingGlyph(_)), "got {err:?}");

    // Invalid font bytes are an explicit error.
    let err = build_draw_list_with_font(&scene, Some(b"not a font")).unwrap_err();
    assert!(matches!(err, Error::InvalidFont(_)), "got {err:?}");
}
