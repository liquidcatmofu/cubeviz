//! Pure-Rust image and animation encoders for WebAssembly:
//! - Static WebP (`image-webp` lossless VP8L, alpha-preserving)
//! - Animated WebP (`image-webp` VP8L frames muxed into RIFF/VP8X/ANIM/ANMF)
//! - Animated GIF89a (`gif`, infinite loop, cumulative centisecond timing)

use image_webp::{ColorType, WebPEncoder};
use rubikviz::{
    build_draw_list_with_outline_font, AnimationTimeline, OutlineFont, Rasterizer, RgbaFrame,
    Scene, ViewMode,
};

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

const MAX_WASM_CANVAS_DIM: u32 = 4096;
const MAX_WASM_BUFFER_BYTES: usize = 64 * 1024 * 1024;

pub(crate) fn checked_canvas_dims(
    scene: &Scene,
    max_dim: u32,
    format_name: &str,
) -> Result<(u32, u32), String> {
    let limit = max_dim.min(MAX_WASM_CANVAS_DIM);
    let convert = |v: f64, name: &str| -> Result<u32, String> {
        if !v.is_finite() || v <= 0.0 {
            return Err(format!("{format_name} {name} must be finite and > 0 (got {v})"));
        }
        let r = v.round();
        if r < 1.0 || r > limit as f64 {
            return Err(format!(
                "{format_name} {name} must be in 1..={limit} (got {v})"
            ));
        }
        Ok(r as u32)
    };
    let w = convert(scene.style.width, "width")?;
    let h = convert(scene.style.height, "height")?;
    let bytes = (w as usize)
        .checked_mul(h as usize)
        .and_then(|px| px.checked_mul(4));
    match bytes {
        Some(b) if b <= MAX_WASM_BUFFER_BYTES => Ok((w, h)),
        _ => Err(format!(
            "{format_name} dimensions {w}x{h} exceed 64 MiB RGBA buffer limit"
        )),
    }
}

fn frame_centiseconds(frame: usize, fps: u32) -> u64 {
    let fps = fps.max(1) as u64;
    ((frame as u64) * 100 + fps / 2) / fps
}

fn frame_milliseconds(frame: usize, fps: u32) -> u64 {
    let fps = fps.max(1) as u64;
    ((frame as u64) * 1000 + fps / 2) / fps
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

/// Encode a single scene as a lossless static WebP (`VP8L`, alpha-preserving).
pub fn encode_still_webp(
    scene: &Scene,
    outline_font: Option<&OutlineFont<'_>>,
    rasterizer: &mut Rasterizer,
    frame: &mut RgbaFrame,
) -> Result<Vec<u8>, String> {
    let (w, h) = checked_canvas_dims(scene, 16383, "WebP")?;
    render_scene(scene, rasterizer, frame, outline_font)?;
    let mut out = Vec::new();
    WebPEncoder::new(&mut out)
        .encode(&frame.data, w, h, ColorType::Rgba8)
        .map_err(|e| format!("WebP encoding failed: {e}"))?;
    Ok(out)
}

fn extract_bitstream_chunk(webp: &[u8]) -> Result<&[u8], String> {
    if webp.len() < 12 || &webp[..4] != b"RIFF" || &webp[8..12] != b"WEBP" {
        return Err("internal error: invalid single-frame WebP header".to_string());
    }
    let mut pos = 12usize;
    while pos + 8 <= webp.len() {
        let fourcc = &webp[pos..pos + 4];
        let size = u32::from_le_bytes(webp[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let padded = size + (size & 1);
        let end = pos + 8 + padded;
        if end > webp.len() {
            return Err("internal error: truncated WebP chunk".to_string());
        }
        if fourcc == b"VP8L" || fourcc == b"VP8 " {
            return Ok(&webp[pos..end]);
        }
        pos = end;
    }
    Err("internal error: missing VP8L/VP8 chunk in single-frame WebP".to_string())
}

fn write_u24_le(buf: &mut Vec<u8>, v: u32) {
    buf.push((v & 0xFF) as u8);
    buf.push(((v >> 8) & 0xFF) as u8);
    buf.push(((v >> 16) & 0xFF) as u8);
}

/// Encode `timeline` as an infinitely looping lossless animated WebP
/// (`RIFF/WEBP + VP8X + ANIM + ANMF*`) in pure Rust.
pub fn encode_animated_webp(
    timeline: &AnimationTimeline,
    outline_font: Option<&OutlineFont<'_>>,
) -> Result<Vec<u8>, String> {
    let (w, h) = checked_canvas_dims(timeline.base_scene(), 16383, "WebP")?;
    let fps = timeline.fps();
    if fps > 120 {
        return Err(format!("WebP animation fps ({fps}) exceeds maximum 120"));
    }

    let mut rasterizer = Rasterizer::new();
    let mut frame = RgbaFrame::new(0, 0);
    let mut frame_buf = Vec::new();

    let mut payload = Vec::new();
    payload.extend_from_slice(b"WEBP");

    // VP8X (10 bytes): Animation (0x02) | Alpha (0x10) = 0x12.
    payload.extend_from_slice(b"VP8X");
    payload.extend_from_slice(&10u32.to_le_bytes());
    payload.push(0x12);
    payload.extend_from_slice(&[0u8; 3]);
    write_u24_le(&mut payload, w - 1);
    write_u24_le(&mut payload, h - 1);

    // ANIM (6 bytes): background BGRA = [0,0,0,0], loop_count = 0 (infinite).
    payload.extend_from_slice(b"ANIM");
    payload.extend_from_slice(&6u32.to_le_bytes());
    payload.extend_from_slice(&[0u8; 4]);
    payload.extend_from_slice(&0u16.to_le_bytes());

    const MAX_ANMF_DURATION_MS: u64 = 0xFF_FFFF;
    let mut written_ms: u64 = 0;
    for (run_idx, (scene, _start, end)) in RunIter::new(timeline).enumerate() {
        render_scene(&scene, &mut rasterizer, &mut frame, outline_font)?;
        let target_ms = frame_milliseconds(end, fps);
        let mut remaining_ms = target_ms.saturating_sub(written_ms).max(1);
        written_ms += remaining_ms;

        frame_buf.clear();
        WebPEncoder::new(&mut frame_buf)
            .encode(&frame.data, w, h, ColorType::Rgba8)
            .map_err(|e| format!("WebP run {run_idx} encoding failed: {e}"))?;
        let bitstream = extract_bitstream_chunk(&frame_buf)?;

        let anmf_size = u32::try_from(16 + bitstream.len())
            .map_err(|_| "WebP ANMF chunk size overflow".to_string())?;

        // Split holds exceeding the 24-bit ANMF duration limit across multiple chunks.
        while remaining_ms > 0 {
            let chunk_ms = remaining_ms.min(MAX_ANMF_DURATION_MS) as u32;
            remaining_ms -= chunk_ms as u64;

            payload.extend_from_slice(b"ANMF");
            payload.extend_from_slice(&anmf_size.to_le_bytes());
            write_u24_le(&mut payload, 0); // frame X / 2
            write_u24_le(&mut payload, 0); // frame Y / 2
            write_u24_le(&mut payload, w - 1);
            write_u24_le(&mut payload, h - 1);
            write_u24_le(&mut payload, chunk_ms);
            // Flags: bit 0 = dispose to background (1), bit 1 = do not blend (1) => 0x03.
            payload.push(0x03);
            payload.extend_from_slice(bitstream);
            if payload.len() & 1 == 1 {
                payload.push(0);
            }
        }
    }

    let riff_size = u32::try_from(payload.len())
        .map_err(|_| "WebP output exceeds 4 GiB RIFF limit".to_string())?;
    let mut out = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(&payload);
    Ok(out)
}

/// Encode `timeline` as an infinitely looping GIF89a byte stream in pure Rust.
pub fn encode_gif(
    timeline: &AnimationTimeline,
    outline_font: Option<&OutlineFont<'_>>,
) -> Result<Vec<u8>, String> {
    let (width, height) = checked_canvas_dims(timeline.base_scene(), u16::MAX as u32, "GIF")?;
    let (gw, gh) = (width as u16, height as u16);
    let fps = timeline.fps();
    if fps > 100 {
        return Err(format!("GIF animation fps ({fps}) exceeds maximum 100"));
    }

    let mut rasterizer = Rasterizer::new();
    let mut frame = RgbaFrame::new(0, 0);
    let mut out = Vec::new();
    let mut written_cs: u64 = 0;

    {
        let mut encoder = gif::Encoder::new(&mut out, gw, gh, &[])
            .map_err(|e| format!("GIF encoder init failed: {e}"))?;
        encoder
            .set_repeat(gif::Repeat::Infinite)
            .map_err(|e| format!("GIF repeat header failed: {e}"))?;

        for (run_idx, (scene, _start, end)) in RunIter::new(timeline).enumerate() {
            render_scene(&scene, &mut rasterizer, &mut frame, outline_font)?;
            let target_cs = frame_centiseconds(end, fps);
            let mut remaining_cs = target_cs.saturating_sub(written_cs).max(1);
            written_cs += remaining_cs;

            while remaining_cs > 0 {
                let chunk_cs = remaining_cs.min(u16::MAX as u64) as u16;
                remaining_cs -= chunk_cs as u64;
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
