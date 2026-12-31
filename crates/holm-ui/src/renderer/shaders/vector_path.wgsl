// Pre-tessellated AA vector path pipeline (lyon_tessellation) supporting solid
// and multi-stop gradient fills/strokes and NotchOutline clips.

struct ViewportUniform {
    viewport_size: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0)
var<uniform> u_view: ViewportUniform;

struct PathUniform {
    transform_row0: vec4<f32>, // a, c, tx, opacity
    transform_row1: vec4<f32>, // b, d, ty, 0
    bounds: vec4<f32>,         // x, y, w, h
    brush_meta: vec4<u32>,     // kind (0=solid,1=lin,2=rad,3=conic), stop_count, 0, 0
    grad_p0_p1: vec4<f32>,
    stop_colors: array<vec4<f32>, 6>,
    stop_offsets_0_3: vec4<f32>,
    stop_offsets_4_5: vec4<f32>,
};

@group(1) @binding(0)
var<uniform> u_path: PathUniform;

struct VertexIn {
    @location(0) pos: vec2<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_pos: vec2<f32>,
};

@vertex
fn vs_main(vin: VertexIn) -> VsOut {
    let wx = u_path.transform_row0.x * vin.pos.x + u_path.transform_row0.y * vin.pos.y + u_path.transform_row0.z;
    let wy = u_path.transform_row1.x * vin.pos.x + u_path.transform_row1.y * vin.pos.y + u_path.transform_row1.z;

    let ndc_x = (wx / u_view.viewport_size.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (wy / u_view.viewport_size.y) * 2.0;

    var out: VsOut;
    out.clip_pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.local_pos = vin.pos;
    return out;
}

fn sample_stops(t_raw: f32) -> vec4<f32> {
    let count = clamp(u_path.brush_meta.y, 1u, 6u);
    let t = clamp(t_raw, 0.0, 1.0);
    var offsets = array<f32, 6>(
        u_path.stop_offsets_0_3.x, u_path.stop_offsets_0_3.y, u_path.stop_offsets_0_3.z,
        u_path.stop_offsets_0_3.w, u_path.stop_offsets_4_5.x, u_path.stop_offsets_4_5.y
    );
    if t <= offsets[0] || count == 1u {
        return u_path.stop_colors[0];
    }
    for (var i = 1u; i < 6u; i = i + 1u) {
        if i >= count {
            break;
        }
        if t <= offsets[i] {
            let span = max(offsets[i] - offsets[i - 1u], 1e-5);
            let f = clamp((t - offsets[i - 1u]) / span, 0.0, 1.0);
            return mix(u_path.stop_colors[i - 1u], u_path.stop_colors[i], f);
        }
    }
    return u_path.stop_colors[count - 1u];
}

fn eval_radial_gradient(uv: vec2<f32>) -> vec4<f32> {
    let center = u_path.grad_p0_p1.xy;
    let rad = max(u_path.grad_p0_p1.zw, vec2<f32>(1e-4, 1e-4));
    let origin = u_path.stop_offsets_4_5.zw;
    let q = (uv - center) / rad;
    let f = (origin - center) / rad;
    if dot(f, f) < 1e-8 {
        return sample_stops(length(q));
    }
    let d = q - f;
    let a = 1.0 - dot(f, f);
    let b = dot(d, f);
    let c = dot(d, d);
    if abs(a) <= 1e-5 {
        if b >= -1e-6 {
            return vec4<f32>(0.0, 0.0, 0.0, 0.0);
        }
        return sample_stops(-c / (2.0 * b));
    }
    let disc = b * b + a * c;
    if disc < 0.0 {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    let t = select((b - sqrt(disc)) / a, (b + sqrt(disc)) / a, a > 0.0);
    if a < 0.0 && t <= 0.0 {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    return sample_stops(t);
}

@fragment
fn fs_main(v: VsOut) -> @location(0) vec4<f32> {
    let kind = u_path.brush_meta.x;
    var col = u_path.stop_colors[0];
    if kind != 0u {
        let size = max(u_path.bounds.zw, vec2<f32>(1.0, 1.0));
        let uv = (v.local_pos - u_path.bounds.xy) / size;
        if kind == 1u {
            let p0 = u_path.grad_p0_p1.xy;
            let p1 = u_path.grad_p0_p1.zw;
            let dir = p1 - p0;
            let t = dot(uv - p0, dir) / max(dot(dir, dir), 1e-6);
            col = sample_stops(t);
        } else if kind == 2u {
            col = eval_radial_gradient(uv);
        } else {
            let center = u_path.grad_p0_p1.xy;
            let angle_offset = u_path.grad_p0_p1.z;
            let d = uv - center;
            var deg = degrees(atan2(d.x, -d.y));
            if deg < 0.0 {
                deg = deg + 360.0;
            }
            col = sample_stops(fract((deg - angle_offset) / 360.0));
        }
    }
    let a = col.a * u_path.transform_row0.w;
    return vec4<f32>(col.rgb * a, a);
}
