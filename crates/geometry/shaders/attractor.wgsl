// Engine 9 — Chaotic Attractor: trail segments between consecutive samples
// of each particle's integrated trajectory (CPU RK4, `crate::attractors`),
// drawn as thin additive quads. Newer samples are brighter; faster segments
// (longer between samples) are warmer.
//
// extra[0]: brightness gain, history length, active particles, sampling phase
//
// 0.2 (material only; the trajectories are untouched): accents widen the
// filaments; colour follows identity, direction (spectral mapping) and speed; particle
// group k (id mod 8) is lit by spectral peak slot k. (Wider quads with a
// halo were tried: their additive overlap at the joints shifted with every
// new sample and pulsed the image in silence — the SG-09 gate caught it.)

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) across: f32,
    @location(1) color: vec3<f32>,
};

fn to_clip(p: vec3<f32>) -> vec4<f32> {
    let rel = p - F.cam_pos.xyz;
    let x = dot(rel, F.cam[0].xyz);
    let y = dot(rel, F.cam[1].xyz);
    let z = max(dot(rel, F.cam[2].xyz), 0.05);
    let focal = 1.6 * max(u_zoom(), 0.05);
    let aspect = F.resolution.x / F.resolution.y;
    return vec4(x * focal / aspect, y * focal, clamp((z - 0.05) / 40.0, 0.0, 1.0) * z, z);
}

@vertex
fn vs_trail(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32, @location(0) a: vec4<f32>, @location(1) b: vec4<f32>) -> VOut {
    let ca = to_clip(a.xyz);
    let cb = to_clip(b.xyz);
    let sa = ca.xy / ca.w;
    let sb = cb.xy / cb.w;
    var dir = sb - sa;
    if (length(dir) < 1.0e-6) { dir = vec2(1.0, 0.0); }
    let n = normalize(vec2(-dir.y, dir.x));
    let half_w = (0.9 + 1.2 * u_onset() + 1.5 * u_pulse()) * 2.0 / F.resolution.y;
    let corner = array<vec2<f32>, 6>(vec2(0.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0), vec2(0.0, -1.0), vec2(1.0, 1.0), vec2(0.0, 1.0));
    let c = corner[vi];
    let cs = mix(ca, cb, c.x);
    let s = mix(sa, sb, c.x) + n * c.y * half_w * vec2(F.resolution.y / F.resolution.x, 1.0);
    var o: VOut;
    o.pos = vec4(s * cs.w, cs.z, cs.w);
    o.across = c.y;
    // Particle identity (golden-ratio hue spread) and segment speed.
    let id = f32(ii / u32(max(F.extra[0].y, 1.0)));
    let speed = clamp(length(b.xyz - a.xyz) * 40.0, 0.0, 1.0);
    // Stored samples age with the sampling phase; the current point (age 0)
    // does not. The oldest segment thus fades out continuously.
    let shift = F.extra[0].w / max(F.extra[0].y, 1.0);
    let age = mix(a.w + shift, select(b.w + shift, 0.0, b.w == 0.0), c.x);
    let hue = fract(0.15 + 0.35 * fract(id * 0.6180339) + 0.45 * speed + 0.1 * u_centroid());
    let fade = pow(clamp(1.0 - age, 0.0, 1.0), 1.5);
    let depth_dim = clamp(1.6 / cs.w, 0.35, 1.4);
    // Geometry: the particle's identity; depth: clip-space w.
    // Ripple: a brightness wave travelling down each trail from its head.
    let wave = 1.0 + 0.5 * u_ripple() * sin(TAU * (age * 3.0) - F.time.x * 5.0);
    let heading = atan2(dir.y, dir.x) / TAU;
    let lit = 1.0 + 2.0 * u_peak_sal(i32(id) % 8);
    o.color = color_at(hue, fract(id * 0.6180339 + 0.25 * heading), cs.w) * F.extra[0].x * fade * depth_dim * wave * lit
        * (0.35 + 0.9 * u_band(1) + 0.6 * u_rms() + 1.2 * u_pulse());
    return o;
}

@fragment
fn fs_trail(in: VOut) -> FsOut {
    let g = 1.0 - smoothstep(0.3, 1.0, abs(in.across));
    var o: FsOut;
    o.color = vec4(finite3(in.color * g), 1.0);
    return o;
}
