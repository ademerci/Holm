/// Pixel math behind a cover's backdrop and accent colour, operating on plain BGRA bytes.
pub struct CoverMath;

impl CoverMath {
    /// Width and height of the blurred cover backdrop.
    pub const BACKDROP_SIZE: usize = 24;

    /// Turns a 24x24 BGRA copy of the cover, in place, into a heavily blurred, slightly more
    /// saturated one, returning average luminance in `0.0..=1.0`.
    pub fn backdrop(px: &mut [u8]) -> f64 {
        const N: usize = CoverMath::BACKDROP_SIZE;
        assert!(
            px.len() >= N * N * 4,
            "CoverMath::backdrop expects at least {} bytes (24x24 BGRA)",
            N * N * 4
        );

        let mut planes = [vec![0.0_f64; N * N], vec![0.0_f64; N * N], vec![0.0_f64; N * N]];
        for (c, plane) in planes.iter_mut().enumerate() {
            for (i, val) in plane.iter_mut().enumerate() {
                *val = px[i * 4 + c] as f64 / 255.0;
            }
        }

        for _pass in 0..3 {
            for plane in &mut planes {
                Self::box_blur(plane, N, true, 2);
                Self::box_blur(plane, N, false, 2);
            }
        }

        let mut luminance = 0.0_f64;
        for i in 0..(N * N) {
            let b = planes[0][i];
            let g = planes[1][i];
            let r = planes[2][i];
            let gray = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            luminance += gray;
            px[i * 4] = Self::to_byte(gray + (b - gray) * 1.35);
            px[i * 4 + 1] = Self::to_byte(gray + (g - gray) * 1.35);
            px[i * 4 + 2] = Self::to_byte(gray + (r - gray) * 1.35);
            px[i * 4 + 3] = 255;
        }
        luminance / (N * N) as f64
    }

    /// How much black goes over a backdrop of `luminance` so white text stays readable.
    pub fn shade_for(luminance: f64) -> f64 {
        (1.0 - 0.22 / luminance.max(0.01)).clamp(0.25, 0.8)
    }

    #[inline]
    fn to_byte(v: f64) -> u8 {
        (v.clamp(0.0, 1.0) * 255.0).round_ties_even() as u8
    }

    fn box_blur(plane: &mut [f64], n: usize, horizontal: bool, radius: isize) {
        let mut line = vec![0.0_f64; n];
        let denom = (2 * radius + 1) as f64;
        for a in 0..n {
            for (b, slot) in line.iter_mut().enumerate() {
                let idx = if horizontal { a * n + b } else { b * n + a };
                *slot = plane[idx];
            }
            for b in 0..n {
                let mut sum = 0.0_f64;
                for k in -radius..=radius {
                    let clamped = (b as isize + k).clamp(0, n as isize - 1) as usize;
                    sum += line[clamped];
                }
                let idx = if horizontal { a * n + b } else { b * n + a };
                plane[idx] = sum / denom;
            }
        }
    }

    /// Computes a bright, saturated accent `(R, G, B)` from a small BGRA copy of the cover.
    /// Falls back to `(235, 235, 240)` when empty or saturation `< 0.18`.
    pub fn accent(px: &[u8]) -> (u8, u8, u8) {
        if px.len() < 4 {
            return (235, 235, 240);
        }

        let mut r = 0.0_f64;
        let mut g = 0.0_f64;
        let mut b = 0.0_f64;
        let mut total = 0.0_f64;

        for chunk in px.as_chunks::<4>().0 {
            let b_px = chunk[0] as f64;
            let g_px = chunk[1] as f64;
            let r_px = chunk[2] as f64;
            let max = r_px.max(g_px.max(b_px));
            let min = r_px.min(g_px.min(b_px));
            let sat = if max <= 0.0 { 0.0 } else { (max - min) / max };
            let weight = 0.02 + sat * sat * (max / 255.0);
            r += r_px * weight;
            g += g_px * weight;
            b += b_px * weight;
            total += weight;
        }

        r /= total;
        g /= total;
        b /= total;

        let vmax = r.max(g.max(b));
        let vmin = r.min(g.min(b));
        let s = if vmax <= 0.0 {
            0.0
        } else {
            (vmax - vmin) / vmax
        };
        if s < 0.18 {
            return (235, 235, 240);
        }

        let mut hue = if vmax == vmin {
            0.0
        } else if vmax == r {
            60.0 * (((g - b) / (vmax - vmin)) % 6.0)
        } else if vmax == g {
            60.0 * ((b - r) / (vmax - vmin) + 2.0)
        } else {
            60.0 * ((r - g) / (vmax - vmin) + 4.0)
        };
        if hue < 0.0 {
            hue += 360.0;
        }

        Self::from_hsv(hue, (s * 1.15).min(0.8), 1.0)
    }

    fn from_hsv(h: f64, s: f64, v: f64) -> (u8, u8, u8) {
        let c = v * s;
        let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
        let m = v - c;
        let (r, g, b) = if h < 60.0 {
            (c, x, 0.0)
        } else if h < 120.0 {
            (x, c, 0.0)
        } else if h < 180.0 {
            (0.0, c, x)
        } else if h < 240.0 {
            (0.0, x, c)
        } else if h < 300.0 {
            (x, 0.0, c)
        } else {
            (c, 0.0, x)
        };
        (
            ((r + m) * 255.0) as u8,
            ((g + m) * 255.0) as u8,
            ((b + m) * 255.0) as u8,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backdrop_uniform_gray_stays_gray_and_opaque() {
        let mut px = [0u8; 24 * 24 * 4];
        for chunk in px.as_chunks_mut::<4>().0 {
            chunk[0] = 128; // B
            chunk[1] = 128; // G
            chunk[2] = 128; // R
            chunk[3] = 42; // A (overwritten to 255)
        }
        let lum = CoverMath::backdrop(&mut px);
        assert!((lum - 128.0 / 255.0).abs() < 1e-6);
        for chunk in px.as_chunks::<4>().0 {
            assert_eq!(chunk, &[128, 128, 128, 255]);
        }
    }

    #[test]
    fn backdrop_blurs_and_boosts_saturation() {
        let mut px = [0u8; 24 * 24 * 4];
        // Left half vivid red (BGRA: 0, 0, 220, 255), right half dark (20, 20, 20, 255)
        for y in 0..24 {
            for x in 0..24 {
                let i = (y * 24 + x) * 4;
                if x < 12 {
                    px[i] = 20;
                    px[i + 1] = 20;
                    px[i + 2] = 200;
                    px[i + 3] = 255;
                } else {
                    px[i] = 20;
                    px[i + 1] = 20;
                    px[i + 2] = 20;
                    px[i + 3] = 255;
                }
            }
        }
        let lum = CoverMath::backdrop(&mut px);
        assert!(lum > 0.05 && lum < 0.5);
        // Boundary pixel (x=12) should now have blended red > 20 due to blur
        let mid = (12 * 24 + 12) * 4;
        assert!(px[mid + 2] > 40, "expected blurred R > 40, got {}", px[mid + 2]);
        assert_eq!(px[mid + 3], 255);
    }

    #[test]
    fn shade_for_clamps_correctly() {
        assert_eq!(CoverMath::shade_for(0.0), 0.25);
        assert_eq!(CoverMath::shade_for(0.01), 0.25);
        assert!((CoverMath::shade_for(0.44) - 0.5).abs() < 1e-12);
        assert_eq!(CoverMath::shade_for(1.0), 0.78);
        assert!((CoverMath::shade_for(2.0) - 0.8).abs() < 1e-12); // clamped at 0.8? Wait: 1 - 0.22/2 = 0.89 -> 0.8
    }

    #[test]
    fn accent_handles_desaturated_and_saturated_colors() {
        // Desaturated gray -> fallback (235, 235, 240)
        let gray_px = [120u8, 120, 120, 255].repeat(16);
        assert_eq!(CoverMath::accent(&gray_px), (235, 235, 240));
        assert_eq!(CoverMath::accent(&[]), (235, 235, 240));

        // Pure blue BGRA = (255, 0, 0, 255) -> hue=240, sat=min(1*1.15, 0.8)=0.8, val=1.0
        // IEEE-754: m = 1.0 - 0.8 = 0.19999999999999996, (m * 255.0) as u8 == 50 (truncating cast)
        let blue_px = [255u8, 0, 0, 255].repeat(4);
        assert_eq!(CoverMath::accent(&blue_px), (50, 50, 255));

        // Pure red BGRA = (0, 0, 255, 255) -> (255, 50, 50)
        let red_px = [0u8, 0, 255, 255].repeat(4);
        assert_eq!(CoverMath::accent(&red_px), (255, 50, 50));
    }
}
