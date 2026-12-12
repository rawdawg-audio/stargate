// Engine 12 — Curvature Well (CPU reference: `crate::lensing`). Artistic,
// spacetime-inspired lensing; NOT Schwarzschild/Kerr relativity, NOT a real
// wormhole. Each ray is integrated through the softened field
//   a(r) = −2k (r − c) / (|r − c|² + r_c²)^{3/2}   (one or two lenses)
// with velocity-Verlet steps (bounded count), which deflects it by
// α(b) = 4k b / (b² + r_c²) in the Born approximation: θE²/b away from the
// core, zero at b = 0 (no division by zero). Rays within the horizon radius
// are absorbed (shadow). The throat variant glues two flat copies of space
// along a sphere: a ray reaching it continues on the other copy, reflected
// about the tangent plane, under the other copy's sky.
//
// extra[0]: k1, k2, core r_c, horizon       extra[1]: c1.xyz, throat radius
// extra[2]: c2.xyz                          extra[3]: steps, far, h_min, h_max
// extra[4]: source direction, source size   extra[5]: variant, star density

const MAX_STEPS: i32 = 160;

fn accel(p: vec3<f32>) -> vec3<f32> {
    var a = vec3(0.0);
    let rc2 = F.extra[0].z * F.extra[0].z;
    for (var i = 0; i < 2; i = i + 1) {
        let k = select(F.extra[0].y, F.extra[0].x, i == 0);
        if (k == 0.0) { continue; }
        let c = select(F.extra[2].xyz, F.extra[1].xyz, i == 0);
        let d = p - c;
        let s = dot(d, d) + rc2;
        a = a - d * (2.0 * k / (s * sqrt(s)));
    }
    return a;
}

fn nearest(p: vec3<f32>) -> f32 {
    var r = 1.0e9;
    if (F.extra[0].x != 0.0) { r = min(r, length(p - F.extra[1].xyz)); }
    if (F.extra[0].y != 0.0) { r = min(r, length(p - F.extra[2].xyz)); }
    return r;
}

struct Traced {
    dir: vec3<f32>,
    side: f32,
    absorbed: bool,
};

fn trace(ro: vec3<f32>, rd: vec3<f32>) -> Traced {
    var p = ro;
    var v = normalize(rd);
    var side = 0.0;
    var a = accel(p);
    let n_steps = i32(F.extra[3].x);
    let far = F.extra[3].y;
    let throat = F.extra[1].w;
    let horizon = F.extra[0].w;
    var out: Traced;
    out.absorbed = false;
    for (var i = 0; i < MAX_STEPS; i = i + 1) {
        if (i >= n_steps) { break; }
        let r = nearest(p);
        if (horizon > 0.0 && r < horizon) {
            out.absorbed = true;
            break;
        }
        let pr = length(p);
        if (pr > far && dot(p, v) > 0.0) { break; }
        var lim = r;
        if (throat > 0.0) { lim = min(lim, max(abs(pr - throat), 0.05)); }
        let h = clamp(0.3 * lim, F.extra[3].z, F.extra[3].w);
        let vh = v + a * (0.5 * h);
        let np = p + vh * h;
        if (throat > 0.0 && length(np) < throat && pr >= throat) {
            let n = normalize(p);
            v = normalize(v - n * (2.0 * dot(v, n)));
            side = 1.0 - side;
            continue;
        }
        p = np;
        a = accel(p);
        v = normalize(vh + a * (0.5 * h));
    }
    out.dir = v;
    out.side = side;
    return out;
}

// Smooth 3D value noise on directions (no seams, unlike a lat-long map).
fn vnoise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    var acc = 0.0;
    for (var z = 0; z < 2; z = z + 1) {
        for (var y = 0; y < 2; y = y + 1) {
            for (var x = 0; x < 2; x = x + 1) {
                let o = vec3(f32(x), f32(y), f32(z));
                let w = mix(1.0 - u, u, o);
                acc = acc + hash3(i + o) * w.x * w.y * w.z;
            }
        }
    }
    return acc;
}

fn sky(d: vec3<f32>, side: f32) -> vec3<f32> {
    let hue0 = select(0.1, 0.6, side > 0.5);
    // Nebula: two octaves of direction noise, lit by the low/mid bands.
    let n = 0.65 * vnoise3(d * 3.0 + side * 7.3) + 0.35 * vnoise3(d * 7.0 - side * 3.1);
    // Geometry: sky direction (azimuth); depth: the nebula noise as optical depth.
    var col = color_at(hue0 + 0.3 * n, atan2(d.z, d.x) / TAU + 0.5 + 0.2 * d.y, 8.0 * n) * pow(n, 2.2) * (0.25 + 0.9 * u_band(1) + 0.5 * u_band(2));
    // Stars on a direction grid (density control); high bands sparkle.
    let g = d * 90.0;
    let cell = floor(g);
    let h = hash3(cell + side * 17.0);
    let star_p = cell + 0.5 + 0.35 * (vec3(hash3(cell + 1.7), hash3(cell + 2.9), hash3(cell + 4.1)) - 0.5);
    let dist = length(g - star_p);
    let present = step(1.0 - (0.01 + 0.08 * F.extra[5].y), h);
    // A few bright stars, many faint ones (brightness ∝ hash⁶).
    let bright = 0.3 + 3.0 * pow(hash3(cell + 9.3), 6.0);
    col = col + palette(hue0 + 0.5 * h) * present * bright * exp(-dist * dist * 14.0) * (0.6 + 2.0 * u_band(5) * h);
    // The bright source behind the lens (this side only).
    if (side < 0.5) {
        let ang = acos(clamp(dot(d, F.extra[4].xyz), -1.0, 1.0));
        let s = F.extra[4].w;
        col = col + palette(0.85) * 1.2 * exp(-(ang * ang) / (s * s)) * (0.6 + 0.8 * u_rms());
    }
    return col;
}

@fragment
fn fs_main(in: VsFull) -> FsOut {
    let ray = camera_ray(in.pos);
    let t = trace(ray.ro, ray.rd);
    var out: FsOut;
    if (probe_on()) {
        out.color = vec4(t.dir, t.side + select(0.0, 2.0, t.absorbed));
        return out;
    }
    var col = vec3(0.0);
    if (!t.absorbed) {
        col = sky(t.dir, t.side);
    }
    // A faint rim at the throat / horizon from the onset (an accent only).
    col = col * (0.85 + 0.3 * u_onset() + 0.6 * u_pulse());
    // Ripple: rings running outward through the lensed sky.
    col = col * (1.0 + 0.3 * u_ripple() * sin(TAU * (4.0 * length(screen_uv(in.pos)) - 2.0 * u_flow()) - F.time.x * 3.0));
    out.color = vec4(finite3(col), 1.0);
    return out;
}
