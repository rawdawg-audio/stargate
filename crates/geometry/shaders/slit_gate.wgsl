// Engine 0 — Slit Gate: procedural slit-scan optics.
//
// Virtual light planes (a cylinder of planes around the travel axis in the
// radial variant, a floor/ceiling pair in the parallel variant) carry a
// procedural "artwork" of seven luminous ribbons, one per analysis band.
// Each pixel integrates a bounded number of samples of that artwork along
// the moving slit (the travel direction), which turns the ribbons into
// longitudinal streaks receding to the horizon, as a slit-scan exposure
// does. Everything is generated here; no footage or images.
//
// extra[0]: travel position (wrapped by the artwork period), slit
//           rotation, plane radius/height, ripple phase
// extra[1], extra[2].xyz: ribbon centres (0…1 across the planes)
// extra[3]: streak length, horizon displacement phase, ribbon drift, -

const ART_PERIOD: f32 = 64.0;
const RIBBON_K = array<i32, 7>(64, 48, 40, 32, 27, 24, 21);

fn ribbon_centre(b: i32) -> f32 {
    if (b < 4) { return F.extra[1][b]; }
    return F.extra[2][b - 4];
}

// Symmetry folds the planes into mirrored repetitions.
fn fold_u(u: f32) -> f32 {
    let reps = 1.0 + floor(u_symmetry() * 4.0 + 0.5);
    let folded = abs(fract(u * reps) * 2.0 - 1.0);
    return mix(u, folded, smoothstep(0.05, 0.25, u_symmetry()));
}

// The colour of ribbon b at (folded) transverse coordinate u: one lookup
// per ribbon and pixel, outside the slit integration (it does not vary
// along the slit). Geometry: across the ribbons (u); depth: distance to
// the light plane.
fn ribbon_tint(b: i32, u: f32, depth: f32) -> vec3<f32> {
    return color_at(0.30 + 0.62 * f32(b) / 6.0 + 0.18 * (u_centroid() - 0.5), u, depth);
}

// The seven ribbon tints travel as plain values and are picked by a
// select chain: a function-local array indexed by the ribbon (and passed
// by value per slit sample) becomes an indexable temporary in HLSL, which
// an older WARP (Windows Server 2022) failed on.
struct Tints {
    t0: vec3<f32>,
    t1: vec3<f32>,
    t2: vec3<f32>,
    t3: vec3<f32>,
    t4: vec3<f32>,
    t5: vec3<f32>,
    t6: vec3<f32>,
};

fn tint_of(t: Tints, b: i32) -> vec3<f32> {
    var c = t.t6;
    c = select(c, t.t5, b == 5);
    c = select(c, t.t4, b == 4);
    c = select(c, t.t3, b == 3);
    c = select(c, t.t2, b == 2);
    c = select(c, t.t1, b == 1);
    return select(c, t.t0, b == 0);
}

// The artwork on the planes at transverse coordinate u (periodic, 0…1) and
// longitudinal coordinate v (along the travel axis), with the ribbons'
// tints. `contrast` fades the slit pattern where it would alias.
fn artwork(u_in: f32, v: f32, contrast: f32, radial: bool, tints: Tints) -> vec3<f32> {
    var u = fold_u(u_in);
    // Entropy-driven angular disorder.
    // (Periodic in v with the artwork period, so travel can wrap.)
    u = u + u_complexity() * 0.05 * sin(u * 61.0 + TAU * v / 8.0) * sin(u * 23.0 - TAU * v / 16.0);
    var col = vec3(0.0);
    let width_base = 0.012 + 0.05 * u_density();
    for (var b = 0; b < 7; b = b + 1) {
        let lvl = u_band(b);
        let c = ribbon_centre(b);
        var du = u - c;
        if (radial) { du = du - round(du); }
        let w = width_base * (0.6 + 1.4 * lvl);
        let prof = exp(-(du * du) / (w * w));
        // Light planes: a slit grating with a per-ribbon period.
        // Periods divide ART_PERIOD, so the pattern is continuous when the
        // travel position wraps.
        let period = ART_PERIOD / f32(RIBBON_K[b]);
        let phase = 0.5 + 0.5 * cos(TAU * (v / period + 0.13 * f32(b)));
        let slits = mix(0.55, pow(phase, 6.0), contrast);
        let energy = 0.10 + 1.6 * lvl;
        col = col + tint_of(tints, b) * energy * prof * slits;
    }
    // A faint field of fine slits between the ribbons.
    let fine = pow(0.5 + 0.5 * cos(TAU * v * 3.0), 24.0) * contrast;
    col = col + palette(0.15) * 0.05 * fine;
    return col;
}

@fragment
fn fs_main(in: VsFull) -> FsOut {
    var p = screen_uv(in.pos) / max(u_zoom(), 0.05);
    p = rot2(F.extra[0].y + 0.4 * u_roll()) * p;
    let radial = u_variant() == 0;
    let travel = F.extra[0].x;
    let radius = F.extra[0].z;
    let streak = F.extra[3].x;
    let r = length(p);
    // Onset ripple: a bounded radial wave.
    let ripple = u_ripple() * 0.035 * sin(TAU * (r * 5.0 - F.extra[0].w)) * exp(-1.5 * r);

    var u: f32;
    var z: f32;
    var horizon_glow = 0.0;
    if (radial) {
        let rr = max(r + ripple, 0.002);
        z = radius / rr;
        u = atan2(p.y, p.x) / TAU + 0.5;
        horizon_glow = exp(-rr * 9.0);
    } else {
        // Floor and ceiling; the horizon line is displaced by a slow wave.
        let disp = u_deform() * 0.12 * sin(p.x * 2.3 + F.extra[3].y) * (0.6 + 0.4 * sin(p.x * 0.7 - F.extra[3].y * 0.5));
        let y = p.y - disp + ripple;
        let h = max(abs(y), 0.002);
        z = radius / h;
        u = fract(p.x * z * 0.08 + select(0.0, 0.37, y > 0.0) + 0.5);
        horizon_glow = exp(-h * 14.0);
    }
    // Derivative-based anti-aliasing of the slit pattern (uniform control flow).
    let dz = fwidth(z);
    let contrast = clamp(1.4 - dz * 1.2, 0.0, 1.0);

    // Integrate along the moving slit: bounded samples.
    let n = clamp(i32(mix(4.0, f32(u_steps()) * 0.25, u_detail())), 2, 40);
    let uf = fold_u(u);
    // One loop (one inlined colour lookup) fills the seven tints.
    var tints: Tints;
    for (var b = 0; b < 7; b = b + 1) {
        let c = ribbon_tint(b, uf, z);
        if (b == 0) { tints.t0 = c; }
        if (b == 1) { tints.t1 = c; }
        if (b == 2) { tints.t2 = c; }
        if (b == 3) { tints.t3 = c; }
        if (b == 4) { tints.t4 = c; }
        if (b == 5) { tints.t5 = c; }
        if (b == 6) { tints.t6 = c; }
    }
    var acc = vec3(0.0);
    for (var k = 0; k < 40; k = k + 1) {
        if (k >= n) { break; }
        let s = f32(k) / f32(n);
        let v = z + travel - streak * s;
        acc = acc + artwork(u, v, contrast, radial, tints) * (1.0 - 0.6 * s);
    }
    acc = acc / f32(n) * 1.8;
    // Depth fog toward the horizon.
    let fog = exp(-z * (0.015 + 0.06 * (1.0 - u_density())));
    var col = acc * fog;
    col = col + palette(0.92) * horizon_glow * (0.25 + 0.9 * u_rms());
    // Stereo balance tilts the field left/right.
    col = col * (1.0 + 0.45 * u_asym() * clamp(p.x, -1.0, 1.0));
    var o: FsOut;
    o.color = vec4(finite3(col), 1.0);
    return o;
}
