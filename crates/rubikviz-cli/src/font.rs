//! CLI font resolution: explicit file path, `RUBIKVIZ_FONT`, font family name,
//! and cross-platform system font discovery via `fontdb`.

use std::fs;
use std::path::Path;

use fontdb::{Database, Family, Query, Stretch, Style as FontStyle, Weight};
use rubikviz::{Annotation, OutlineFont, Scene, TextMode};

/// Loaded font bytes together with the TrueType collection face index.
pub struct LoadedFont {
    pub bytes: Vec<u8>,
    pub face_index: u32,
}

impl LoadedFont {
    pub fn as_outline_font(&self) -> Result<OutlineFont<'_>, String> {
        OutlineFont::parse_index(&self.bytes, self.face_index).map_err(|e| e.to_string())
    }
}

/// Heuristic: does `spec` look like an explicit filesystem path rather than a
/// font family name?
pub fn looks_like_font_path(spec: &str) -> bool {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed == "."
        || trimmed == ".."
        || trimmed.starts_with("./")
        || trimmed.starts_with("../")
        || trimmed.starts_with(".\\")
        || trimmed.starts_with("..\\")
    {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.ends_with(".ttf")
        || lower.ends_with(".otf")
        || lower.ends_with(".ttc")
        || lower.ends_with(".otc")
}

/// Resolve the font for `scene` when `scene.style.text_mode == TextMode::Path`.
///
/// Priority (highest first):
/// 1. CLI `--font <PATH_OR_FAMILY>`
/// 2. JSON `style.font` (path-resolved relative to its declaring JSON if it was a path)
/// 3. `RUBIKVIZ_FONT` environment variable
/// 4. System font auto-discovery via `fontdb` using `style.font_family` (falling back to sans-serif)
///
/// Bold weight is preferred to match SVG `<text font-weight="bold">` rendering;
/// `fontdb` automatically selects the closest available weight if bold is absent.
pub fn resolve_font(scene: &Scene, cli_font: Option<&str>) -> Result<Option<LoadedFont>, String> {
    if scene.style.text_mode != TextMode::Path {
        return Ok(None);
    }

    let required_chars = collect_required_chars(scene);

    if let Some(raw) = cli_font {
        let spec = raw.trim();
        if spec.is_empty() {
            return Err("empty font value provided via --font".to_string());
        }
        return load_explicit_font(spec, "--font", &required_chars).map(Some);
    }

    if let Some(raw) = scene.style.font.as_deref() {
        let spec = raw.trim();
        if spec.is_empty() {
            return Err("empty font value provided via style.font".to_string());
        }
        return load_explicit_font(spec, "style.font", &required_chars).map(Some);
    }

    if let Ok(env_val) = std::env::var("RUBIKVIZ_FONT") {
        let spec = env_val.trim();
        if !spec.is_empty() {
            return load_explicit_font(spec, "RUBIKVIZ_FONT", &required_chars).map(Some);
        }
    }

    // Auto-discover from system/user fonts using `style.font_family` + sans-serif fallback.
    let mut db = Database::new();
    db.load_system_fonts();

    let family_names = parse_css_family_list(&scene.style.font_family);
    if let Some(loaded) = query_fontdb_with_fallback(&db, &family_names, &required_chars) {
        return Ok(Some(loaded));
    }

    Err(format!(
        "no usable system font found for text_mode \"path\" (font_family: {:?}); specify --font, style.font, or RUBIKVIZ_FONT",
        scene.style.font_family
    ))
}

/// Collect unique non-whitespace characters used by labels in `scene` so
/// fallback font selection avoids symbol/emoji fonts missing required glyphs.
fn collect_required_chars(scene: &Scene) -> Vec<char> {
    let mut chars = Vec::new();
    for ann in &scene.annotations {
        let text = match ann {
            Annotation::Label { text, .. } => Some(text.as_str()),
            Annotation::FaceArrow { label, .. } => label.as_deref(),
            _ => None,
        };
        if let Some(text) = text {
            for ch in text.chars() {
                if !ch.is_whitespace() && !chars.contains(&ch) {
                    chars.push(ch);
                }
            }
        }
    }
    chars
}

fn load_explicit_font(
    spec: &str,
    source: &str,
    required_chars: &[char],
) -> Result<LoadedFont, String> {
    let path = Path::new(spec);
    if path.is_dir() {
        return Err(format!(
            "failed to read font {spec} (from {source}): path is a directory"
        ));
    }
    if path.is_file() {
        let bytes = fs::read(path)
            .map_err(|e| format!("failed to read font {spec} (from {source}): {e}"))?;
        // Validate immediately so corrupt files report the source clearly.
        OutlineFont::parse_index(&bytes, 0)
            .map_err(|e| format!("invalid font {spec} (from {source}): {e}"))?;
        return Ok(LoadedFont {
            bytes,
            face_index: 0,
        });
    }

    if looks_like_font_path(spec) {
        return Err(format!(
            "failed to read font {spec} (from {source}): file not found"
        ));
    }

    // Treat as a font family name and query system/user fonts via fontdb.
    let mut db = Database::new();
    db.load_system_fonts();
    let families = vec![spec.to_string()];
    query_fontdb_exact(&db, &families, required_chars).ok_or_else(|| {
        format!("font family {spec:?} (from {source}) not found in system fonts")
    })
}

fn parse_css_family_list(css: &str) -> Vec<String> {
    css.split(',')
        .map(|part| part.trim().trim_matches('"').trim_matches('\'').trim())
        .filter(|part| !part.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

/// Resolve a family name case-insensitively against installed `fontdb` faces so
/// queries like `"arial"` or `"dejavu sans"` match `"Arial"` / `"DejaVu Sans"`.
fn resolve_canonical_family(db: &Database, requested: &str) -> Option<String> {
    for face in db.faces() {
        for (name, _) in &face.families {
            if name.eq_ignore_ascii_case(requested) {
                return Some(name.clone());
            }
        }
    }
    None
}

enum FamilySpec {
    GenericSansSerif,
    GenericSerif,
    GenericMonospace,
    GenericCursive,
    GenericFantasy,
    Named(String),
}

fn expand_family_specs(name: &str, out: &mut Vec<FamilySpec>) {
    if name.eq_ignore_ascii_case("sans-serif") {
        out.push(FamilySpec::GenericSansSerif);
        for candidate in [
            "DejaVu Sans",
            "Liberation Sans",
            "Noto Sans",
            "Arial",
            "Helvetica",
            "Segoe UI",
        ] {
            out.push(FamilySpec::Named(candidate.to_string()));
        }
    } else if name.eq_ignore_ascii_case("serif") {
        out.push(FamilySpec::GenericSerif);
        for candidate in [
            "DejaVu Serif",
            "Liberation Serif",
            "Noto Serif",
            "Times New Roman",
            "Georgia",
        ] {
            out.push(FamilySpec::Named(candidate.to_string()));
        }
    } else if name.eq_ignore_ascii_case("monospace") {
        out.push(FamilySpec::GenericMonospace);
        for candidate in [
            "DejaVu Sans Mono",
            "Liberation Mono",
            "Consolas",
            "Menlo",
            "Courier New",
        ] {
            out.push(FamilySpec::Named(candidate.to_string()));
        }
    } else if name.eq_ignore_ascii_case("cursive") {
        out.push(FamilySpec::GenericCursive);
    } else if name.eq_ignore_ascii_case("fantasy") {
        out.push(FamilySpec::GenericFantasy);
    } else {
        out.push(FamilySpec::Named(name.to_string()));
    }
}

fn query_single_spec(
    db: &Database,
    spec: &FamilySpec,
    required_chars: &[char],
    require_glyphs: bool,
) -> Option<LoadedFont> {
    let canonical;
    let family = match spec {
        FamilySpec::GenericSansSerif => Family::SansSerif,
        FamilySpec::GenericSerif => Family::Serif,
        FamilySpec::GenericMonospace => Family::Monospace,
        FamilySpec::GenericCursive => Family::Cursive,
        FamilySpec::GenericFantasy => Family::Fantasy,
        FamilySpec::Named(name) => {
            canonical = resolve_canonical_family(db, name)?;
            Family::Name(&canonical)
        }
    };

    // Prefer bold to match SVG `<text font-weight="bold">`; fontdb selects the
    // closest available weight automatically if bold is unavailable.
    let query = Query {
        families: &[family],
        weight: Weight::BOLD,
        stretch: Stretch::Normal,
        style: FontStyle::Normal,
    };
    let id = db.query(&query)?;
    load_face_from_db(db, id, required_chars, require_glyphs)
}

fn query_fontdb_exact(
    db: &Database,
    family_names: &[String],
    required_chars: &[char],
) -> Option<LoadedFont> {
    let mut specs = Vec::new();
    for name in family_names {
        expand_family_specs(name, &mut specs);
    }
    // For explicit family requests, prefer a face with all required glyphs,
    // then allow returning the requested family even if a glyph is missing so
    // core reports `MissingGlyph` rather than "font family not found".
    for spec in &specs {
        if let Some(loaded) = query_single_spec(db, spec, required_chars, true) {
            return Some(loaded);
        }
    }
    for spec in &specs {
        if let Some(loaded) = query_single_spec(db, spec, required_chars, false) {
            return Some(loaded);
        }
    }
    None
}

fn query_fontdb_with_fallback(
    db: &Database,
    family_names: &[String],
    required_chars: &[char],
) -> Option<LoadedFont> {
    let mut specs = Vec::new();
    for name in family_names {
        expand_family_specs(name, &mut specs);
    }
    expand_family_specs("sans-serif", &mut specs);
    expand_family_specs("serif", &mut specs);
    expand_family_specs("monospace", &mut specs);

    // Require glyph coverage for scene labels (or basic ASCII `'U'` when no
    // labels exist) so symbol/emoji fonts are skipped during auto-discovery.
    let probe_chars: &[char] = if required_chars.is_empty() {
        &['U', '1']
    } else {
        required_chars
    };

    for spec in &specs {
        if let Some(loaded) = query_single_spec(db, spec, probe_chars, true) {
            return Some(loaded);
        }
    }

    // Last resort: scan all faces in the database for any parseable face
    // covering the required characters.
    for face in db.faces() {
        if let Some(loaded) = load_face_from_db(db, face.id, probe_chars, true) {
            return Some(loaded);
        }
    }
    None
}

fn load_face_from_db(
    db: &Database,
    id: fontdb::ID,
    required_chars: &[char],
    require_glyphs: bool,
) -> Option<LoadedFont> {
    let (bytes, face_index) = db.with_face_data(id, |data, index| (data.to_vec(), index))?;
    let parsed = OutlineFont::parse_index(&bytes, face_index).ok()?;
    if require_glyphs && !required_chars.iter().all(|&ch| parsed.has_glyph(ch)) {
        return None;
    }
    Some(LoadedFont { bytes, face_index })
}
