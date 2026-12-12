// Post-processing shared by every engine: feedback, bloom, tone mapping.
// Inputs are linear HDR. The final pass encodes sRGB itself and writes an
// `Rgba8Unorm` target holding gamma-encoded values: exactly what the editor
// (egui shows native textures as gamma-encoded) and PNG files expect.

struct Post {
    // exposure multiplier, bloom amount, feedback blend (<= 0.92), fade
    a: vec4<f32>,
    // source texel size (x, y), frame index, seed
    b: vec4<f32>,
    // bloom threshold, vignette, grain amount, -
    c: vec4<f32>,
};

@group(0) @binding(0) var<uniform> P: Post;
@group(0) @binding(1) var tex_a: texture_2d<f32>;
@group(0) @binding(2) var tex_b: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_post(@builtin(vertex_index) i: u32) -> VsOut {
    var p = array<vec2<f32>, 3>(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    var o: VsOut;
    o.pos = vec4(p[i], 0.0, 1.0);
    o.uv = vec2(0.5 * p[i].x + 0.5, 0.5 - 0.5 * p[i].y);
    return o;
}

fn finite_or_zero(c: vec3<f32>) -> vec3<f32> {
    let e = bitcast<vec3<u32>>(c) & vec3(0x7f800000u);
    return select(vec3(0.0), clamp(c, vec3(0.0), vec3(64.0)), all(e != vec3(0x7f800000u)));
}

// acc = mix(scene, previous accumulation, feedback): a convex combination,
// so persistence can never grow luminance; non-finite input is dropped.
@fragment
fn fs_feedback(in: VsOut) -> @location(0) vec4<f32> {
    let scene = finite_or_zero(textureSampleLevel(tex_a, samp, in.uv, 0.0).rgb);
    let prev = finite_or_zero(textureSampleLevel(tex_b, samp, in.uv, 0.0).rgb);
    let fb = clamp(P.a.z, 0.0, 0.92);
    return vec4(mix(scene, prev, fb), 1.0);
}

// Soft-knee bright pass with a 4-tap box downsample.
@fragment
fn fs_bright(in: VsOut) -> @location(0) vec4<f32> {
    let t = P.b.xy;
    var c = vec3(0.0);
    c = c + textureSampleLevel(tex_a, samp, in.uv + vec2(-t.x, -t.y), 0.0).rgb;
    c = c + textureSampleLevel(tex_a, samp, in.uv + vec2(t.x, -t.y), 0.0).rgb;
    c = c + textureSampleLevel(tex_a, samp, in.uv + vec2(-t.x, t.y), 0.0).rgb;
    c = c + textureSampleLevel(tex_a, samp, in.uv + vec2(t.x, t.y), 0.0).rgb;
    c = finite_or_zero(c * 0.25 * P.a.x);
    let l = max(c.r, max(c.g, c.b));
    let th = P.c.x;
    let knee = 0.5 * th;
    let s = clamp(l - th + knee, 0.0, 2.0 * knee);
    let w = max(s * s / (4.0 * knee + 1.0e-4), l - th) / max(l, 1.0e-4);
    return vec4(c * clamp(w, 0.0, 1.0), 1.0);
}

fn blur(uv: vec2<f32>, dir: vec2<f32>) -> vec3<f32> {
    let w = array<f32, 5>(0.227027, 0.1945946, 0.1216216, 0.054054, 0.016216);
    var c = textureSampleLevel(tex_a, samp, uv, 0.0).rgb * w[0];
    for (var i = 1; i < 5; i = i + 1) {
        let o = dir * f32(i) * 1.5;
        c = c + textureSampleLevel(tex_a, samp, uv + o, 0.0).rgb * w[i];
        c = c + textureSampleLevel(tex_a, samp, uv - o, 0.0).rgb * w[i];
    }
    return c;
}

@fragment
fn fs_blur_h(in: VsOut) -> @location(0) vec4<f32> {
    return vec4(blur(in.uv, vec2(P.b.x, 0.0)), 1.0);
}

@fragment
fn fs_blur_v(in: VsOut) -> @location(0) vec4<f32> {
    return vec4(blur(in.uv, vec2(0.0, P.b.y)), 1.0);
}

// Filmic curve (Narkowicz's ACES fit) with highlight roll-off.
fn tonemap(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3(0.0), vec3(1.0));
}

fn srgb_encode(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3(0.0031308));
}

fn hash2(p: vec2<f32>, k: f32) -> f32 {
    var h = bitcast<u32>(p.x * 0.7071 + k) * 1597334677u ^ bitcast<u32>(p.y + 13.37 * k) * 3812015801u;
    h = (h ^ (h >> 16u)) * 2246822519u;
    h = h ^ (h >> 13u);
    return f32(h) / 4294967295.0;
}

@fragment
fn fs_composite(in: VsOut) -> @location(0) vec4<f32> {
    let hdr = finite_or_zero(textureSampleLevel(tex_a, samp, in.uv, 0.0).rgb) * P.a.x;
    let bloom = finite_or_zero(textureSampleLevel(tex_b, samp, in.uv, 0.0).rgb);
    var c = hdr + bloom * P.a.y;
    c = tonemap(c) * P.a.w;
    let q = in.uv - 0.5;
    c = c * (1.0 - P.c.y * dot(q, q) * 1.6);
    var g = srgb_encode(clamp(c, vec3(0.0), vec3(1.0)));
    // Deterministic dither in gamma space (seed and frame), one 8-bit step.
    let n = hash2(in.pos.xy, P.b.z * 0.618 + P.b.w) - 0.5;
    g = g + vec3(n * P.c.z);
    return vec4(clamp(g, vec3(0.0), vec3(1.0)), 1.0);
}
