// Textured quad & A8 glyph atlas shader with optional SDF rounded-rect clip
// and repeating pattern tile support.

struct ViewportUniform {
    viewport_size: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0)
var<uniform> u_view: ViewportUniform;

@group(1) @binding(0)
var t_rgba: texture_2d<f32>;
@group(1) @binding(1)
var s_sampler: sampler;
@group(1) @binding(2)
var t_alpha: texture_2d<f32>;

struct QuadInstance {
    @location(0) dst_rect: vec4<f32>,       // x, y, w, h
    @location(1) uv_rect: vec4<f32>,        // u0, v0, u1, v1
    @location(2) radii: vec4<f32>,          // tl, tr, br, bl
    @location(3) tint: vec4<f32>,           // straight RGBA
    @location(4) transform_row0: vec4<f32>, // a, c, tx, mode (0=rgba, 1=r8_glyph, 2=pattern)
    @location(5) transform_row1: vec4<f32>, // b, d, ty, opacity
    @location(6) pattern_size: vec4<f32>,   // tile_w, tile_h, 0, 0
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) local_pos: vec2<f32>,
    @location(2) size: vec2<f32>,
    @location(3) radii: vec4<f32>,
    @location(4) tint: vec4<f32>,
    @location(5) quad_meta: vec2<f32>,    // x=mode, y=opacity
    @location(6) pattern_size: vec2<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vid: u32,
    inst: QuadInstance,
) -> VsOut {
    let corner_idx = vid % 4u;
    let ux = select(0.0, 1.0, corner_idx == 1u || corner_idx == 3u);
    let uy = select(0.0, 1.0, corner_idx >= 2u);

    let lx = ux * inst.dst_rect.z;
    let ly = uy * inst.dst_rect.w;
    let px = inst.dst_rect.x + lx;
    let py = inst.dst_rect.y + ly;

    let wx = inst.transform_row0.x * px + inst.transform_row0.y * py + inst.transform_row0.z;
    let wy = inst.transform_row1.x * px + inst.transform_row1.y * py + inst.transform_row1.z;

    let ndc_x = (wx / u_view.viewport_size.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (wy / u_view.viewport_size.y) * 2.0;

    var out: VsOut;
    out.clip_pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.uv = vec2<f32>(
        mix(inst.uv_rect.x, inst.uv_rect.z, ux),
        mix(inst.uv_rect.y, inst.uv_rect.w, uy)
    );
    out.local_pos = vec2<f32>(lx, ly);
    out.size = inst.dst_rect.zw;
    out.radii = inst.radii;
    out.tint = inst.tint;
    out.quad_meta = vec2<f32>(inst.transform_row0.w, inst.transform_row1.w);
    out.pattern_size = inst.pattern_size.xy;
    return out;
}

fn sd_rounded_box(p: vec2<f32>, b: vec2<f32>, r_tl_tr_br_bl: vec4<f32>) -> f32 {
    let r_right = select(r_tl_tr_br_bl.y, r_tl_tr_br_bl.z, p.y > 0.0);
    let r_left = select(r_tl_tr_br_bl.x, r_tl_tr_br_bl.w, p.y > 0.0);
    let r = select(r_left, r_right, p.x > 0.0);
    let clamped_r = clamp(r, 0.0, min(b.x, b.y));
    let q = abs(p) - b + vec2<f32>(clamped_r, clamped_r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0, 0.0))) - clamped_r;
}

@fragment
fn fs_main(v: VsOut) -> @location(0) vec4<f32> {
    let mode = u32(v.quad_meta.x + 0.5);
    let opacity = v.quad_meta.y;

    var clip_cov = 1.0;
    let has_radii = (v.radii.x + v.radii.y + v.radii.z + v.radii.w) > 0.0;
    if has_radii {
        let half_s = max(v.size * 0.5, vec2<f32>(0.0, 0.0));
        let d = sd_rounded_box(v.local_pos - half_s, half_s, v.radii);
        let aa = max(fwidth(d), 0.75);
        clip_cov = clamp(0.5 - d / aa, 0.0, 1.0);
    }

    if mode == 1u {
        let cov = textureSample(t_alpha, s_sampler, v.uv).r;
        let a = v.tint.a * cov * clip_cov * opacity;
        return vec4<f32>(v.tint.rgb * a, a);
    } else if mode == 2u {
        let tile_uv = fract(v.local_pos / max(v.pattern_size, vec2<f32>(1.0, 1.0)));
        let texel = textureSample(t_rgba, s_sampler, tile_uv);
        let tinted = vec4<f32>(texel.rgb * v.tint.rgb * v.tint.a, texel.a * v.tint.a);
        return tinted * (clip_cov * opacity);
    } else {
        let texel = textureSample(t_rgba, s_sampler, v.uv);
        let tinted = vec4<f32>(texel.rgb * v.tint.rgb * v.tint.a, texel.a * v.tint.a);
        return tinted * (clip_cov * opacity);
    }
}
