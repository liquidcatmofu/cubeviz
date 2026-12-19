use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use rubikviz::{
    build_draw_list_with_outline_font, render_svg, write_svg, AnimationTimeline, Easing, Patch,
    Rasterizer, ResolveOptions, SceneSpec, TextMode,
};

mod animation;
mod font;
use animation::{
    encode_animation, encode_raw_still, encode_still_webp, write_raw_animation, AnimationFormat,
};
use font::{looks_like_font_path, resolve_font};

#[derive(Parser, Debug)]
#[command(
    name = "rubikviz",
    version,
    about = "Render Rubik's cube scenes to SVG, PNG, WebP, GIF, or raw RGBA/RGB"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum OutputFormat {
    Svg,
    Png,
    Webp,
    Rgba,
    Rgb,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum AnimateFormatArg {
    Gif,
    Webp,
    Rgba,
    Rgb,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum EasingArg {
    #[value(name = "ease-in-out", alias = "easeinout")]
    EaseInOut,
    Linear,
}

impl From<EasingArg> for Easing {
    fn from(value: EasingArg) -> Self {
        match value {
            EasingArg::EaseInOut => Easing::EaseInOut,
            EasingArg::Linear => Easing::Linear,
        }
    }
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Render a scene JSON file to SVG, PNG, WebP, or raw RGBA/RGB
    Render {
        /// Input scene JSON file
        input: PathBuf,
        /// Write the rendered image to this file instead of stdout
        #[arg(short = 'o', long = "output", value_name = "OUTPUT")]
        output: Option<PathBuf>,
        /// Output format (auto-detected from .svg/.png/.webp; pass --format rgba|rgb explicitly for raw pixels)
        #[arg(long = "format", value_enum, value_name = "FORMAT")]
        format: Option<OutputFormat>,
        /// Base default JSON files, applied left to right before the input
        #[arg(long = "defaults", value_name = "FILE")]
        defaults: Vec<PathBuf>,
        /// Override font file path or system font family name (falls back to RUBIKVIZ_FONT, then system fonts)
        #[arg(long = "font", value_name = "PATH_OR_FAMILY")]
        font: Option<String>,
        /// Override background color (raster: #RGB/#RRGGBB/#RRGGBBAA/white/black/transparent; SVG: any CSS color)
        #[arg(long = "background", value_name = "COLOR")]
        background: Option<String>,
        /// Validate that an explicit state.cubie initial state is physically solvable
        #[arg(long = "validate-solvable")]
        validate_solvable: bool,
    },
    /// Animate a scene JSON with a move sequence and write GIF, animated WebP, or raw RGBA/RGB
    Animate {
        /// Input scene JSON file (start state); omit to start from defaults/solved
        input: Option<PathBuf>,
        /// Move sequence to animate (overrides JSON animation.moves)
        #[arg(long = "moves", value_name = "MOVES")]
        moves: Option<String>,
        /// Play the inverse move sequence (reversed order and opposite turn directions)
        #[arg(long = "reverse")]
        reverse: bool,
        /// Write the animation to this file (.gif or .webp; pass --format rgba|rgb for raw video streams)
        #[arg(short = 'o', long = "output", value_name = "OUTPUT")]
        output: Option<PathBuf>,
        /// Output format (auto-detected from .gif/.webp; defaults to gif on stdout; pass --format rgba|rgb for raw)
        #[arg(long = "format", value_enum, value_name = "FORMAT")]
        format: Option<AnimateFormatArg>,
        /// Base default JSON files, applied left to right before the input
        #[arg(long = "defaults", value_name = "FILE")]
        defaults: Vec<PathBuf>,
        /// Override font file path or system font family name (falls back to RUBIKVIZ_FONT, then system fonts)
        #[arg(long = "font", value_name = "PATH_OR_FAMILY")]
        font: Option<String>,
        /// Override background color (raster: #RGB/#RRGGBB/#RRGGBBAA/white/black/transparent; SVG: any CSS color)
        #[arg(long = "background", value_name = "COLOR")]
        background: Option<String>,
        /// Frames per second (default 30)
        #[arg(long = "fps", value_name = "N")]
        fps: Option<u32>,
        /// Duration of a 90-degree move in milliseconds (default 350)
        #[arg(long = "move-ms", value_name = "MS")]
        move_ms: Option<u32>,
        /// Static pause between moves in milliseconds (default 80)
        #[arg(long = "pause-ms", value_name = "MS")]
        pause_ms: Option<u32>,
        /// Static hold before the animation in milliseconds (default 300)
        #[arg(long = "start-hold-ms", value_name = "MS")]
        start_hold_ms: Option<u32>,
        /// Static hold after the animation in milliseconds (default 600)
        #[arg(long = "end-hold-ms", value_name = "MS")]
        end_hold_ms: Option<u32>,
        /// Easing curve (default ease-in-out)
        #[arg(long = "easing", value_enum, value_name = "EASING")]
        easing: Option<EasingArg>,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(1)
        }
    }
}

fn run(cli: Cli) -> Result<(), String> {
    match cli.command {
        Commands::Render {
            input,
            output,
            format,
            defaults,
            font,
            background,
            validate_solvable,
        } => {
            let mut combined = SceneSpec::default();
            for default_path in &defaults {
                let mut stack = Vec::new();
                let chain = load_spec_chain(default_path, &mut stack)
                    .map_err(|e| format!("{}: {e}", default_path.display()))?;
                for spec in chain {
                    combined = combined.merge(&spec);
                }
            }

            let mut stack = Vec::new();
            let input_chain = load_spec_chain(&input, &mut stack)
                .map_err(|e| format!("{}: {e}", input.display()))?;
            for spec in input_chain {
                combined = combined.merge(&spec);
            }

            let mut scene = combined
                .resolve_with_options(ResolveOptions { validate_solvable })
                .map_err(|e| format!("{}: {e}", input.display()))?;
            if let Some(bg) = background {
                scene.style.background = bg;
            }

            let format = match format {
                Some(f) => f,
                None => detect_format(output.as_deref())?,
            };

            let loaded_font = resolve_font(&scene, font.as_deref())?;
            let outline_font = loaded_font
                .as_ref()
                .map(|f| f.as_outline_font())
                .transpose()?;

            let bytes: Vec<u8> = match format {
                OutputFormat::Svg => {
                    let svg = match scene.style.text_mode {
                        TextMode::Path => {
                            let draw_list =
                                build_draw_list_with_outline_font(&scene, outline_font.as_ref())
                                    .map_err(|e| e.to_string())?;
                            let mut svg = String::new();
                            write_svg(&draw_list, &mut svg).map_err(|e| e.to_string())?;
                            svg
                        }
                        TextMode::Text => render_svg(&scene).map_err(|e| e.to_string())?,
                    };
                    svg.into_bytes()
                }
                OutputFormat::Png => {
                    let draw_list =
                        build_draw_list_with_outline_font(&scene, outline_font.as_ref())
                            .map_err(|e| e.to_string())?;
                    let mut rasterizer = Rasterizer::new();
                    rasterizer.draw(&draw_list).map_err(|e| e.to_string())?;
                    rasterizer.to_png().map_err(|e| e.to_string())?
                }
                OutputFormat::Webp => encode_still_webp(&scene, outline_font.as_ref())?,
                OutputFormat::Rgba => encode_raw_still(&scene, outline_font.as_ref(), true)?,
                OutputFormat::Rgb => encode_raw_still(&scene, outline_font.as_ref(), false)?,
            };
            write_output(output.as_deref(), &bytes)
        }
        Commands::Animate {
            input,
            moves,
            reverse,
            output,
            format,
            defaults,
            font,
            background,
            fps,
            move_ms,
            pause_ms,
            start_hold_ms,
            end_hold_ms,
            easing,
        } => {
            let mut combined = SceneSpec::default();
            for default_path in &defaults {
                let mut stack = Vec::new();
                let chain = load_spec_chain(default_path, &mut stack)
                    .map_err(|e| format!("{}: {e}", default_path.display()))?;
                for spec in chain {
                    combined = combined.merge(&spec);
                }
            }
            if let Some(path) = &input {
                let mut stack = Vec::new();
                let input_chain = load_spec_chain(path, &mut stack)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                for spec in input_chain {
                    combined = combined.merge(&spec);
                }
            }

            let mut scene = combined
                .resolve_with_options(ResolveOptions {
                    validate_solvable: false,
                })
                .map_err(|e| match &input {
                    Some(path) => format!("{}: {e}", path.display()),
                    None => e.to_string(),
                })?;
            if let Some(bg) = background {
                scene.style.background = bg;
            }

            let format = match format {
                Some(AnimateFormatArg::Gif) => AnimationFormat::Gif,
                Some(AnimateFormatArg::Webp) => AnimationFormat::Webp,
                Some(AnimateFormatArg::Rgba) => AnimationFormat::Rgba,
                Some(AnimateFormatArg::Rgb) => AnimationFormat::Rgb,
                None => detect_animation_format(output.as_deref())?,
            };

            let loaded_font = resolve_font(&scene, font.as_deref())?;
            let outline_font = loaded_font
                .as_ref()
                .map(|f| f.as_outline_font())
                .transpose()?;

            let mut resolved_anim = combined.resolve_animation();
            if let Some(m) = moves {
                resolved_anim.moves = m;
            }
            if reverse {
                resolved_anim.config.reverse = true;
            }
            if let Some(v) = fps {
                resolved_anim.config.fps = v;
            }
            if let Some(v) = move_ms {
                resolved_anim.config.move_duration_ms = v;
            }
            if let Some(v) = pause_ms {
                resolved_anim.config.pause_ms = v;
            }
            if let Some(v) = start_hold_ms {
                resolved_anim.config.start_hold_ms = v;
            }
            if let Some(v) = end_hold_ms {
                resolved_anim.config.end_hold_ms = v;
            }
            if let Some(e) = easing {
                resolved_anim.config.easing = Easing::from(e);
            }

            let timeline =
                AnimationTimeline::new(scene, &resolved_anim.moves, resolved_anim.config)
                    .map_err(|e| e.to_string())?;
            match format {
                AnimationFormat::Rgba | AnimationFormat::Rgb => {
                    let include_alpha = format == AnimationFormat::Rgba;
                    match output.as_deref() {
                        Some(path) => {
                            let mut tmp_name = path.as_os_str().to_os_string();
                            tmp_name.push(format!(".tmp.{}", std::process::id()));
                            let tmp_path = PathBuf::from(tmp_name);
                            let res = write_raw_animation(
                                &timeline,
                                outline_font.as_ref(),
                                include_alpha,
                                || {
                                    if let Some(parent) = path.parent() {
                                        if !parent.as_os_str().is_empty() {
                                            fs::create_dir_all(parent).map_err(|e| {
                                                format!(
                                                    "failed to create directory {}: {e}",
                                                    parent.display()
                                                )
                                            })?;
                                        }
                                    }
                                    let file = File::create(&tmp_path).map_err(|e| {
                                        format!("failed to create {}: {e}", path.display())
                                    })?;
                                    Ok(BufWriter::new(file))
                                },
                            );
                            match res {
                                Ok(()) => fs::rename(&tmp_path, path).map_err(|e| {
                                    let _ = fs::remove_file(&tmp_path);
                                    format!("failed to write {}: {e}", path.display())
                                }),
                                Err(err) => {
                                    let _ = fs::remove_file(&tmp_path);
                                    Err(format!("{}: {err}", path.display()))
                                }
                            }
                        }
                        None => {
                            let stdout = std::io::stdout();
                            write_raw_animation(
                                &timeline,
                                outline_font.as_ref(),
                                include_alpha,
                                || Ok(BufWriter::new(stdout.lock())),
                            )
                        }
                    }
                }
                AnimationFormat::Gif | AnimationFormat::Webp => {
                    let bytes = encode_animation(&timeline, outline_font.as_ref(), format)?;
                    write_output(output.as_deref(), &bytes)
                }
            }
        }
    }
}

fn write_output(output: Option<&Path>, bytes: &[u8]) -> Result<(), String> {
    match output {
        Some(path) => {
            if let Some(parent) = path.parent() {
                if !parent.as_os_str().is_empty() {
                    fs::create_dir_all(parent).map_err(|e| {
                        format!("failed to create directory {}: {e}", parent.display())
                    })?;
                }
            }
            fs::write(path, bytes)
                .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
        }
        None => {
            let mut stdout = std::io::stdout().lock();
            stdout
                .write_all(bytes)
                .map_err(|e| format!("failed to write stdout: {e}"))?;
            stdout
                .flush()
                .map_err(|e| format!("failed to flush stdout: {e}"))?;
        }
    }
    Ok(())
}

fn detect_animation_format(output: Option<&Path>) -> Result<AnimationFormat, String> {
    let Some(path) = output else {
        return Ok(AnimationFormat::Gif);
    };
    match path.extension().and_then(|ext| ext.to_str()) {
        Some(ext) if ext.eq_ignore_ascii_case("gif") => Ok(AnimationFormat::Gif),
        Some(ext) if ext.eq_ignore_ascii_case("webp") => Ok(AnimationFormat::Webp),
        Some(ext) => Err(format!(
            "unsupported animation output extension '.{ext}' for {}; use .gif/.webp or pass --format",
            path.display()
        )),
        None => Err(format!(
            "cannot infer animation format from {} (no extension); pass --format gif|webp|rgba|rgb",
            path.display()
        )),
    }
}

fn detect_format(output: Option<&Path>) -> Result<OutputFormat, String> {
    let Some(path) = output else {
        return Ok(OutputFormat::Svg);
    };
    match path.extension().and_then(|ext| ext.to_str()) {
        Some(ext) if ext.eq_ignore_ascii_case("svg") => Ok(OutputFormat::Svg),
        Some(ext) if ext.eq_ignore_ascii_case("png") => Ok(OutputFormat::Png),
        Some(ext) if ext.eq_ignore_ascii_case("webp") => Ok(OutputFormat::Webp),
        Some(ext) => Err(format!(
            "unsupported output extension '.{ext}' for {}; use .svg/.png/.webp or pass --format",
            path.display()
        )),
        None => Err(format!(
            "cannot infer output format from {} (no extension); pass --format svg|png|webp|rgba|rgb",
            path.display()
        )),
    }
}


/// Recursively load a JSON spec and its `extends` ancestors in parent-to-child
/// order so callers can merge `--defaults` and `extends` chains strictly left
/// to right (preserving intermediate `null` clears).
fn load_spec_chain(path: &Path, stack: &mut Vec<PathBuf>) -> Result<Vec<SceneSpec>, String> {
    let canonical =
        fs::canonicalize(path).map_err(|e| format!("cannot access {}: {e}", path.display()))?;

    if let Some(pos) = stack.iter().position(|p| p == &canonical) {
        let mut chain: Vec<String> = stack[pos..]
            .iter()
            .map(|p| p.display().to_string())
            .collect();
        chain.push(canonical.display().to_string());
        return Err(format!(
            "circular extends reference detected: {}",
            chain.join(" -> ")
        ));
    }

    let text = fs::read_to_string(&canonical)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let mut spec =
        SceneSpec::from_json_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;

    let base_dir = canonical
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    resolve_font_path(&mut spec, &base_dir);

    stack.push(canonical);
    let result = match spec.extends.clone() {
        Some(extends) => {
            let extends_path = resolve_relative(&base_dir, &extends);
            let mut chain = load_spec_chain(&extends_path, stack)
                .map_err(|e| format!("failed to load extends {extends:?}: {e}"))?;
            chain.push(spec);
            Ok(chain)
        }
        None => Ok(vec![spec]),
    };
    stack.pop();
    result
}

fn resolve_relative(base_dir: &Path, value: &str) -> PathBuf {
    let candidate = Path::new(value);
    if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        base_dir.join(candidate)
    }
}

/// Resolve a relative `style.font` path against the JSON file that declared
/// it, before specs are merged across files. Plain family names (e.g. "Arial",
/// "DejaVu Sans") are left intact so `fontdb` can resolve them later.
fn resolve_font_path(spec: &mut SceneSpec, base_dir: &Path) {
    if let Patch::Set(style) = &mut spec.style {
        if let Patch::Set(font) = &mut style.font {
            if !font.is_empty() && Path::new(font.as_str()).is_relative() {
                let candidate = base_dir.join(font.as_str());
                if candidate.is_file() || looks_like_font_path(font.as_str()) {
                    *font = candidate.to_string_lossy().into_owned();
                }
            }
        }
    }
}
