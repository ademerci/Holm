// 2-pass separable Gaussian blur shader (Neon 10px edge glow & blurred shadows).

struct BlurParams {
    texel_step: vec2<f32>, // (1/w, 0) for horizontal or (0, 1/h) for vertical
    radius: f32,
    opacity: f32,
};

@group(0) @binding(0)
var<uniform> u_blur: BlurParams;

@group(0) @binding(1)
var t_src: texture_2d<f32>;

@group(0) @binding(2)
var s_linear: sampler;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    // Fullscreen triangle
    let x = f32((vid << 1u) & 2u);
    let y = f32(vid & 2u);
    var out: VsOut;
    out.clip_pos = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    out.uv = vec2<f32>(x, y);
    return out;
}

@fragment
fn fs_main(v: VsOut) -> @location(0) vec4<f32> {
    let r = clamp(i32(ceil(u_blur.radius)), 1, 16);
    let sigma = max(u_blur.radius * 0.5, 0.5);
    let two_sigma2 = 2.0 * sigma * sigma;

    var sum = vec4<f32>(0.0, 0.0, 0.0, 0.0);
    var weight_sum = 0.0;
    for (var i = -r; i <= r; i = i + 1) {
        let fi = f32(i);
        let w = exp(-(fi * fi) / two_sigma2);
        let sample_uv = clamp(v.uv + u_blur.texel_step * fi, vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0));
        sum = sum + textureSample(t_src, s_linear, sample_uv) * w;
        weight_sum = weight_sum + w;
    }
    return (sum / max(weight_sum, 1e-5)) * u_blur.opacity;
}
