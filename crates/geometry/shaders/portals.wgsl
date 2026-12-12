// Engine 8 — Impossible Cathedral (CPU reference: `crate::portals`). One
// Euclidean chart glued to itself by rigid portals. A ray that crosses a
// doorway along its normal is moved by the portal's transform
// x' = R x + t, d' = R d, and marches on; at most MAX_PORTALS crossings
// per ray (then the doorway is a wall). The closed walk composes to a
// non-identity isometry: variant 0 descends by H (so the stairs ascend
// forever), variant 1 is a half turn (two right turns close the loop).
// Explicitly non-physical: no Euclidean building has this holonomy.
//
// extra[0..5]: portal 0 (centre+half_u, normal+half_v, u axis, R columns+t)
// extra[6..11]: portal 1 (its inverse)
// extra[12]: steps per flight, column spacing, room size, fog
// extra[13]: x rise per loop H

const S: f32 = 7.0;
const W: f32 = 1.6;
const T0: f32 = 0.114285714; // W / (2 S)
const WALL: f32 = 4.2;
// The seam wall's half thickness; doorway alcoves reach past its face into
// open air (a carved face that ended on the wall face would leave a near-zero
// distance bound across the open mouth, i.e. false hits).
const SEAM_HALF: f32 = 0.35;
const ALCOVE_FRONT: f32 = 0.6;
const ALCOVE_BACK: f32 = 0.2;
const MAX_PORTALS: i32 = 6;
const MAX_STEPS: i32 = 192;

fn sd_box(q: vec3<f32>, b: vec3<f32>) -> f32 {
    let d = abs(q) - b;
    return length(max(d, vec3(0.0))) + min(max(d.x, max(d.y, d.z)), 0.0);
}

// Floor height: landings at corner k at H k/4 (corner (−S,−S) is the top
// landing at H), `steps()` steps per flight; each flight's first tread is
// flush with the landing before it, its last one riser below the next.
fn rise() -> f32 { return F.extra[13].x; }
fn steps() -> f32 { return F.extra[12].x; }

// The ring side of p (dominant axis) and the coordinate along it from the
// flight's start, in the walking direction (negative: the landing before,
// beyond the flight's length: the landing after).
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

// Exact distance (in the side's vertical plane) to the solid under the
// stairs: the union of the step boxes around p (a scaled height field is
// no distance across a riser, and overstepped into the steps).
fn stairs_dist(p: vec3<f32>) -> f32 {
    if (u_variant() != 0) { return p.y; }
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
        let dy = p.y - step_height(js.x, kk);
        let dx = max(a - js.y, js.y - b);
        var e = dy;
        if (dx > 0.0) { e = select(dx, length(vec2(dx, dy)), dy > 0.0); }
        d = min(d, e);
    }
    return d;
}

struct Sd {
    d: f32,
    mat: f32,
};

fn sdf(p: vec3<f32>) -> Sd {
    let m = max(abs(p.x), abs(p.z));
    let fh = floor_h(p);
    var o: Sd;
    // Walkway: solid below the stairs, between the courtyard edge and the
    // outer wall; the courtyard is an open abyss.
    o.d = max((S - W - 0.3) - m, stairs_dist(p));
    o.mat = 0.0;
    // Outer wall.
    let outer = max((S + W) - m, p.y - (fh + WALL));
    if (outer < o.d) {
        o.d = outer;
        o.mat = 1.0;
    }
    // Parapet along the courtyard edge.
    let par = max(abs(m - (S - W - 0.15)) - 0.15, p.y - (fh + 1.1));
    if (par < o.d) {
        o.d = par;
        o.mat = 2.0;
    }
    // Colonnade on both sides of the walkway, spaced by the symmetry
    // control, joined across it by round ribs (open between them).
    let spacing = F.extra[12].y;
    let along = select(p.z, p.x, abs(p.z) >= abs(p.x));
    let cell = along - spacing * round(along / spacing);
    let w = m - S;
    let spring = fh + 2.7;
    let colw = abs(abs(w) - (W - 0.45));
    let col = max(length(vec2(cell, colw)) - 0.26, p.y - spring);
    let rib = max(max(abs(length(vec2(w, max(p.y - spring, 0.0))) - (W - 0.45)) - 0.12, abs(cell) - 0.16), spring - 0.05 - p.y);
    let colrib = min(col, rib);
    if (colrib < o.d) {
        o.d = colrib;
        o.mat = 3.0;
    }
    if (u_variant() == 0) {
        // The wall across the walkway at the top landing's edge, holding
        // both doorways (the chart's seam stays behind it).
        let H = rise();
        let seam = max(sd_box(vec3(p.x - (-S + W), 0.0, p.z + S), vec3(SEAM_HALF, 1.0, W + 0.2)), p.y - (H + WALL));
        if (seam < o.d) {
            o.d = seam;
            o.mat = 4.0;
        }
    } else {
        // The U's missing side is solid rock.
        let blk = max(p.x - (-S + W), p.y - WALL);
        if (blk < o.d) {
            o.d = blk;
            o.mat = 4.0;
        }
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
        }
    }
    return o;
}

// The surface normal (tetrahedral gradient, four samples) and the room in
// front of the surface (one sample along that normal), from one loop: HLSL
// compilers inline every call, and loops are not unrolled, so the distance
// function is compiled once here instead of seven times. (Seven inlined
// copies made the first frame on WARP take long enough, on a slow machine,
// to trip the D3D12 watchdog and reset the adapter.)
struct Shade {
    n: vec3<f32>,
    room: f32,
};

fn shade_samples(p: vec3<f32>) -> Shade {
    let e = 0.003;
    var grad = vec3(0.0);
    var room = 0.0;
    for (var j = 0; j < 5; j = j + 1) {
        var k = vec3(0.0);
        if (j == 0) { k = vec3(1.0, -1.0, -1.0); }
        if (j == 1) { k = vec3(-1.0, -1.0, 1.0); }
        if (j == 2) { k = vec3(-1.0, 1.0, -1.0); }
        if (j == 3) { k = vec3(1.0, 1.0, 1.0); }
        let n_now = normalize(grad + vec3(0.0, 1.0e-6, 0.0));
        let q = select(p + n_now * 0.35, p + k * e, j < 4);
        let d = sdf(q).d;
        if (j < 4) {
            grad = grad + k * d;
        } else {
            room = d;
        }
    }
    var o: Shade;
    o.n = normalize(grad + vec3(0.0, 1.0e-6, 0.0));
    o.room = room;
    return o;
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
        for (var i = 0; i < MAX_STEPS; i = i + 1) {
        sd = sdf(p);
        if (sd.d < 0.0015 * (1.0 + t)) {
            hit = true;
            break;
        }
        let step = max(sd.d, 0.01);
        var crossed = false;
        if (crossings < MAX_PORTALS) {
            let c = portal_crossing(p, d, step);
            if (c.k >= 0) {
                // Progress epsilon past the doorway, then the glued chart.
                p = portal_point(c.k, p + d * (c.t + 1.0e-3));
                d = portal_rot(c.k) * d;
                t = t + c.t + 1.0e-3;
                crossings = crossings + 1;
                crossed = true;
            }
        }
        if (!crossed) {
            p = p + d * step;
            t = t + step;
        }
        if (t > 140.0) { break; }
    }
    var out: FsOut;
    if (probe_on()) {
        out.color = vec4(select(-1.0, t, hit), f32(crossings), select(-1.0, sd.mat, hit), 1.0);
        return out;
    }
    // Sky above, darkness below (the courtyard abyss).
    var col = mix(F.palette[0].rgb * 0.15, F.palette[1].rgb * 0.55, smoothstep(-0.6, 0.6, d.y));
    if (hit) {
        let sh = shade_samples(p);
        let n = sh.n;
        let key = normalize(vec3(-0.35, 0.85, 0.4));
        let diff = max(dot(n, key), 0.0);
        let amb = 0.25 + 0.2 * n.y;
        // Colour is periodic in the height (it must agree across the glued
        // doorway, where the height jumps by exactly one rise).
        let fh = floor_h(p);
        let level = 0.5 - 0.5 * cos(TAU * fh / max(rise(), 1.0));
        // Geometry: the floor level around the loop; depth: ray length.
        var base = color_at(0.25 + 0.5 * level, fh / max(rise(), 1.0) * 0.25 + 0.05 * p.x, t);
        if (sd.mat == 3.0) {
            base = palette(0.7 + 0.2 * level);
        }
        if (sd.mat == 1.0 || sd.mat == 4.0) {
            base = base * 0.65;
        }
        let ao = 0.45 + 0.55 * clamp(sh.room / 0.35, 0.0, 1.0);
        col = base * (amb + 0.9 * diff) * ao * (0.7 + 0.6 * u_band(2));
        // Step nosings glow with the high bands: a thin band on each tread
        // at its front edge (in world units along the flight).
        let js = side_s(p);
        if (u_variant() == 0 && sd.mat == 0.0 && n.y > 0.9 && js.y > 0.0 && js.y < 2.0 * S - 2.0 * W) {
            let edge = (1.0 - fract(js.y / tread())) * tread();
            // Widened by the pixel footprint and faded once thinner than a
            // pixel, so the lines do not shimmer in the distance.
            let foot = t * pixel_angle();
            let nose = (1.0 - smoothstep(0.02, 0.09 + 1.5 * foot, edge)) * clamp(0.07 / max(foot, 1.0e-4), 0.0, 1.0);
            col = col + palette(0.95) * nose * (0.15 + 0.9 * u_band(5));
        }
        // Doorway frames pulse with onsets.
        if (sd.mat == 4.0) {
            col = col + palette(0.9) * 0.25 * u_onset();
        }
        col = col * (0.75 + 0.7 * u_rms());
    }
    // Distances are in walker units: fog follows the room size. A ray that
    // found nothing is fogged fully (where its march stopped would band).
    col = fog_mix(col, select(140.0, t, hit) * F.extra[12].z, 0.008 + 0.04 * F.extra[12].w);
    out.color = vec4(finite3(col), 1.0);
    return out;
}
