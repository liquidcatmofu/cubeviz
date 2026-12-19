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
            std::env::temp_dir().join(format!("rubikviz-cli-{}-{}-{}", std::process::id(), tag, id));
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

fn rubikviz() -> Command {
    Command::new(env!("CARGO_BIN_EXE_rubikviz"))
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

    let output = rubikviz()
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

    let output = rubikviz()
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
    let output = rubikviz().arg("render").arg(&self_ref).output().unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("circular extends reference"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("self.json"), "stderr: {stderr}");

    let a = dir.write("a.json", r#"{"extends":"./b.json"}"#);
    dir.write("b.json", r#"{"extends":"./a.json"}"#);
    let output = rubikviz().arg("render").arg(&a).output().unwrap();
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
    let output = rubikviz().arg("render").arg(&bad).output().unwrap();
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
    let output = rubikviz().arg("render").arg(&twisted).output().unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    // With --validate-solvable the twisted corner is rejected.
    let output = rubikviz()
        .arg("render")
        .arg(&twisted)
        .arg("--validate-solvable")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("solvable"), "stderr: {stderr}");

    // A solvable cubie still succeeds with --validate-solvable.
    let output = rubikviz()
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
fn path_text_mode_missing_explicit_font_is_an_error() {
    let dir = TempDir::new("path-missing-font");
    let scene = dir.write(
        "scene.json",
        r#"{"style":{"text_mode":"path"},"annotations":[{"type":"label","face":"U","index":4,"text":"U"}]}"#,
    );

    // Explicit missing file path must fail rather than silently falling back.
    let output = rubikviz()
        .arg("render")
        .arg(&scene)
        .arg("--font")
        .arg(dir.path.join("does-not-exist.ttf"))
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("font"), "stderr: {stderr}");

    // Explicit unknown family name must also fail cleanly.
    let output = rubikviz()
        .arg("render")
        .arg(&scene)
        .arg("--font")
        .arg("NoSuchRubikvizFontFamily99999")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("font"), "stderr: {stderr}");

    // Invalid RUBIKVIZ_FONT env var must fail cleanly.
    let output = rubikviz()
        .arg("render")
        .arg(&scene)
        .env("RUBIKVIZ_FONT", dir.path.join("missing-env-font.ttf"))
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("RUBIKVIZ_FONT"), "stderr: {stderr}");

    // Explicit empty --font "" must fail rather than silently falling back.
    let output = rubikviz()
        .arg("render")
        .arg(&scene)
        .arg("--font")
        .arg("")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("--font"), "stderr: {stderr}");

    // Corrupt font file must report source clearly.
    let corrupt = dir.write("corrupt.ttf", "not a valid font");
    let output = rubikviz()
        .arg("render")
        .arg(&scene)
        .arg("--font")
        .arg(&corrupt)
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("invalid font") && stderr.contains("--font"),
        "stderr: {stderr}"
    );
}

#[test]
fn path_text_mode_font_priority_and_case_insensitive_family() {
    let Some(font) = find_ttf() else {
        eprintln!("no system .ttf font found; skipping font priority CLI test");
        return;
    };
    let dir = TempDir::new("path-font-priority");
    let missing = dir.path.join("nonexistent.ttf");

    // 1. style.font overrides an invalid RUBIKVIZ_FONT.
    let valid_scene = dir.write(
        "valid.json",
        &format!(
            r#"{{"style":{{"text_mode":"path","font":{:?}}},"annotations":[{{"type":"label","face":"U","index":4,"text":"U"}}]}}"#,
            font.to_string_lossy()
        ),
    );
    let output = rubikviz()
        .arg("render")
        .arg(&valid_scene)
        .env("RUBIKVIZ_FONT", &missing)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "style.font should override RUBIKVIZ_FONT; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    // 2. --font overrides both an invalid style.font and an invalid RUBIKVIZ_FONT.
    let broken_scene = dir.write(
        "broken.json",
        r#"{"style":{"text_mode":"path","font":"./does-not-exist.ttf"},"annotations":[{"type":"label","face":"U","index":4,"text":"U"}]}"#,
    );
    let output = rubikviz()
        .arg("render")
        .arg(&broken_scene)
        .arg("--font")
        .arg(&font)
        .env("RUBIKVIZ_FONT", &missing)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "--font should override style.font and RUBIKVIZ_FONT; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    // 3. Case-insensitive family name matching (e.g. "SANS-SERIF").
    let output = rubikviz()
        .arg("render")
        .arg(&broken_scene)
        .arg("--font")
        .arg("SANS-SERIF")
        .env_remove("RUBIKVIZ_FONT")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "case-insensitive family name failed; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn path_text_mode_auto_discovers_system_font_and_env_var() {
    let Some(font) = find_ttf() else {
        eprintln!("no system .ttf font found; skipping auto-discovery CLI test");
        return;
    };
    let dir = TempDir::new("path-auto-font");
    let scene = dir.write(
        "scene.json",
        r#"{"style":{"text_mode":"path"},"annotations":[{"type":"label","face":"U","index":4,"text":"U"}]}"#,
    );

    // Auto-discovery via fontdb when neither --font, style.font, nor RUBIKVIZ_FONT is set.
    let output = rubikviz()
        .arg("render")
        .arg(&scene)
        .env_remove("RUBIKVIZ_FONT")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let svg = String::from_utf8(output.stdout).unwrap();
    assert_svg_sane(&svg);
    assert!(!svg.contains("<text"), "path mode must not emit <text>");

    // Generic family name via --font and JSON style.font.
    let output = rubikviz()
        .arg("render")
        .arg(&scene)
        .arg("--font")
        .arg("sans-serif")
        .env_remove("RUBIKVIZ_FONT")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let svg = String::from_utf8(output.stdout).unwrap();
    assert_svg_sane(&svg);
    assert!(!svg.contains("<text"));

    let family_scene = dir.write(
        "family.json",
        r#"{"style":{"text_mode":"path","font":"sans-serif"},"annotations":[{"type":"label","face":"U","index":4,"text":"U"}]}"#,
    );
    let output = rubikviz()
        .arg("render")
        .arg(&family_scene)
        .env_remove("RUBIKVIZ_FONT")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let svg = String::from_utf8(output.stdout).unwrap();
    assert_svg_sane(&svg);
    assert!(!svg.contains("<text"));

    // RUBIKVIZ_FONT environment variable.
    let output = rubikviz()
        .arg("render")
        .arg(&scene)
        .env("RUBIKVIZ_FONT", &font)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let svg = String::from_utf8(output.stdout).unwrap();
    assert_svg_sane(&svg);
    assert!(!svg.contains("<text"));
}

fn find_ttf() -> Option<PathBuf> {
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
        if path.is_file() {
            return Some(path);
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
            return Some(path);
        }
    }
    None
}

#[test]
fn path_text_mode_with_font_renders_outlines() {
    let Some(font) = find_ttf() else {
        eprintln!("no system .ttf font found; skipping CLI outline test");
        return;
    };
    let dir = TempDir::new("path-with-font");
    let scene = dir.write(
        "scene.json",
        r#"{"style":{"text_mode":"path"},"annotations":[{"type":"label","face":"U","index":4,"text":"U"}]}"#,
    );
    let output = rubikviz()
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
    let output = rubikviz()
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
    let output = rubikviz()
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
    let output = rubikviz()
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

/// Parse top-level RIFF chunk FourCCs inside a WebP container.
fn webp_chunk_fourccs(bytes: &[u8]) -> Vec<[u8; 4]> {
    assert!(bytes.len() >= 12, "WebP buffer shorter than RIFF header");
    assert_eq!(&bytes[..4], b"RIFF", "missing RIFF header");
    assert_eq!(&bytes[8..12], b"WEBP", "missing WEBP FourCC");
    let mut chunks = Vec::new();
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let fourcc: [u8; 4] = bytes[pos..pos + 4].try_into().unwrap();
        let size = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
        chunks.push(fourcc);
        pos = pos + 8 + size + (size & 1);
    }
    chunks
}

#[test]
fn render_webp_by_extension_and_format_flag() {
    let dir = TempDir::new("render-webp");
    let scene = dir.write(
        "scene.json",
        r##"{
            "state": { "moves": "R U R' U'" },
            "style": { "width": 120, "height": 80, "background": "transparent" }
        }"##,
    );
    let out = dir.path.join("out.webp");

    // Auto-detected from .webp extension.
    let output = rubikviz()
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
    let chunks = webp_chunk_fourccs(&bytes);
    assert!(
        !chunks.contains(b"ANIM"),
        "still WebP should not contain an ANIM chunk (chunks={chunks:?})"
    );
    assert!(
        chunks.contains(b"VP8L"),
        "still WebP should be encoded as lossless VP8L (chunks={chunks:?})"
    );

    // Decode the single WebP frame and verify dimensions + transparent corner pixel.
    let decoder = webp_animation::Decoder::new(&bytes).unwrap();
    let frames: Vec<_> = decoder.into_iter().collect();
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].dimensions(), (120, 80));
    assert_eq!(&frames[0].data()[..4], &[0, 0, 0, 0]);

    // Explicit --format webp overrides a non-.webp extension.
    let forced = dir.path.join("forced.bin");
    let output = rubikviz()
        .arg("render")
        .arg(&scene)
        .arg("--format")
        .arg("webp")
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
    let forced_chunks = webp_chunk_fourccs(&forced_bytes);
    assert!(!forced_chunks.contains(b"ANIM"));

    // Explicit --format webp to stdout.
    let output = rubikviz()
        .arg("render")
        .arg(&scene)
        .arg("--format")
        .arg("webp")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout_chunks = webp_chunk_fourccs(&output.stdout);
    assert!(!stdout_chunks.contains(b"ANIM"));
}

#[test]
fn background_flag_overrides_scene_style_in_render_and_animate() {
    let dir = TempDir::new("bg-flag");
    let defaults = dir.write(
        "defaults.json",
        r##"{ "style": { "width": 64, "height": 64, "background": "#000000" } }"##,
    );
    let scene = dir.write(
        "scene.json",
        r##"{
            "state": { "moves": "R U" },
            "style": { "background": "transparent" }
        }"##,
    );

    // SVG: --background "#123456" overrides both --defaults and scene JSON.
    let output = rubikviz()
        .arg("render")
        .arg(&scene)
        .arg("--defaults")
        .arg(&defaults)
        .arg("--background")
        .arg("#123456")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let svg = String::from_utf8(output.stdout).unwrap();
    assert_svg_sane(&svg);
    assert!(
        svg.contains(r##"fill="#123456""##),
        "expected overridden background rect in SVG"
    );

    // SVG: --background transparent suppresses the JSON background.
    let white_scene = dir.write(
        "white.json",
        r##"{ "style": { "width": 64, "height": 64, "background": "#FFFFFF" } }"##,
    );
    let output = rubikviz()
        .arg("render")
        .arg(&white_scene)
        .arg("--background")
        .arg("transparent")
        .output()
        .unwrap();
    assert!(output.status.success());
    let svg = String::from_utf8(output.stdout).unwrap();
    assert!(
        !svg.contains(r##"<rect x="0" y="0""##),
        "expected transparent override to omit background rect"
    );

    // Still WebP: --background "#112233" renders exact RGB pixels in corner.
    let webp_out = dir.path.join("bg.webp");
    let output = rubikviz()
        .arg("render")
        .arg(&scene)
        .arg("--defaults")
        .arg(&defaults)
        .arg("--background")
        .arg("#112233")
        .arg("-o")
        .arg(&webp_out)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let webp_bytes = fs::read(&webp_out).unwrap();
    let decoder = webp_animation::Decoder::new(&webp_bytes).unwrap();
    let frames: Vec<_> = decoder.into_iter().collect();
    assert_eq!(frames.len(), 1);
    assert_eq!(&frames[0].data()[..4], &[0x11, 0x22, 0x33, 0xFF]);

    // Invalid background color fails cleanly on raster output.
    let bad_out = dir.path.join("bad.webp");
    let output = rubikviz()
        .arg("render")
        .arg(&scene)
        .arg("--defaults")
        .arg(&defaults)
        .arg("--background")
        .arg("not-a-color")
        .arg("-o")
        .arg(&bad_out)
        .output()
        .unwrap();
    assert!(!output.status.success(), "invalid color should fail for WebP");

    // Animate: --background "#FFFFFF" actually fills decoded GIF background pixels.
    let gif_out = dir.path.join("bg.gif");
    let output = rubikviz()
        .arg("animate")
        .arg(&scene)
        .arg("--defaults")
        .arg(&defaults)
        .arg("--moves")
        .arg("R")
        .arg("--fps")
        .arg("10")
        .arg("--move-ms")
        .arg("100")
        .arg("--start-hold-ms")
        .arg("0")
        .arg("--end-hold-ms")
        .arg("0")
        .arg("--background")
        .arg("#FFFFFF")
        .arg("-o")
        .arg(&gif_out)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let gif_bytes = fs::read(&gif_out).unwrap();
    assert_eq!(&gif_bytes[..6], b"GIF89a");
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    let mut gif_decoder = options.read_info(std::io::Cursor::new(&gif_bytes)).unwrap();
    let first_frame = gif_decoder.read_next_frame().unwrap().unwrap();
    assert_eq!(&first_frame.buffer[..4], &[255, 255, 255, 255]);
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

    let output = rubikviz()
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

    let output = rubikviz()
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
    let output = rubikviz()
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
    let output = rubikviz()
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
    let output = rubikviz()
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

    let output = rubikviz()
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

    let output = rubikviz()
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
    let output = rubikviz()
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

#[test]
fn render_raw_rgba_and_rgb_formats() {
    let dir = TempDir::new("render-raw");
    let scene = dir.write(
        "scene.json",
        r##"{
            "state": { "moves": "R U" },
            "style": { "width": 40, "height": 30, "background": "#112233" }
        }"##,
    );

    // Raw RGBA8 to stdout.
    let output = rubikviz()
        .arg("render")
        .arg(&scene)
        .arg("--format")
        .arg("rgba")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout.len(), 40 * 30 * 4);
    assert_eq!(&output.stdout[..4], &[0x11, 0x22, 0x33, 0xFF]);

    // Raw RGB24 to stdout.
    let output = rubikviz()
        .arg("render")
        .arg(&scene)
        .arg("--format")
        .arg("rgb")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout.len(), 40 * 30 * 3);
    assert_eq!(&output.stdout[..3], &[0x11, 0x22, 0x33]);

    // Transparent background yields alpha=0 in RGBA and black in RGB.
    let output = rubikviz()
        .arg("render")
        .arg(&scene)
        .arg("--background")
        .arg("transparent")
        .arg("--format")
        .arg("rgba")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(&output.stdout[..4], &[0, 0, 0, 0]);

    let output = rubikviz()
        .arg("render")
        .arg(&scene)
        .arg("--background")
        .arg("transparent")
        .arg("--format")
        .arg("rgb")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(&output.stdout[..3], &[0, 0, 0]);

    // Semi-transparent background (#FFFFFF80) composites over black (~128) in RGB.
    let output = rubikviz()
        .arg("render")
        .arg(&scene)
        .arg("--background")
        .arg("#FFFFFF80")
        .arg("--format")
        .arg("rgb")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(&output.stdout[..3], &[128, 128, 128]);
}

#[test]
fn animate_raw_rgba_and_rgb_streams_constant_frame_rate() {
    let dir = TempDir::new("animate-raw");
    let scene = dir.write(
        "scene.json",
        r##"{"style": {"width": 32, "height": 24, "background": "#224466"}}"##,
    );

    // 10 fps * (200ms move + 300ms end hold) = 5 frames total.
    let output = rubikviz()
        .arg("animate")
        .arg(&scene)
        .arg("--moves")
        .arg("R")
        .arg("--fps")
        .arg("10")
        .arg("--move-ms")
        .arg("200")
        .arg("--pause-ms")
        .arg("0")
        .arg("--start-hold-ms")
        .arg("0")
        .arg("--end-hold-ms")
        .arg("300")
        .arg("--format")
        .arg("rgba")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let frame_bytes = 32 * 24 * 4;
    assert_eq!(output.stdout.len(), 5 * frame_bytes);
    assert_eq!(&output.stdout[..4], &[0x22, 0x44, 0x66, 0xFF]);
    // First frame and last frame differ visually; last 2 hold frames are identical.
    let first = &output.stdout[0..frame_bytes];
    let frame3 = &output.stdout[3 * frame_bytes..4 * frame_bytes];
    let frame4 = &output.stdout[4 * frame_bytes..5 * frame_bytes];
    assert_ne!(first, frame4);
    assert_eq!(frame3, frame4);

    // Same timeline in RGB24 written to file.
    let raw_out = dir.path.join("frames.raw");
    let output = rubikviz()
        .arg("animate")
        .arg(&scene)
        .arg("--moves")
        .arg("R")
        .arg("--fps")
        .arg("10")
        .arg("--move-ms")
        .arg("200")
        .arg("--pause-ms")
        .arg("0")
        .arg("--start-hold-ms")
        .arg("0")
        .arg("--end-hold-ms")
        .arg("300")
        .arg("--format")
        .arg("rgb")
        .arg("-o")
        .arg(&raw_out)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let rgb_bytes = fs::read(&raw_out).unwrap();
    assert_eq!(rgb_bytes.len(), 5 * 32 * 24 * 3);
    assert_eq!(&rgb_bytes[..3], &[0x22, 0x44, 0x66]);

    // A failing raw animation render must not truncate an existing output file.
    let existing = dir.write("keep.raw", "preserve-me");
    let output = rubikviz()
        .arg("animate")
        .arg(&scene)
        .arg("--moves")
        .arg("R")
        .arg("--background")
        .arg("not-a-color")
        .arg("--format")
        .arg("rgba")
        .arg("-o")
        .arg(&existing)
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert_eq!(fs::read_to_string(&existing).unwrap(), "preserve-me");
}
