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
