// Engine 4 — Hyperbolic Labyrinth: H²×R. H² is the hyperboloid
// <x,x> = −1 (x0 > 0) in R^(2,1) with <a,b> = −a0 b0 + a1 b1 + a2 b2, scaled
// by the curvature radius R (K = −1/R² on the H² factor only; this is not
// H³). A ray with horizontal fraction cos α follows
//   x(s) = cosh(s cos α / R) p + sinh(s cos α / R) u,  h(s) = h0 + s sin α,
// a geodesic of the product metric. Walls are the images of the triangle
// group's third mirror, extruded as arches of fixed absolute size. Points
// are folded into the fundamental triangle by Lorentz reflections; the
// product distance sqrt((R·d_H)² + d_h²) to the wall slab (a lower bound,
// since the distance to the mirror line bounds the distance to its segment)
// drives conservative sphere tracing. Variant 3 is a Poincaré-disk overview
// (a projection of the same tiling).
//
// cam columns: p, forward, right (Lorentz vectors); cam_pos: _, eye height,
//   pitch, parity of the camera's recentring
// extra[0..2]: mirror normals n1, n2, n3
// extra[3]: R, wall half-thickness, arch opening, wall height
// extra[4]: step limit, ray range factor, fog (density), variant
// extra[5]: vertex where mirrors 2 and 3 meet (edge midpoint for r = 2)

const MAX_STEPS: i32 = 160;
const MAX_FOLDS: i32 = 64;

fn lor(a: vec3<f32>, b: vec3<f32>) -> f32 {
    return -a.x * b.x + a.y * b.y + a.z * b.z;
}

fn reproject(x: vec3<f32>) -> vec3<f32> {
    return vec3(sqrt(1.0 + x.y * x.y + x.z * x.z), x.y, x.z);
}

struct Folded {
    x: vec3<f32>,
    parity: f32,
};

fn fold(x_in: vec3<f32>) -> Folded {
    var x = x_in;
    var parity = 0.0;
    for (var i = 0; i < MAX_FOLDS; i = i + 1) {
        var done = true;
        for (var k = 0; k < 3; k = k + 1) {
            let n = F.extra[k].xyz;
            let d = lor(x, n);
            if (d < 0.0) {
                x = x - 2.0 * d * n;
                parity = 1.0 - parity;
                done = false;
            }
        }
        if (done) { break; }
        x = reproject(x);
    }
    var o: Folded;
    o.x = x;
    o.parity = parity;
    return o;
}

// Metric distance (R-scaled) from a folded point to the wall line, and the
// signed position along the wall from the edge midpoint.
fn wall_metrics(x: vec3<f32>) -> vec2<f32> {
    let r = F.extra[3].x;
    let d = asinh(abs(lor(x, F.extra[2].xyz)));
    // Distance along the wall: from the foot of the perpendicular to the
    // edge midpoint (both on mirror 3).
    let n3 = F.extra[2].xyz;
    let foot = reproject(x - lor(x, n3) * n3);
    let along = acosh(max(-lor(foot, F.extra[5].xyz), 1.0));
    return vec2(r * d, r * along);
}

struct Probe {
    dist: f32,
    parity: f32,
    wall: f32,
};

// Product-metric lower bound of the distance to the solid at (x, h).
fn scene_de(x: vec3<f32>, h: f32) -> Probe {
    let fo = fold(x);
    let m = wall_metrics(fo.x);
    let thick = F.extra[3].y;
    let wall_h = F.extra[3].w;
    let arch_w = F.extra[3].z;
    // Arch opening around the edge midpoint: a half-ellipse doorway.
    let k = clamp(m.y / max(arch_w, 1.0e-3), 0.0, 1.0);
    let open_top = 0.72 * wall_h * sqrt(max(1.0 - k * k, 0.0)) * step(m.y, arch_w);
    let dh = max(m.x - thick, 0.0);
    var dv = 0.0;
    if (h > wall_h) {
        dv = h - wall_h;
    } else if (h < open_top) {
        dv = open_top - h;
    }
    let wall = sqrt(dh * dh + dv * dv);
    let floor_d = max(h, 0.0);
    var o: Probe;
    o.dist = min(wall, floor_d);
    o.parity = fo.parity;
    o.wall = select(0.0, 1.0, wall < floor_d);
    return o;
}

fn poincare(frag: vec4<f32>) -> vec3<f32> {
    let q = screen_uv(frag) / 0.95;
    let r2 = dot(q, q);
    if (r2 >= 1.0) {
        return palette(0.05) * 0.3 * exp(-(r2 - 1.0) * 8.0);
    }
    // Disk point -> hyperboloid, then into the camera's frame.
    let l = vec3((1.0 + r2), 2.0 * q.x, 2.0 * q.y) / (1.0 - r2);
    let x = F.cam[0].xyz * l.x + F.cam[1].xyz * l.y + F.cam[2].xyz * l.z;
    let fo = fold(x);
    let m = wall_metrics(fo.x);
    let r = F.extra[3].x;
    let line = exp(-max(m.x - F.extra[3].y, 0.0) / (0.05 * r) );
    let mir = min(asinh(abs(lor(fo.x, F.extra[0].xyz))), asinh(abs(lor(fo.x, F.extra[1].xyz))));
    let faint = exp(-mir * 60.0);
    let par = abs(fo.parity - F.cam_pos.w);
    // Geometry: radius in the disk with the parity; depth: hyperbolic radius.
    var col = mix(color_at(0.18, 0.5 * par + 0.5 * sqrt(r2), 2.0 * atanh(min(sqrt(r2), 0.999))), palette(0.32), par) * (0.4 + 0.8 * u_band(1));
    col = col + palette(0.85) * line * (0.6 + 1.5 * u_rms()) + palette(0.6) * faint * 0.25;
    // Camera marker at the disk centre.
    col = col + palette(1.0) * exp(-r2 * 900.0) * 2.0;
    return col * (1.0 - r2 * 0.4);
}

@fragment
fn fs_main(in: VsFull) -> FsOut {
    var out: FsOut;
    if (u_variant() == 3) {
        out.color = vec4(finite3(poincare(in.pos)), 1.0);
        return out;
    }
    let r = F.extra[3].x;
    let pv = screen_uv(in.pos);
    let focal = 1.5 * max(u_zoom(), 0.05);
    // Local direction: right, up, forward; the pitch tilts it.
    let pitch = F.cam_pos.z;
    var dir = normalize(vec3(pv.x, pv.y, focal));
    dir = vec3(dir.x, dir.y * cos(pitch) + dir.z * sin(pitch), -dir.y * sin(pitch) + dir.z * cos(pitch));
    let horiz = length(dir.xz);
    let u = (F.cam[2].xyz * dir.x + F.cam[1].xyz * dir.z) / max(horiz, 1.0e-6);
    let p = F.cam[0].xyz;
    let h0 = F.cam_pos.y;
    let limit = min(i32(F.extra[4].x), MAX_STEPS);
    // Bound the unit-hyperboloid arc so cosh stays well inside f32.
    let max_s = min(6.5 * r / max(horiz, 0.05), 40.0) * F.extra[4].y;
    var s = 0.0;
    var hit = false;
    var pr: Probe;
    for (var i = 0; i < MAX_STEPS; i = i + 1) {
        if (i >= limit) { break; }
        let a = s * horiz / r;
        let x = reproject(cosh(a) * p + sinh(a) * u);
        let h = h0 + s * dir.y;
        pr = scene_de(x, h);
        if (pr.dist < 0.002 * (1.0 + s)) {
            hit = true;
            break;
        }
        s = s + 0.85 * pr.dist;
        if (s > max_s) { break; }
    }
    if (probe_on()) {
        out.color = vec4(select(-1.0, s, hit), pr.wall, pr.parity, 1.0);
        return out;
    }
    // Sky: the R axis continues upward; a seeded star field gives depth.
    var col = mix(F.palette[1].rgb * 0.18, F.palette[0].rgb * 0.5, clamp(dir.y * 1.5, 0.0, 1.0));
    let star = hash1(floor(vec2(atan2(dir.x, dir.z), dir.y) * 140.0) + u_seed());
    col = col + palette(0.95) * step(0.996, star) * 0.8 * clamp(dir.y * 4.0, 0.0, 1.0);
    if (hit) {
        let a = s * horiz / r;
        let x = reproject(cosh(a) * p + sinh(a) * u);
        let h = h0 + s * dir.y;
        let fo = fold(x);
        let m = wall_metrics(fo.x);
        let par = abs(fo.parity - F.cam_pos.w);
        if (pr.wall > 0.5) {
            // Stone arches: dark at the base, gilded at the crown, with a
            // lit rim along the arch opening.
            let t = clamp(h / F.extra[3].w, 0.0, 1.0);
            let shade = 0.25 + 0.75 * clamp(0.5 + 0.5 * dir.x + 0.3 * t, 0.0, 1.0);
            // Geometry: arch height crossed with the tile parity; depth: geodesic distance.
            col = mix(color_at(0.16 + 0.1 * par, 0.5 * par + 0.5 * t, s), palette(0.55), t) * shade * (0.5 + 0.8 * u_band(2));
            col = col + palette(0.95) * pow(t, 10.0) * (0.15 + 1.0 * u_band(5));
        } else {
            // Floor: dark cells that alternate with parity; the seams along
            // the walls glow, the mirror lines are faint geodesics.
            let glow = exp(-m.x * 22.0);
            let mir = min(asinh(abs(lor(fo.x, F.extra[0].xyz))), asinh(abs(lor(fo.x, F.extra[1].xyz))));
            col = mix(palette(0.07), palette(0.2), par) * (0.4 + 0.9 * u_band(1));
            col = col + palette(0.85) * glow * (0.35 + 1.2 * u_rms()) + palette(0.55) * exp(-mir * r * 60.0) * 0.12;
        }
        col = fog_mix(col, s, 0.05 + 0.25 * F.extra[4].z);
    }
    col = col * (1.0 + 0.2 * u_ripple() * sin(s * 6.0 - F.time.x * 3.0));
    out.color = vec4(finite3(col), 1.0);
    return out;
}
