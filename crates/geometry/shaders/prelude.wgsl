// Stargate shared WGSL prelude: the uniform block and helpers every engine
// uses. Prepended to each engine's kernel (one shader module per engine).
// Layout mirrors `FrameUniforms` in `src/uniforms.rs` (vec4/mat4 only).

struct Frame {
    resolution: vec4<f32>,
    time: vec4<f32>,
    ctrl0: vec4<f32>,
    ctrl1: vec4<f32>,
    ctrl2: vec4<f32>,
    ctrl3: vec4<f32>,
    bands0: vec4<f32>,
    bands1: vec4<f32>,
    feat0: vec4<f32>,
    feat1: vec4<f32>,
    quality: vec4<f32>,
    view: vec4<f32>,
    palette: array<vec4<f32>, 4>,
    cam_pos: vec4<f32>,
    cam: mat4x4<f32>,
    aux: mat4x4<f32>,
    extra: array<vec4<f32>, 16>,
};

@group(0) @binding(0) var<uniform> F: Frame;

const PI: f32 = 3.14159265358979;
const TAU: f32 = 6.28318530717959;

// Named accessors (keep the kernels readable).
fn u_scale() -> f32 { return F.ctrl0.x; }
fn u_detail() -> f32 { return F.ctrl0.y; }
fn u_curv_radius() -> f32 { return F.ctrl0.z; }
fn u_symmetry() -> f32 { return F.ctrl0.w; }
fn u_deform() -> f32 { return F.ctrl1.x; }
fn u_dimrot() -> f32 { return F.ctrl1.y; }
fn u_density() -> f32 { return F.ctrl1.z; }
fn u_travel() -> f32 { return F.ctrl1.w; }
fn u_zoom() -> f32 { return F.ctrl2.x; }
fn u_warmth() -> f32 { return F.ctrl2.z; }
fn u_complexity() -> f32 { return F.ctrl2.w; }
fn u_ripple() -> f32 { return F.ctrl3.x; }
fn u_asym() -> f32 { return F.ctrl3.y; }
fn u_roll() -> f32 { return F.ctrl3.z; }
fn u_ctrl_motion() -> f32 { return F.ctrl3.w; }
fn u_band(i: i32) -> f32 {
    if (i < 4) { return F.bands0[i]; }
    return F.bands1[min(i - 4, 2)];
}
fn u_rms() -> f32 { return F.bands1.w; }
fn u_centroid() -> f32 { return F.feat0.x; }
fn u_onset() -> f32 { return F.feat0.y; }
fn u_entropy() -> f32 { return F.feat0.w; }
fn u_pitch() -> f32 { return F.feat1.x; }
fn u_width() -> f32 { return F.feat1.y; }
fn u_balance() -> f32 { return F.feat1.z; }
fn u_steps() -> i32 { return i32(F.quality.x); }
fn u_iters() -> i32 { return i32(F.quality.y); }
fn u_variant() -> i32 { return i32(F.quality.z + 0.5); }
fn u_seed() -> f32 { return F.quality.w; }

// Integer hash (deterministic, seed-driven).
fn hash_u(x: u32) -> u32 {
    var h = x * 747796405u + 2891336453u;
    h = ((h >> ((h >> 28u) + 4u)) ^ h) * 277803737u;
    return (h >> 22u) ^ h;
}
fn hash1(p: vec2<f32>) -> f32 {
    let q = vec2<u32>(bitcast<u32>(p.x), bitcast<u32>(p.y));
    return f32(hash_u(q.x ^ hash_u(q.y + 0x9e3779b9u))) / 4294967295.0;
}
fn hash3(p: vec3<f32>) -> f32 {
    let q = vec3<u32>(vec3<i32>(floor(p)) + vec3<i32>(4096));
    return f32(hash_u(q.x ^ hash_u(q.y ^ hash_u(q.z)))) / 4294967295.0;
}
fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash1(i);
    let b = hash1(i + vec2(1.0, 0.0));
    let c = hash1(i + vec2(0.0, 1.0));
    let d = hash1(i + vec2(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// Palette: piecewise-linear over the four stops, rotated by the hue control
// about the grey axis and tilted cold/warm by the warmth modulation.
fn hue_rotate(c: vec3<f32>, a: f32) -> vec3<f32> {
    let k = vec3(0.57735027);
    let ca = cos(a);
    return c * ca + cross(k, c) * sin(a) + k * dot(k, c) * (1.0 - ca);
}
fn palette(t_in: f32) -> vec3<f32> {
    let t = clamp(t_in, 0.0, 1.0) * 3.0;
    var c: vec3<f32>;
    if (t < 1.0) {
        c = mix(F.palette[0].rgb, F.palette[1].rgb, t);
    } else if (t < 2.0) {
        c = mix(F.palette[1].rgb, F.palette[2].rgb, t - 1.0);
    } else {
        c = mix(F.palette[2].rgb, F.palette[3].rgb, t - 2.0);
    }
    c = max(hue_rotate(c, F.ctrl2.y), vec3(0.0));
    let w = u_warmth() - 0.5;
    return c * (vec3(1.0) + w * vec3(0.30, 0.02, -0.30));
}

fn rot2(a: f32) -> mat2x2<f32> {
    let c = cos(a);
    let s = sin(a);
    return mat2x2<f32>(c, s, -s, c);
}

// Normalized device coordinates of a fragment, aspect-corrected: y in [-1, 1].
fn screen_uv(frag: vec4<f32>) -> vec2<f32> {
    let res = F.resolution.xy;
    var p = (2.0 * frag.xy - res) / res.y;
    p.y = -p.y;
    return p;
}

// Never let a non-finite value leave a kernel.
fn finite3(c: vec3<f32>) -> vec3<f32> {
    // Exponent bits all ones = infinity or NaN (comparisons with NaN are not
    // reliable in shaders, bit patterns are).
    let e = bitcast<vec3<u32>>(c) & vec3(0x7f800000u);
    let ok = all(e != vec3(0x7f800000u));
    return select(vec3(0.0), clamp(c, vec3(0.0), vec3(64.0)), ok);
}
fn finite1(x: f32) -> f32 {
    let ok = (bitcast<u32>(x) & 0x7f800000u) != 0x7f800000u;
    return select(0.0, x, ok);
}

struct FsOut {
    @location(0) color: vec4<f32>,
};

// Full-screen triangle.
struct VsFull {
    @builtin(position) pos: vec4<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) i: u32) -> VsFull {
    var p = array<vec2<f32>, 3>(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    var o: VsFull;
    o.pos = vec4(p[i], 0.0, 1.0);
    return o;
}

// Euclidean pinhole camera: `cam_pos.xyz` is the eye, the columns of `cam`
// are right, up and forward; the zoom control sets the focal length.
struct Ray {
    ro: vec3<f32>,
    rd: vec3<f32>,
};

fn camera_ray(frag: vec4<f32>) -> Ray {
    let p = screen_uv(frag);
    let focal = 1.6 * max(u_zoom(), 0.05);
    var r: Ray;
    r.ro = F.cam_pos.xyz;
    r.rd = normalize(F.cam[0].xyz * p.x + F.cam[1].xyz * p.y + F.cam[2].xyz * focal);
    return r;
}

// Angular size of one pixel of the pinhole camera (radians): the width of
// a pixel's cone at distance t is t times this. Kernels stop resolving
// detail finer than that (cone level of detail), which is what keeps fine
// structure from shimmering as the camera moves.
fn pixel_angle() -> f32 {
    return 2.0 / (F.resolution.y * 1.6 * max(u_zoom(), 0.05));
}

// Probe mode (tests only): kernels write raw geometric quantities instead
// of colour, so GPU results can be compared with the CPU reference.
fn probe_on() -> bool {
    return F.extra[15].x > 0.5;
}

// Soft exponential fog toward the palette's darkest stop.
fn fog_mix(c: vec3<f32>, dist: f32, density: f32) -> vec3<f32> {
    let k = exp(-max(dist, 0.0) * density);
    return mix(F.palette[0].rgb * 0.6, c, k);
}
