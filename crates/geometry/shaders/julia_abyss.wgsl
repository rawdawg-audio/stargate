// Engine 1 — Julia Abyss: filled Julia sets of z <- z^2 + c with nu_s
// escape time and orbit traps. Variant 1 views the same set through a
// log-polar projection (labelled as such in the editor).
//
// extra[0]: c.re, c.im, zoom, rotation
// extra[1]: view centre (re, im), iteration limit, tunnel phase
// extra[2]: trap weight (symmetry), glow width (density), supersample flag
// extra[3]: boundary point the tunnel is centred on (re, im)

const HARD_CAP: i32 = 320;
const BAILOUT2: f32 = 256.0;

struct Orbit {
    nu_s: f32,
    escaped: f32,
    trap: f32,
};

fn julia(z0: vec2<f32>, c: vec2<f32>, limit: i32, w: f32) -> Orbit {
    var z = z0;
    var trap = 1.0e9;
    var o: Orbit;
    o.escaped = 0.0;
    o.nu_s = f32(limit);
    for (var n = 0; n < HARD_CAP; n = n + 1) {
        if (n >= limit) { break; }
        let r2 = dot(z, z);
        trap = min(trap, abs(sqrt(r2) - 0.6) * (1.0 - w) + abs(z.y) * w);
        if (r2 > BAILOUT2) {
            let log_zn = 0.5 * log(r2);
            let nu = log2(log_zn / 0.69314718);
            o.nu_s = f32(n) + 1.0 - nu;
            o.escaped = 1.0;
            break;
        }
        z = vec2(z.x * z.x - z.y * z.y + c.x, 2.0 * z.x * z.y + c.y);
    }
    o.trap = trap;
    return o;
}

fn shade(o: Orbit, limit: i32) -> vec3<f32> {
    let w = F.extra[2].y;
    let glow = exp(-o.trap * (6.0 + 30.0 * (1.0 - w)));
    if (o.escaped > 0.5) {
        let t = fract(o.nu_s * 0.025 * (1.0 + u_complexity()) + 0.15 * u_pitch());
        let k = clamp(o.nu_s / f32(limit), 0.0, 1.0);
        // Geometry: the orbit trap distance; depth: the escape time.
        let base = color_at(0.25 + 0.7 * t, o.trap * 3.0, o.nu_s * 0.1) * (0.08 + 1.1 * pow(k, 0.6));
        return base + palette(0.95) * glow * (0.3 + 1.2 * u_band(2));
    }
    // Interior: dark, lit only by the orbit trap.
    return palette(0.1) * 0.25 + palette(0.85) * glow * (0.4 + 1.5 * u_rms());
}

fn sample_point(p: vec2<f32>) -> vec2<f32> {
    let zoom = max(F.extra[0].z, 0.01);
    var q = rot2(F.extra[0].w) * p;
    if (u_variant() == 1) {
        // Log-polar tunnel: the screen angle is arg(z), the inverse screen
        // radius is depth along log|z|; travel scrolls (bounded, no wrap).
        // Log-polar around a boundary point of the set: deeper rings show
        // ever finer boundary detail (bounded at depth 9 for f32).
        let rs = max(length(q), 1.0e-3);
        let a = atan2(q.y, q.x);
        let depth = min(0.6 / rs, 9.0) + F.extra[1].w;
        return F.extra[3].xy + 1.1 * exp(-depth) * vec2(cos(a), sin(a));
    }
    return F.extra[1].xy + q * (1.5 / zoom);
}

@fragment
fn fs_main(in: VsFull) -> FsOut {
    let c = F.extra[0].xy;
    let limit = clamp(i32(F.extra[1].z), 16, HARD_CAP);
    let w = clamp(F.extra[2].x, 0.0, 1.0);
    var col = vec3(0.0);
    var o0: Orbit;
    let ss = select(1, 2, F.extra[2].z > 0.5);
    let px = 1.0 / F.resolution.y;
    var count = 0.0;
    for (var j = 0; j < 2; j = j + 1) {
        for (var i = 0; i < 2; i = i + 1) {
            if (i >= ss || j >= ss) { continue; }
            let off = (vec2(f32(i), f32(j)) + 0.5) / f32(ss) - 0.5;
            let p = screen_uv(in.pos + vec4(off, 0.0, 0.0));
            let o = julia(sample_point(p), c, limit, w);
            if (count == 0.0) { o0 = o; }
            col = col + shade(o, limit);
            count = count + 1.0;
        }
    }
    col = col / max(count, 1.0);
    if (u_variant() == 1) {
        // The tunnel's far end fades into fog.
        let rs = length(screen_uv(in.pos));
        col = fog_mix(col, min(0.6 / max(rs, 1.0e-3), 9.0), 0.12 + 0.25 * (1.0 - u_density()));
    }
    let ripple = 1.0 + 0.25 * u_ripple() * sin(length(screen_uv(in.pos)) * 18.0 - F.time.x * 3.0);
    var out: FsOut;
    if (probe_on()) {
        out.color = vec4(o0.nu_s, o0.escaped, o0.trap, 1.0);
        return out;
    }
    out.color = vec4(finite3(col * ripple * (1.0 + 0.3 * u_asym() * screen_uv(in.pos).x)), 1.0);
    let _unused = px;
    return out;
}
