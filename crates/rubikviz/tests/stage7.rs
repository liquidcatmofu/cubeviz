#![cfg(feature = "raster")]

use rubikviz::*;

const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

fn assert_png_sane(bytes: &[u8], expected_w: u32, expected_h: u32) {
    assert!(bytes.len() > 8, "PNG too short");
    assert_eq!(&bytes[..8], PNG_SIG, "missing PNG signature");
    // First chunk must be IHDR: length(4) type(4) width(4) height(4) ...
    assert_eq!(&bytes[12..16], b"IHDR", "first chunk is not IHDR");
    let w = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let h = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    assert_eq!((w, h), (expected_w, expected_h), "unexpected PNG dimensions");
}

fn pixel(frame: &RgbaFrame, x: u32, y: u32) -> [u8; 4] {
    assert!(x < frame.width && y < frame.height);
    let idx = ((y * frame.width + x) * 4) as usize;
    [
        frame.data[idx],
        frame.data[idx + 1],
        frame.data[idx + 2],
        frame.data[idx + 3],
    ]
}

fn count_pixels_different_from(frame: &RgbaFrame, bg: [u8; 4]) -> usize {
    frame
        .data
        .chunks_exact(4)
        .filter(|px| px[0..4] != bg)
        .count()
}

#[test]
fn render_rgba_and_png_default_transparent_background() {
    let scene = Scene::default();
    let frame = render_rgba(&scene, None).unwrap();
    assert_eq!((frame.width, frame.height), (400, 400));
    assert_eq!(frame.data.len(), 400 * 400 * 4);
    // Default transparent background: canvas corner is fully transparent.
    assert_eq!(pixel(&frame, 0, 0), [0, 0, 0, 0]);
    // Dense stride: some sticker pixels are opaque.
    assert!(frame.data.chunks_exact(4).any(|px| px[3] == 255));

    let png = render_png(&scene, None).unwrap();
    assert_png_sane(&png, 400, 400);
}

#[test]
fn background_color_forms_are_supported() {
    // Opaque #RRGGBB.
    let mut scene = Scene::default();
    scene.style.background = "#101010".to_string();
    let frame = render_rgba(&scene, None).unwrap();
    assert_eq!(pixel(&frame, 0, 0), [16, 16, 16, 255]);
    assert!(count_pixels_different_from(&frame, [16, 16, 16, 255]) > 1000);

    // #RGB shorthand.
    scene.style.background = "#0f0".to_string();
    let frame = render_rgba(&scene, None).unwrap();
    assert_eq!(pixel(&frame, 0, 0), [0, 255, 0, 255]);

    // #RRGGBBAA with partial alpha (straight alpha output).
    scene.style.background = "#11223380".to_string();
    let frame = render_rgba(&scene, None).unwrap();
    let px = pixel(&frame, 0, 0);
    assert!((px[3] as i32 - 128).abs() <= 1, "alpha should be ~128, got {px:?}");
    assert!((px[0] as i32 - 17).abs() <= 2, "red should be ~17, got {px:?}");
    assert!((px[1] as i32 - 34).abs() <= 2, "green should be ~34, got {px:?}");
    assert!((px[2] as i32 - 51).abs() <= 2, "blue should be ~51, got {px:?}");

    // PNG uses the same background.
    let png = render_png(&scene, None).unwrap();
    assert_png_sane(&png, 400, 400);
}

#[test]
fn render_3d_scramble_partial_turn_and_net2d() {
    let mut scramble = Scene::default();
    scramble.state = CubeState::from_moves("R U R' U' F2").unwrap();
    scramble.style.background = "#FFFFFF".to_string();

    let frame = render_rgba(&scramble, None).unwrap();
    assert_eq!((frame.width, frame.height), (400, 400));
    assert!(count_pixels_different_from(&frame, [255, 255, 255, 255]) > 1000);
    let png = render_png(&scramble, None).unwrap();
    assert_png_sane(&png, 400, 400);

    // Partial turn (U1D3 mid-turn: both outer layers rotated by the same angle).
    let mut turning = scramble.clone();
    turning.layer_turn = Some(LayerTurn {
        axis: Axis::Y,
        angles_deg: LayerAngles {
            neg: -35.0,
            mid: 0.0,
            pos: -35.0,
        },
    });
    let turn_frame = render_rgba(&turning, None).unwrap();
    assert_ne!(frame.data, turn_frame.data, "partial turn must change pixels");
    let turn_png = render_png(&turning, None).unwrap();
    assert_png_sane(&turn_png, 400, 400);

    // 2D net layout.
    let mut net = scramble.clone();
    net.view.mode = ViewMode::Net2D;
    net.style.width = 320.0;
    net.style.height = 240.0;
    let net_frame = render_rgba(&net, None).unwrap();
    assert_eq!((net_frame.width, net_frame.height), (320, 240));
    assert_eq!(net_frame.data.len(), 320 * 240 * 4);
    assert!(count_pixels_different_from(&net_frame, [255, 255, 255, 255]) > 1000);
    let net_png = render_png(&net, None).unwrap();
    assert_png_sane(&net_png, 320, 240);
}

#[test]
fn text_mode_text_with_label_is_rejected_by_rasterizer() {
    let mut scene = Scene::default();
    assert_eq!(scene.style.text_mode, TextMode::Text);
    scene.annotations.push(Annotation::Label {
        face: Face::U,
        index: 4,
        text: "U".to_string(),
    });
    let err = render_rgba(&scene, None).unwrap_err();
    assert!(
        matches!(err, Error::RasterTextUnsupported),
        "expected RasterTextUnsupported, got {err:?}"
    );
    let err = render_png(&scene, None).unwrap_err();
    assert!(
        matches!(err, Error::RasterTextUnsupported),
        "expected RasterTextUnsupported, got {err:?}"
    );
}

#[cfg(feature = "text-path")]
fn find_ttf() -> Option<Vec<u8>> {
    use std::fs;
    use std::path::{Path, PathBuf};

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
fn text_mode_path_with_font_and_label_rasterizes_successfully() {
    let Some(font) = find_ttf() else {
        eprintln!("no system .ttf font found; skipping raster outline test");
        return;
    };
    let mut scene = Scene::default();
    scene.style.background = "#FFFFFF".to_string();
    scene.style.text_mode = TextMode::Path;
    scene.annotations.push(Annotation::Label {
        face: Face::U,
        index: 4,
        text: "U2 R'".to_string(),
    });

    let frame = render_rgba(&scene, Some(&font)).unwrap();
    assert_eq!((frame.width, frame.height), (400, 400));
    let png = render_png(&scene, Some(&font)).unwrap();
    assert_png_sane(&png, 400, 400);

    // Path mode requires font bytes even for rasterization.
    let err = render_rgba(&scene, None).unwrap_err();
    assert!(matches!(err, Error::MissingFont), "got {err:?}");
}

#[test]
fn rasterizer_reuses_buffers_across_frames() {
    let mut scene = Scene::default();
    scene.style.width = 200.0;
    scene.style.height = 150.0;
    scene.style.background = "#FF0000".to_string();
    let draw_red = build_draw_list(&scene).unwrap();

    let mut rasterizer = Rasterizer::new();
    let mut frame = RgbaFrame::new(200, 150);
    rasterizer.rasterize_into(&draw_red, &mut frame).unwrap();
    assert_eq!((frame.width, frame.height), (200, 150));
    assert_eq!(frame.data.len(), 200 * 150 * 4);
    assert_eq!(rasterizer.size(), Some((200, 150)));
    let red_corner = pixel(&frame, 0, 0);
    assert_eq!(red_corner, [255, 0, 0, 255]);

    // Reuse on a same-sized frame: no reallocation of the frame buffer or pixmap.
    let ptr = frame.data.as_ptr();
    let capacity = frame.data.capacity();
    scene.style.background = "#0000FF".to_string();
    let draw_blue = build_draw_list(&scene).unwrap();
    rasterizer.rasterize_into(&draw_blue, &mut frame).unwrap();
    assert_eq!(frame.data.as_ptr(), ptr, "frame buffer should be reused");
    assert_eq!(
        frame.data.capacity(),
        capacity,
        "frame capacity should be unchanged"
    );
    assert_eq!(rasterizer.size(), Some((200, 150)));
    assert_eq!(pixel(&frame, 0, 0), [0, 0, 255, 255]);
    assert_ne!(red_corner, pixel(&frame, 0, 0));

    // The free function/method convenience APIs agree with rasterize_into.
    let from_free_fn = rasterize_draw_list(&draw_blue).unwrap();
    assert_eq!(from_free_fn, frame);
    rasterizer.draw(&draw_blue).unwrap();
    assert_eq!(rasterizer.to_rgba_frame().unwrap(), frame);
    let fresh = Rasterizer::new().rasterize_frame(&draw_blue).unwrap();
    assert_eq!(fresh, frame);

    // Changing canvas size reallocates the internal pixmap and updates the frame.
    scene.style.width = 120.0;
    scene.style.height = 90.0;
    let draw_small = build_draw_list(&scene).unwrap();
    rasterizer.rasterize_into(&draw_small, &mut frame).unwrap();
    assert_eq!(rasterizer.size(), Some((120, 90)));
    assert_eq!((frame.width, frame.height), (120, 90));
    assert_eq!(frame.data.len(), 120 * 90 * 4);
    assert_eq!(pixel(&frame, 0, 0), [0, 0, 255, 255]);
}

#[test]
fn rasterizer_handles_all_path_segments_and_fill_rules() {
    let mut draw = DrawList::new(160.0, 120.0, "transparent");
    let path = Path::new(vec![
        PathSegment::MoveTo(Point2::new(10.0, 10.0)),
        PathSegment::LineTo(Point2::new(150.0, 10.0)),
        PathSegment::QuadTo {
            ctrl: Point2::new(150.0, 60.0),
            to: Point2::new(140.0, 110.0),
        },
        PathSegment::CubicTo {
            c1: Point2::new(100.0, 115.0),
            c2: Point2::new(50.0, 115.0),
            to: Point2::new(10.0, 110.0),
        },
        PathSegment::Close,
    ]);
    draw.commands.push(DrawCommand::Path {
        path: path.clone(),
        fill: Some("#009B48".to_string()),
        stroke: Some("#1A1A1A".to_string()),
        stroke_width: 3.0,
        fill_rule: FillRule::EvenOdd,
    });
    draw.commands.push(DrawCommand::Path {
        path,
        fill: Some("#FFD500".to_string()),
        stroke: Some("#000000".to_string()),
        stroke_width: 1.5,
        fill_rule: FillRule::NonZero,
    });
    draw.commands.push(DrawCommand::Polygon {
        points: vec![
            Point2::new(5.0, 5.0),
            Point2::new(30.0, 5.0),
            Point2::new(30.0, 30.0),
            Point2::new(5.0, 30.0),
        ],
        fill: Some("#B71234".to_string()),
        stroke: Some("#1A1A1A".to_string()),
        stroke_width: 2.0,
    });

    let frame = rasterize_draw_list(&draw).unwrap();
    assert_eq!((frame.width, frame.height), (160, 120));
    assert!(frame.data.chunks_exact(4).any(|px| px[3] == 255));
    // Something was drawn at the polygon corner area.
    assert_eq!(pixel(&frame, 0, 0), [0, 0, 0, 0]);
    assert!(frame.data.chunks_exact(4).filter(|px| px[3] > 0).count() > 500);

    // Invalid background color is an explicit error.
    let mut bad = draw.clone();
    bad.background = "not-a-color".to_string();
    let err = rasterize_draw_list(&bad).unwrap_err();
    assert!(matches!(err, Error::InvalidColor(_)), "got {err:?}");
}
