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
// extra[13]: x rise per loop H, yzw the camera's up (transported)
//
// Variant 2, "Monumental cross halls": a nave of square section along +x
// whose end doorway is glued to its start by a quarter roll about the axis.
// Each face is a floor with its own architecture (colonnade and ribs,
// stained-glass walls between buttresses, inverted stair flights), all of
// it confined to the face's own wedge of the section, so evaluating only
// the nearest face (plus a bound to the wedge boundary) stays a lower
// bound of the distance. The doorway is a square on the axis: the roll
// maps it onto itself, so the seam is exact.
//
// Materials (0.2, artistic): stained-glass windows coloured by the
// spectral partition, glowing tracery, a pulse travelling along the
// colonnades, light shafts and halos accumulated along the march (bounded
// by the step count), a spire across the courtyard as a landmark.

const S: f32 = 7.0;
const W: f32 = 1.6;
const T0: f32 = 0.114285714; // W / (2 S)
const WALL: f32 = 6.5;
const HALL_A: f32 = 6.0;
const HALL_L: f32 = 28.0;
const HALL_DOOR: f32 = 5.0;
// The seam wall's half thickness; doorway alcoves reach past its face into
// open air (a carved face that ended on the wall face would leave a near-zero
// distance bound across the open mouth, i.e. false hits).
const SEAM_HALF: f32 = 0.35;
const ALCOVE_FRONT: f32 = 0.6;
const ALCOVE_BACK: f32 = 0.2;
const MAX_PORTALS: i32 = 6;
const MAX_STEPS: i32 = 192;
// The march plus the five shading samples (see `tetra`).
const MARCH_ITERS: i32 = 197;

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

// Face-local coordinates in the cross halls: (u above the nearest face,
// w across it, face index). Faces 0…3 are y = −A, z = −A, y = +A, z = +A;
// the quarter roll maps each face's (u, w) onto the next one's.
fn hall_face(p: vec3<f32>) -> vec3<f32> {
    if (abs(p.y) >= abs(p.z)) {
        if (p.y < 0.0) { return vec3(p.y + HALL_A, p.z, 0.0); }
        return vec3(HALL_A - p.y, -p.z, 2.0);
    }
    if (p.z < 0.0) { return vec3(p.z + HALL_A, -p.y, 1.0); }
    return vec3(HALL_A - p.z, p.y, 3.0);
}

fn sd_box2(q: vec2<f32>, b: vec2<f32>) -> f32 {
    let d = abs(q) - b;
    return length(max(d, vec2(0.0))) + min(max(d.x, d.y), 0.0);
}

fn hall_sdf(p: vec3<f32>) -> Sd {
    let f = hall_face(p);
    let u = f.x;
    let w = f.y;
    let face = i32(f.z + 0.5);
    var o: Sd;
    o.d = u;
    o.mat = 10.0 + f.z;
    // Décor stays inside x ∈ [1.2, L − 1.2] (clear of both doorways) and
    // inside its wedge (|w| + u ≤ A − 0.5).
    let xin = max(1.2 - p.x, p.x - (HALL_L - 1.2));
    let spacing = F.extra[12].y * 1.6;
    let cell = p.x - spacing * (floor(p.x / spacing) + 0.5);
    var dec = 1.0e3;
    var dmat = 20.0;
    if (face == 0) {
        // Colonnade along the walkway and pointed ribs over it.
        let spring = 2.4;
        let col = max(length(vec2(cell, abs(w) - 2.2)) - 0.25, u - spring);
        let arch = abs(length(vec2(abs(w) - 0.35, max(u - spring, 0.0))) - 1.85) - 0.12;
        let rib = max(max(arch, abs(cell) - 0.14), spring - 0.05 - u);
        dec = min(col, rib);
    } else if (face == 2) {
        // Inverted flights on both sides of the walkway: six steps per bay,
        // the exact union of the step boxes around p.
        let bay = spacing * 2.0;
        let xb = p.x - bay * floor(p.x / bay);
        let k = floor(xb / bay * 6.0);
        let len = bay / 6.0;
        for (var dk = -1; dk <= 1; dk = dk + 1) {
            let kk = clamp(k + f32(dk), 0.0, 5.0);
            let hgt = 0.35 * (kk + 1.0);
            let b = sd_box2(vec2(xb - (kk + 0.5) * len, u - 0.5 * hgt), vec2(0.5 * len, 0.5 * hgt));
            dec = min(dec, max(b, abs(abs(w) - 2.3) - 0.75));
        }
        dmat = 22.0;
    } else {
        // Low mullions across the glass face, one per bay (walkable: the
        // eye passes 1.25 above them when gravity turns onto this face).
        dec = max(max(abs(cell) - 0.15, abs(w) - 4.8), u - 0.45);
        dmat = 21.0;
    }
    dec = max(dec, xin);
    if (dec < o.d) {
        o.d = dec;
        o.mat = dmat;
    }
    // The other faces' décor lies beyond this wedge's boundary planes.
    o.d = min(o.d, (HALL_A - u - abs(w)) * 0.70710678 + 0.35);
    // End walls holding the square doorways (portal planes x = 0 and x = L
    // lie inside the openings, in free space).
    let door = HALL_DOOR - max(abs(p.y), abs(p.z));
    let endw = max(min(abs(p.x - HALL_L + 0.2) - 0.4, abs(p.x + 0.2) - 0.4), door);
    if (endw < o.d) {
        o.d = endw;
        o.mat = 4.0;
    }
    return o;
}

// The courtyard spire of the ring variants: a landmark seen across the
// abyss (radius 1.3, far from the walkways).
fn spire(p: vec3<f32>) -> f32 {
    let r = length(p.xz);
    let flute = 0.06 * cos(atan2(p.z, p.x) * 12.0);
    return max(r - 1.3 - flute, abs(p.y - 10.0) - 70.0);
}

fn sdf(p: vec3<f32>) -> Sd {
    if (u_variant() == 2) {
        return hall_sdf(p);
    }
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
    let sp = spire(p);
    if (sp < o.d) {
        o.d = sp;
        o.mat = 5.0;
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
// front of the surface (one sample along that normal) are taken by five
// extra iterations of the march loop itself: HLSL compilers inline every
// call and do not unroll loops, so the distance function is compiled once
// in the whole kernel. (Seven inlined copies once made the first frame on
// WARP take long enough, on a slow machine, to trip the D3D12 watchdog.)
fn tetra(j: i32) -> vec3<f32> {
    if (j == 0) { return vec3(1.0, -1.0, -1.0); }
    if (j == 1) { return vec3(-1.0, -1.0, 1.0); }
    if (j == 2) { return vec3(-1.0, 1.0, -1.0); }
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

// Stained glass: panes between the tracery of a pointed window, each pane
// its own colour coordinate (so the spectral partition colours separate
// panes), lit through. `a`: along the wall within the bay (−0.5…0.5),
// `b`: up the window (0…1). Returns (lead mask, pane id).
fn glass(a: f32, b: f32) -> vec2<f32> {
    // Pointed top: two arcs.
    let arch = length(vec2(abs(a) + 0.35, max(b - 0.62, 0.0) * 1.3)) - 0.85;
    let inside = select(0.0, 1.0, arch < 0.0 && abs(a) < 0.5 && b > 0.0);
    let ga = a * 4.0;
    let gb = b * 6.0;
    // Distance to the nearest lead line (cell units): panes glow, the
    // lead between them stays dark.
    let line = 0.5 - max(abs(fract(ga) - 0.5), abs(fract(gb) - 0.5));
    let pane_mask = smoothstep(0.03, 0.09, line) * smoothstep(0.0, 0.04, -arch) * inside;
    return vec2(pane_mask, floor(ga) * 7.0 + floor(gb));
}

// Light that the ray gathers during the march (halos around emissive
// architecture, shafts slanting across the space): two scalars per step,
// coloured once afterwards; bounded by the step count, labelled artistic.
fn gather(p: vec3<f32>, sd: Sd, step: f32) -> vec2<f32> {
    let lit = sd.mat == 5.0 || sd.mat == 11.0 || sd.mat == 13.0 || sd.mat == 1.0;
    let halo = select(0.0, exp(-max(sd.d, 0.0) * 2.5) * 0.02, lit);
    let spacing = F.extra[12].y * select(1.0, 1.6, u_variant() == 2);
    let along = select(p.x - 0.45 * p.y, p.x + 0.35 * (p.y + p.z), u_variant() == 2);
    let shaft = pow(max(cos(TAU * along / spacing), 0.0), 12.0) * 0.012;
    return vec2(halo, shaft) * min(step, 1.5);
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
    var gathered = vec2(0.0);
    // The walker's up, carried by the ray through every doorway like its
    // direction, so lighting that refers to "up" agrees across the seam.
    var ray_up = normalize(F.extra[13].yzw + vec3(0.0, 1.0e-6, 0.0));
    // Shading samples after a hit (see `tetra`).
    var shading = false;
    var j = 0;
    var grad = vec3(0.0);
    var room = 0.0;
    var hp = p;
    for (var i = 0; i < MARCH_ITERS; i = i + 1) {
        var q = p;
        var k = vec3(0.0);
        if (shading) {
            k = tetra(j);
            let n_now = normalize(grad + vec3(0.0, 1.0e-6, 0.0));
            q = select(hp + n_now * 0.35, hp + k * 0.003, j < 4);
        }
        let r = sdf(q);
        if (shading) {
            if (j < 4) {
                grad = grad + k * r.d;
                j = j + 1;
                continue;
            }
            room = r.d;
            break;
        }
        sd = r;
        if (sd.d < 0.0015 * (1.0 + t)) {
            hit = true;
            shading = true;
            hp = p;
            continue;
        }
        if (i >= MAX_STEPS - 1) { break; }
        let step = max(sd.d, 0.01);
        gathered = gathered + gather(p, sd, step) * exp(-t * 0.02);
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
        if (t > 140.0) { break; }
    }
    var out: FsOut;
    if (probe_on()) {
        out.color = vec4(select(-1.0, t, hit), f32(crossings), select(-1.0, sd.mat, hit), 1.0);
        return out;
    }
    // Background: deep below, a glowing vault above (along the walker's up
    // in the chart where the ray ended).
    let upv = ray_up;
    var col = mix(F.palette[0].rgb * 0.15, F.palette[1].rgb * 0.45 + palette(0.6) * 0.06, smoothstep(-0.6, 0.6, dot(d, upv)));
    if (hit) {
        let n = normalize(grad + vec3(0.0, 1.0e-6, 0.0));
        let key = normalize(vec3(-0.35, 0.85, 0.4));
        let diff = max(dot(n, key), 0.0);
        let amb = 0.12 + 0.12 * abs(dot(n, upv));
        let ao = 0.45 + 0.55 * clamp(room / 0.35, 0.0, 1.0);
        // Emission: each branch sets a colour coordinate and a strength; the
        // colour is looked up once (one inlined mapping, not five).
        var e_t = 0.0;
        var e_g = 0.0;
        var e_k = 0.0;
        // Stained glass: window coordinates (along, up), pane offset and
        // strength, evaluated once below.
        var g_ab = vec2(-9.0, -9.0);
        var g_pane = 0.0;
        var g_k = 0.0;
        // Surface colour: coordinates per branch, one lookup below.
        var b_t = 0.0;
        var b_g = 0.0;
        var b_scale = 1.0;
        if (u_variant() == 2) {
            let f = hall_face(p);
            let fi = f.z;
            let spacing = F.extra[12].y * 1.6;
            // Geometry: the face and the bay; depth: ray length.
            let bay = floor(p.x / spacing);
            b_t = 0.2 + 0.18 * fi + 0.04 * sin(bay);
            b_g = fract(0.25 * fi + 0.07 * bay);
            if (sd.mat >= 20.0) {
                b_t = 0.55 + 0.1 * fi;
                b_scale = 0.9;
            }
            // Stained glass on the window faces (1 and 3) between the fins.
            if ((sd.mat == 11.0 || sd.mat == 13.0) && f.x < 0.05) {
                g_ab = vec2((p.x - spacing * (bay + 0.5)) / spacing * 1.3, (f.y + 2.6) / 5.2);
                g_pane = 31.0 * bay + 101.0 * fi;
                g_k = (0.5 + 1.4 * u_band(2) + 0.9 * u_pulse()) * 1.6;
                b_scale = 0.35;
            }
        } else {
            // Colour is periodic in the height (it must agree across the
            // glued doorway, where the height jumps by exactly one rise).
            let fh = floor_h(p);
            let level = 0.5 - 0.5 * cos(TAU * fh / max(rise(), 1.0));
            // Geometry: the floor level around the loop; depth: ray length.
            b_t = 0.25 + 0.5 * level;
            b_g = fh / max(rise(), 1.0) * 0.25 + 0.05 * p.x;
            if (sd.mat == 3.0) {
                b_t = 0.7 + 0.2 * level;
            }
            if (sd.mat == 1.0 || sd.mat == 4.0) {
                b_scale = 0.65;
            }
            // Stained glass in the outer wall, one window per column bay.
            let m = max(abs(p.x), abs(p.z));
            if (sd.mat == 1.0 && m > S + W - 0.05) {
                let spacing = F.extra[12].y;
                let along = select(p.z, p.x, abs(p.z) >= abs(p.x));
                let bay = floor(along / spacing + 0.5);
                g_ab = vec2((along / spacing - bay) * 1.25, (p.y - fh - 1.4) / (WALL - 2.2));
                g_pane = 31.0 * bay + 17.0 * floor(fh);
                g_k = (0.45 + 1.4 * u_band(2) + 0.9 * u_pulse()) * 1.5;
            }
            // The spire: rising bands of light, faster with the flow.
            if (sd.mat == 5.0) {
                let band = pow(0.5 + 0.5 * sin(p.y * 1.3 - 6.0 * u_flow()), 8.0);
                e_t = fract(p.y * 0.03);
                e_g = fract(p.y * 0.05 + 0.3);
                e_k = band * (0.6 + 1.5 * u_pulse() + u_band(5));
            }
        }
        // Columns and ribs carry a pulse along the halls with the flow.
        if (sd.mat == 3.0 || sd.mat == 20.0) {
            let along = select(select(p.z, p.x, abs(p.z) >= abs(p.x)), p.x, u_variant() == 2);
            let wave = pow(0.5 + 0.5 * sin(0.45 * along - 9.0 * u_flow()), 6.0);
            e_t = 0.85;
            e_g = fract(along * 0.02);
            e_k = wave * (0.15 + 1.6 * u_pulse());
        }
        // Stone: the mapped colour, half desaturated and darkened, so the
        // glass and the pulses are the light of the place.
        let mapped = color_at(b_t, b_g, t);
        let base = mix(vec3(dot(mapped, vec3(0.2126, 0.7152, 0.0722))), mapped, 0.55) * 0.55 * b_scale;
        if (g_k > 0.0) {
            let gl = glass(g_ab.x, g_ab.y);
            let pane = gl.y + g_pane;
            e_t = fract(pane * 0.1213);
            e_g = fract(pane * 0.0731);
            e_k = gl.x * g_k;
        }
        var emit = vec3(0.0);
        if (e_k > 0.0) {
            emit = color_at(e_t, e_g, t) * e_k;
        }
        col = base * (amb + 0.8 * diff) * ao * (0.7 + 0.6 * u_band(2)) + emit;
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
            col = col + palette(0.9) * (0.25 * u_onset() + 0.3 * u_pulse());
        }
        col = col * (0.75 + 0.7 * u_rms());
        // Ripple: rings of light running out along the floors.
        col = col * (1.0 + 0.3 * u_ripple() * sin(t * 1.2 - F.time.x * 4.0));
    }
    // Distances are in walker units: fog follows the room size. A ray that
    // found nothing is fogged fully (where its march stopped would band).
    // Haze toward a dim tone of the palette, not black: depth reads as air.
    let haze = F.palette[0].rgb * 0.6 + palette(0.35) * 0.05;
    col = mix(haze, col, exp(-select(140.0, t, hit) * F.extra[12].z * (0.012 + 0.05 * F.extra[12].w)));
    let glow = palette(0.8) * gathered.x + palette(0.9) * gathered.y * (0.4 + u_band(1) + 0.8 * u_pulse());
    col = col + glow * (0.6 + 0.8 * F.extra[12].w);
    out.color = vec4(finite3(col), 1.0);
    return out;
}
