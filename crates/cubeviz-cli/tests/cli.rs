use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::SeqCst);
        let path =
            std::env::temp_dir().join(format!("cubeviz-cli-{}-{}-{}", std::process::id(), tag, id));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }

    fn write(&self, name: &str, content: &str) -> PathBuf {
        let path = self.path.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&path, content).unwrap();
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn cubeviz() -> Command {
    Command::new(env!("CARGO_BIN_EXE_cubeviz"))
}

fn assert_svg_sane(svg: &str) {
    assert!(svg.starts_with("<svg"), "missing <svg> root: {svg}");
    assert!(svg.trim_end().ends_with("</svg>"), "missing closing </svg>");
    assert!(!svg.contains("NaN"));
    assert!(!svg.contains("Infinity"));
}

#[test]
fn defaults_extends_and_body_priority_render_to_file() {
    let dir = TempDir::new("priority");
    let defaults = dir.write(
        "defaults.json",
        r##"{
            "style": {"width": 320, "height": 240, "background": "#101010"},
            "view": {"camera": {"azimuth_deg": 10.0}}
        }"##,
    );
    dir.write(
        "shared.json",
        r##"{
            "state": {"moves": "R"},
            "style": {"background": "#222222", "stroke_width": 1.5}
        }"##,
    );
    dir.write(
        "mid.json",
        r##"{
            "extends": "./shared.json",
            "state": {"moves": "U"},
            "style": {"width": 500, "font": "./fonts/mid.ttf"}
        }"##,
    );
    let fig = dir.write(
        "fig.json",
        r##"{
            "extends": "./mid.json",
            "state": {"moves": "R U R' U'"},
            "style": {"palette": {"g": "#00AA00"}}
        }"##,
    );
    let out = dir.path.join("fig.svg");

    let output = cubeviz()
        .arg("render")
        .arg(&fig)
        .arg("--defaults")
        .arg(&defaults)
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty(), "stdout should be empty with -o");

    let svg = fs::read_to_string(&out).unwrap();
    assert_svg_sane(&svg);
    assert!(
        svg.contains("width=\"500\""),
        "mid width should override defaults"
    );
    assert!(
        svg.contains("height=\"240\""),
        "defaults height should remain"
    );
    assert!(
        svg.contains("fill=\"#222222\""),
        "extends parent background should override defaults"
    );
    assert!(
        svg.contains("fill=\"#00AA00\""),
        "input body palette should apply"
    );
    assert!(svg.contains("<polygon"));
    assert!(svg.contains("<path"));
}

#[test]
fn multiple_defaults_apply_left_to_right_and_stdout_is_used_without_output() {
    let dir = TempDir::new("multiple");
    let d1 = dir.write(
        "d1.json",
        r##"{"style":{"width":300,"background":"#111111"}}"##,
    );
    let d2 = dir.write(
        "d2.json",
        r##"{"style":{"height":260,"background":"#333333"}}"##,
    );
    let input = dir.write("input.json", r#"{"state":{"moves":"F"}}"#);

    let output = cubeviz()
        .arg("render")
        .arg(&input)
        .arg("--defaults")
        .arg(&d1)
        .arg("--defaults")
        .arg(&d2)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let svg = String::from_utf8(output.stdout).unwrap();
    assert_svg_sane(&svg);
    assert!(svg.contains("width=\"300\""));
    assert!(svg.contains("height=\"260\""));
    assert!(svg.contains("fill=\"#333333\""));
}

#[test]
fn circular_extends_is_detected() {
    let dir = TempDir::new("cycle");
    let self_ref = dir.write("self.json", r#"{"extends":"./self.json"}"#);
    let output = cubeviz().arg("render").arg(&self_ref).output().unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("circular extends reference"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("self.json"), "stderr: {stderr}");

    let a = dir.write("a.json", r#"{"extends":"./b.json"}"#);
    dir.write("b.json", r#"{"extends":"./a.json"}"#);
    let output = cubeviz().arg("render").arg(&a).output().unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("circular extends reference"),
        "stderr: {stderr}"
    );
    assert!(
        stderr.contains("a.json") && stderr.contains("b.json"),
        "stderr: {stderr}"
    );
}

#[test]
fn invalid_json_reports_failure() {
    let dir = TempDir::new("invalid");
    let bad = dir.write("bad.json", r#"{"unknown_field": 1}"#);
    let output = cubeviz().arg("render").arg(&bad).output().unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("unknown field"), "stderr: {stderr}");
}

#[test]
fn validate_solvable_rejects_unsolvable_cubie() {
    let dir = TempDir::new("solvable");
    let valid_cubie = r#"{
        "cp": [0, 1, 2, 3, 4, 5, 6, 7],
        "co": [0, 0, 0, 0, 0, 0, 0, 0],
        "ep": [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        "eo": [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    }"#;
    let twisted_cubie = r#"{
        "cp": [0, 1, 2, 3, 4, 5, 6, 7],
        "co": [1, 0, 0, 0, 0, 0, 0, 0],
        "ep": [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        "eo": [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    }"#;
    let valid = dir.write(
        "valid.json",
        &format!(r#"{{"state":{{"cubie":{valid_cubie}}}}}"#),
    );
    let twisted = dir.write(
        "twisted.json",
        &format!(r#"{{"state":{{"cubie":{twisted_cubie}}}}}"#),
    );

    // Without the flag the structurally valid but unsolvable state renders.
    let output = cubeviz().arg("render").arg(&twisted).output().unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    // With --validate-solvable the twisted corner is rejected.
    let output = cubeviz()
        .arg("render")
        .arg(&twisted)
        .arg("--validate-solvable")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("solvable"), "stderr: {stderr}");

    // A solvable cubie still succeeds with --validate-solvable.
    let output = cubeviz()
        .arg("render")
        .arg(&valid)
        .arg("--validate-solvable")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn path_text_mode_without_font_is_an_error() {
    let dir = TempDir::new("path-missing-font");
    let scene = dir.write(
        "scene.json",
        r#"{"style":{"text_mode":"path"},"annotations":[{"type":"label","face":"U","index":4,"text":"U"}]}"#,
    );
    let output = cubeviz().arg("render").arg(&scene).output().unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("font"), "stderr: {stderr}");
}

fn find_ttf() -> Option<PathBuf> {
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
            return Some(path);
        }
    }
    None
}

#[test]
fn path_text_mode_with_font_renders_outlines() {
    let Some(font) = find_ttf() else {
        eprintln!("no .ttf font found under /usr/share/fonts; skipping CLI outline test");
        return;
    };
    let dir = TempDir::new("path-with-font");
    let scene = dir.write(
        "scene.json",
        r#"{"style":{"text_mode":"path"},"annotations":[{"type":"label","face":"U","index":4,"text":"U"}]}"#,
    );
    let output = cubeviz()
        .arg("render")
        .arg(&scene)
        .arg("--font")
        .arg(&font)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let svg = String::from_utf8(output.stdout).unwrap();
    assert_svg_sane(&svg);
    assert!(svg.contains("<path"));
    assert!(!svg.contains("<text"));
}

#[test]
fn render_png_by_extension_and_format_flag() {
    let dir = TempDir::new("png");
    let scene = dir.write(
        "scene.json",
        r##"{"state":{"moves":"R U"},"style":{"width":120,"height":80,"background":"#101010"}}"##,
    );

    // Auto-detect PNG from the -o extension.
    let out = dir.path.join("out.png");
    let output = cubeviz()
        .arg("render")
        .arg(&scene)
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    let bytes = fs::read(&out).unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(&bytes[12..16], b"IHDR");
    assert_eq!(u32::from_be_bytes(bytes[16..20].try_into().unwrap()), 120);
    assert_eq!(u32::from_be_bytes(bytes[20..24].try_into().unwrap()), 80);

    // Explicit --format png overrides a non-.png output extension.
    let forced = dir.path.join("forced.bin");
    let output = cubeviz()
        .arg("render")
        .arg(&scene)
        .arg("--format")
        .arg("png")
        .arg("-o")
        .arg(&forced)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let forced_bytes = fs::read(&forced).unwrap();
    assert_eq!(&forced_bytes[..8], b"\x89PNG\r\n\x1a\n");

    // Explicit --format svg overrides a .png extension.
    let svg_out = dir.path.join("forced.png");
    let output = cubeviz()
        .arg("render")
        .arg(&scene)
        .arg("--format")
        .arg("svg")
        .arg("-o")
        .arg(&svg_out)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let svg = fs::read_to_string(&svg_out).unwrap();
    assert_svg_sane(&svg);
}

#[test]
fn animate_produces_gif89a_with_expected_dimensions_and_loop() {
    let dir = TempDir::new("animate-gif");
    let defaults = dir.write(
        "defaults.json",
        r##"{"style":{"width":96,"height":72,"background":"#101010"}}"##,
    );
    let scene = dir.write(
        "scene.json",
        r##"{"state":{"moves":"R U"}}"##,
    );
    let out = dir.path.join("anim.gif");

    let output = cubeviz()
        .arg("animate")
        .arg(&scene)
        .arg("--defaults")
        .arg(&defaults)
        .arg("--moves")
        .arg("U1D3 R2")
        .arg("--fps")
        .arg("10")
        .arg("--move-ms")
        .arg("180")
        .arg("--pause-ms")
        .arg("0")
        .arg("--start-hold-ms")
        .arg("0")
        .arg("--end-hold-ms")
        .arg("100")
        .arg("--easing")
        .arg("linear")
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty(), "stdout should be empty with -o");

    let bytes = fs::read(&out).unwrap();
    assert!(bytes.len() > 20, "GIF unexpectedly small");
    assert_eq!(&bytes[..6], b"GIF89a", "missing GIF89a signature");
    let width = u16::from_le_bytes(bytes[6..8].try_into().unwrap());
    let height = u16::from_le_bytes(bytes[8..10].try_into().unwrap());
    assert_eq!((width, height), (96, 72));
    assert!(
        bytes.windows(11).any(|w| w == b"NETSCAPE2.0"),
        "expected infinite-loop NETSCAPE extension"
    );
    assert_eq!(*bytes.last().unwrap(), 0x3B, "missing GIF trailer");

    // Decode every frame to confirm the stream is structurally valid.
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    let mut decoder = options.read_info(std::io::Cursor::new(&bytes)).unwrap();
    let mut frame_count = 0usize;
    let mut total_delay_cs = 0u32;
    while let Some(frame) = decoder.read_next_frame().unwrap() {
        assert_eq!((frame.width, frame.height), (width, height));
        total_delay_cs += frame.delay as u32;
        frame_count += 1;
    }
    assert!(
        frame_count >= 3,
        "expected multiple animation frames, got {frame_count}"
    );
    assert!(
        total_delay_cs >= 30,
        "expected combined frame delays to preserve holds, got {total_delay_cs}0ms"
    );
}

#[test]
fn animate_webp_produces_riff_webp_animation_header() {
    let dir = TempDir::new("animate-webp");
    let scene = dir.write(
        "scene.json",
        r##"{"state":{"moves":"F"},"style":{"width":64,"height":64,"background":"#FFFFFF"}}"##,
    );
    let out = dir.path.join("anim.webp");

    let output = cubeviz()
        .arg("animate")
        .arg(&scene)
        .arg("--moves")
        .arg("R U R' U'")
        .arg("--fps")
        .arg("10")
        .arg("--move-ms")
        .arg("60")
        .arg("--pause-ms")
        .arg("0")
        .arg("--start-hold-ms")
        .arg("0")
        .arg("--end-hold-ms")
        .arg("20")
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let bytes = fs::read(&out).unwrap();
    assert!(bytes.len() > 12, "WebP unexpectedly small");
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WEBP");
    // Animated WebP uses the extended VP8X chunk and contains an ANIM chunk.
    assert_eq!(&bytes[12..16], b"VP8X");
    assert!(
        bytes.windows(4).any(|w| w == b"ANIM"),
        "expected WebP ANIM chunk"
    );
}

#[test]
fn animate_without_input_and_with_transparent_background() {
    let dir = TempDir::new("animate-no-input");
    let out = dir.path.join("solved.gif");
    let output = cubeviz()
        .arg("animate")
        .arg("--moves")
        .arg("R M' x")
        .arg("--fps")
        .arg("5")
        .arg("--move-ms")
        .arg("50")
        .arg("--pause-ms")
        .arg("0")
        .arg("--start-hold-ms")
        .arg("0")
        .arg("--end-hold-ms")
        .arg("0")
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let bytes = fs::read(&out).unwrap();
    assert_eq!(&bytes[..6], b"GIF89a");
    let width = u16::from_le_bytes(bytes[6..8].try_into().unwrap());
    let height = u16::from_le_bytes(bytes[8..10].try_into().unwrap());
    assert_eq!((width, height), (400, 400));

    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    let mut decoder = options.read_info(std::io::Cursor::new(&bytes)).unwrap();
    let mut frames = 0usize;
    while decoder.read_next_frame().unwrap().is_some() {
        frames += 1;
    }
    assert!(frames >= 3, "transparent-background GIF should still decode, got {frames}");
}

#[test]
fn animate_rejects_invalid_moves_and_unknown_extension() {
    let dir = TempDir::new("animate-errors");
    let out = dir.path.join("out.gif");
    let output = cubeviz()
        .arg("animate")
        .arg("--moves")
        .arg("R Z")
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("move token"), "stderr: {stderr}");

    let bad_ext = dir.path.join("out.bin");
    let output = cubeviz()
        .arg("animate")
        .arg("--moves")
        .arg("R")
        .arg("-o")
        .arg(&bad_ext)
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("unsupported animation output extension"), "stderr: {stderr}");
}

#[test]
fn animate_reads_animation_section_from_json_and_supports_reverse() {
    let dir = TempDir::new("animate-json-section");
    let defaults = dir.write(
        "defaults.json",
        r##"{
            "style": {"width": 64, "height": 64, "background": "#FFFFFF"},
            "animation": {"fps": 10, "move_ms": 120, "pause_ms": 0, "start_hold_ms": 100, "end_hold_ms": 100}
        }"##,
    );
    let scene = dir.write(
        "anim.json",
        r##"{
            "state": {"moves": "R U"},
            "animation": {"moves": "R U", "reverse": true, "easing": "linear"}
        }"##,
    );
    let out = dir.path.join("solve.gif");

    let output = cubeviz()
        .arg("animate")
        .arg(&scene)
        .arg("--defaults")
        .arg(&defaults)
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let bytes = fs::read(&out).unwrap();
    assert_eq!(&bytes[..6], b"GIF89a");
}

#[test]
fn multilevel_defaults_plus_extends_preserves_null_clear() {
    let dir = TempDir::new("multilevel-null-clear");
    let defaults = dir.write("defaults.json", r##"{"style": {"width": 900}}"##);
    let _parent = dir.write("parent.json", r##"{"style": null}"##);
    let child = dir.write(
        "child.json",
        r##"{"extends": "./parent.json", "style": {"height": 300}}"##,
    );
    let out = dir.path.join("out.svg");

    let output = cubeviz()
        .arg("render")
        .arg(&child)
        .arg("--defaults")
        .arg(&defaults)
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let svg = fs::read_to_string(&out).unwrap();
    // Parent's `style: null` cleared defaults' width=900 back to built-in 400.
    assert!(svg.contains("width=\"400\""), "svg: {svg}");
    assert!(svg.contains("height=\"300\""), "svg: {svg}");
}

#[test]
fn gif_cumulative_timestamps_preserve_exact_duration() {
    let dir = TempDir::new("gif-duration");
    let scene = dir.write(
        "scene.json",
        r##"{"style": {"width": 64, "height": 64, "background": "#FFFFFF"}}"##,
    );
    let out = dir.path.join("exact.gif");
    let output = cubeviz()
        .arg("animate")
        .arg(&scene)
        .arg("--moves")
        .arg("R")
        .arg("--fps")
        .arg("30")
        .arg("--move-ms")
        .arg("1000")
        .arg("--pause-ms")
        .arg("0")
        .arg("--start-hold-ms")
        .arg("0")
        .arg("--end-hold-ms")
        .arg("0")
        .arg("-o")
        .arg(&out)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let bytes = fs::read(&out).unwrap();
    let mut decoder = gif::DecodeOptions::new()
        .read_info(std::io::Cursor::new(&bytes))
        .unwrap();
    let mut total_cs = 0u32;
    while let Some(frame) = decoder.read_next_frame().unwrap() {
        total_cs += frame.delay as u32;
    }
    assert_eq!(total_cs, 100, "expected 1000ms (100cs), got {total_cs}cs");
}
