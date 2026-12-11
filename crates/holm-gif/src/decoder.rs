use std::sync::atomic::{AtomicBool, Ordering};

use weezl::{BitOrder, LzwStatus, decode::Configuration};

use crate::inspector::GifInspector;

/// Output pixel byte order (always premultiplied alpha).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    /// `[R, G, B, A]` premultiplied — zero-copy for `wgpu` and `tiny-skia`.
    Rgba8Premul,
    /// `[B, G, R, A]` premultiplied — parity with C# SkiaSharp `SKColorType.Bgra8888`.
    Bgra8Premul,
}

/// Options controlling capped GIF decoding.
#[derive(Debug, Clone)]
pub struct DecodeOptions<'a> {
    pub max_side: u32,
    pub max_frames: usize,
    pub format: PixelFormat,
    pub cancel: Option<&'a AtomicBool>,
}

impl Default for DecodeOptions<'_> {
    fn default() -> Self {
        Self {
            max_side: 320,
            max_frames: GifDecoder::MAX_FRAMES,
            format: PixelFormat::Rgba8Premul,
            cancel: None,
        }
    }
}

/// A single decoded and scaled GIF frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GifFrame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// A decoded GIF ready for playback.
#[derive(Debug, Clone)]
pub struct GifAnimation {
    pub width: u32,
    pub height: u32,
    pub format: PixelFormat,
    pub frames: Vec<GifFrame>,
    pub delays_ms: Vec<u32>,
    pub total_duration_ms: u64,
    pub bytes: usize,
}

#[derive(Debug, Clone, Copy)]
struct GceState {
    disposal: u8,
    has_transparent: bool,
    transparent_index: u8,
    delay_ms: u32,
}

impl Default for GceState {
    fn default() -> Self {
        Self {
            disposal: 0,
            has_transparent: false,
            transparent_index: 0,
            delay_ms: GifDecoder::delay_ms(0),
        }
    }
}

/// Hardened pure-Rust GIF87a/GIF89a decoder with strict frame, pixel, and byte caps.
pub struct GifDecoder;

impl GifDecoder {
    pub const MAX_FRAMES: usize = 120;
    pub const MAX_BYTES: usize = 16 * 1024 * 1024;

    /// Returns true if `data` starts with `GIF87a` or `GIF89a`.
    pub fn is_gif(data: &[u8]) -> bool {
        GifInspector::is_gif(data)
    }

    /// Normalizes a raw GIF frame delay (matching browsers and C#: `<= 10 ms` -> `100 ms`).
    pub fn delay_ms(milliseconds: u32) -> u32 {
        if milliseconds <= 10 {
            100
        } else {
            milliseconds
        }
    }

    /// Frame-skip stride so at most `max` sampled frames are kept.
    pub fn step(count: usize, max: usize) -> usize {
        let max = max.max(1);
        if count <= max {
            1
        } else {
            count.div_ceil(max)
        }
    }

    /// Inspects and decodes `data` into `PixelFormat::Rgba8Premul` frames.
    pub fn decode(data: &[u8], max_side: u32, max_frames: usize) -> Option<GifAnimation> {
        Self::decode_with_options(
            data,
            DecodeOptions {
                max_side,
                max_frames,
                format: PixelFormat::Rgba8Premul,
                cancel: None,
            },
        )
    }

    /// Inspects and decodes `data` using explicit [`DecodeOptions`].
    pub fn decode_with_options(data: &[u8], opts: DecodeOptions<'_>) -> Option<GifAnimation> {
        if is_cancelled(opts.cancel) {
            return None;
        }
        let checked = GifInspector::check(data)?;
        let width = checked.width as usize;
        let height = checked.height as usize;

        let max_side = opts.max_side.clamp(1, 1024);
        let scale = (max_side as f64 / (width.max(height) as f64)).min(1.0);
        let out_w = ((width as f64 * scale).round_ties_even().max(1.0)) as u32;
        let out_h = ((height as f64 * scale).round_ties_even().max(1.0)) as u32;

        let max_frames = opts.max_frames.clamp(1, Self::MAX_FRAMES);
        let count = if max_frames == 1 { 1 } else { checked.frames };
        let frame_bytes = (out_w as usize).checked_mul(out_h as usize)?.checked_mul(4)?;
        let budget = (Self::MAX_BYTES / frame_bytes).max(1);
        let step = Self::step(count, max_frames.min(budget));

        let stream = checked.data.as_ref();
        if stream.len() < 13 {
            return None;
        }

        let packed = stream[10];
        let mut at: usize = 13;
        let gct = if (packed & 0x80) != 0 {
            let entries = 1usize << ((packed & 7) + 1);
            let table_bytes = entries * 3;
            if at + table_bytes > stream.len() {
                return None;
            }
            let table = parse_color_table(&stream[at..at + table_bytes]);
            at += table_bytes;
            table
        } else {
            Vec::new()
        };

        let mut canvas = vec![0u8; width.checked_mul(height)?.checked_mul(4)?];
        let mut saved_prev: Option<Vec<u8>> = None;
        let mut prev_disposal: u8 = 0;
        let mut prev_rect: (usize, usize, usize, usize) = (0, 0, 0, 0);

        let mut frames = Vec::new();
        let mut delays_ms = Vec::new();
        let mut pending_ms: u32 = 0;
        let mut gce = GceState::default();
        let mut frame_idx: usize = 0;

        while at < stream.len() && frame_idx < count {
            if is_cancelled(opts.cancel) {
                return None;
            }

            let block = stream[at];
            if block == 0x3B {
                break;
            }
            if block == 0x21 {
                if at + 2 > stream.len() {
                    break;
                }
                let label = stream[at + 1];
                if label == 0xF9 && at + 7 < stream.len() && stream[at + 2] == 4 {
                    let gce_packed = stream[at + 3];
                    let delay_cs = u16::from_le_bytes([stream[at + 4], stream[at + 5]]);
                    gce = GceState {
                        disposal: (gce_packed >> 2) & 0x07,
                        has_transparent: (gce_packed & 0x01) != 0,
                        transparent_index: stream[at + 6],
                        delay_ms: Self::delay_ms(delay_cs as u32 * 10),
                    };
                }
                let Some(next) = skip_sub_blocks(stream, at + 2) else {
                    break;
                };
                at = next;
                continue;
            }
            if block != 0x2C || at + 10 > stream.len() {
                break;
            }

            let left = u16::from_le_bytes([stream[at + 1], stream[at + 2]]) as usize;
            let top = u16::from_le_bytes([stream[at + 3], stream[at + 4]]) as usize;
            let w = u16::from_le_bytes([stream[at + 5], stream[at + 6]]) as usize;
            let h = u16::from_le_bytes([stream[at + 7], stream[at + 8]]) as usize;
            let local = stream[at + 9];
            let interlaced = (local & 0x40) != 0;
            at += 10;

            let lct = if (local & 0x80) != 0 {
                let entries = 1usize << ((local & 7) + 1);
                let table_bytes = entries * 3;
                if at + table_bytes > stream.len() {
                    break;
                }
                let table = parse_color_table(&stream[at..at + table_bytes]);
                at += table_bytes;
                Some(table)
            } else {
                None
            };

            if at >= stream.len() {
                break;
            }
            let code_size = stream[at];
            if !(1..=11).contains(&code_size) {
                break;
            }
            at += 1;

            let expected_pixels = w.checked_mul(h)?;
            let mut indices = vec![0u8; expected_pixels];
            let mut written = 0usize;
            let mut lzw = Configuration::new(BitOrder::Lsb, code_size)
                .with_yield_on_full_buffer(true)
                .build();
            let mut lzw_done = false;
            let mut lzw_err = false;

            while at < stream.len() {
                let block_len = stream[at] as usize;
                at += 1;
                if block_len == 0 {
                    break;
                }
                if at + block_len > stream.len() {
                    lzw_err = true;
                    break;
                }
                let mut chunk = &stream[at..at + block_len];
                at += block_len;

                while written < expected_pixels && !lzw_done && !lzw_err {
                    let res = lzw.decode_bytes(chunk, &mut indices[written..]);
                    written += res.consumed_out;
                    chunk = &chunk[res.consumed_in..];
                    match res.status {
                        Ok(LzwStatus::Ok) => {}
                        Ok(LzwStatus::Done) => {
                            lzw_done = true;
                        }
                        Ok(LzwStatus::NoProgress) => {
                            if res.consumed_in == 0 && res.consumed_out == 0 {
                                break;
                            }
                        }
                        Err(_) => {
                            lzw_err = true;
                        }
                    }
                }
            }

            if lzw_err {
                break;
            }

            if frame_idx > 0 {
                match prev_disposal {
                    2 => {
                        let (pl, pt, pw, ph) = prev_rect;
                        clear_rect(&mut canvas, width, height, pl, pt, pw, ph);
                    }
                    3 => {
                        if let Some(ref prev) = saved_prev {
                            canvas.copy_from_slice(prev);
                        }
                    }
                    _ => {}
                }
            }

            if gce.disposal == 3 {
                match saved_prev.as_mut() {
                    Some(buf) => buf.copy_from_slice(&canvas),
                    None => saved_prev = Some(canvas.clone()),
                }
            } else {
                saved_prev = None;
            }

            let palette = lct.as_deref().unwrap_or(&gct);
            blit_frame(
                &mut canvas,
                width,
                height,
                left,
                top,
                w,
                h,
                interlaced,
                &indices[..written],
                palette,
                gce,
                opts.format,
            );

            prev_disposal = gce.disposal;
            prev_rect = (left, top, w, h);
            let frame_delay = gce.delay_ms;
            gce = GceState::default();

            pending_ms = pending_ms.saturating_add(frame_delay);
            if frame_idx.is_multiple_of(step) || frame_idx == count - 1 {
                let pixels = if out_w as usize == width && out_h as usize == height {
                    canvas.clone()
                } else {
                    Self::shrink(&canvas, width, height, out_w as usize, out_h as usize)
                };
                frames.push(GifFrame {
                    width: out_w,
                    height: out_h,
                    pixels,
                });
                delays_ms.push(pending_ms);
                pending_ms = 0;
            }

            frame_idx += 1;
        }

        if is_cancelled(opts.cancel) || frames.is_empty() {
            return None;
        }

        if frames.len() > 1
            && pending_ms > 0
            && let Some(last) = delays_ms.last_mut()
        {
            *last = last.saturating_add(pending_ms);
        }

        let total_duration_ms: u64 = delays_ms.iter().map(|&d| d as u64).sum();
        let bytes: usize = frames.iter().map(|f| f.pixels.len()).sum();

        Some(GifAnimation {
            width: out_w,
            height: out_h,
            format: opts.format,
            frames,
            delays_ms,
            total_duration_ms,
            bytes,
        })
    }

    /// Premultiplied box-average downscaler matching `GifDecoder.Shrink` in `Holm.App/Gifs.cs`.
    pub(crate) fn shrink(
        canvas: &[u8],
        width: usize,
        height: usize,
        out_w: usize,
        out_h: usize,
    ) -> Vec<u8> {
        let mut result = vec![0u8; out_w * out_h * 4];
        for oy in 0..out_h {
            let y0 = oy * height / out_h;
            let y1 = ((oy + 1) * height / out_h).max(y0 + 1).min(height);
            for ox in 0..out_w {
                let x0 = ox * width / out_w;
                let x1 = ((ox + 1) * width / out_w).max(x0 + 1).min(width);
                let mut sum = [0u32; 4];
                for y in y0..y1 {
                    let row_start = (y * width + x0) * 4;
                    let row_end = (y * width + x1) * 4;
                    for px in canvas[row_start..row_end].as_chunks::<4>().0 {
                        sum[0] += px[0] as u32;
                        sum[1] += px[1] as u32;
                        sum[2] += px[2] as u32;
                        sum[3] += px[3] as u32;
                    }
                }
                let n = ((y1 - y0) * (x1 - x0)) as u32;
                let o = (oy * out_w + ox) * 4;
                for c in 0..4 {
                    result[o + c] = ((sum[c] + n / 2) / n) as u8;
                }
            }
        }
        result
    }
}

fn is_cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|c| c.load(Ordering::Relaxed))
}

fn parse_color_table(raw: &[u8]) -> Vec<[u8; 3]> {
    raw.as_chunks::<3>().0.to_vec()
}

fn skip_sub_blocks(data: &[u8], mut at: usize) -> Option<usize> {
    loop {
        if at >= data.len() {
            return None;
        }
        let size = data[at] as usize;
        at = at.checked_add(1 + size)?;
        if size == 0 {
            return Some(at);
        }
    }
}

fn clear_rect(
    canvas: &mut [u8],
    canvas_w: usize,
    canvas_h: usize,
    left: usize,
    top: usize,
    w: usize,
    h: usize,
) {
    let x_start = left.min(canvas_w);
    let x_end = left.saturating_add(w).min(canvas_w);
    let y_start = top.min(canvas_h);
    let y_end = top.saturating_add(h).min(canvas_h);
    for y in y_start..y_end {
        let row_start = (y * canvas_w + x_start) * 4;
        let row_end = (y * canvas_w + x_end) * 4;
        canvas[row_start..row_end].fill(0);
    }
}

fn interlace_row_map(h: usize) -> Vec<usize> {
    let mut map = Vec::with_capacity(h);
    for (start, step) in [(0, 8), (4, 8), (2, 4), (1, 2)] {
        let mut y = start;
        while y < h {
            map.push(y);
            y += step;
        }
    }
    map
}

#[allow(clippy::too_many_arguments)]
fn blit_frame(
    canvas: &mut [u8],
    canvas_w: usize,
    canvas_h: usize,
    left: usize,
    top: usize,
    w: usize,
    h: usize,
    interlaced: bool,
    indices: &[u8],
    palette: &[[u8; 3]],
    gce: GceState,
    format: PixelFormat,
) {
    let row_map = if interlaced {
        Some(interlace_row_map(h))
    } else {
        None
    };

    for (pos, &idx) in indices.iter().enumerate() {
        if gce.has_transparent && idx == gce.transparent_index {
            continue;
        }
        let seq_y = pos / w;
        let px = pos % w;
        if seq_y >= h {
            break;
        }
        let dst_y = match row_map {
            Some(ref map) => map[seq_y],
            None => seq_y,
        };
        let cy = top + dst_y;
        let cx = left + px;
        if cx >= canvas_w || cy >= canvas_h {
            continue;
        }
        let [r, g, b] = palette.get(idx as usize).copied().unwrap_or([0, 0, 0]);
        let off = (cy * canvas_w + cx) * 4;
        match format {
            PixelFormat::Rgba8Premul => {
                canvas[off] = r;
                canvas[off + 1] = g;
                canvas[off + 2] = b;
                canvas[off + 3] = 255;
            }
            PixelFormat::Bgra8Premul => {
                canvas[off] = b;
                canvas[off + 1] = g;
                canvas[off + 2] = r;
                canvas[off + 3] = 255;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use weezl::{BitOrder, encode::Encoder};

    use super::{DecodeOptions, GifDecoder, PixelFormat};

    fn lzw_encode(min_code_size: u8, pixels: &[u8]) -> Vec<u8> {
        let compressed = Encoder::new(BitOrder::Lsb, min_code_size)
            .encode(pixels)
            .unwrap();
        let mut out = vec![min_code_size];
        for chunk in compressed.chunks(255) {
            out.push(chunk.len() as u8);
            out.extend_from_slice(chunk);
        }
        out.push(0x00);
        out
    }

    type FrameSpec<'a> = (u16, u16, u16, u16, u8, u16, Option<u8>, bool, &'a [u8]);

    fn build_gif_from_frames(
        width: u16,
        height: u16,
        palette: &[[u8; 3]],
        frames: &[FrameSpec<'_>],
    ) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"GIF89a");
        out.extend_from_slice(&width.to_le_bytes());
        out.extend_from_slice(&height.to_le_bytes());
        // GCT of 4 colors (packed = 0x81)
        assert!(palette.len() <= 4);
        out.extend_from_slice(&[0x81, 0x00, 0x00]);
        for i in 0..4 {
            let rgb = palette.get(i).copied().unwrap_or([0, 0, 0]);
            out.extend_from_slice(&rgb);
        }

        for &(left, top, w, h, disposal, delay_cs, transparent, interlaced, pixels) in frames {
            let mut gce_packed = (disposal & 0x07) << 2;
            let t_idx = match transparent {
                Some(idx) => {
                    gce_packed |= 0x01;
                    idx
                }
                None => 0,
            };
            out.extend_from_slice(&[0x21, 0xF9, 0x04, gce_packed]);
            out.extend_from_slice(&delay_cs.to_le_bytes());
            out.extend_from_slice(&[t_idx, 0x00]);

            out.push(0x2C);
            out.extend_from_slice(&left.to_le_bytes());
            out.extend_from_slice(&top.to_le_bytes());
            out.extend_from_slice(&w.to_le_bytes());
            out.extend_from_slice(&h.to_le_bytes());
            out.push(if interlaced { 0x40 } else { 0x00 });
            out.extend_from_slice(&lzw_encode(2, pixels));
        }

        out.push(0x3B);
        out
    }

    #[test]
    fn delay_ms_and_step_match_csharp() {
        assert_eq!(GifDecoder::delay_ms(0), 100);
        assert_eq!(GifDecoder::delay_ms(10), 100);
        assert_eq!(GifDecoder::delay_ms(11), 11);
        assert_eq!(GifDecoder::delay_ms(50), 50);

        assert_eq!(GifDecoder::step(10, 120), 1);
        assert_eq!(GifDecoder::step(120, 120), 1);
        assert_eq!(GifDecoder::step(121, 120), 2);
        assert_eq!(GifDecoder::step(1000, 120), 9);
    }

    #[test]
    fn disposal_2_and_disposal_3_restore_canvas_accurately() {
        let palette = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [0, 0, 0]];
        let red_4x4 = [0u8; 16];
        let green_2x2 = [1u8; 4];
        let blue_1x1 = [2u8; 1];

        // Disposal 2: frame 0 fills 4x4 red (disp 1), frame 1 fills (1,1,2,2) green (disp 2),
        // frame 2 fills (0,0,1,1) blue (disp 1) -> center (1,1,2,2) becomes transparent [0,0,0,0].
        let gif_d2 = build_gif_from_frames(
            4,
            4,
            &palette,
            &[
                (0, 0, 4, 4, 1, 5, None, false, &red_4x4),
                (1, 1, 2, 2, 2, 5, None, false, &green_2x2),
                (0, 0, 1, 1, 1, 5, None, false, &blue_1x1),
            ],
        );
        let anim_d2 = GifDecoder::decode(&gif_d2, 320, 120).unwrap();
        assert_eq!(anim_d2.frames.len(), 3);
        let f2 = &anim_d2.frames[2].pixels;
        // (0,0) is blue
        assert_eq!(&f2[0..4], &[0, 0, 255, 255]);
        // (1,0) is still red
        assert_eq!(&f2[4..8], &[255, 0, 0, 255]);
        // (1,1) was cleared to transparent
        assert_eq!(&f2[(4 + 1) * 4..(4 + 1) * 4 + 4], &[0, 0, 0, 0]);

        // Disposal 3: frame 1 uses disposal 3 -> frame 2 sees red at (1,1), not green!
        let gif_d3 = build_gif_from_frames(
            4,
            4,
            &palette,
            &[
                (0, 0, 4, 4, 1, 5, None, false, &red_4x4),
                (1, 1, 2, 2, 3, 5, None, false, &green_2x2),
                (0, 0, 1, 1, 1, 5, None, false, &blue_1x1),
            ],
        );
        let anim_d3 = GifDecoder::decode(&gif_d3, 320, 120).unwrap();
        let f2_d3 = &anim_d3.frames[2].pixels;
        assert_eq!(&f2_d3[0..4], &[0, 0, 255, 255]);
        assert_eq!(&f2_d3[(4 + 1) * 4..(4 + 1) * 4 + 4], &[255, 0, 0, 255]);

        // Consecutive disposal 3 frames restore cleanly to frame 0
        let gif_d3_consec = build_gif_from_frames(
            4,
            4,
            &palette,
            &[
                (0, 0, 4, 4, 1, 5, None, false, &red_4x4),
                (1, 1, 2, 2, 3, 5, None, false, &green_2x2),
                (0, 0, 1, 1, 3, 5, None, false, &blue_1x1),
                (3, 3, 1, 1, 1, 5, None, false, &blue_1x1),
            ],
        );
        let anim_d3c = GifDecoder::decode(&gif_d3_consec, 320, 120).unwrap();
        let f3 = &anim_d3c.frames[3].pixels;
        assert_eq!(&f3[0..4], &[255, 0, 0, 255]); // (0,0) restored from frame 0
        assert_eq!(&f3[(4 + 1) * 4..(4 + 1) * 4 + 4], &[255, 0, 0, 255]);
        assert_eq!(&f3[(3 * 4 + 3) * 4..(3 * 4 + 3) * 4 + 4], &[0, 0, 255, 255]);
    }

    #[test]
    fn transparent_pixels_and_interlacing_and_bgra_format_work() {
        let palette = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0]];
        // 2x9 interlaced frame:
        // pass 0 (0, 8): rows 0, 8 -> color 0
        // pass 1 (4): row 4 -> color 1
        // pass 2 (2, 6): rows 2, 6 -> color 2
        // pass 3 (1, 3, 5, 7): rows 1, 3, 5, 7 -> color 3
        let mut interlace_pixels = Vec::new();
        interlace_pixels.extend_from_slice(&[0, 0, 0, 0]); // rows 0, 8
        interlace_pixels.extend_from_slice(&[1, 1]); // row 4
        interlace_pixels.extend_from_slice(&[2, 2, 2, 2]); // rows 2, 6
        interlace_pixels.extend_from_slice(&[3, 3, 3, 3, 3, 3, 3, 3]); // rows 1, 3, 5, 7

        let gif = build_gif_from_frames(
            2,
            9,
            &palette,
            &[(0, 0, 2, 9, 1, 5, None, true, &interlace_pixels)],
        );
        let rgba = GifDecoder::decode(&gif, 320, 120).unwrap();
        let px = &rgba.frames[0].pixels;
        let expected_row_colors = [0, 3, 2, 3, 1, 3, 2, 3, 0];
        for (row, &c_idx) in expected_row_colors.iter().enumerate() {
            let rgb = palette[c_idx];
            assert_eq!(
                &px[row * 8..row * 8 + 4],
                &[rgb[0], rgb[1], rgb[2], 255],
                "row={row}"
            );
        }

        // BGRA format check
        let bgra = GifDecoder::decode_with_options(
            &gif,
            DecodeOptions {
                max_side: 320,
                max_frames: 120,
                format: PixelFormat::Bgra8Premul,
                cancel: None,
            },
        )
        .unwrap();
        assert_eq!(&bgra.frames[0].pixels[0..4], &[0, 0, 255, 255]); // red as BGRA

        // Transparent pixel preserves frame 0 color
        let gif_t = build_gif_from_frames(
            2,
            1,
            &palette,
            &[
                (0, 0, 2, 1, 1, 5, None, false, &[0, 0]),
                (0, 0, 2, 1, 1, 5, Some(1), false, &[1, 2]),
            ],
        );
        let anim_t = GifDecoder::decode(&gif_t, 320, 120).unwrap();
        assert_eq!(
            &anim_t.frames[1].pixels,
            &[255, 0, 0, 255, 0, 0, 255, 255]
        );
    }

    #[test]
    fn shrink_premultiplied_rounding_and_cancellation() {
        // 2x2 block: 1 opaque (200, 100, 50, 255) + 3 transparent (0, 0, 0, 0)
        // Average = (sum + 2) / 4 -> (50, 25, 13, 64)
        let canvas = vec![
            200, 100, 50, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        let shrunk = GifDecoder::shrink(&canvas, 2, 2, 1, 1);
        assert_eq!(shrunk, vec![50, 25, 13, 64]);

        let palette = [[255, 0, 0], [0, 255, 0]];
        let gif = build_gif_from_frames(
            1,
            1,
            &palette,
            &[(0, 0, 1, 1, 1, 5, None, false, &[0])],
        );
        let cancel = AtomicBool::new(true);
        assert!(
            GifDecoder::decode_with_options(
                &gif,
                DecodeOptions {
                    cancel: Some(&cancel),
                    ..Default::default()
                }
            )
            .is_none()
        );
    }

    #[test]
    fn lzw_bomb_and_corrupt_streams_never_oom_or_panic() {
        let palette = [[255, 0, 0], [0, 255, 0]];
        // Frame claims 2x2 (4 pixels), but LZW encodes 100_000 pixels!
        let huge = vec![1u8; 100_000];
        let bomb = build_gif_from_frames(
            2,
            2,
            &palette,
            &[(0, 0, 2, 2, 1, 5, None, false, &huge)],
        );
        let anim = GifDecoder::decode(&bomb, 320, 120).unwrap();
        assert_eq!(anim.frames.len(), 1);
        assert_eq!(anim.frames[0].pixels.len(), 16);
        assert_eq!(&anim.frames[0].pixels[0..4], &[0, 255, 0, 255]);

        // Frame 0 with invalid LZW code -> None
        let bad_frame0 = vec![
            b'G', b'I', b'F', b'8', b'9', b'a', 1, 0, 1, 0, 0x80, 0, 0, 0, 0, 0, 255, 255, 255,
            0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 0x02, 0x02, 0xFF, 0xFF, 0x00, 0x3B,
        ];
        assert!(GifDecoder::decode(&bad_frame0, 320, 120).is_none());

        // Frame 0 valid, Frame 1 invalid LZW code -> keeps Frame 0 cleanly
        let mut frame0_ok_frame1_bad = build_gif_from_frames(
            1,
            1,
            &palette,
            &[(0, 0, 1, 1, 1, 5, None, false, &[0])],
        );
        frame0_ok_frame1_bad.pop(); // remove 0x3B
        frame0_ok_frame1_bad.extend_from_slice(&[
            0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 0x02, 0x02, 0xFF, 0xFF, 0x00, 0x3B,
        ]);
        let recovered = GifDecoder::decode(&frame0_ok_frame1_bad, 320, 120).unwrap();
        assert_eq!(recovered.frames.len(), 1);
    }
}
