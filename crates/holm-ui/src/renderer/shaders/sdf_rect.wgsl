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
    @location(5) shadow_color: vec4<f32>,   // straight RGBA
    @location(6) border_color: vec4<f32>,   // straight RGBA
    @location(7) brush_meta: vec4<u32>,     // kind (0=solid,1=lin,2=rad,3=conic), stop_count, stroke_only, spread_u32
    @location(8) grad_p0_p1: vec4<f32>,     // linear: start.xy, end.xy | radial: center.xy, radius.xy | conic: center.xy, angle_deg, 0
    @location(9) stop0_color: vec4<f32>,
    @location(10) stop1_color: vec4<f32>,
    @location(11) stop2_color: vec4<f32>,
    @location(12) stop3_color: vec4<f32>,
    @location(13) stop4_color: vec4<f32>,
    @location(14) stop5_color: vec4<f32>,
    @location(15) stop_offsets_0_3: vec4<f32>,
    @location(16) stop_offsets_4_5: vec4<f32>, // x=off4, y=off5, z=shadow_spread, w=0
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_pos: vec2<f32>,
    @location(1) bounds: vec4<f32>,
    @location(2) radii: vec4<f32>,
    @location(3) border_shadow: vec4<f32>,
    @location(4) shadow_color: vec4<f32>,
    @location(5) border_color: vec4<f32>,
    @location(6) @interpolate(flat) brush_meta: vec4<u32>,
    @location(7) grad_p0_p1: vec4<f32>,
    @location(8) stop0_color: vec4<f32>,
    @location(9) stop1_color: vec4<f32>,
    @location(10) stop2_color: vec4<f32>,
    @location(11) stop3_color: vec4<f32>,
    @location(12) stop4_color: vec4<f32>,
    @location(13) stop5_color: vec4<f32>,
    @location(14) stop_offsets_0_3: vec4<f32>,
    @location(15) stop_offsets_4_5: vec4<f32>,
    @location(16) shape_meta: vec2<f32>, // x=shape_kind, y=opacity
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
    let ux = select(0.0, 1.0, corner_idx == 1u || corner_idx == 2u);
    let uy = select(0.0, 1.0, corner_idx == 2u || corner_idx == 3u);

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
    out.bounds = inst.bounds;
    out.radii = inst.radii;
    out.border_shadow = inst.border_shadow;
    out.shadow_color = inst.shadow_color;
    out.border_color = inst.border_color;
    out.brush_meta = inst.brush_meta;
    out.grad_p0_p1 = inst.grad_p0_p1;
    out.stop0_color = inst.stop0_color;
    out.stop1_color = inst.stop1_color;
    out.stop2_color = inst.stop2_color;
    out.stop3_color = inst.stop3_color;
    out.stop4_color = inst.stop4_color;
    out.stop5_color = inst.stop5_color;
    out.stop_offsets_0_3 = inst.stop_offsets_0_3;
    out.stop_offsets_4_5 = inst.stop_offsets_4_5;
    out.shape_meta = vec2<f32>(inst.transform_row0.w, inst.transform_row1.w);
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
    let count = clamp(v.brush_meta.y, 1u, 6u);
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

fn eval_brush(uv: vec2<f32>, v: VsOut) -> vec4<f32> {
    let kind = v.brush_meta.x;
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
        let center = v.grad_p0_p1.xy;
        let rad = max(v.grad_p0_p1.zw, vec2<f32>(1e-4, 1e-4));
        let d = (uv - center) / rad;
        return sample_stops(length(d), v);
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
    let is_ellipse = v.shape_meta.x > 0.5;
    let opacity = v.shape_meta.y;

    let dist = eval_shape_sdf(p, half_size, v.radii, is_ellipse);
    let aa = max(fwidth(dist), 0.75);

    var out_premul = vec4<f32>(0.0, 0.0, 0.0, 0.0);

    // Shadow pass (behind body)
    if v.shadow_color.a > 0.0 {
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
        let sa = v.shadow_color.a * sh_cov;
        out_premul = vec4<f32>(v.shadow_color.rgb * sa, sa);
    }

    let uv = clamp(v.local_pos / max(size, vec2<f32>(1.0, 1.0)), vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0));
    let fill_col = eval_brush(uv, v);

    let stroke_only = v.brush_meta.z != 0u;
    let border_w = v.border_shadow.x;

    if stroke_only && border_w > 0.0 {
        let half_w = border_w * 0.5;
        let ring_dist = abs(dist + half_w) - half_w;
        let ring_cov = clamp(0.5 - ring_dist / aa, 0.0, 1.0);
        let fa = fill_col.a * ring_cov;
        let fg = vec4<f32>(fill_col.rgb * fa, fa);
        out_premul = fg + out_premul * (1.0 - fg.a);
    } else {
        let fill_cov = clamp(0.5 - dist / aa, 0.0, 1.0);
        let fa = fill_col.a * fill_cov;
        let fill_premul = vec4<f32>(fill_col.rgb * fa, fa);
        out_premul = fill_premul + out_premul * (1.0 - fill_premul.a);

        if border_w > 0.0 && v.border_color.a > 0.0 {
            let inner_cov = clamp(0.5 - (dist + border_w) / aa, 0.0, 1.0);
            let ring_cov = max(fill_cov - inner_cov, 0.0);
            let ba = v.border_color.a * ring_cov;
            let border_premul = vec4<f32>(v.border_color.rgb * ba, ba);
            out_premul = border_premul + out_premul * (1.0 - border_premul.a);
        }
    }

    return out_premul * opacity;
}
