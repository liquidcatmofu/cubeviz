//! WebAssembly bindings (`wasm-bindgen`) for `rubikviz`.
//!
//! Exposes:
//! - One-shot JSON rendering (`render_svg`, `render_png`)
//! - Reusable buffer renderer (`RubikvizRenderer`)
//! - Interactive 60 FPS cube simulator (`RubikvizSimulator`)
//! - Deterministic move-sequence animator (`RubikvizAnimator`)

use std::collections::VecDeque;

mod encode;
use encode::{checked_canvas_dims, encode_animated_webp, encode_gif, encode_still_webp};

use rubikviz::{
    build_draw_list_with_outline_font, invert_animation_steps, parse_animation_steps, render_svg as core_render_svg,
    write_svg, AnimConfig, AnimStep, AnimationTimeline, CubeState, Easing, LayerAngles, LayerTurn,
    OutlineFont, Projection, Rasterizer, RgbaFrame, Scene, SceneSpec, TextMode, ViewMode,
};
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
fn js_err(msg: impl ToString) -> JsValue {
    JsValue::from_str(&msg.to_string())
}

#[cfg(not(target_arch = "wasm32"))]
fn js_err(_msg: impl ToString) -> JsValue {
    JsValue::NULL
}

fn parse_scene(spec_json: &str) -> Result<Scene, String> {
    let spec = SceneSpec::from_json_str(spec_json).map_err(|e| e.to_string())?;
    spec.resolve().map_err(|e| e.to_string())
}

fn render_scene_svg(scene: &Scene, font_bytes: Option<&[u8]>) -> Result<String, String> {
    match scene.style.text_mode {
        TextMode::Path => {
            let parsed = font_bytes
                .map(OutlineFont::parse)
                .transpose()
                .map_err(|e| e.to_string())?;
            let draw_list = build_draw_list_with_outline_font(scene, parsed.as_ref())
                .map_err(|e| e.to_string())?;
            let mut svg = String::new();
            write_svg(&draw_list, &mut svg).map_err(|e| e.to_string())?;
            Ok(svg)
        }
        TextMode::Text => core_render_svg(scene).map_err(|e| e.to_string()),
    }
}

fn render_scene_rgba_into(
    scene: &Scene,
    font_bytes: Option<&[u8]>,
    rasterizer: &mut Rasterizer,
    frame: &mut RgbaFrame,
) -> Result<(), String> {
    checked_canvas_dims(scene, 4096, "RGBA")?;
    let parsed = if scene.style.text_mode == TextMode::Path {
        font_bytes
            .map(OutlineFont::parse)
            .transpose()
            .map_err(|e| e.to_string())?
    } else {
        None
    };
    let draw_list =
        build_draw_list_with_outline_font(scene, parsed.as_ref()).map_err(|e| e.to_string())?;
    rasterizer
        .rasterize_into(&draw_list, frame)
        .map_err(|e| e.to_string())
}

fn render_scene_png(
    scene: &Scene,
    font_bytes: Option<&[u8]>,
    rasterizer: &mut Rasterizer,
) -> Result<Vec<u8>, String> {
    checked_canvas_dims(scene, 4096, "PNG")?;
    let parsed = if scene.style.text_mode == TextMode::Path {
        font_bytes
            .map(OutlineFont::parse)
            .transpose()
            .map_err(|e| e.to_string())?
    } else {
        None
    };
    let draw_list =
        build_draw_list_with_outline_font(scene, parsed.as_ref()).map_err(|e| e.to_string())?;
    rasterizer.draw(&draw_list).map_err(|e| e.to_string())?;
    rasterizer.to_png().map_err(|e| e.to_string())
}

/// Render a JSON scene specification directly to an SVG string.
#[wasm_bindgen(js_name = renderSvg)]
pub fn render_svg(spec_json: &str, font_bytes: Option<Vec<u8>>) -> Result<String, JsValue> {
    let scene = parse_scene(spec_json).map_err(js_err)?;
    render_scene_svg(&scene, font_bytes.as_deref()).map_err(js_err)
}

/// Render a JSON scene specification directly to PNG bytes (`Uint8Array`).
#[wasm_bindgen(js_name = renderPng)]
pub fn render_png(spec_json: &str, font_bytes: Option<Vec<u8>>) -> Result<Vec<u8>, JsValue> {
    let scene = parse_scene(spec_json).map_err(js_err)?;
    let mut rasterizer = Rasterizer::new();
    render_scene_png(&scene, font_bytes.as_deref(), &mut rasterizer).map_err(js_err)
}

/// Render a JSON scene specification directly to lossless static WebP bytes (`Uint8Array`).
#[wasm_bindgen(js_name = renderWebp)]
pub fn render_webp(spec_json: &str, font_bytes: Option<Vec<u8>>) -> Result<Vec<u8>, JsValue> {
    let scene = parse_scene(spec_json).map_err(js_err)?;
    let parsed = if scene.style.text_mode == TextMode::Path {
        font_bytes
            .as_deref()
            .map(OutlineFont::parse)
            .transpose()
            .map_err(js_err)?
    } else {
        None
    };
    let mut rasterizer = Rasterizer::new();
    let mut frame = RgbaFrame::new(0, 0);
    encode_still_webp(&scene, parsed.as_ref(), &mut rasterizer, &mut frame).map_err(js_err)
}

fn build_timeline_from_args(
    spec_json: &str,
    moves: Option<String>,
    reverse: Option<bool>,
    fps: Option<u32>,
    move_ms: Option<u32>,
) -> Result<AnimationTimeline, String> {
    let spec = SceneSpec::from_json_str(spec_json).map_err(|e| e.to_string())?;
    let scene = spec.resolve().map_err(|e| e.to_string())?;
    let mut resolved = spec.resolve_animation();
    if let Some(m) = moves {
        resolved.moves = m;
    }
    if let Some(rev) = reverse {
        resolved.config.reverse = rev;
    }
    if let Some(v) = fps {
        resolved.config.fps = v;
    }
    if let Some(v) = move_ms {
        resolved.config.move_duration_ms = v;
    }
    let config = AnimConfig {
        fps: resolved.config.fps.max(1),
        ..resolved.config
    };
    AnimationTimeline::new(scene, &resolved.moves, config).map_err(|e| e.to_string())
}

/// Render a move sequence animation from a start scene JSON directly to GIF89a bytes.
#[wasm_bindgen(js_name = renderGifAnimation)]
pub fn render_gif_animation(
    spec_json: &str,
    moves: Option<String>,
    reverse: Option<bool>,
    fps: Option<u32>,
    move_ms: Option<u32>,
    font_bytes: Option<Vec<u8>>,
) -> Result<Vec<u8>, JsValue> {
    let timeline =
        build_timeline_from_args(spec_json, moves, reverse, fps, move_ms).map_err(js_err)?;
    let parsed = if timeline.base_scene().style.text_mode == TextMode::Path {
        font_bytes
            .as_deref()
            .map(OutlineFont::parse)
            .transpose()
            .map_err(js_err)?
    } else {
        None
    };
    encode_gif(&timeline, parsed.as_ref()).map_err(js_err)
}

/// Render a move sequence animation from a start scene JSON directly to
/// lossless animated WebP bytes (pure Rust `image-webp` + ANMF).
#[wasm_bindgen(js_name = renderWebpAnimation)]
pub fn render_webp_animation(
    spec_json: &str,
    moves: Option<String>,
    reverse: Option<bool>,
    fps: Option<u32>,
    move_ms: Option<u32>,
    font_bytes: Option<Vec<u8>>,
) -> Result<Vec<u8>, JsValue> {
    let timeline =
        build_timeline_from_args(spec_json, moves, reverse, fps, move_ms).map_err(js_err)?;
    let parsed = if timeline.base_scene().style.text_mode == TextMode::Path {
        font_bytes
            .as_deref()
            .map(OutlineFont::parse)
            .transpose()
            .map_err(js_err)?
    } else {
        None
    };
    encode_animated_webp(&timeline, parsed.as_ref()).map_err(js_err)
}

/// Reusable renderer holding CPU rasterizer buffers and an optional font for
/// fast repeated rendering from JSON scene specs.
#[wasm_bindgen]
pub struct RubikvizRenderer {
    rasterizer: Rasterizer,
    frame: RgbaFrame,
    font_bytes: Option<Vec<u8>>,
}

impl Default for RubikvizRenderer {
    fn default() -> Self {
        Self::new()
    }
}

#[wasm_bindgen]
impl RubikvizRenderer {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self {
            rasterizer: Rasterizer::new(),
            frame: RgbaFrame::new(0, 0),
            font_bytes: None,
        }
    }

    /// Store raw `.ttf` / `.otf` / `.ttc` bytes for `text_mode = "path"`.
    #[wasm_bindgen(js_name = setFont)]
    pub fn set_font(&mut self, font_bytes: Vec<u8>) -> Result<(), JsValue> {
        OutlineFont::parse(&font_bytes).map_err(js_err)?;
        self.font_bytes = Some(font_bytes);
        Ok(())
    }

    /// Clear the stored font bytes.
    #[wasm_bindgen(js_name = clearFont)]
    pub fn clear_font(&mut self) {
        self.font_bytes = None;
    }

    /// Render a JSON scene specification to an SVG string.
    #[wasm_bindgen(js_name = renderSvg)]
    pub fn render_svg(&self, spec_json: &str) -> Result<String, JsValue> {
        let scene = parse_scene(spec_json).map_err(js_err)?;
        render_scene_svg(&scene, self.font_bytes.as_deref()).map_err(js_err)
    }

    /// Render a JSON scene specification to straight-alpha RGBA8 pixels
    /// suitable for `new ImageData(new Uint8ClampedArray(pixels), w, h)`.
    #[wasm_bindgen(js_name = renderRgba)]
    pub fn render_rgba(&mut self, spec_json: &str) -> Result<Vec<u8>, JsValue> {
        let scene = parse_scene(spec_json).map_err(js_err)?;
        render_scene_rgba_into(
            &scene,
            self.font_bytes.as_deref(),
            &mut self.rasterizer,
            &mut self.frame,
        )
        .map_err(js_err)?;
        Ok(self.frame.data.clone())
    }

    /// Render a JSON scene specification to PNG bytes.
    #[wasm_bindgen(js_name = renderPng)]
    pub fn render_png(&mut self, spec_json: &str) -> Result<Vec<u8>, JsValue> {
        let scene = parse_scene(spec_json).map_err(js_err)?;
        render_scene_png(&scene, self.font_bytes.as_deref(), &mut self.rasterizer).map_err(js_err)
    }

    /// Width of the most recently rendered RGBA frame.
    #[wasm_bindgen(js_name = lastWidth)]
    pub fn last_width(&self) -> u32 {
        self.frame.width
    }

    /// Height of the most recently rendered RGBA frame.
    #[wasm_bindgen(js_name = lastHeight)]
    pub fn last_height(&self) -> u32 {
        self.frame.height
    }
}

struct ActiveTurn {
    step: AnimStep,
    elapsed_ms: f64,
    duration_ms: f64,
}

/// Interactive 60 FPS Rubik's Cube simulator with smooth queued move animation,
/// real-time camera orbit, and zero JSON parsing per frame.
#[wasm_bindgen]
pub struct RubikvizSimulator {
    scene: Scene,
    mask: Option<String>,
    rasterizer: Rasterizer,
    frame: RgbaFrame,
    font_bytes: Option<Vec<u8>>,
    move_duration_ms: u32,
    easing: Easing,
    queue: VecDeque<AnimStep>,
    active: Option<ActiveTurn>,
}

#[wasm_bindgen]
impl RubikvizSimulator {
    #[wasm_bindgen(constructor)]
    pub fn new(width: u32, height: u32) -> Result<RubikvizSimulator, JsValue> {
        let mut scene = Scene::default();
        scene.style.width = width as f64;
        scene.style.height = height as f64;
        let (w, h) = checked_canvas_dims(&scene, 4096, "Simulator").map_err(js_err)?;
        scene.style.width = w as f64;
        scene.style.height = h as f64;
        scene.view.projection = Projection::Perspective;
        Ok(Self {
            scene,
            mask: None,
            rasterizer: Rasterizer::new(),
            frame: RgbaFrame::new(w, h),
            font_bytes: None,
            move_duration_ms: 260,
            easing: Easing::EaseInOut,
            queue: VecDeque::new(),
            active: None,
        })
    }

    /// Store raw `.ttf` / `.otf` / `.ttc` bytes for `text_mode = "path"`.
    #[wasm_bindgen(js_name = setFont)]
    pub fn set_font(&mut self, font_bytes: Vec<u8>) -> Result<(), JsValue> {
        OutlineFont::parse(&font_bytes).map_err(js_err)?;
        self.font_bytes = Some(font_bytes);
        Ok(())
    }

    /// Clear the stored font bytes.
    #[wasm_bindgen(js_name = clearFont)]
    pub fn clear_font(&mut self) {
        self.font_bytes = None;
    }

    /// Reset the cube to the solved state and clear any queued moves.
    pub fn reset(&mut self) {
        self.scene.state = CubeState::solved();
        self.scene.layer_turn = None;
        self.scene.annotations.clear();
        self.mask = None;
        self.queue.clear();
        self.active = None;
    }

    /// Update canvas dimensions in pixels.
    #[wasm_bindgen(js_name = setSize)]
    pub fn set_size(&mut self, width: u32, height: u32) -> Result<(), JsValue> {
        let mut probe = self.scene.clone();
        probe.style.width = width as f64;
        probe.style.height = height as f64;
        let (w, h) = checked_canvas_dims(&probe, 4096, "Simulator").map_err(js_err)?;
        self.scene.style.width = w as f64;
        self.scene.style.height = h as f64;
        Ok(())
    }

    /// Set background color (e.g. `"transparent"`, `"#111827"`, `"#FFFFFF"`).
    #[wasm_bindgen(js_name = setBackground)]
    pub fn set_background(&mut self, color: &str) {
        self.scene.style.background = color.to_string();
    }

    pub fn background(&self) -> String {
        self.scene.style.background.clone()
    }

    /// Set non-destructive display mask (`""` / `"none"`, `"oll"`, `"pll"`, `"f2l"`, `"cross"`).
    #[wasm_bindgen(js_name = setMask)]
    pub fn set_mask(&mut self, mask: &str) -> Result<(), JsValue> {
        let m = mask.trim().to_ascii_lowercase();
        if m.is_empty() || m == "none" {
            self.mask = None;
            return Ok(());
        }
        match m.as_str() {
            "oll" | "pll" | "f2l" | "cross" => {
                self.mask = Some(m);
                Ok(())
            }
            _ => Err(js_err(format!("unknown mask {mask:?}"))),
        }
    }

    pub fn mask(&self) -> String {
        self.mask.clone().unwrap_or_default()
    }

    /// Set sticker border stroke width.
    #[wasm_bindgen(js_name = setStrokeWidth)]
    pub fn set_stroke_width(&mut self, width: f64) {
        if width.is_finite() && width >= 0.0 {
            self.scene.style.stroke_width = width;
        }
    }

    #[wasm_bindgen(js_name = strokeWidth)]
    pub fn stroke_width(&self) -> f64 {
        self.scene.style.stroke_width
    }

    /// Set sticker corner radius ratio (`0.0..=0.45`).
    #[wasm_bindgen(js_name = setCornerRadius)]
    pub fn set_corner_radius(&mut self, radius: f64) {
        if radius.is_finite() {
            self.scene.style.corner_radius = radius.clamp(0.0, 0.45);
        }
    }

    #[wasm_bindgen(js_name = cornerRadius)]
    pub fn corner_radius(&self) -> f64 {
        self.scene.style.corner_radius
    }

    /// Set camera spherical coordinates (azimuth/elevation in degrees) and distance.
    #[wasm_bindgen(js_name = setCamera)]
    pub fn set_camera(&mut self, azimuth_deg: f64, elevation_deg: f64, distance: f64) {
        if azimuth_deg.is_finite() {
            self.scene.view.camera.azimuth_deg = azimuth_deg;
        }
        if elevation_deg.is_finite() {
            self.scene.view.camera.elevation_deg = elevation_deg.clamp(-89.0, 89.0);
        }
        if distance.is_finite() && distance > 0.5 {
            self.scene.view.camera.distance = distance;
        }
    }

    /// Switch between perspective (`true`) and orthographic (`false`) projection.
    #[wasm_bindgen(js_name = setPerspective)]
    pub fn set_perspective(&mut self, perspective: bool) {
        self.scene.view.projection = if perspective {
            Projection::Perspective
        } else {
            Projection::Orthographic
        };
    }

    /// Switch between 2D net (`true`) and 3D view (`false`).
    #[wasm_bindgen(js_name = setNet2d)]
    pub fn set_net2d(&mut self, net2d: bool) {
        self.scene.view.mode = if net2d {
            ViewMode::Net2D
        } else {
            ViewMode::ThreeD
        };
    }

    /// Set duration (in milliseconds) of a single 90-degree turn.
    #[wasm_bindgen(js_name = setMoveDurationMs)]
    pub fn set_move_duration_ms(&mut self, ms: u32) {
        self.move_duration_ms = ms.max(40);
    }

    /// Apply moves immediately without animation (transactional: invalid moves
    /// leave the current state and queue untouched).
    #[wasm_bindgen(js_name = applyMovesInstant)]
    pub fn apply_moves_instant(&mut self, moves: &str) -> Result<(), JsValue> {
        let steps = parse_animation_steps(moves).map_err(js_err)?;
        self.finish_active_immediately();
        self.queue.clear();
        for step in steps {
            for op in &step.ops {
                self.scene.state.apply_op(*op);
            }
        }
        Ok(())
    }

    /// Parse standard / solver / simultaneous move tokens and append them to the animation queue.
    #[wasm_bindgen(js_name = enqueueMoves)]
    pub fn enqueue_moves(&mut self, moves: &str) -> Result<usize, JsValue> {
        let steps = parse_animation_steps(moves).map_err(js_err)?;
        let count = steps.len();
        self.queue.extend(steps);
        Ok(count)
    }

    /// Enqueue the inverse of `moves` (reversed order, opposite turn directions).
    #[wasm_bindgen(js_name = enqueueMovesReversed)]
    pub fn enqueue_moves_reversed(&mut self, moves: &str) -> Result<usize, JsValue> {
        let steps = parse_animation_steps(moves).map_err(js_err)?;
        let inv = invert_animation_steps(&steps);
        let count = inv.len();
        self.queue.extend(inv);
        Ok(count)
    }

    /// Whether a turn animation is currently active or queued.
    #[wasm_bindgen(js_name = isAnimating)]
    pub fn is_animating(&self) -> bool {
        self.active.is_some() || !self.queue.is_empty()
    }

    /// Number of moves remaining (including the currently active turn).
    #[wasm_bindgen(js_name = queuedMoves)]
    pub fn queued_moves(&self) -> usize {
        self.queue.len() + usize::from(self.active.is_some())
    }

    /// Whether the committed cube state is solved (and no turns are active or queued).
    #[wasm_bindgen(js_name = isSolved)]
    pub fn is_solved(&self) -> bool {
        self.active.is_none() && self.queue.is_empty() && self.scene.state == CubeState::solved()
    }

    /// 54-character sticker string of the current committed state.
    #[wasm_bindgen(js_name = stickersString)]
    pub fn stickers_string(&self) -> Result<String, JsValue> {
        self.scene.state.to_54_string().map_err(js_err)
    }

    /// Advance active move animations by `dt_ms` milliseconds.
    /// Returns `true` if the visual state changed and should be re-rendered.
    pub fn tick(&mut self, dt_ms: f64) -> bool {
        if !dt_ms.is_finite() || dt_ms < 0.0 {
            return false;
        }
        let mut remaining = dt_ms;
        let mut changed = false;

        loop {
            if self.active.is_none() {
                if let Some(step) = self.queue.pop_front() {
                    let max_angle = step
                        .angles_deg
                        .neg
                        .abs()
                        .max(step.angles_deg.mid.abs())
                        .max(step.angles_deg.pos.abs());
                    let base = self.move_duration_ms as f64;
                    let duration_ms = if max_angle > 135.0 {
                        (base * 1.4).round()
                    } else {
                        base
                    };
                    self.active = Some(ActiveTurn {
                        step,
                        elapsed_ms: 0.0,
                        duration_ms: duration_ms.max(1.0),
                    });
                    changed = true;
                } else {
                    break;
                }
            }

            if let Some(active) = self.active.as_mut() {
                let needed = (active.duration_ms - active.elapsed_ms).max(0.0);
                if remaining >= needed {
                    remaining -= needed;
                    let completed = self.active.take().expect("active turn");
                    for op in &completed.step.ops {
                        self.scene.state.apply_op(*op);
                    }
                    self.scene.layer_turn = None;
                    changed = true;
                    continue;
                } else {
                    active.elapsed_ms += remaining;
                    let t = (active.elapsed_ms / active.duration_ms).clamp(0.0, 1.0);
                    let eased = self.easing.apply(t);
                    self.scene.layer_turn = Some(LayerTurn {
                        axis: active.step.axis,
                        angles_deg: LayerAngles {
                            neg: active.step.angles_deg.neg * eased,
                            mid: active.step.angles_deg.mid * eased,
                            pos: active.step.angles_deg.pos * eased,
                        },
                    });
                    changed = true;
                    break;
                }
            }
        }

        changed
    }

    /// Render the current frame to straight-alpha RGBA8 pixels.
    #[wasm_bindgen(js_name = renderRgba)]
    pub fn render_rgba(&mut self) -> Result<Vec<u8>, JsValue> {
        let render_scene = self.scene_for_render();
        render_scene_rgba_into(
            &render_scene,
            self.font_bytes.as_deref(),
            &mut self.rasterizer,
            &mut self.frame,
        )
        .map_err(js_err)?;
        Ok(self.frame.data.clone())
    }

    /// Export the current simulator view as an SVG string.
    #[wasm_bindgen(js_name = renderSvg)]
    pub fn render_svg(&self) -> Result<String, JsValue> {
        let render_scene = self.scene_for_render();
        render_scene_svg(&render_scene, self.font_bytes.as_deref()).map_err(js_err)
    }

    /// Export the current simulator view as PNG bytes.
    #[wasm_bindgen(js_name = renderPng)]
    pub fn render_png(&mut self) -> Result<Vec<u8>, JsValue> {
        let render_scene = self.scene_for_render();
        render_scene_png(&render_scene, self.font_bytes.as_deref(), &mut self.rasterizer)
            .map_err(js_err)
    }

    /// Export the current simulator view as lossless static WebP bytes.
    #[wasm_bindgen(js_name = renderWebp)]
    pub fn render_webp(&mut self) -> Result<Vec<u8>, JsValue> {
        let render_scene = self.scene_for_render();
        let parsed = if render_scene.style.text_mode == TextMode::Path {
            self.font_bytes
                .as_deref()
                .map(OutlineFont::parse)
                .transpose()
                .map_err(js_err)?
        } else {
            None
        };
        encode_still_webp(
            &render_scene,
            parsed.as_ref(),
            &mut self.rasterizer,
            &mut self.frame,
        )
        .map_err(js_err)
    }

    pub fn width(&self) -> u32 {
        self.scene.style.width.round().max(1.0) as u32
    }

    pub fn height(&self) -> u32 {
        self.scene.style.height.round().max(1.0) as u32
    }

    #[wasm_bindgen(js_name = azimuthDeg)]
    pub fn azimuth_deg(&self) -> f64 {
        self.scene.view.camera.azimuth_deg
    }

    #[wasm_bindgen(js_name = elevationDeg)]
    pub fn elevation_deg(&self) -> f64 {
        self.scene.view.camera.elevation_deg
    }

    pub fn distance(&self) -> f64 {
        self.scene.view.camera.distance
    }

    #[wasm_bindgen(js_name = isPerspective)]
    pub fn is_perspective(&self) -> bool {
        self.scene.view.projection == Projection::Perspective
    }

    #[wasm_bindgen(js_name = isNet2d)]
    pub fn is_net2d(&self) -> bool {
        self.scene.view.mode == ViewMode::Net2D
    }

    /// Export the current simulator state as a pretty-printed `SceneSpec` JSON
    /// string that can be fed directly into `rubikviz render` or `loadSceneJson`.
    #[wasm_bindgen(js_name = exportSceneJson)]
    pub fn export_scene_json(&self) -> Result<String, JsValue> {
        let round1 = |v: f64| (v * 10.0).round() / 10.0;
        let round2 = |v: f64| (v * 100.0).round() / 100.0;

        let stickers_val = match self.scene.state.to_54_string() {
            Ok(s) => serde_json::Value::String(s),
            Err(_) => {
                let mut faces = Vec::with_capacity(6);
                for f in 0..6 {
                    let mut row = Vec::with_capacity(9);
                    for i in 0..9 {
                        let s = match self.scene.state.0[f][i] {
                            rubikviz::Sticker::White => "w".to_string(),
                            rubikviz::Sticker::Yellow => "y".to_string(),
                            rubikviz::Sticker::Green => "g".to_string(),
                            rubikviz::Sticker::Red => "r".to_string(),
                            rubikviz::Sticker::Blue => "b".to_string(),
                            rubikviz::Sticker::Orange => "o".to_string(),
                            rubikviz::Sticker::Gray => "x".to_string(),
                            rubikviz::Sticker::Hidden => ".".to_string(),
                            rubikviz::Sticker::Rgb(r, g, b) => format!("#{r:02X}{g:02X}{b:02X}"),
                        };
                        row.push(serde_json::Value::String(s));
                    }
                    faces.push(serde_json::Value::Array(row));
                }
                serde_json::Value::Array(faces)
            }
        };

        let mut state_obj = serde_json::Map::new();
        state_obj.insert("stickers".to_string(), stickers_val);
        if let Some(mask) = &self.mask {
            state_obj.insert("mask".to_string(), serde_json::Value::String(mask.clone()));
        }
        let mut root = serde_json::Map::new();
        root.insert("state".to_string(), serde_json::Value::Object(state_obj));

        if let Some(turn) = &self.scene.layer_turn {
            let axis = match turn.axis {
                rubikviz::Axis::X => "x",
                rubikviz::Axis::Y => "y",
                rubikviz::Axis::Z => "z",
            };
            root.insert(
                "layer_turn".to_string(),
                serde_json::json!({
                    "axis": axis,
                    "angles_deg": {
                        "neg": round1(turn.angles_deg.neg),
                        "mid": round1(turn.angles_deg.mid),
                        "pos": round1(turn.angles_deg.pos),
                    }
                }),
            );
        }

        if self.scene.pose != rubikviz::Pose::default() {
            if let Ok(pose_val) = serde_json::to_value(&self.scene.pose) {
                root.insert("pose".to_string(), pose_val);
            }
        }

        let mut camera_obj = serde_json::Map::new();
        camera_obj.insert(
            "azimuth_deg".to_string(),
            serde_json::json!(round1(self.scene.view.camera.azimuth_deg)),
        );
        camera_obj.insert(
            "elevation_deg".to_string(),
            serde_json::json!(round1(self.scene.view.camera.elevation_deg)),
        );
        camera_obj.insert(
            "distance".to_string(),
            serde_json::json!(round2(self.scene.view.camera.distance)),
        );
        let default_cam = rubikviz::Camera::default();
        if (self.scene.view.camera.fov_deg - default_cam.fov_deg).abs() > 1e-6 {
            camera_obj.insert(
                "fov_deg".to_string(),
                serde_json::json!(round2(self.scene.view.camera.fov_deg)),
            );
        }
        if (self.scene.view.camera.near - default_cam.near).abs() > 1e-6 {
            camera_obj.insert(
                "near".to_string(),
                serde_json::json!(round2(self.scene.view.camera.near)),
            );
        }

        root.insert(
            "view".to_string(),
            serde_json::json!({
                "mode": match self.scene.view.mode {
                    ViewMode::ThreeD => "3d",
                    ViewMode::Net2D => "net2d",
                },
                "projection": match self.scene.view.projection {
                    Projection::Orthographic => "orthographic",
                    Projection::Perspective => "perspective",
                },
                "camera": serde_json::Value::Object(camera_obj),
            }),
        );

        let default_style = rubikviz::Style::default();
        let mut style_obj = serde_json::Map::new();
        style_obj.insert("width".to_string(), serde_json::json!(self.width()));
        style_obj.insert("height".to_string(), serde_json::json!(self.height()));
        style_obj.insert(
            "background".to_string(),
            serde_json::json!(self.scene.style.background),
        );
        style_obj.insert(
            "stroke_width".to_string(),
            serde_json::json!(round2(self.scene.style.stroke_width)),
        );
        style_obj.insert(
            "corner_radius".to_string(),
            serde_json::json!(round2(self.scene.style.corner_radius)),
        );
        if (self.scene.style.sticker_gap - default_style.sticker_gap).abs() > 1e-6 {
            style_obj.insert(
                "sticker_gap".to_string(),
                serde_json::json!(round2(self.scene.style.sticker_gap)),
            );
        }
        if self.scene.style.text_mode != default_style.text_mode {
            if let Ok(tm) = serde_json::to_value(self.scene.style.text_mode) {
                style_obj.insert("text_mode".to_string(), tm);
            }
        }
        if self.scene.style.font_family != default_style.font_family {
            style_obj.insert(
                "font_family".to_string(),
                serde_json::json!(self.scene.style.font_family),
            );
        }
        if let Some(font) = &self.scene.style.font {
            style_obj.insert("font".to_string(), serde_json::json!(font));
        }
        if self.scene.style.palette != default_style.palette {
            if let Ok(pal) = serde_json::to_value(&self.scene.style.palette) {
                style_obj.insert("palette".to_string(), pal);
            }
        }
        root.insert("style".to_string(), serde_json::Value::Object(style_obj));

        if !self.scene.annotations.is_empty() {
            if let Ok(anns) = serde_json::to_value(&self.scene.annotations) {
                root.insert("annotations".to_string(), anns);
            }
        }

        serde_json::to_string_pretty(&serde_json::Value::Object(root)).map_err(js_err)
    }

    /// Copy the cube state and interpolated `layer_turn` at `elapsed_ms` from
    /// a [`RubikvizAnimator`] into this simulator while preserving the current
    /// camera, view mode, mask, and style settings.
    #[wasm_bindgen(js_name = applyAnimatorFrame)]
    pub fn apply_animator_frame(&mut self, animator: &RubikvizAnimator, elapsed_ms: f64) {
        let idx = animator.frame_index_at_ms(elapsed_ms);
        let sampled = animator.timeline.scene_at_frame(idx);
        self.queue.clear();
        self.active = None;
        self.scene.state = sampled.state;
        self.scene.layer_turn = sampled.layer_turn;
    }

    /// Replace the current simulator scene from a `SceneSpec` JSON string.
    #[wasm_bindgen(js_name = loadSceneJson)]
    pub fn load_scene_json(&mut self, spec_json: &str) -> Result<(), JsValue> {
        let mut spec = SceneSpec::from_json_str(spec_json).map_err(js_err)?;
        // Extract `state.mask` so we can store it non-destructively in the simulator.
        let extracted_mask = if let rubikviz::Patch::Set(state_spec) = &mut spec.state {
            match std::mem::replace(&mut state_spec.mask, rubikviz::Patch::Missing) {
                rubikviz::Patch::Set(m) => {
                    let trimmed = m.trim().to_ascii_lowercase();
                    if matches!(trimmed.as_str(), "oll" | "pll" | "f2l" | "cross") {
                        Some(trimmed)
                    } else {
                        // Put invalid mask back so `resolve()` returns the canonical error.
                        state_spec.mask = rubikviz::Patch::Set(m);
                        None
                    }
                }
                _ => None,
            }
        } else {
            None
        };

        let mut scene = spec.resolve().map_err(js_err)?;
        // Keep simulator canvas dimensions if the JSON omitted style width/height.
        if let rubikviz::Patch::Set(style) = &spec.style {
            if matches!(style.width, rubikviz::Patch::Missing) {
                scene.style.width = self.scene.style.width;
            }
            if matches!(style.height, rubikviz::Patch::Missing) {
                scene.style.height = self.scene.style.height;
            }
        } else {
            scene.style.width = self.scene.style.width;
            scene.style.height = self.scene.style.height;
        }
        checked_canvas_dims(&scene, 4096, "Scene").map_err(js_err)?;
        self.queue.clear();
        self.active = None;
        self.mask = extracted_mask;
        self.scene = scene;
        Ok(())
    }
}

impl RubikvizSimulator {
    fn scene_for_render(&self) -> Scene {
        let mut scene = self.scene.clone();
        if let Some(mask) = &self.mask {
            let _ = rubikviz::apply_mask(&mut scene.state, mask);
        }
        scene
    }

    fn finish_active_immediately(&mut self) {
        if let Some(active) = self.active.take() {
            for op in &active.step.ops {
                self.scene.state.apply_op(*op);
            }
        }
        self.scene.layer_turn = None;
    }
}

/// Deterministic timeline animator wrapping [`AnimationTimeline`] for scrubbing
/// or `requestAnimationFrame` playback from a JSON scene spec.
#[wasm_bindgen]
pub struct RubikvizAnimator {
    timeline: AnimationTimeline,
    mask: Option<String>,
    rasterizer: Rasterizer,
    frame: RgbaFrame,
    font_bytes: Option<Vec<u8>>,
}

#[wasm_bindgen]
impl RubikvizAnimator {
    #[wasm_bindgen(constructor)]
    pub fn new(
        spec_json: &str,
        moves: Option<String>,
        reverse: Option<bool>,
    ) -> Result<RubikvizAnimator, JsValue> {
        let mut spec = SceneSpec::from_json_str(spec_json).map_err(js_err)?;
        // Keep `state.mask` separate so `timeline` holds unmasked CubeState and
        // `applyAnimatorFrame` never destroys original sticker colors.
        let extracted_mask = if let rubikviz::Patch::Set(state_spec) = &mut spec.state {
            match std::mem::replace(&mut state_spec.mask, rubikviz::Patch::Missing) {
                rubikviz::Patch::Set(m) => {
                    let trimmed = m.trim().to_ascii_lowercase();
                    if matches!(trimmed.as_str(), "oll" | "pll" | "f2l" | "cross") {
                        Some(trimmed)
                    } else {
                        state_spec.mask = rubikviz::Patch::Set(m);
                        None
                    }
                }
                _ => None,
            }
        } else {
            None
        };
        let scene = spec.resolve().map_err(js_err)?;
        checked_canvas_dims(&scene, 4096, "Animator").map_err(js_err)?;
        let mut resolved = spec.resolve_animation();
        if let Some(m) = moves {
            resolved.moves = m;
        }
        if let Some(rev) = reverse {
            resolved.config.reverse = rev;
        }
        let config = AnimConfig {
            fps: resolved.config.fps.max(1),
            ..resolved.config
        };
        let timeline = AnimationTimeline::new(scene, &resolved.moves, config).map_err(js_err)?;
        Ok(Self {
            timeline,
            mask: extracted_mask,
            rasterizer: Rasterizer::new(),
            frame: RgbaFrame::new(0, 0),
            font_bytes: None,
        })
    }

    #[wasm_bindgen(js_name = setFont)]
    pub fn set_font(&mut self, font_bytes: Vec<u8>) -> Result<(), JsValue> {
        OutlineFont::parse(&font_bytes).map_err(js_err)?;
        self.font_bytes = Some(font_bytes);
        Ok(())
    }

    #[wasm_bindgen(js_name = clearFont)]
    pub fn clear_font(&mut self) {
        self.font_bytes = None;
    }

    #[wasm_bindgen(js_name = totalFrames)]
    pub fn total_frames(&self) -> usize {
        self.timeline.total_frames()
    }

    pub fn fps(&self) -> u32 {
        self.timeline.fps()
    }

    #[wasm_bindgen(js_name = durationMs)]
    pub fn duration_ms(&self) -> f64 {
        (self.timeline.total_frames() as f64) * 1000.0 / (self.timeline.fps().max(1) as f64)
    }

    pub fn width(&self) -> u32 {
        self.timeline.base_scene().style.width.round().max(1.0) as u32
    }

    pub fn height(&self) -> u32 {
        self.timeline.base_scene().style.height.round().max(1.0) as u32
    }

    #[wasm_bindgen(js_name = renderRgbaAtMs)]
    pub fn render_rgba_at_ms(&mut self, elapsed_ms: f64) -> Result<Vec<u8>, JsValue> {
        let idx = self.frame_index_at_ms(elapsed_ms);
        let mut scene = self.timeline.scene_at_frame(idx);
        if let Some(mask) = &self.mask {
            let _ = rubikviz::apply_mask(&mut scene.state, mask);
        }
        render_scene_rgba_into(
            &scene,
            self.font_bytes.as_deref(),
            &mut self.rasterizer,
            &mut self.frame,
        )
        .map_err(js_err)?;
        Ok(self.frame.data.clone())
    }

    #[wasm_bindgen(js_name = renderSvgAtMs)]
    pub fn render_svg_at_ms(&self, elapsed_ms: f64) -> Result<String, JsValue> {
        let idx = self.frame_index_at_ms(elapsed_ms);
        let mut scene = self.timeline.scene_at_frame(idx);
        if let Some(mask) = &self.mask {
            let _ = rubikviz::apply_mask(&mut scene.state, mask);
        }
        render_scene_svg(&scene, self.font_bytes.as_deref()).map_err(js_err)
    }
}

impl RubikvizAnimator {
    fn frame_index_at_ms(&self, elapsed_ms: f64) -> usize {
        let total = self.timeline.total_frames();
        if elapsed_ms.is_nan() || elapsed_ms <= 0.0 {
            return 0;
        }
        if elapsed_ms.is_infinite() {
            return total.saturating_sub(1);
        }
        let idx = ((elapsed_ms * (self.timeline.fps() as f64)) / 1000.0).floor() as usize;
        idx.min(total.saturating_sub(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simulator_enqueues_animates_and_reverses_to_solved() {
        let mut sim = RubikvizSimulator::new(128, 128).unwrap();
        assert!(sim.is_solved());

        assert_eq!(sim.enqueue_moves("U1D3 R2").unwrap(), 2);
        assert!(sim.is_animating());
        assert!(!sim.is_solved());

        // Mid-turn sample produces a non-empty RGBA buffer of exact size.
        assert!(sim.tick(100.0));
        let rgba = sim.render_rgba().unwrap();
        assert_eq!(rgba.len(), 128 * 128 * 4);

        // Advance well past both moves.
        assert!(sim.tick(2000.0));
        assert!(!sim.is_animating());
        assert!(!sim.is_solved());

        // Reverse returns to solved.
        assert_eq!(sim.enqueue_moves_reversed("U1D3 R2").unwrap(), 2);
        assert!(sim.tick(2000.0));
        assert!(sim.is_solved());

        // SVG, PNG, static WebP, and SceneSpec JSON round-trip exports succeed.
        let svg = sim.render_svg().unwrap();
        assert!(svg.starts_with("<svg"));
        let png = sim.render_png().unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let webp = sim.render_webp().unwrap();
        assert_eq!(&webp[..4], b"RIFF");
        assert_eq!(&webp[8..12], b"WEBP");

        let json = sim.export_scene_json().unwrap();
        assert!(json.contains("\"stickers\""));
        assert!(json.contains("\"azimuth_deg\""));
        sim.load_scene_json(&json).unwrap();
        assert!(sim.is_solved());

        // Partial layer_turn loaded from JSON must survive idle tick() calls.
        let partial = r#"{
            "state": { "moves": "R U" },
            "layer_turn": { "axis": "y", "angles_deg": { "neg": -35.0, "mid": 0.0, "pos": -35.0 } }
        }"#;
        sim.load_scene_json(partial).unwrap();
        assert!(!sim.tick(16.0));
        let exported = sim.export_scene_json().unwrap();
        assert!(exported.contains("\"layer_turn\""), "exported: {exported}");
        assert!(exported.contains("-35"), "exported: {exported}");
    }

    #[test]
    fn renderer_and_animator_work_from_json() {
        let spec = r#"{"state":{"moves":"R U R' U'"},"style":{"width":96,"height":96}}"#;
        let mut renderer = RubikvizRenderer::new();
        let svg = renderer.render_svg(spec).unwrap();
        assert!(svg.starts_with("<svg"));
        let rgba = renderer.render_rgba(spec).unwrap();
        assert_eq!(rgba.len(), 96 * 96 * 4);
        assert_eq!((renderer.last_width(), renderer.last_height()), (96, 96));

        let mut anim = RubikvizAnimator::new(spec, Some("U1D3".to_string()), Some(false)).unwrap();
        assert!(anim.total_frames() > 1);
        let frame0 = anim.render_rgba_at_ms(0.0).unwrap();
        assert_eq!(frame0.len(), 96 * 96 * 4);

        // Pure-Rust GIF and animated WebP encoders produce valid streams.
        let gif_bytes = render_gif_animation(
            spec,
            Some("U1D3".to_string()),
            Some(false),
            Some(12),
            Some(180),
            None,
        )
        .unwrap();
        assert_eq!(&gif_bytes[..6], b"GIF89a");
        assert!(gif_bytes.windows(11).any(|w| w == b"NETSCAPE2.0"));

        let webp_bytes = render_webp_animation(
            spec,
            Some("U1D3".to_string()),
            Some(false),
            Some(12),
            Some(180),
            None,
        )
        .unwrap();
        assert_eq!(&webp_bytes[..4], b"RIFF");
        assert_eq!(&webp_bytes[8..12], b"WEBP");
        let dec = image_webp::WebPDecoder::new(std::io::Cursor::new(&webp_bytes)).unwrap();
        assert!(dec.is_animated());
        assert!(dec.num_frames() >= 2);
        assert_eq!(dec.dimensions(), (96, 96));
    }

    #[test]
    fn mask_is_non_destructive_across_animator_and_json_roundtrip_preserves_style() {
        let mut sim = RubikvizSimulator::new(96, 96).unwrap();
        sim.set_mask("pll").unwrap();
        let spec = r##"{
            "state": { "moves": "R U", "mask": "pll" },
            "view": { "camera": { "fov_deg": 42.5, "near": 0.25 } },
            "style": {
                "width": 96,
                "height": 96,
                "sticker_gap": 0.14,
                "palette": { "w": "#F5F5F5" }
            }
        }"##;
        sim.load_scene_json(spec).unwrap();
        let exported = sim.export_scene_json().unwrap();
        assert!(exported.contains("\"mask\": \"pll\""), "{exported}");
        assert!(exported.contains("\"fov_deg\": 42.5"), "{exported}");
        assert!(exported.contains("\"sticker_gap\": 0.14"), "{exported}");
        assert!(exported.contains("#F5F5F5"), "{exported}");

        // Playing with an Animator that has a mask must NOT gray out Simulator's underlying stickers.
        let anim = RubikvizAnimator::new(&exported, Some("U' R'".to_string()), Some(false)).unwrap();
        sim.apply_animator_frame(&anim, f64::INFINITY);
        sim.set_mask("").unwrap();
        assert!(
            sim.is_solved(),
            "clearing mask after masked playback should restore original solved stickers"
        );

        // Transactional applyMovesInstant leaves queued moves intact on error.
        sim.enqueue_moves("R").unwrap();
        assert!(sim.apply_moves_instant("NOT_A_MOVE").is_err());
        assert_eq!(sim.queued_moves(), 1);

        // Oversized dimensions are rejected cleanly instead of trapping WASM.
        assert!(RubikvizSimulator::new(32768, 32768).is_err());
    }
}
