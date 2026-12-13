// Engine 8 — Paradox (CPU reference: `crate::portals`): impossible
// architecture floating in a void. One Euclidean chart, glued to itself by
// rigid portals: a ray that crosses a doorway along its normal is moved by
// the portal's transform x' = R x + t, d' = R d, and marches on; at most
// MAX_PORTALS crossings per ray (then the doorway is a wall). The closed
// walks compose to non-identity isometries. Explicitly non-physical.
//
// Variants (indices kept from release 0.2.0):
// 0 Eternal Ascent — a Penrose staircase circuit: four floating flights
//   around a void; one doorway glues the top landing to the first step, so
//   the circuit rises forever (holonomy: a vertical translation by H).
// 1 Spatial Contradiction — three floating walkways with two right turns,
//   closed by a half-turn doorway; a tribar that closes only when seen
//   along one line (a perspective paradox: real 3D beams, open elsewhere).
// 2 Gravity Paradox — an open frame of square section along +x whose four
//   faces carry walkways and structures with their own gravity; its end
//   doorway (a square on the axis) is glued to its start by a quarter roll,
//   so each lap turns gravity onto the next face.
// 3 Recursive Megastructure — no doorway: the levels S^k(U), k = −1…4, of a
//   D6-symmetric unit U under the similarity S (scale REC_S, twist REC_THETA
//   about REC_AXIS through the origin). The camera spirals along S^λ(c0) and
//   is re-expressed by S⁻¹ at λ = 1 (CPU: `rec_camera`); each level's
//   thickness is weighted by its level relative to the camera, so that
//   re-expression changes nothing on screen.
// All variants (0–2): floating clusters — platform, pylon, flight — around
// the paths, each with its own up-axis (conflicting gravity), turning by
// quarter turns between compatible configurations when the music changes.
//
// extra[0..5]: portal 0 (centre+half_u, normal+half_v, u axis, R columns+t)
// extra[6..11]: portal 1 (its inverse)
// extra[12]: steps per flight, column spacing, room size, haze density
// extra[13]: x rise per loop H, yzw the camera's up (transported)
// extra[14]: configuration phase, recursion level λ, pull-back, recursion
//            depth (levels beyond the camera)
//
// Materials (artistic): iridescent surfaces, emissive edges (a Laplacian of
// the distance taken by extra march iterations), illumination of each
// structural system by the pitch classes and its own spectral peak,
// ripples of light running out along the surfaces, a void with stars.

const S: f32 = 7.0;
const W: f32 = 1.6;
const T0: f32 = 0.114285714; // W / (2 S)
const SEAM_HALF: f32 = 0.35;
const ALCOVE_FRONT: f32 = 0.6;
const ALCOVE_BACK: f32 = 0.2;
const MAX_PORTALS: i32 = 6;
const MAX_STEPS: i32 = 192;
// The march, then 4 normal samples, 1 occlusion sample, 4 edge samples.
const MARCH_ITERS: i32 = 201;
const HALL_A: f32 = 6.0;
const HALL_L: f32 = 28.0;
const HALL_DOOR: f32 = 5.0;
const HALL_FRAME: f32 = 7.5;
const REC_S: f32 = 0.45;
const REC_THETA: f32 = 0.55;
const REC_AXIS: vec3<f32> = vec3<f32>(0.242535625, 0.9701425, 0.0);
const REC_R0: f32 = 12.0;
const CL: f32 = 4.0;
const SLAB: f32 = 0.5;

struct Sd {
    d: f32,
    mat: f32,
    // Structural system (colour and illumination identity).
    sys: f32,
};

fn sd_box(q: vec3<f32>, b: vec3<f32>) -> f32 {
    let d = abs(q) - b;
    return length(max(d, vec3(0.0))) + min(max(d.x, max(d.y, d.z)), 0.0);
}

fn sd_box2(q: vec2<f32>, b: vec2<f32>) -> f32 {
    let d = abs(q) - b;
    return length(max(d, vec2(0.0))) + min(max(d.x, d.y), 0.0);
}

// Rotation of v by a about the unit axis k (Rodrigues).
fn rot_axis(v: vec3<f32>, k: vec3<f32>, a: f32) -> vec3<f32> {
    let c = cos(a);
    return v * c + cross(k, v) * sin(a) + k * dot(k, v) * (1.0 - c);
}

// ------------------------------------------------------------------
// Variants 0 and 1: the floating circuit.

fn rise() -> f32 { return F.extra[13].x; }
fn steps() -> f32 { return F.extra[12].x; }

// The ring side of p (dominant axis) and the coordinate along it from the
// flight's start, in the walking direction.
fn side_s(p: vec3<f32>) -> vec2<f32> {
    if (abs(p.z) >= abs(p.x)) {
        if (p.z < 0.0) { return vec2(0.0, p.x + S - W); }
        return vec2(2.0, (S - W) - p.x);
    }
    if (p.x > 0.0) { return vec2(1.0, p.z + S - W); }
    return vec2(3.0, (S - W) - p.z);
}

// Height of step k of flight j (k < 0: the landing before, k ≥ n: after).
fn step_height(j: f32, k: f32) -> f32 {
    let H = rise();
    let n = steps();
    if (k < 0.0) { return select(H * j / 4.0, H, j == 0.0); }
    if (k >= n) { return H * (j + 1.0) / 4.0; }
    return H * (j + k / n) / 4.0;
}

fn tread() -> f32 { return (2.0 * S - 2.0 * W) / steps(); }

fn floor_h(p: vec3<f32>) -> f32 {
    if (u_variant() != 0) { return 0.0; }
    let js = side_s(p);
    return step_height(js.x, clamp(floor(js.y / tread()), -1.0, steps()));
}

// Exact distance (in the side's vertical plane) to the floating steps: the
// union of the step slabs around p, each SLAB thick under its tread.
fn stairs_dist(p: vec3<f32>) -> f32 {
    if (u_variant() != 0) { return abs(p.y + 0.5 * SLAB) - 0.5 * SLAB; }
    let js = side_s(p);
    let n = steps();
    let l = tread();
    let k = floor(js.y / l);
    var d = 1.0e9;
    for (var dk = -1; dk <= 1; dk = dk + 1) {
        let kk = clamp(k + f32(dk), -1.0, n);
        var a = kk * l;
        var b = (kk + 1.0) * l;
        if (kk < 0.0) { a = -1.0e4; b = 0.0; }
        if (kk >= n) { a = n * l; b = 1.0e4; }
        let h = step_height(js.x, kk);
        d = min(d, sd_box2(vec2(js.y - 0.5 * (a + b), p.y - (h - 0.5 * SLAB)), vec2(0.5 * (b - a), 0.5 * SLAB)));
    }
    return d;
}

fn ring_sdf(p: vec3<f32>) -> Sd {
    let m = max(abs(p.x), abs(p.z));
    var o: Sd;
    // The floating path: a band around the void.
    o.d = max(abs(m - S) - 0.85 * W, stairs_dist(p));
    if (u_variant() == 1) {
        // The U has no fourth side.
        o.d = max(o.d, (-S + W - 0.6) - p.x);
    }
    o.mat = 0.0;
    o.sys = side_s(p).x;
    // The monolith gates holding the doorways (seen from the side they are
    // slabs; the doorway alcoves are carved through them below).
    var gate = 1.0e9;
    if (u_variant() == 0) {
        gate = max(sd_box(vec3(p.x - (-S + W), 0.0, p.z + S), vec3(SEAM_HALF, 1.0, W + 1.6)), max(p.y - (rise() + 6.0), -6.0 - p.y));
    } else {
        let zs = select(-S, S, p.z > 0.0);
        gate = sd_box(vec3(p.x - (-S + W), p.y - 1.6, p.z - zs), vec3(SEAM_HALF, 3.6, W + 1.6));
    }
    if (gate < o.d) {
        o.d = gate;
        o.mat = 4.0;
        o.sys = 5.0;
    }
    // Doorway alcoves: carved through everything so that each portal plane
    // lies in free space (rays cross it before they could hit anything).
    for (var k = 0; k < 2; k = k + 1) {
        let q = p - F.extra[k * 6].xyz;
        let n = F.extra[k * 6 + 1].xyz;
        let dn = dot(q, n) + 0.5 * (ALCOVE_FRONT - ALCOVE_BACK);
        let half = vec3(0.5 * (ALCOVE_FRONT + ALCOVE_BACK), F.extra[k * 6].w, F.extra[k * 6 + 1].w);
        let alcove = sd_box(vec3(dn, dot(q, F.extra[k * 6 + 2].xyz), q.y), half);
        if (-alcove > o.d) {
            o.d = -alcove;
            o.mat = 4.0;
            o.sys = 5.0;
        }
    }
    return o;
}

// The tribar of variant 1: three square beams A→B (+x), B→C (+y), C→D
// (+z) with D = A + L(1,1,1); seen along (1,1,1) D hides behind A and the
// open path reads as a closed triangle. (CPU: `portals::tribar`.)
fn tribar(p: vec3<f32>) -> f32 {
    let a = vec3(38.5, 31.2, 26.0);
    let l = 10.0;
    let t = 0.9;
    let bx = sd_box(p - (a + vec3(0.5 * l, 0.0, 0.0)), vec3(0.5 * l + t, t, t));
    let by = sd_box(p - (a + vec3(l, 0.5 * l, 0.0)), vec3(t, 0.5 * l + t, t));
    let bz = sd_box(p - (a + vec3(l, l, 0.5 * l)), vec3(t, t, 0.5 * l));
    return min(bx, min(by, bz));
}

// ------------------------------------------------------------------
// Variant 2: the gravity frame.

// Face-local coordinates: (u above the nearest face, w across it, face).
// Faces 0…3 are y = −A, z = −A, y = +A, z = +A; the quarter roll maps each
// face's (u, w) onto the next one's.
fn hall_face(p: vec3<f32>) -> vec3<f32> {
    if (abs(p.y) >= abs(p.z)) {
        if (p.y < 0.0) { return vec3(p.y + HALL_A, p.z, 0.0); }
        return vec3(HALL_A - p.y, -p.z, 2.0);
    }
    if (p.z < 0.0) { return vec3(p.z + HALL_A, -p.y, 1.0); }
    return vec3(HALL_A - p.z, p.y, 3.0);
}

fn hall_sdf(p: vec3<f32>) -> Sd {
    let f = hall_face(p);
    let u = f.x;
    let w = f.y;
    let face = i32(f.z + 0.5);
    var o: Sd;
    o.mat = 10.0 + f.z;
    o.sys = f.z;
    // This face's walkway: a thin strip inside the gates.
    o.d = max(max(abs(u + 0.175) - 0.175, abs(w) - 1.6), max(0.2 - p.x, p.x - (HALL_L - 0.6)));
    // Structures beside the walkway (|w| ≥ 1.55), inside the face's wedge
    // (|w| + u ≤ A − 0.5) and away from both doorways.
    let xin = max(1.2 - p.x, p.x - (HALL_L - 1.2));
    let bay = F.extra[12].y * 3.2;
    var dec = 1.0e3;
    if (face == 0 || face == 2) {
        // Flights on both sides, rising along +x on face 0 and falling on
        // face 2: the exact union of the step boxes around p.
        let xr = p.x - bay * floor(p.x / bay);
        let xb = select(xr, bay - xr, face == 2);
        let k = floor(xb / bay * 6.0);
        let len = bay / 6.0;
        for (var dk = -1; dk <= 1; dk = dk + 1) {
            let kk = clamp(k + f32(dk), 0.0, 5.0);
            let hgt = 0.35 * (kk + 1.0);
            let b = sd_box2(vec2(xb - (kk + 0.5) * len, u - 0.5 * hgt), vec2(0.5 * len, 0.5 * hgt));
            dec = min(dec, max(b, abs(abs(w) - 2.3) - 0.75));
        }
    } else {
        // Platforms and pylons standing on the face.
        let cell = p.x - bay * (floor(p.x / bay) + 0.5);
        let plat = sd_box(vec3(cell, u - 0.15, abs(w) - 3.2), vec3(0.32 * bay, 0.15, 1.2));
        let pyl = sd_box(vec3(cell, u - 1.1, abs(w) - 3.0), vec3(0.2, 1.1, 0.2));
        dec = min(plat, pyl);
    }
    dec = max(dec, xin);
    if (dec < o.d) {
        o.d = dec;
        o.mat = 20.0 + f.z;
    }
    // The other faces' structures lie beyond this wedge's boundary planes.
    o.d = min(o.d, (HALL_A - u - abs(w)) * 0.70710678 + 0.35);
    // Gates: square frames holding the doorways (portal planes x = 0 and
    // x = L lie inside the openings, in free space).
    let rad = max(abs(p.y), abs(p.z));
    let slab = min(abs(p.x - HALL_L + 0.2) - 0.4, abs(p.x + 0.2) - 0.4);
    let endw = max(max(slab, HALL_DOOR - rad), rad - HALL_FRAME);
    if (endw < o.d) {
        o.d = endw;
        o.mat = 4.0;
        o.sys = 5.0;
    }
    return o;
}

// ------------------------------------------------------------------
// Floating clusters (variants 0–2): a platform, a pylon through it and a
// flight of six steps, in a frame with its own up-axis, turned about that
// axis by the configuration phase. Bounding radius 6·CL.

// Cluster centres and up-axes. Select chains, not local arrays: a local
// array indexed by the loop counter becomes an indexable temporary in
// HLSL, which an older WARP (Windows Server 2022) handled so slowly
// inside the march that the D3D12 watchdog reset the adapter.
fn cluster_centre(v: i32, c: i32) -> vec3<f32> {
    if (v == 2) {
        var t = vec3(3.0, -31.0, -34.0);
        t = select(t, vec3(26.0, -26.0, 29.0), c == 4);
        t = select(t, vec3(10.0, 25.0, -35.0), c == 3);
        t = select(t, vec3(22.0, -38.0, -10.0), c == 2);
        t = select(t, vec3(14.0, -8.0, 41.0), c == 1);
        return select(t, vec3(6.0, 40.0, 5.0), c == 0);
    }
    var t = vec3(13.0, 40.0, -40.0);
    t = select(t, vec3(-51.0, 5.0, -22.0), c == 4);
    t = select(t, vec3(40.0, -8.0, 40.0), c == 3);
    t = select(t, vec3(8.0, -24.0, -51.0), c == 2);
    t = select(t, vec3(-40.0, 30.0, 35.0), c == 1);
    return select(t, vec3(54.0, 11.0, 8.0), c == 0);
}

fn cluster_up(c: i32) -> vec3<f32> {
    var t = vec3(-1.0, 0.0, 0.0);
    t = select(t, vec3(0.0, 0.0, 1.0), c == 4);
    t = select(t, vec3(0.0, -1.0, 0.0), c == 3);
    t = select(t, vec3(0.0, 0.0, -1.0), c == 2);
    t = select(t, vec3(1.0, 0.0, 0.0), c == 1);
    return select(t, vec3(0.0, 1.0, 0.0), c == 0);
}

// The cluster unit (up = +y), in units of CL.
fn cluster_unit(q: vec3<f32>) -> f32 {
    let plat = sd_box(q, vec3(2.0, 0.25, 2.0));
    let pyl = sd_box(q, vec3(0.2, 2.8, 0.2));
    // Six steps rising outward along +x from the platform's edge.
    let k = clamp(floor((q.x - 2.1) / 0.45), 0.0, 5.0);
    var st = 1.0e3;
    for (var dk = -1; dk <= 1; dk = dk + 1) {
        let kk = clamp(k + f32(dk), 0.0, 5.0);
        st = min(st, sd_box(q - vec3(2.33 + 0.45 * kk, 0.3 + 0.35 * kk, 0.0), vec3(0.22, 0.12, 0.6)));
    }
    return min(min(plat, pyl), st);
}

fn clusters(p: vec3<f32>, o_in: Sd) -> Sd {
    var o = o_in;
    let v = u_variant();
    for (var c = 0; c < 6; c = c + 1) {
        let centre = cluster_centre(v, c);
        let rel = p - centre;
        // Skip a cluster whose bounding sphere is farther than the best hit.
        if (length(rel) - 6.0 * CL > o.d) {
            continue;
        }
        let up = cluster_up(c);
        // A frame whose +y is `up`, turned about it by the configuration.
        let side0 = select(vec3(1.0, 0.0, 0.0), vec3(0.0, 1.0, 0.0), abs(up.x) > 0.5);
        let ex = normalize(cross(side0, up));
        let ez = cross(ex, up);
        let a = 1.5707963 * F.extra[14].x + 0.7 * f32(c);
        let ca = cos(a);
        let sa = sin(a);
        let x0 = dot(rel, ex);
        let z0 = dot(rel, ez);
        let q = vec3(ca * x0 + sa * z0, dot(rel, up), -sa * x0 + ca * z0) / CL;
        let d = cluster_unit(q) * CL;
        if (d < o.d) {
            o.d = d;
            o.mat = 6.0;
            o.sys = 8.0 + f32(c);
        }
    }
    return o;
}

// ------------------------------------------------------------------
// Variant 3: the recursive megastructure.

// The D6-symmetric unit U in its own coordinates (ring radius REC_R0):
// with the azimuth folded into [0°, 30°] (exact for a D6-symmetric set)
// only the platform at 0°, its spine and the arched flight 0° → 60° are
// needed. `wgt` (0…1) thins every element (levels fade by thinning).
fn unit_dist(q_in: vec3<f32>, wgt: f32) -> f32 {
    let r = length(q_in.xz);
    let phi = atan2(q_in.z, q_in.x);
    let sector = 1.04719755;
    let f = abs(phi - sector * floor(phi / sector + 0.5));
    let q = vec3(r * cos(f), q_in.y, r * sin(f));
    let plat = sd_box(q - vec3(REC_R0, 0.0, 0.0), vec3(2.4, 0.35, 2.4) * wgt);
    let spine = sd_box(q - vec3(REC_R0, 0.0, 0.0), vec3(0.35 * wgt, 4.5, 0.35 * wgt));
    // The flight: 10 steps on the chord from the platform at 0° to the one
    // at 60°, arching up 3.2 at the middle (the 30° mirror line).
    let p0 = vec3(REC_R0, 0.0, 0.0);
    let p1 = vec3(REC_R0 * 0.5, 0.0, REC_R0 * 0.8660254);
    let ch = p1 - p0;
    let len = length(ch);
    let ua = ch / len;
    let vb = vec3(-ua.z, 0.0, ua.x);
    let a = dot(q - p0, ua);
    let b = dot(q - p0, vb);
    let k = clamp(floor(((a / len) - 0.15) / 0.07), 0.0, 9.0);
    var st = 1.0e3;
    for (var dk = -2; dk <= 2; dk = dk + 1) {
        let kk = clamp(k + f32(dk), 0.0, 9.0);
        let s = 0.15 + 0.07 * (kk + 0.5);
        let y = 3.2 * sin(3.14159265 * (kk + 0.5) / 10.0);
        st = min(st, sd_box(vec3(a - s * len, q.y - y, b), vec3(0.03 * len, 0.18, 1.1) * wgt));
    }
    return min(min(plat, spine), st);
}

// Thickness weight of the level at x = k − λ (levels relative to the
// camera): huge levels and tiny ones thin out continuously.
fn level_weight(x: f32) -> f32 {
    let depth = F.extra[14].w;
    return smoothstep(-1.9, -1.3, x) * (1.0 - smoothstep(depth - 0.6, depth, x));
}

fn rec_sdf(p: vec3<f32>) -> Sd {
    var o: Sd;
    o.d = 1.0e3;
    o.mat = 30.0;
    o.sys = 0.0;
    let lambda = F.extra[14].y;
    for (var k = -1; k <= 4; k = k + 1) {
        let x = f32(k) - lambda;
        let wgt = level_weight(x);
        if (wgt <= 0.0) {
            continue;
        }
        let sk = pow(REC_S, f32(k));
        let q = rot_axis(p, REC_AXIS, -f32(k) * REC_THETA) / sk;
        // The unit lies between radii 9.2 and 15.4: a cheap lower bound.
        let rq = length(q);
        let bound = max(max(9.2 - rq, rq - 15.4), 0.0) * sk;
        if (bound > o.d) {
            continue;
        }
        let d = unit_dist(q, wgt) * sk;
        if (d < o.d) {
            o.d = d;
            o.sys = x;
        }
    }
    return o;
}

// ------------------------------------------------------------------

fn sdf(p: vec3<f32>) -> Sd {
    let v = u_variant();
    if (v == 3) {
        return rec_sdf(p);
    }
    var o: Sd;
    if (v == 2) {
        o = hall_sdf(p);
    } else {
        o = ring_sdf(p);
    }
    if (v == 1) {
        let tb = tribar(p);
        if (tb < o.d) {
            o.d = tb;
            o.mat = 7.0;
            o.sys = 15.0;
        }
    }
    return clusters(p, o);
}

// The normal (4 tetrahedral samples), the room in front (1 sample) and the
// edge measure (4 wider tetrahedral samples: their sum vanishes on a flat
// face and grows at a convex edge) are taken by extra iterations of the
// march loop itself: HLSL compilers inline every call and do not unroll
// loops, so the distance function is compiled once in the whole kernel.
fn tetra(j: i32) -> vec3<f32> {
    if (j % 4 == 0) { return vec3(1.0, -1.0, -1.0); }
    if (j % 4 == 1) { return vec3(-1.0, -1.0, 1.0); }
    if (j % 4 == 2) { return vec3(-1.0, 1.0, -1.0); }
    return vec3(1.0, 1.0, 1.0);
}

struct Crossing {
    t: f32,
    k: i32,
};

// First doorway the segment p → p + d·len crosses along its normal.
fn portal_crossing(p: vec3<f32>, d: vec3<f32>, len: f32) -> Crossing {
    var c: Crossing;
    c.t = -1.0;
    c.k = -1;
    for (var k = 0; k < 2; k = k + 1) {
        let n = F.extra[k * 6 + 1].xyz;
        let dn = dot(d, n);
        if (dn > 1.0e-6) {
            let t = dot(F.extra[k * 6].xyz - p, n) / dn;
            let q = p + d * t - F.extra[k * 6].xyz;
            let inside = abs(dot(q, F.extra[k * 6 + 2].xyz)) <= F.extra[k * 6].w && abs(q.y) <= F.extra[k * 6 + 1].w;
            if (t >= 0.0 && t <= len && inside) {
                c.t = t;
                c.k = k;
            }
        }
    }
    return c;
}

fn portal_rot(k: i32) -> mat3x3<f32> {
    let b = k * 6 + 3;
    return mat3x3<f32>(F.extra[b].xyz, F.extra[b + 1].xyz, F.extra[b + 2].xyz);
}

fn portal_point(k: i32, p: vec3<f32>) -> vec3<f32> {
    let b = k * 6 + 3;
    return portal_rot(k) * p + vec3(F.extra[b].w, F.extra[b + 1].w, F.extra[b + 2].w);
}

// The illumination of a structural system: its own spectral peak, and the
// pitch classes dealt over the systems (a chord change re-lights them).
fn system_light(sys: f32) -> f32 {
    let i = i32(floor(sys));
    let f = fract(sys);
    let pa = u_peak_sal(((i % 8) + 8) % 8);
    let pb = u_peak_sal((((i + 1) % 8) + 8) % 8);
    let ca = u_chroma((((i * 5) % 12) + 12) % 12) + u_chroma((((i * 5 + 7) % 12) + 12) % 12);
    let cb = u_chroma(((((i + 1) * 5) % 12) + 12) % 12) + u_chroma(((((i + 1) * 5 + 7) % 12) + 12) % 12);
    return 2.4 * mix(pa, pb, f) + 4.0 * mix(ca, cb, f);
}

@fragment
fn fs_main(in: VsFull) -> FsOut {
    let ray = camera_ray(in.pos);
    var p = ray.ro;
    var d = ray.rd;
    var t = 0.0;
    var crossings = 0;
    var hit = false;
    var sd: Sd;
    sd.d = 1.0e3;
    sd.mat = -1.0;
    sd.sys = 0.0;
    var near = 0.0;
    // The recursion's frame: at level λ the world is S^λ of the unit's
    // frame (scale σ = s^λ, twist λθ). Everything measured in world units
    // — tolerances, sample spacing, glow, haze, depth colour, the void's
    // directions, the key light — is measured in that frame, so the
    // re-expression by S⁻¹ (λ: 1 → 0) changes nothing on screen. Other
    // variants have λ = 0: σ = 1 and no turn.
    let lam = F.extra[14].y;
    let sigma = pow(REC_S, lam);
    let twist = -lam * REC_THETA;
    // The walker's up, carried by the ray through every doorway like its
    // direction, so lighting that refers to "up" agrees across the seam.
    var ray_up = normalize(F.extra[13].yzw + vec3(0.0, 1.0e-6, 0.0));
    // Shading samples after a hit (see `tetra`).
    var shading = false;
    var j = 0;
    var grad = vec3(0.0);
    var room = 0.0;
    var lap = 0.0;
    var hp = p;
    let e_edge = (0.05 + 0.004 * F.extra[12].z) * sigma;
    for (var i = 0; i < MARCH_ITERS; i = i + 1) {
        var q = p;
        var k = vec3(0.0);
        if (shading) {
            // The sample directions turn with the recursion's frame too
            // (at a kink the tetrahedral estimate depends on them).
            k = rot_axis(tetra(j), REC_AXIS, -twist);
            let n_now = normalize(grad + vec3(0.0, 1.0e-6, 0.0));
            let ee = select(e_edge * (1.0 + 0.004 * t / sigma), 0.004 * sigma, j < 4);
            q = select(hp + k * ee, hp + n_now * 0.4 * sigma, j == 4);
        }
        let r = sdf(q);
        if (shading) {
            if (j < 4) {
                grad = grad + k * r.d;
            } else if (j == 4) {
                room = r.d;
            } else {
                lap = lap + r.d;
            }
            j = j + 1;
            if (j >= 9) {
                break;
            }
            continue;
        }
        sd = r;
        if (sd.d < 0.0015 * (sigma + t)) {
            hit = true;
            shading = true;
            hp = p;
            continue;
        }
        if (i >= MAX_STEPS - 1) { break; }
        let step = max(sd.d, 0.01 * sigma);
        // Near misses (small steps) glow faintly: silhouettes in the void.
        near = near + exp(-sd.d / sigma * 6.0) * 0.012;
        var crossed = false;
        if (crossings < MAX_PORTALS) {
            let c = portal_crossing(p, d, step);
            if (c.k >= 0) {
                // Progress epsilon past the doorway, then the glued chart.
                p = portal_point(c.k, p + d * (c.t + 1.0e-3));
                d = portal_rot(c.k) * d;
                ray_up = portal_rot(c.k) * ray_up;
                t = t + c.t + 1.0e-3;
                crossings = crossings + 1;
                crossed = true;
            }
        }
        if (!crossed) {
            p = p + d * step;
            t = t + step;
        }
        if (t > 160.0 * sigma) { break; }
    }
    var out: FsOut;
    if (probe_on()) {
        out.color = vec4(select(-1.0, t, hit), f32(crossings), select(-1.0, sd.mat, hit), 1.0);
        return out;
    }
    // Distance and direction in the recursion's frame.
    let tn = t / sigma;
    let dn = rot_axis(d, REC_AXIS, twist);
    // The void: black, a few stars, a faint veil of colour.
    let star = step(0.9965, hash1(floor(vec2(atan2(dn.z, dn.x), dn.y) * 160.0) + u_seed()));
    let veil = pow(0.5 + 0.5 * sin(3.0 * dn.x + 2.0 * dn.y + sin(4.0 * dn.z + 0.3 * u_flow())), 6.0);
    var col = palette(0.95) * star * 0.5 + palette(fract(0.3 + 0.2 * dn.y)) * veil * 0.02 + F.palette[0].rgb * 0.08;
    if (hit) {
        let n = rot_axis(normalize(grad + vec3(0.0, 1.0e-6, 0.0)), REC_AXIS, twist);
        let facing = abs(dot(n, dn));
        let key = normalize(rot_axis(ray_up, REC_AXIS, twist) * 0.8 + vec3(0.3, 0.0, 0.4));
        let diff = max(dot(n, key), 0.0);
        let ao = 0.4 + 0.6 * clamp(room / (0.4 * sigma), 0.0, 1.0);
        // Iridescent surfaces: the colour coordinate follows the view angle
        // and the system; Geometry mapping: the system and the position
        // along it; depth: the ray length.
        let sysv = sd.sys;
        let along = dot(rot_axis(hp, REC_AXIS, twist) / sigma, vec3(0.071, 0.053, 0.037));
        // One spectral region per structural system (a chord change
        // recolours whole systems, not stripes across them).
        let mapped = color_at(fract(0.17 * sysv + 0.45 * (1.0 - facing) + 0.06 * sin(along * 3.0)), fract(0.137 * sysv + 0.05), tn);
        let light = system_light(sysv);
        col = mapped * (0.05 + 0.55 * diff + 0.15 * (1.0 - facing)) * ao * (0.6 + 0.7 * u_band(2));
        // Emissive edges, widening with distance; ripples of light run out
        // along them with the flow; the system's peak and pitch classes
        // light them. The residual distance at the hit point is removed
        // from the sum (it bands with the march's convergence).
        let edge = smoothstep(0.08, 0.6, (lap - 4.0 * sd.d) / (4.0 * e_edge * (1.0 + 0.004 * tn)));
        let wave = pow(0.5 + 0.5 * sin(TAU * (tn / 6.0 - 2.5 * u_flow())), 12.0);
        let edge_col = color_at(fract(0.21 * sysv + 0.6), fract(0.137 * sysv + 0.31), tn);
        col = col + edge_col * edge * (0.35 + light + 1.4 * u_pulse() + 2.0 * wave * (u_ripple() + 0.6 * u_onset()));
        // The doorway frames answer the onsets.
        if (sd.mat == 4.0) {
            col = col + palette(0.9) * edge * 0.4 * u_onset();
        }
        col = col * (0.8 + 0.5 * u_rms());
    }
    col = col + palette(0.8) * near * (0.3 + 1.2 * u_pulse());
    // Atmospheric perspective toward a dark haze (walker units).
    let haze = F.palette[0].rgb * 0.12 + palette(0.3) * 0.015;
    col = mix(haze, col, exp(-select(160.0, tn, hit) * F.extra[12].z * (0.006 + 0.03 * F.extra[12].w)));
    out.color = vec4(finite3(col), 1.0);
    return out;
}
