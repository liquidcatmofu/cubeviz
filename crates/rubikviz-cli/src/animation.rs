//! Image and animation encoders for the CLI frontend: GIF89a (pure Rust),
//! animated WebP, static WebP, and raw RGBA8 / RGB24 streams.

use std::io::Write;

use rubikviz::{
    build_draw_list_with_outline_font, AnimationTimeline, OutlineFont, Rasterizer, RgbaFrame,
    Scene, ViewMode,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimationFormat {
    Gif,
    Webp,
    Rgba,
    Rgb,
}

/// Streaming iterator that yields `(scene, start_frame, end_frame)` runs,
/// collapsing consecutive visually identical frames without buffering the
/// entire timeline in memory.
struct RunIter<'a> {
    timeline: &'a AnimationTimeline,
    next_idx: usize,
    total: usize,
}

impl<'a> RunIter<'a> {
    fn new(timeline: &'a AnimationTimeline) -> Self {
        Self {
            timeline,
            next_idx: 0,
            total: timeline.total_frames(),
        }
    }
}

fn scenes_visually_equal(a: &Scene, b: &Scene) -> bool {
    if a.view.mode == ViewMode::Net2D && b.view.mode == ViewMode::Net2D {
        a.state == b.state && a.style == b.style && a.annotations == b.annotations
    } else {
        a == b
    }
}

impl<'a> Iterator for RunIter<'a> {
    type Item = (Scene, usize, usize);

    fn next(&mut self) -> Option<Self::Item> {
        if self.next_idx >= self.total {
            return None;
        }
        let start = self.next_idx;
        let first = self.timeline.scene_at_frame(start);
        let mut end = start + 1;
        while end < self.total {
            let cand = self.timeline.scene_at_frame(end);
            if scenes_visually_equal(&first, &cand) {
                end += 1;
            } else {
                break;
            }
        }
        self.next_idx = end;
        Some((first, start, end))
    }
}

fn checked_canvas_dims(scene: &Scene, max_dim: u32, format_name: &str) -> Result<(u32, u32), String> {
    let convert = |v: f64, name: &str| -> Result<u32, String> {
        if !v.is_finite() || v <= 0.0 {
            return Err(format!("{format_name} {name} must be finite and > 0 (got {v})"));
        }
        let r = v.round();
        if r < 1.0 || r > max_dim as f64 {
            return Err(format!(
                "{format_name} {name} must be in 1..={max_dim} (got {v})"
            ));
        }
        Ok(r as u32)
    };
    let w = convert(scene.style.width, "width")?;
    let h = convert(scene.style.height, "height")?;
    if (w as usize)
        .checked_mul(h as usize)
        .and_then(|px| px.checked_mul(4))
        .is_none()
    {
        return Err(format!("{format_name} dimensions {w}x{h} overflow memory"));
    }
    Ok((w, h))
}

fn render_scene(
    scene: &Scene,
    rasterizer: &mut Rasterizer,
    frame: &mut RgbaFrame,
    outline_font: Option<&OutlineFont<'_>>,
) -> Result<(), String> {
    let draw_list =
        build_draw_list_with_outline_font(scene, outline_font).map_err(|e| e.to_string())?;
    rasterizer
        .rasterize_into(&draw_list, frame)
        .map_err(|e| e.to_string())
}

/// Cumulative centiseconds (10ms units) for frame index `frame` at `fps`.
fn frame_centiseconds(frame: usize, fps: u32) -> u64 {
    let fps = fps.max(1) as u64;
    ((frame as u64) * 100 + fps / 2) / fps
}

/// Cumulative milliseconds for frame index `frame` at `fps`.
fn frame_milliseconds(frame: usize, fps: u32) -> u64 {
    let fps = fps.max(1) as u64;
    ((frame as u64) * 1000 + fps / 2) / fps
}

/// Render every run of `timeline` sequentially and encode it as an infinitely
/// looping GIF89a byte stream using cumulative timestamps so total playback
/// duration stays accurate.
pub fn encode_gif(
    timeline: &AnimationTimeline,
    outline_font: Option<&OutlineFont<'_>>,
) -> Result<Vec<u8>, String> {
    let (width, height) = checked_canvas_dims(timeline.base_scene(), u16::MAX as u32, "GIF")?;
    let (gw, gh) = (width as u16, height as u16);
    let fps = timeline.fps();

    let mut rasterizer = Rasterizer::new();
    let mut frame = RgbaFrame::new(0, 0);
    let mut out = Vec::new();
    let mut written_cs: u64 = 0;

    {
        let mut encoder = gif::Encoder::new(&mut out, gw, gh, &[])
            .map_err(|e| format!("GIF encoder initialization failed: {e}"))?;
        encoder
            .set_repeat(gif::Repeat::Infinite)
            .map_err(|e| format!("GIF repeat configuration failed: {e}"))?;

        for (run_idx, (scene, _start, end)) in RunIter::new(timeline).enumerate() {
            render_scene(&scene, &mut rasterizer, &mut frame, outline_font)?;
            let target_cs = frame_centiseconds(end, fps);
            let mut remaining_cs = target_cs.saturating_sub(written_cs).max(1);
            written_cs += remaining_cs;

            // Split very long holds (> 655.35s) across multiple GIF frames.
            while remaining_cs > 0 {
                let chunk_cs = remaining_cs.min(u16::MAX as u64) as u16;
                remaining_cs -= chunk_cs as u64;
                // `from_rgba_speed` mutates the slice in place; clone only if
                // splitting across multiple chunks.
                let mut gif_frame = if remaining_cs > 0 {
                    let mut copy = frame.data.clone();
                    gif::Frame::from_rgba_speed(gw, gh, &mut copy, 10)
                } else {
                    gif::Frame::from_rgba_speed(gw, gh, &mut frame.data, 10)
                };
                gif_frame.delay = chunk_cs;
                gif_frame.dispose = gif::DisposalMethod::Background;
                encoder
                    .write_frame(&gif_frame)
                    .map_err(|e| format!("GIF run {run_idx} encoding failed: {e}"))?;
            }
        }
    }
    Ok(out)
}

/// Render every run of `timeline` sequentially and encode it as an infinitely
/// looping animated WebP byte stream using cumulative timestamps.
pub fn encode_webp(
    timeline: &AnimationTimeline,
    outline_font: Option<&OutlineFont<'_>>,
) -> Result<Vec<u8>, String> {
    // WebP canvas limit is 16383x16383.
    let (width, height) = checked_canvas_dims(timeline.base_scene(), 16383, "WebP")?;
    let fps = timeline.fps();

    let mut rasterizer = Rasterizer::new();
    let mut frame = RgbaFrame::new(0, 0);
    let options = webp_animation::EncoderOptions {
        encoding_config: Some(webp_animation::EncodingConfig {
            encoding_type: webp_animation::EncodingType::Lossless,
            ..Default::default()
        }),
        ..Default::default()
    };
    let mut encoder = webp_animation::Encoder::new_with_options((width, height), options)
        .map_err(|e| format!("WebP encoder init failed: {e}"))?;

    let mut prev_ts: i64 = -1;
    for (run_idx, (scene, start, _end)) in RunIter::new(timeline).enumerate() {
        render_scene(&scene, &mut rasterizer, &mut frame, outline_font)?;
        let mut ts = frame_milliseconds(start, fps) as i64;
        if ts <= prev_ts {
            ts = prev_ts + 1;
        }
        let ts_i32 = i32::try_from(ts)
            .map_err(|_| "animation is too long for WebP timestamps".to_string())?;
        encoder
            .add_frame(&frame.data, ts_i32)
            .map_err(|e| format!("WebP run {run_idx} encoding failed: {e}"))?;
        prev_ts = ts;
    }

    let mut final_ts = frame_milliseconds(timeline.total_frames(), fps) as i64;
    if final_ts <= prev_ts {
        final_ts = prev_ts + 1;
    }
    let final_ts_i32 = i32::try_from(final_ts)
        .map_err(|_| "animation is too long for WebP timestamps".to_string())?;
    let data = encoder
        .finalize(final_ts_i32)
        .map_err(|e| format!("WebP animation finalization failed: {e}"))?;
    Ok(data.to_vec())
}

/// Render a single `scene` and encode it as a static WebP byte stream.
pub fn encode_still_webp(
    scene: &Scene,
    outline_font: Option<&OutlineFont<'_>>,
) -> Result<Vec<u8>, String> {
    // WebP canvas limit is 16383x16383.
    let (width, height) = checked_canvas_dims(scene, 16383, "WebP")?;

    let mut rasterizer = Rasterizer::new();
    let mut frame = RgbaFrame::new(0, 0);
    render_scene(scene, &mut rasterizer, &mut frame, outline_font)?;

    let options = webp_animation::EncoderOptions {
        encoding_config: Some(webp_animation::EncodingConfig {
            encoding_type: webp_animation::EncodingType::Lossless,
            ..Default::default()
        }),
        ..Default::default()
    };
    let mut encoder = webp_animation::Encoder::new_with_options((width, height), options)
        .map_err(|e| format!("WebP encoder init failed: {e}"))?;
    encoder
        .add_frame(&frame.data, 0)
        .map_err(|e| format!("WebP encoding failed: {e}"))?;
    let data = encoder
        .finalize(1)
        .map_err(|e| format!("WebP finalization failed: {e}"))?;
    Ok(data.to_vec())
}

fn rgba_to_rgb_into(rgba: &[u8], out: &mut Vec<u8>) {
    let pixels = rgba.len() / 4;
    out.clear();
    out.reserve(pixels * 3);
    for px in rgba.chunks_exact(4) {
        let a = px[3];
        if a == 255 {
            out.push(px[0]);
            out.push(px[1]);
            out.push(px[2]);
        } else if a == 0 {
            out.extend_from_slice(&[0, 0, 0]);
        } else {
            let a = a as u16;
            out.push(((px[0] as u16 * a + 127) / 255) as u8);
            out.push(((px[1] as u16 * a + 127) / 255) as u8);
            out.push(((px[2] as u16 * a + 127) / 255) as u8);
        }
    }
}

/// Render a single `scene` into raw RGBA8 (`include_alpha = true`) or RGB24
/// (`include_alpha = false`, semi-transparent pixels composited over black)
/// bytes with no header or row padding.
pub fn encode_raw_still(
    scene: &Scene,
    outline_font: Option<&OutlineFont<'_>>,
    include_alpha: bool,
) -> Result<Vec<u8>, String> {
    let _ = checked_canvas_dims(scene, u32::MAX, if include_alpha { "RGBA" } else { "RGB" })?;
    let mut rasterizer = Rasterizer::new();
    let mut frame = RgbaFrame::new(0, 0);
    render_scene(scene, &mut rasterizer, &mut frame, outline_font)?;
    if include_alpha {
        Ok(frame.data)
    } else {
        let mut rgb = Vec::new();
        rgba_to_rgb_into(&frame.data, &mut rgb);
        Ok(rgb)
    }
}

/// Stream every frame of `timeline` at constant frame rate (`timeline.total_frames()`
/// frames total) as raw RGBA8 or RGB24 bytes without buffering the whole animation
/// in memory. `open_writer` is invoked only after canvas dimensions are validated
/// and the first frame renders successfully, avoiding creating/truncating files on error.
pub fn write_raw_animation<W: Write, F: FnOnce() -> Result<W, String>>(
    timeline: &AnimationTimeline,
    outline_font: Option<&OutlineFont<'_>>,
    include_alpha: bool,
    open_writer: F,
) -> Result<(), String> {
    let fmt = if include_alpha { "RGBA" } else { "RGB" };
    let _ = checked_canvas_dims(timeline.base_scene(), u32::MAX, fmt)?;
    let mut rasterizer = Rasterizer::new();
    let mut frame = RgbaFrame::new(0, 0);
    let mut rgb_buf = Vec::new();
    let mut open = Some(open_writer);
    let mut writer: Option<W> = None;

    for (scene, start, end) in RunIter::new(timeline) {
        debug_assert!(end > start);
        render_scene(&scene, &mut rasterizer, &mut frame, outline_font)?;
        let out = match writer.as_mut() {
            Some(w) => w,
            None => {
                let make = open.take().expect("open_writer called once");
                writer = Some(make()?);
                writer.as_mut().expect("writer initialized")
            }
        };
        let bytes: &[u8] = if include_alpha {
            &frame.data
        } else {
            rgba_to_rgb_into(&frame.data, &mut rgb_buf);
            &rgb_buf
        };
        for _ in start..end {
            out.write_all(bytes)
                .map_err(|e| format!("failed to write {fmt} frame: {e}"))?;
        }
    }
    if let Some(mut out) = writer {
        out.flush()
            .map_err(|e| format!("failed to flush {fmt} stream: {e}"))?;
    }
    Ok(())
}

/// Encode `timeline` in the requested animation format (GIF / WebP).
pub fn encode_animation(
    timeline: &AnimationTimeline,
    outline_font: Option<&OutlineFont<'_>>,
    format: AnimationFormat,
) -> Result<Vec<u8>, String> {
    match format {
        AnimationFormat::Gif => encode_gif(timeline, outline_font),
        AnimationFormat::Webp => encode_webp(timeline, outline_font),
        AnimationFormat::Rgba | AnimationFormat::Rgb => {
            Err("internal error: raw formats must use write_raw_animation".to_string())
        }
    }
}
