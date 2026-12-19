//! Stage 7 CPU rasterization benchmark (design.md §7).
//!
//! Run with:
//! `cargo run --release -p rubikviz --features "text-path raster" --example bench_raster`
//!
//! Measures `build_draw_list_with_outline_font` + direct `tiny-skia`
//! rasterization into a reused pixmap/frame buffer.  SVG serialization and PNG
//! encoding are NOT included.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use rubikviz::{
    build_draw_list_with_outline_font, Annotation, ArrowDirection, Axis, Face, LayerAngles,
    LayerTurn, OutlineFont, Rasterizer, RgbaFrame, Scene, TextMode,
};

const WARMUP_FRAMES: usize = 100;
const MEASURED_FRAMES: usize = 1000;

fn find_ttf() -> Option<(PathBuf, Vec<u8>)> {
    for var in ["RUBIKVIZ_BENCH_FONT", "RUBIKVIZ_FONT"] {
        if let Ok(custom) = std::env::var(var) {
            let path = PathBuf::from(custom);
            if let Ok(bytes) = fs::read(&path) {
                if OutlineFont::parse(&bytes).is_ok() {
                    return Some((path, bytes));
                }
            }
        }
    }

    // Prefer well-known Latin TrueType fonts so symbol-only fonts (e.g. wingding.ttf) are skipped.
    let mut preferred = Vec::new();
    if cfg!(windows) {
        let windir = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let fonts_dir = windir.join("Fonts");
        for name in [
            "arial.ttf",
            "segoeui.ttf",
            "consola.ttf",
            "calibri.ttf",
            "tahoma.ttf",
        ] {
            preferred.push(fonts_dir.join(name));
        }
    } else if cfg!(target_os = "macos") {
        for path in [
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/System/Library/Fonts/Supplemental/Courier New.ttf",
            "/Library/Fonts/Arial.ttf",
        ] {
            preferred.push(PathBuf::from(path));
        }
    } else {
        for path in [
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
        ] {
            preferred.push(PathBuf::from(path));
        }
    }
    for path in preferred {
        if let Ok(bytes) = fs::read(&path) {
            if OutlineFont::parse(&bytes).is_ok() {
                return Some((path, bytes));
            }
        }
    }

    fn walk(dir: &Path, depth: u32) -> Option<(PathBuf, Vec<u8>)> {
        if depth == 0 {
            return None;
        }
        let mut subdirs = Vec::new();
        let mut files = Vec::new();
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
                files.push(path);
            }
        }
        files.sort();
        for path in files {
            if let Ok(bytes) = fs::read(&path) {
                if OutlineFont::parse(&bytes).is_ok() {
                    return Some((path, bytes));
                }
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

    let mut roots = Vec::new();
    if cfg!(windows) {
        let windir = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        roots.push(windir.join("Fonts"));
        if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
            roots.push(
                PathBuf::from(local_app_data)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Fonts"),
            );
        }
    } else if cfg!(target_os = "macos") {
        roots.push(PathBuf::from("/System/Library/Fonts"));
        roots.push(PathBuf::from("/Library/Fonts"));
    } else {
        roots.push(PathBuf::from("/usr/share/fonts"));
        roots.push(PathBuf::from("/usr/local/share/fonts"));
    }

    for root in roots {
        if let Some(found) = walk(&root, 6) {
            return Some(found);
        }
    }
    None
}

fn make_scene(width: f64, height: f64, with_labels: bool) -> Scene {
    let mut scene = Scene::default();
    scene.state = rubikviz::CubeState::from_moves("R U R' U'").unwrap();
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
    if cfg!(target_os = "macos") {
        if let Ok(output) = std::process::Command::new("sysctl")
            .args(["-n", "machdep.cpu.brand_string"])
            .output()
        {
            if output.status.success() {
                if let Ok(s) = String::from_utf8(output.stdout) {
                    if !s.trim().is_empty() {
                        return s.trim().to_string();
                    }
                }
            }
        }
    }
    if cfg!(windows) {
        if let Ok(output) = std::process::Command::new("reg")
            .args([
                "query",
                r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0",
                "/v",
                "ProcessorNameString",
            ])
            .output()
        {
            if output.status.success() {
                let text = String::from_utf8_lossy(&output.stdout);
                for line in text.lines() {
                    if let Some((_, value)) = line.split_once("REG_SZ") {
                        let name = value.trim();
                        if !name.is_empty() {
                            return name.to_string();
                        }
                    }
                }
            }
        }
        if let Ok(id) = std::env::var("PROCESSOR_IDENTIFIER") {
            if !id.trim().is_empty() {
                return id.trim().to_string();
            }
        }
    }
    "unknown".to_string()
}

fn main() {
    let font_found = find_ttf();
    let font_bytes = font_found.as_ref().map(|(_, bytes)| bytes.as_slice());
    println!("rubikviz stage-7 CPU raster benchmark (design.md §7)");
    println!(
        "Warmup: {WARMUP_FRAMES} frames, measured: {MEASURED_FRAMES} frames, anti-alias: ON"
    );
    println!(
        "Mode: build_draw_list_with_outline_font (reused OutlineFont) + direct tiny-skia rasterization (no SVG, no PNG encode)"
    );
    println!(
        "Scene: scramble R U R' U', partial U1D3 turn advanced every frame, face arrow{}",
        if let Some((path, _)) = &font_found {
            format!(" (+ sticker/arrow labels with text_mode=path, font: {})", path.display())
        } else {
            " (no labels)".to_string()
        }
    );
    println!(
        "Environment: {} {} | CPU: {}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        cpu_model()
    );
    println!();

    if font_bytes.is_none() {
        println!("[skip] no system .ttf font found (set RUBIKVIZ_BENCH_FONT to specify one); label cases skipped");
    }

    let mut results = Vec::new();
    for (w, h) in [(512u32, 512u32), (800u32, 800u32)] {
        results.push(run_case(
            &format!("{w}x{h} no labels"),
            w,
            h,
            false,
            None,
        ));
        if let Some(font) = font_bytes {
            results.push(run_case(
                &format!("{w}x{h} labels (reused OutlineFont)"),
                w,
                h,
                true,
                Some(font),
            ));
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
