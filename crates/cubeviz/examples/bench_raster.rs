//! Stage 7 CPU rasterization benchmark (design.md §7).
//!
//! Run with:
//! `cargo run --release -p cubeviz --features "text-path raster" --example bench_raster`
//!
//! Measures `build_draw_list_with_outline_font` + direct `tiny-skia`
//! rasterization into a reused pixmap/frame buffer.  SVG serialization and PNG
//! encoding are NOT included.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use cubeviz::{
    build_draw_list_with_outline_font, Annotation, ArrowDirection, Axis, Face, LayerAngles,
    LayerTurn, OutlineFont, Rasterizer, RgbaFrame, Scene, TextMode,
};

const WARMUP_FRAMES: usize = 100;
const MEASURED_FRAMES: usize = 1000;

fn find_ttf() -> Option<Vec<u8>> {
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
    for root in ["/usr/share/fonts", "/usr/local/share/fonts"] {
        if let Some(path) = walk(Path::new(root), 6) {
            if let Ok(bytes) = fs::read(path) {
                return Some(bytes);
            }
        }
    }
    None
}

fn make_scene(width: f64, height: f64, with_labels: bool) -> Scene {
    let mut scene = Scene::default();
    scene.state = cubeviz::CubeState::from_moves("R U R' U'").unwrap();
    scene.style.width = width;
    scene.style.height = height;
    scene.style.background = "#FFFFFF".to_string();
    scene.layer_turn = Some(LayerTurn {
        axis: Axis::Y,
        angles_deg: LayerAngles {
            neg: 0.0,
            mid: 0.0,
            pos: 0.0,
        },
    });
    if with_labels {
        scene.style.text_mode = TextMode::Path;
        scene.annotations.push(Annotation::Label {
            face: Face::U,
            index: 4,
            text: "U".to_string(),
        });
        scene.annotations.push(Annotation::FaceArrow {
            face: Face::F,
            direction: ArrowDirection::Cw,
            label: Some("1".to_string()),
            color: None,
        });
    } else {
        scene.annotations.push(Annotation::FaceArrow {
            face: Face::F,
            direction: ArrowDirection::Cw,
            label: None,
            color: None,
        });
    }
    scene
}

fn percentile(sorted_ms: &[f64], pct: f64) -> f64 {
    if sorted_ms.is_empty() {
        return 0.0;
    }
    let idx = ((pct / 100.0) * sorted_ms.len() as f64).ceil() as usize;
    sorted_ms[idx.saturating_sub(1).min(sorted_ms.len() - 1)]
}

struct CaseResult {
    label: String,
    avg_ms: f64,
    p95_ms: f64,
    fps: f64,
}

fn run_case(
    label: &str,
    width: u32,
    height: u32,
    with_labels: bool,
    font_bytes: Option<&[u8]>,
) -> CaseResult {
    let mut scene = make_scene(width as f64, height as f64, with_labels);
    let mut rasterizer = Rasterizer::new();
    let mut frame = RgbaFrame::new(width, height);

    let outline_font = if with_labels {
        font_bytes.map(|bytes| OutlineFont::parse(bytes).expect("parse outline font"))
    } else {
        None
    };

    // Advance a partial U1D3 turn each frame: pos = -θ, neg = -θ.
    let mut draw_frame = |frame_index: usize, rasterizer: &mut Rasterizer, frame: &mut RgbaFrame| {
        let theta = ((frame_index as f64) * 2.0) % 90.0;
        if let Some(turn) = scene.layer_turn.as_mut() {
            turn.angles_deg = LayerAngles {
                neg: -theta,
                mid: 0.0,
                pos: -theta,
            };
        }
        let draw_list =
            build_draw_list_with_outline_font(&scene, outline_font.as_ref()).expect("build draw list");
        rasterizer
            .rasterize_into(&draw_list, frame)
            .expect("rasterize");
    };

    for i in 0..WARMUP_FRAMES {
        draw_frame(i, &mut rasterizer, &mut frame);
    }

    let mut times_ms = Vec::with_capacity(MEASURED_FRAMES);
    let start = Instant::now();
    for i in 0..MEASURED_FRAMES {
        let t0 = Instant::now();
        draw_frame(i, &mut rasterizer, &mut frame);
        times_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let total_s = start.elapsed().as_secs_f64();

    let avg_ms = times_ms.iter().sum::<f64>() / times_ms.len() as f64;
    let mut sorted = times_ms.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let p95_ms = percentile(&sorted, 95.0);
    let fps = MEASURED_FRAMES as f64 / total_s;

    CaseResult {
        label: label.to_string(),
        avg_ms,
        p95_ms,
        fps,
    }
}

fn cpu_model() -> String {
    if let Ok(text) = fs::read_to_string("/proc/cpuinfo") {
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("model name") {
                if let Some((_, value)) = rest.split_once(':') {
                    return value.trim().to_string();
                }
            }
        }
    }
    "unknown".to_string()
}

fn main() {
    let font_bytes = find_ttf();
    println!("cubeviz stage-7 CPU raster benchmark (design.md §7)");
    println!(
        "Warmup: {WARMUP_FRAMES} frames, measured: {MEASURED_FRAMES} frames, anti-alias: ON"
    );
    println!(
        "Mode: build_draw_list_with_outline_font (reused OutlineFont) + direct tiny-skia rasterization (no SVG, no PNG encode)"
    );
    println!(
        "Scene: scramble R U R' U', partial U1D3 turn advanced every frame, face arrow{}",
        if font_bytes.is_some() {
            " (+ sticker/arrow labels with text_mode=path)"
        } else {
            " (no labels)"
        }
    );
    println!(
        "Environment: {} {} | CPU: {}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        cpu_model()
    );
    println!();

    let mut results = Vec::new();
    for (w, h) in [(512u32, 512u32), (800u32, 800u32)] {
        results.push(run_case(
            &format!("{w}x{h} no labels"),
            w,
            h,
            false,
            None,
        ));
        if let Some(font) = font_bytes.as_deref() {
            results.push(run_case(
                &format!("{w}x{h} labels (reused OutlineFont)"),
                w,
                h,
                true,
                Some(font),
            ));
        } else {
            println!("[skip] no .ttf font found under /usr/share/fonts; label cases skipped");
        }
    }

    println!(
        "{:<42} {:>10} {:>10} {:>10} {:>8}",
        "case", "avg (ms)", "p95 (ms)", "FPS", "<=16.67ms"
    );
    println!("{}", "-".repeat(85));
    for r in &results {
        println!(
            "{:<42} {:>10.3} {:>10.3} {:>10.2} {:>8}",
            r.label,
            r.avg_ms,
            r.p95_ms,
            r.fps,
            if r.avg_ms <= 16.67 && r.p95_ms <= 16.67 {
                "PASS"
            } else {
                "FAIL"
            }
        );
    }
    println!();
    let all_60fps = results
        .iter()
        .all(|r| r.avg_ms <= 16.67 && r.p95_ms <= 16.67);
    println!(
        "60 FPS target (avg and p95 <= 16.67 ms/frame): {}",
        if all_60fps { "PASS" } else { "FAIL" }
    );
}
