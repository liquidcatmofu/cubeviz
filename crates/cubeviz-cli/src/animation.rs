//! Animation encoders for the CLI frontend: GIF89a (pure Rust) and animated WebP.

use cubeviz::{
    build_draw_list_with_font, AnimationTimeline, Rasterizer, RgbaFrame, Scene,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimationFormat {
    Gif,
    Webp,
}

/// Collapse consecutive identical scenes (e.g. start_hold, pause, end_hold)
/// into `(scene, duration_ms)` runs so static holds are encoded once with
/// combined delay instead of duplicating identical frames.
fn collapse_runs(timeline: &AnimationTimeline) -> Vec<(Scene, u32)> {
    let total = timeline.total_frames();
    let frame_ms = timeline.frame_delay_ms().max(1);
    let mut runs: Vec<(Scene, u32)> = Vec::new();
    for i in 0..total {
        let scene = timeline.scene_at_frame(i);
        if let Some((prev_scene, prev_ms)) = runs.last_mut() {
            if *prev_scene == scene {
                *prev_ms = prev_ms.saturating_add(frame_ms);
                continue;
            }
        }
        runs.push((scene, frame_ms));
    }
    runs
}

fn render_scene(
    scene: &Scene,
    rasterizer: &mut Rasterizer,
    frame: &mut RgbaFrame,
    font_bytes: Option<&[u8]>,
) -> Result<(u32, u32), String> {
    let draw_list =
        build_draw_list_with_font(scene, font_bytes).map_err(|e| e.to_string())?;
    rasterizer
        .rasterize_into(&draw_list, frame)
        .map_err(|e| e.to_string())?;
    Ok((frame.width, frame.height))
}

/// Render every frame of `timeline` and encode it as an infinitely looping
/// GIF89a byte stream.
pub fn encode_gif(
    timeline: &AnimationTimeline,
    font_bytes: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let runs = collapse_runs(timeline);
    let mut rasterizer = Rasterizer::new();
    let mut frame = RgbaFrame::new(0, 0);

    // Render the first run to establish canvas dimensions.
    let (width, height) = render_scene(&runs[0].0, &mut rasterizer, &mut frame, font_bytes)?;
    if width == 0 || height == 0 || width > u16::MAX as u32 || height > u16::MAX as u32 {
        return Err(format!(
            "GIF dimensions must be in 1..={} (got {width}x{height})",
            u16::MAX
        ));
    }
    let (gw, gh) = (width as u16, height as u16);

    let mut out = Vec::new();
    {
        let mut encoder = gif::Encoder::new(&mut out, gw, gh, &[])
            .map_err(|e| format!("GIF encoder initialization failed: {e}"))?;
        encoder
            .set_repeat(gif::Repeat::Infinite)
            .map_err(|e| format!("GIF repeat configuration failed: {e}"))?;

        for (i, (scene, duration_ms)) in runs.iter().enumerate() {
            if i > 0 {
                render_scene(scene, &mut rasterizer, &mut frame, font_bytes)?;
            }
            // GIF delay is in hundredths of a second (10 ms units).
            let delay_units = ((*duration_ms + 5) / 10).clamp(1, u16::MAX as u32) as u16;
            let mut gif_frame =
                gif::Frame::from_rgba_speed(gw, gh, &mut frame.data, 10);
            gif_frame.delay = delay_units;
            gif_frame.dispose = gif::DisposalMethod::Background;
            encoder
                .write_frame(&gif_frame)
                .map_err(|e| format!("GIF frame {i} encoding failed: {e}"))?;
        }
    }
    Ok(out)
}

/// Render every frame of `timeline` and encode it as an infinitely looping
/// animated WebP byte stream.
pub fn encode_webp(
    timeline: &AnimationTimeline,
    font_bytes: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let runs = collapse_runs(timeline);
    let mut rasterizer = Rasterizer::new();
    let mut frame = RgbaFrame::new(0, 0);

    let (width, height) = render_scene(&runs[0].0, &mut rasterizer, &mut frame, font_bytes)?;
    if width == 0 || height == 0 {
        return Err(format!(
            "WebP dimensions must be positive (got {width}x{height})"
        ));
    }

    let mut encoder = webp_animation::Encoder::new((width, height))
        .map_err(|e| format!("WebP encoder init failed: {e}"))?;

    let mut timestamp_ms: i64 = 0;
    for (i, (scene, duration_ms)) in runs.iter().enumerate() {
        if i > 0 {
            render_scene(scene, &mut rasterizer, &mut frame, font_bytes)?;
        }
        let ts = i32::try_from(timestamp_ms)
            .map_err(|_| "animation is too long for WebP timestamps".to_string())?;
        encoder
            .add_frame(&frame.data, ts)
            .map_err(|e| format!("WebP frame {i} encoding failed: {e}"))?;
        timestamp_ms = timestamp_ms
            .checked_add(*duration_ms as i64)
            .ok_or_else(|| "animation is too long for WebP timestamps".to_string())?;
    }

    let final_ts = i32::try_from(timestamp_ms)
        .map_err(|_| "animation is too long for WebP timestamps".to_string())?;
    let data = encoder
        .finalize(final_ts)
        .map_err(|e| format!("WebP animation finalization failed: {e}"))?;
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
