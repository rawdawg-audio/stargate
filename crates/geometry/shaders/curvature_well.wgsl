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
// extra[4]: source direction, source size   extra[5]: variant, star density, camera's copy
// extra[6]: disk inner, outer radius, Einstein ring radius
//
// 0.2 (artistic, labelled): a thin luminous disk in the plane y = 0 between
// the radii of extra[6], sampled where the integrated ray crosses that plane
// (at most two crossings, front to back), so the lens bends its far side
// into view; Keplerian-like shear driven by the integrated flow; an
// artistic photon ring where the ray grazed the shadow; planet
// silhouettes in the sky. None of it changes the deflection law or the
// probe output.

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
    // Disk crossings (radius, azimuth) front to back, -1 when none.
    d0: vec2<f32>,
    d1: vec2<f32>,
    // Closest approach to a lens centre.
    rmin: f32,
};

fn trace(ro: vec3<f32>, rd: vec3<f32>) -> Traced {
    var p = ro;
    var v = normalize(rd);
    var side = F.extra[5].z;
    var a = accel(p);
    let n_steps = i32(F.extra[3].x);
    let far = F.extra[3].y;
    let throat = F.extra[1].w;
    let horizon = F.extra[0].w;
    var out: Traced;
    out.absorbed = false;
    out.d0 = vec2(-1.0);
    out.d1 = vec2(-1.0);
    out.rmin = 1.0e9;
    var crossings = 0;
    for (var i = 0; i < MAX_STEPS; i = i + 1) {
        if (i >= n_steps) { break; }
        let r = nearest(p);
        out.rmin = min(out.rmin, r);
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
        // The disk plane (this copy only, variants 0 and 1).
        if (F.extra[5].x < 1.5 && side < 0.5 && crossings < 2 && (p.y > 0.0) != (np.y > 0.0)) {
            let f = p.y / (p.y - np.y);
            let q = p + (np - p) * f;
            let rq = length(q.xz);
            if (rq > F.extra[6].x && rq < F.extra[6].y) {
                let hit = vec2(rq, atan2(q.z, q.x));
                if (crossings == 0) { out.d0 = hit; } else { out.d1 = hit; }
                crossings = crossings + 1;
            }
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
    // Planet silhouettes (seeded directions and sizes, both skies), lit on
    // the side facing the bright source.
    for (var k = 0; k < 3; k = k + 1) {
        let fk = f32(k) + side * 3.0;
        let pd = normalize(vec3(hash1(vec2(fk, u_seed())) - 0.5, 0.35 * (hash1(vec2(fk + 7.0, u_seed())) - 0.5), hash1(vec2(fk + 3.0, u_seed())) - 0.5));
        let pr = 0.05 + 0.09 * hash1(vec2(fk + 11.0, u_seed()));
        let ca = dot(d, pd);
        if (ca > cos(pr)) {
            // Sphere normal from the offset inside the disc.
            let off = (d - pd * ca) / sin(pr);
            let nz = sqrt(max(1.0 - dot(off, off), 0.0));
            let nrm = normalize(off - pd * nz);
            let lit = max(dot(nrm, F.extra[4].xyz), 0.0);
            let band = 0.5 + 0.5 * sin(dot(nrm, vec3(0.0, 1.0, 0.0)) * 14.0 + fk);
            col = mix(col, palette(fract(0.2 + 0.3 * fk + 0.15 * band)) * (0.04 + 0.9 * lit), smoothstep(0.0, 0.08, nz));
        }
    }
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
    // The disk, front to back: hot inside, banded rings lit by the peaks,
    // sheared by the integrated flow; its sectors take the music's pitch
    // classes (Geometry mapping: azimuth; depth: radius).
    let rin = F.extra[6].x;
    let rout = F.extra[6].y;
    var trans = 1.0;
    var disk = vec3(0.0);
    for (var k = 0; k < 2; k = k + 1) {
        let dk = select(t.d1, t.d0, k == 0);
        if (dk.x > 0.0) {
            let x = (dk.x - rin) / (rout - rin);
            let shear = pow(rin / dk.x, 1.5);
            let phi = dk.y - 3.0 * u_flow() * shear;
            var rings = 0.0;
            for (var j = 0; j < 8; j = j + 1) {
                let rj = 0.1 + 0.11 * f32(j);
                rings = rings + u_peak_sal(j) * exp(-pow((x - rj) * 28.0, 2.0));
            }
            let streak = 0.55 + 0.45 * sin(phi * 6.0 + 9.0 * x + 2.0 * sin(phi * 3.0));
            let heat = pow(1.0 - x, 2.0) * (0.6 + 0.4 * streak);
            let a = clamp(heat * 1.6 + rings, 0.0, 0.95) * smoothstep(0.0, 0.08, x) * smoothstep(1.0, 0.8, x);
            let c = color_at(0.95 - 0.7 * x, phi / TAU + 0.5, dk.x);
            disk = disk + trans * c * a * (0.9 + 1.6 * heat + 1.2 * u_rms() + 2.0 * rings + 1.4 * u_pulse()) * select(1.0, 0.6, k == 1);
            trans = trans * (1.0 - a);
        }
    }
    col = col * trans + disk;
    // Photon ring: rays that grazed the shadow's edge (artistic).
    if (F.extra[5].x < 1.5 && F.extra[0].w > 0.0) {
        let g = (t.rmin - F.extra[0].w * 1.35) / (0.12 * F.extra[6].z);
        col = col + palette(0.97) * exp(-g * g) * (0.5 + 1.2 * u_band(5) + u_pulse());
    }
    // A faint rim at the throat / horizon from the onset (an accent only).
    col = col * (0.85 + 0.3 * u_onset() + 0.6 * u_pulse());
    // Ripple: rings running outward through the lensed sky.
    col = col * (1.0 + 0.3 * u_ripple() * sin(TAU * (4.0 * length(screen_uv(in.pos)) - 2.0 * u_flow()) - F.time.x * 3.0));
    out.color = vec4(finite3(col), 1.0);
    return out;
}
