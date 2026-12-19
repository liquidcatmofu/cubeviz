//! Image and animation encoders for the CLI frontend: GIF89a (pure Rust),
//! animated WebP, and static WebP.

use rubikviz::{
    build_draw_list_with_outline_font, AnimationTimeline, OutlineFont, Rasterizer, RgbaFrame,
    Scene, ViewMode,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimationFormat {
    Gif,
    Webp,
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
    font_bytes: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let (width, height) = checked_canvas_dims(timeline.base_scene(), u16::MAX as u32, "GIF")?;
    let (gw, gh) = (width as u16, height as u16);
    let fps = timeline.fps();
    let parsed_font = font_bytes
        .map(OutlineFont::parse)
        .transpose()
        .map_err(|e| e.to_string())?;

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
            render_scene(&scene, &mut rasterizer, &mut frame, parsed_font.as_ref())?;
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
    font_bytes: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    // WebP canvas limit is 16383x16383.
    let (width, height) = checked_canvas_dims(timeline.base_scene(), 16383, "WebP")?;
    let fps = timeline.fps();
    let parsed_font = font_bytes
        .map(OutlineFont::parse)
        .transpose()
        .map_err(|e| e.to_string())?;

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
        render_scene(&scene, &mut rasterizer, &mut frame, parsed_font.as_ref())?;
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
pub fn encode_still_webp(scene: &Scene, font_bytes: Option<&[u8]>) -> Result<Vec<u8>, String> {
    // WebP canvas limit is 16383x16383.
    let (width, height) = checked_canvas_dims(scene, 16383, "WebP")?;
    let parsed_font = font_bytes
        .map(OutlineFont::parse)
        .transpose()
        .map_err(|e| e.to_string())?;

    let mut rasterizer = Rasterizer::new();
    let mut frame = RgbaFrame::new(0, 0);
    render_scene(scene, &mut rasterizer, &mut frame, parsed_font.as_ref())?;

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

/// Encode `timeline` in the requested animation format.
pub fn encode_animation(
    timeline: &AnimationTimeline,
    font_bytes: Option<&[u8]>,
    format: AnimationFormat,
) -> Result<Vec<u8>, String> {
    match format {
        AnimationFormat::Gif => encode_gif(timeline, font_bytes),
        AnimationFormat::Webp => encode_webp(timeline, font_bytes),
    }
}
