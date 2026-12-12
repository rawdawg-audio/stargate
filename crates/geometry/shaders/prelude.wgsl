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
    music0: vec4<f32>,
    music1: vec4<f32>,
    music2: vec4<f32>,
    chroma: array<vec4<f32>, 3>,
    peaks: array<vec4<f32>, 4>,
    spec_bound: array<vec4<f32>, 5>,
    spec_coord: array<vec4<f32>, 5>,
    color0: vec4<f32>,
    color1: vec4<f32>,
    phases: vec4<f32>,
    color_mat: mat4x4<f32>,
};

// The table of the selected palette (256 linear-RGB entries; a classic
// palette's four stops sit on entries 0, 85, 170, 255).
struct Lut {
    c: array<vec4<f32>, 256>,
};

@group(0) @binding(0) var<uniform> F: Frame;
@group(0) @binding(1) var<uniform> LUT: Lut;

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
// 0.2 musical features (all × master × reactive gain).
fn u_fast_rms() -> f32 { return F.music0.x; }
fn u_dynamics() -> f32 { return F.music0.y; }
fn u_change() -> f32 { return F.music0.z; }
fn u_novelty() -> f32 { return F.music0.w; }
fn u_sub_attack() -> f32 { return F.music1.x; }
fn u_bass_attack() -> f32 { return F.music1.y; }
fn u_high_attack() -> f32 { return F.music1.z; }
fn u_register() -> f32 { return F.music1.w; }
fn u_chroma_conf() -> f32 { return F.music2.x; }
fn u_accent() -> f32 { return F.music2.y; }
fn u_pulse() -> f32 { return clamp(F.music2.z + F.music2.y, 0.0, 1.0); }
fn u_audio_speed() -> f32 { return F.music2.w; }
fn u_flow() -> f32 { return F.phases.x; }
fn u_chroma(k: i32) -> f32 { return F.chroma[k / 4][k % 4]; }
fn u_peak_pos(j: i32) -> f32 { return F.peaks[j / 2][2 * (j % 2)]; }
fn u_peak_sal(j: i32) -> f32 { return F.peaks[j / 2][2 * (j % 2) + 1]; }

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

// Palette: one lookup in the selected palette's table, then one matrix
// (hue rotation about the grey axis · warmth tilt · saturation, built on
// the CPU). Before the lookup the coordinate is clamped to 0…1 (the release
// 0.2.0 behaviour), reversed, spread about its centre and moved by the
// colour phase; past an end a cyclic map repeats and any other palette
// mirrors, so no motion ever shows a seam. Neutral controls (no reverse,
// spread 1, phase 0, saturation 1) give a classic palette its release
// 0.2.0 colour.
fn hue_rotate(c: vec3<f32>, a: f32) -> vec3<f32> {
    let k = vec3(0.57735027);
    let ca = cos(a);
    return c * ca + cross(k, c) * sin(a) + k * dot(k, c) * (1.0 - ca);
}
fn palette_coord(t_in: f32, shift: f32) -> f32 {
    var t = clamp(t_in, 0.0, 1.0);
    t = select(t, 1.0 - t, F.color0.w < 0.0);
    t = 0.5 + (t - 0.5) * F.color1.y + F.color1.x + shift;
    // Cyclic: repeat. Otherwise mirror (triangle wave, identity on 0…1).
    let m = t - 2.0 * floor(t * 0.5);
    return select(1.0 - abs(1.0 - m), fract(t), F.color0.y > 0.5);
}
fn palette_raw(t_in: f32, shift: f32) -> vec3<f32> {
    let cyc = F.color0.y > 0.5;
    let x = palette_coord(t_in, shift) * select(255.0, 256.0, cyc);
    let i0 = min(i32(x), 255);
    let i1 = select(min(i0 + 1, 255), (i0 + 1) & 255, cyc);
    let c = mix(LUT.c[i0].rgb, LUT.c[i1].rgb, clamp(x - f32(i0), 0.0, 1.0));
    return max((F.color_mat * vec4(c, 0.0)).xyz, vec3(0.0));
}
fn palette(t_in: f32) -> vec3<f32> {
    return palette_raw(t_in, 0.0);
}

// The spectral partition (addendum §6.1): region of geometric coordinate
// g (taken modulo 1) and its palette coordinate. Regions are the twelve
// pitch classes then the eight peak slots, sized by their weights.
fn spec_bound(i: i32) -> f32 { return F.spec_bound[i / 4][i % 4]; }
fn spec_coord(i: i32) -> f32 { return F.spec_coord[i / 4][i % 4]; }
// The palette coordinate of the spectral region at g (no lookup: callers
// blend coordinates and look up once).
fn spectral_coord(g: f32) -> f32 {
    let x = fract(g);
    var lo = 0.0;
    var idx = 19;
    for (var i = 0; i < 20; i = i + 1) {
        if (x < spec_bound(i)) {
            idx = i;
            break;
        }
        lo = spec_bound(i);
    }
    let hi = spec_bound(idx);
    // Soft region edges (0.012 of the axis): toward the nearer neighbour's
    // coordinate, half way at the boundary.
    let e = 0.012;
    let near_lo = x - lo < hi - x;
    let nb = clamp(select(idx + 1, idx - 1, near_lo), 0, 19);
    let d = select(hi - x, x - lo, near_lo);
    let k = select(0.0, 0.5 - 0.5 * clamp(d / e, 0.0, 1.0), nb != idx);
    return mix(spec_coord(idx), spec_coord(nb), k);
}

fn spectral_color(g: f32) -> vec3<f32> {
    return palette(spectral_coord(g));
}

// The one colour mapping every engine uses for its main surfaces.
// `t_native`: the scene's own scalar (what the classic palette always
// showed); `g`: a geometric coordinate of the surface (0…1, wraps);
// `depth`: distance along the view ray. Mapping (F.color1.z): Native,
// Geometry, Depth (1 − e^(−depth·falloff)), Flow (native scalar advected by
// the integrated flow phase), Spectrum (pitch classes/peaks colour the
// regions of g where music is present), Hybrid (half native, half
// geometry, at least half spectral). Spectral Color moves the coordinate
// toward the spectral layer in any mapping, by the spectrum's presence.
fn color_at(t_native: f32, g: f32, depth: f32) -> vec3<f32> {
    let mode = i32(F.color1.z + 0.5);
    var t = t_native;
    var shift = 0.0;
    var k = F.color1.w;
    if (mode == 1) {
        t = fract(g);
    } else if (mode == 2) {
        t = 1.0 - exp(-max(depth, 0.0) * F.phases.z);
    } else if (mode == 3) {
        // Colour bands travel with the integrated flow.
        shift = -u_flow();
    } else if (mode == 4) {
        t = fract(g);
        k = 1.0;
    } else if (mode == 5) {
        t = 0.5 * (clamp(t_native, 0.0, 1.0) + fract(g));
        k = max(k, 0.5);
    }
    // One lookup: the spectral layer moves the palette coordinate toward
    // its region's coordinate (blending coordinates keeps the colours
    // saturated; blending colours would grey them).
    let w = clamp(k * F.phases.y, 0.0, 1.0);
    let tc = clamp(select(t, fract(t), mode == 1 || mode == 4), 0.0, 1.0);
    return palette_raw(mix(tc, spectral_coord(g), w), shift);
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
