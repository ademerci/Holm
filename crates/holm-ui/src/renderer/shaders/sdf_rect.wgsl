// Instanced SDF rounded rectangle & ellipse pipeline with 6-stop gradients,
// borders, hard/soft Gaussian shadows, and premultiplied non-sRGB RGBA output.

struct ViewportUniform {
    viewport_size: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0)
var<uniform> u_view: ViewportUniform;

struct RectInstance {
    @location(0) bounds: vec4<f32>,         // x, y, w, h
    @location(1) radii: vec4<f32>,          // tl, tr, br, bl
    @location(2) transform_row0: vec4<f32>, // a, c, tx, shape_kind (0=rect, 1=ellipse)
    @location(3) transform_row1: vec4<f32>, // b, d, ty, opacity
    @location(4) border_shadow: vec4<f32>,  // border_width, shadow_blur, shadow_off_x, shadow_off_y
    @location(5) meta_colors: vec4<u32>,    // x=kind|(stop_count<<4)|(stroke_only<<8), y=shadow_rgba, z=border_rgba, w=origin.y bits
    @location(6) grad_p0_p1: vec4<f32>,     // linear: start.xy, end.xy | radial: center.xy, radius.xy | conic: center.xy, angle_deg, 0
    @location(7) stop0_color: vec4<f32>,
    @location(8) stop1_color: vec4<f32>,
    @location(9) stop2_color: vec4<f32>,
    @location(10) stop3_color: vec4<f32>,
    @location(11) stop4_color: vec4<f32>,
    @location(12) stop5_color: vec4<f32>,
    @location(13) stop_offsets_0_3: vec4<f32>,
    @location(14) stop_offsets_4_5: vec4<f32>, // x=off4, y=off5, z=shadow_spread, w=origin.x
};

fn unpack_rgba8(c: u32) -> vec4<f32> {
    return vec4<f32>(
        f32(c & 0xFFu),
        f32((c >> 8u) & 0xFFu),
        f32((c >> 16u) & 0xFFu),
        f32((c >> 24u) & 0xFFu)
    ) / 255.0;
}

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_pos: vec2<f32>,
    @location(1) bounds: vec4<f32>,
    @location(2) radii: vec4<f32>,
    @location(3) border_shadow: vec4<f32>,
    @location(4) @interpolate(flat) meta_colors: vec4<u32>,
    @location(5) grad_p0_p1: vec4<f32>,
    @location(6) stop0_color: vec4<f32>,
    @location(7) stop1_color: vec4<f32>,
    @location(8) stop2_color: vec4<f32>,
    @location(9) stop3_color: vec4<f32>,
    @location(10) stop4_color: vec4<f32>,
    @location(11) stop5_color: vec4<f32>,
    @location(12) stop_offsets_0_3: vec4<f32>,
    @location(13) stop_offsets_4_5: vec4<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vid: u32,
    inst: RectInstance,
) -> VsOut {
    // Expand quad by shadow blur + offset + spread + AA margin
    let margin = max(inst.border_shadow.y * 2.5, 0.0)
        + max(abs(inst.border_shadow.z), abs(inst.border_shadow.w))
        + max(inst.stop_offsets_4_5.z, 0.0)
        + inst.border_shadow.x
        + 2.0;

    let corner_idx = vid % 4u;
    let ux = select(0.0, 1.0, corner_idx == 1u || corner_idx == 3u);
    let uy = select(0.0, 1.0, corner_idx >= 2u);

    let lx = mix(-margin, inst.bounds.z + margin, ux);
    let ly = mix(-margin, inst.bounds.w + margin, uy);
    let px = inst.bounds.x + lx;
    let py = inst.bounds.y + ly;

    let wx = inst.transform_row0.x * px + inst.transform_row0.y * py + inst.transform_row0.z;
    let wy = inst.transform_row1.x * px + inst.transform_row1.y * py + inst.transform_row1.z;

    let ndc_x = (wx / u_view.viewport_size.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (wy / u_view.viewport_size.y) * 2.0;

    var out: VsOut;
    out.clip_pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.local_pos = vec2<f32>(lx, ly);
    let ellipse_bit = select(0u, 1u, inst.transform_row0.w > 0.5) << 9u;
    let op_u16 = u32(round(clamp(inst.transform_row1.w, 0.0, 1.0) * 65535.0));
    out.bounds = inst.bounds;
    out.radii = inst.radii;
    out.border_shadow = inst.border_shadow;
    out.meta_colors = vec4<u32>(
        inst.meta_colors.x | ellipse_bit | (op_u16 << 16u),
        inst.meta_colors.y,
        inst.meta_colors.z,
        inst.meta_colors.w
    );
    out.grad_p0_p1 = inst.grad_p0_p1;
    out.stop0_color = inst.stop0_color;
    out.stop1_color = inst.stop1_color;
    out.stop2_color = inst.stop2_color;
    out.stop3_color = inst.stop3_color;
    out.stop4_color = inst.stop4_color;
    out.stop5_color = inst.stop5_color;
    out.stop_offsets_0_3 = inst.stop_offsets_0_3;
    out.stop_offsets_4_5 = inst.stop_offsets_4_5;
    return out;
}

fn sd_rounded_box(p: vec2<f32>, b: vec2<f32>, r_tl_tr_br_bl: vec4<f32>) -> f32 {
    // Select quadrant corner radius: top-left(0), top-right(1), bottom-right(2), bottom-left(3)
    let r_right = select(r_tl_tr_br_bl.y, r_tl_tr_br_bl.z, p.y > 0.0);
    let r_left = select(r_tl_tr_br_bl.x, r_tl_tr_br_bl.w, p.y > 0.0);
    let r = select(r_left, r_right, p.x > 0.0);
    let clamped_r = clamp(r, 0.0, min(b.x, b.y));
    let q = abs(p) - b + vec2<f32>(clamped_r, clamped_r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0, 0.0))) - clamped_r;
}

fn sd_ellipse_approx(p: vec2<f32>, ab: vec2<f32>) -> f32 {
    let safe_ab = max(ab, vec2<f32>(0.001, 0.001));
    let k0 = length(p / safe_ab);
    let k1 = length(p / (safe_ab * safe_ab));
    return select(k0 * (k0 - 1.0) / max(k1, 1e-5), -min(safe_ab.x, safe_ab.y), k0 < 1e-5);
}

fn eval_shape_sdf(p: vec2<f32>, half_size: vec2<f32>, radii: vec4<f32>, is_ellipse: bool) -> f32 {
    if is_ellipse {
        return sd_ellipse_approx(p, half_size);
    }
    return sd_rounded_box(p, half_size, radii);
}

fn erf_approx(x: f32) -> f32 {
    let s = sign(x);
    let a = abs(x);
    let t = 1.0 + (0.278393 + (0.230389 + (0.000972 + 0.078108 * a) * a) * a) * a;
    let t2 = t * t;
    return s - s / (t2 * t2);
}

fn sample_stops(t_raw: f32, v: VsOut) -> vec4<f32> {
    let count = clamp((v.meta_colors.x >> 4u) & 0xFu, 1u, 6u);
    let t = clamp(t_raw, 0.0, 1.0);

    var colors = array<vec4<f32>, 6>(
        v.stop0_color, v.stop1_color, v.stop2_color,
        v.stop3_color, v.stop4_color, v.stop5_color
    );
    var offsets = array<f32, 6>(
        v.stop_offsets_0_3.x, v.stop_offsets_0_3.y, v.stop_offsets_0_3.z,
        v.stop_offsets_0_3.w, v.stop_offsets_4_5.x, v.stop_offsets_4_5.y
    );

    if t <= offsets[0] || count == 1u {
        return colors[0];
    }
    for (var i = 1u; i < 6u; i = i + 1u) {
        if i >= count {
            break;
        }
        if t <= offsets[i] {
            let span = max(offsets[i] - offsets[i - 1u], 1e-5);
            let f = clamp((t - offsets[i - 1u]) / span, 0.0, 1.0);
            return mix(colors[i - 1u], colors[i], f);
        }
    }
    return colors[count - 1u];
}

fn eval_radial_gradient(uv: vec2<f32>, v: VsOut) -> vec4<f32> {
    let center = v.grad_p0_p1.xy;
    let rad = max(v.grad_p0_p1.zw, vec2<f32>(1e-4, 1e-4));
    let origin = vec2<f32>(v.stop_offsets_4_5.w, bitcast<f32>(v.meta_colors.w));
    let q = (uv - center) / rad;
    let f = (origin - center) / rad;
    if dot(f, f) < 1e-8 {
        return sample_stops(length(q), v);
    }
    let d = q - f;
    let a = 1.0 - dot(f, f);
    let b = dot(d, f);
    let c = dot(d, d);
    if abs(a) <= 1e-5 {
        if b >= -1e-6 {
            return vec4<f32>(0.0, 0.0, 0.0, 0.0);
        }
        return sample_stops(-c / (2.0 * b), v);
    }
    let disc = b * b + a * c;
    if disc < 0.0 {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    let t = select((b - sqrt(disc)) / a, (b + sqrt(disc)) / a, a > 0.0);
    if a < 0.0 && t <= 0.0 {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    return sample_stops(t, v);
}

fn eval_brush(uv: vec2<f32>, v: VsOut) -> vec4<f32> {
    let kind = v.meta_colors.x & 0xFu;
    if kind == 0u {
        return v.stop0_color;
    } else if kind == 1u {
        let p0 = v.grad_p0_p1.xy;
        let p1 = v.grad_p0_p1.zw;
        let dir = p1 - p0;
        let len2 = max(dot(dir, dir), 1e-6);
        let t = dot(uv - p0, dir) / len2;
        return sample_stops(t, v);
    } else if kind == 2u {
        return eval_radial_gradient(uv, v);
    } else {
        // ConicGradient clockwise from top matching Avalonia ConicGradientBrush
        let center = v.grad_p0_p1.xy;
        let angle_offset = v.grad_p0_p1.z;
        let d = uv - center;
        // Clockwise from top (0,-1): atan2(d.x, -d.y) in [0, 2pi)
        var deg = degrees(atan2(d.x, -d.y));
        if deg < 0.0 {
            deg = deg + 360.0;
        }
        let rel = fract((deg - angle_offset) / 360.0);
        return sample_stops(rel, v);
    }
}

@fragment
fn fs_main(v: VsOut) -> @location(0) vec4<f32> {
    let size = max(v.bounds.zw, vec2<f32>(0.0, 0.0));
    let half_size = size * 0.5;
    let p = v.local_pos - half_size;
    let flags = v.meta_colors.x;
    let is_ellipse = ((flags >> 9u) & 1u) != 0u;
    let opacity = f32((v.meta_colors.x >> 16u) & 0xFFFFu) / 65535.0;
    let shadow_color = unpack_rgba8(v.meta_colors.y);
    let border_color = unpack_rgba8(v.meta_colors.z);

    let dist = eval_shape_sdf(p, half_size, v.radii, is_ellipse);
    let aa = max(fwidth(dist), 0.75);

    var out_premul = vec4<f32>(0.0, 0.0, 0.0, 0.0);

    // Shadow pass (behind body)
    if shadow_color.a > 0.0 {
        let sh_p = p - v.border_shadow.zw;
        let sh_half = max(half_size + vec2<f32>(v.stop_offsets_4_5.z, v.stop_offsets_4_5.z), vec2<f32>(0.0, 0.0));
        let sh_dist = eval_shape_sdf(sh_p, sh_half, v.radii, is_ellipse);
        let blur = v.border_shadow.y;
        var sh_cov = 0.0;
        if blur <= 0.05 {
            sh_cov = clamp(0.5 - sh_dist / aa, 0.0, 1.0);
        } else {
            let sigma = blur * 0.5;
            sh_cov = 0.5 * (1.0 - erf_approx(sh_dist / (sigma * 1.41421356)));
        }
        let sa = shadow_color.a * sh_cov;
        out_premul = vec4<f32>(shadow_color.rgb * sa, sa);
    }

    let uv = clamp(v.local_pos / max(size, vec2<f32>(1.0, 1.0)), vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0));
    let fill_col = eval_brush(uv, v);

    let stroke_only = ((flags >> 8u) & 1u) != 0u;
    let border_w = v.border_shadow.x;

    if stroke_only {
        if border_w > 0.0 {
            let half_w = border_w * 0.5;
            let ring_dist = abs(dist) - half_w;
            let ring_cov = clamp(0.5 - ring_dist / aa, 0.0, 1.0);
            let fa = fill_col.a * ring_cov;
            let fg = vec4<f32>(fill_col.rgb * fa, fa);
            out_premul = fg + out_premul * (1.0 - fg.a);
        }
    } else {
        let fill_cov = clamp(0.5 - dist / aa, 0.0, 1.0);
        let fa = fill_col.a * fill_cov;
        let fill_premul = vec4<f32>(fill_col.rgb * fa, fa);
        out_premul = fill_premul + out_premul * (1.0 - fill_premul.a);

        if border_w > 0.0 && border_color.a > 0.0 {
            let inner_cov = clamp(0.5 - (dist + border_w) / aa, 0.0, 1.0);
            let ring_cov = max(fill_cov - inner_cov, 0.0);
            let ba = border_color.a * ring_cov;
            let border_premul = vec4<f32>(border_color.rgb * ba, ba);
            out_premul = border_premul + out_premul * (1.0 - border_premul.a);
        }
    }

    return out_premul * opacity;
}
