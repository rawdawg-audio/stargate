// Engine 5 — Spherical Continuum: the 3-sphere S³ ⊂ R⁴ of radius R
// (K = +1/R²). A camera ray is the great circle
//   x(s) = cos(s/R) p + sin(s/R) d,   d ⊥ p, |d| = 1,
// periodic with 2πR: objects reappear behind themselves after a full turn.
// Distances are exact geodesic distances (acos of dot products), so sphere
// tracing with them is safe. Variant 0: tubes around Hopf fibres (great
// circles over base points of S²); variant 1: balls at the 120 vertices of
// the 600-cell; variant 2: a shell around the Clifford torus.
//
// cam columns: position p, forward, right, up (an orthonormal 4-frame)
// aux: isoclinic rotation applied to the scene
// extra[0]: R, object radius (metric), duplicate-image fog (density), step limit
// extra[1]: rings, fibres per ring, pulse (deformation), range factor
//
// 0.2: every animation runs on the integrated flow phase (never time ×
// speed); pulses travel along each object's own great-circle angle and
// each object answers its own spectral peak (object k ↔ peak slot k mod 8);
// a soft glow where rays refocus at the antipode (artistic).

const MAX_STEPS: i32 = 160;
const MAX_FIBRES: i32 = 40;

struct Hit {
    d: f32,
    id: f32,
    // Position along the object (fibre angle, or a lattice/torus phase).
    along: f32,
};

fn fibre(eta: f32, xi: f32) -> mat2x4<f32> {
    let c = cos(eta * 0.5);
    let s = sin(eta * 0.5);
    return mat2x4<f32>(vec4(cos(xi) * c, sin(xi) * c, s, 0.0), vec4(-sin(xi) * c, cos(xi) * c, 0.0, s));
}

// Angular (unit-sphere) distance to the nearest object, and its id.
fn sdf(x: vec4<f32>) -> Hit {
    var h: Hit;
    h.d = 10.0;
    h.id = 0.0;
    h.along = 0.0;
    let v = u_variant();
    if (v == 0) {
        let rings = i32(F.extra[1].x);
        let per = i32(F.extra[1].y);
        for (var k = 0; k < MAX_FIBRES; k = k + 1) {
            if (k >= rings * per) { break; }
            let i = k / per;
            let j = k - i * per;
            let eta = PI * (f32(i) + 0.5) / f32(rings);
            let xi = TAU * f32(j) / f32(per) + 0.37 * f32(i);
            let ab = fibre(eta, xi);
            let pa = dot(x, ab[0]);
            let pb = dot(x, ab[1]);
            let d = acos(clamp(sqrt(pa * pa + pb * pb), 0.0, 1.0));
            if (d < h.d) {
                h.d = d;
                h.id = f32(k) / f32(max(rings * per, 1));
                h.along = atan2(pb, pa) / TAU;
            }
        }
    } else if (v == 1) {
        var best = -1.0;
        var idx = 0;
        for (var k = 0; k < 120; k = k + 1) {
            let c = dot(x, V600[k]);
            if (c > best) {
                best = c;
                idx = k;
            }
        }
        h.d = acos(clamp(best, -1.0, 1.0));
        h.id = f32(idx) / 120.0;
    } else {
        let r1 = length(x.xy);
        let r2 = length(x.zw);
        h.d = abs(atan2(r2, r1) - 0.78539816);
        // Grid on the torus: the two angles.
        let a1 = atan2(x.y, x.x);
        let a2 = atan2(x.w, x.z);
        h.id = fract((a1 + a2) / TAU * (2.0 + floor(u_symmetry() * 6.0)));
        h.along = (a1 - a2) / TAU;
    }
    return h;
}

@fragment
fn fs_main(in: VsFull) -> FsOut {
    let R = F.extra[0].x;
    let pv = screen_uv(in.pos);
    let focal = 1.5 * max(u_zoom(), 0.05);
    let local = normalize(vec3(pv.x, pv.y, focal));
    let p = F.cam[0];
    let d = normalize(F.cam[2] * local.x + F.cam[3] * local.y + F.cam[1] * local.z);
    // Breathing radius on the integrated flow (≤ 1.4 × the base radius,
    // which the engine caps at 0.45 of the eye's clearance).
    let radius = F.extra[0].y * (1.0 + 0.4 * u_deform() * sin(TAU * 0.8 * u_flow()));
    let limit = min(i32(F.extra[0].w), MAX_STEPS);
    // Up to one and a half turns around the sphere (duplicate images).
    let max_s = 3.0 * PI * R * F.extra[1].w;
    var s = 0.0;
    var hit = false;
    var h: Hit;
    for (var i = 0; i < MAX_STEPS; i = i + 1) {
        if (i >= limit) { break; }
        let a = s / R;
        let x = F.aux * (cos(a) * p + sin(a) * d);
        h = sdf(x);
        let dm = h.d * R - radius;
        if (dm < 0.002 * (1.0 + s)) {
            hit = true;
            break;
        }
        s = s + max(dm, 0.001);
        if (s > max_s) { break; }
    }
    var out: FsOut;
    if (probe_on()) {
        out.color = vec4(select(-1.0, s, hit), h.id, h.d, 1.0);
        return out;
    }
    // The background: the antipodal glow where every geodesic refocuses
    // (brighter toward the centre of view, where rays leave the eye).
    let centre = exp(-dot(pv, pv) * 2.5);
    var col = F.palette[0].rgb * 0.4 + palette(0.15) * 0.06 * centre;
    if (hit) {
        let a = s / R;
        let x = cos(a) * p + sin(a) * d;
        let tang = -sin(a) * p + cos(a) * d;
        // Normal from the SDF's change across the tangent space (finite
        // differences along the frame directions transported with the ray).
        let e = 0.002;
        let g1 = sdf(F.aux * normalize(x + e * F.cam[2])).d - sdf(F.aux * normalize(x - e * F.cam[2])).d;
        let g2 = sdf(F.aux * normalize(x + e * F.cam[3])).d - sdf(F.aux * normalize(x - e * F.cam[3])).d;
        let g3 = sdf(F.aux * normalize(x + e * tang)).d - sdf(F.aux * normalize(x - e * tang)).d;
        let n = normalize(vec3(g1, g2, g3) + vec3(1.0e-6));
        let facing = abs(n.z);
        let turns = s / (TAU * R);
        // Geometry: position along the fibre; depth: geodesic distance s.
        let base = color_at(0.25 + 0.7 * fract(h.id + 0.1 * u_centroid()), h.along, s);
        // Bands flowing along each fibre (its own great-circle angle), on
        // the integrated flow.
        let flow = 0.55 + 0.45 * sin(TAU * (h.along * 6.0 - 1.5 * u_flow()));
        col = base * (0.2 + 0.9 * facing) * (0.6 + 0.8 * u_band(3)) * flow;
        col = col + palette(0.95) * pow(1.0 - facing, 3.0) * (0.3 + 1.2 * u_band(5));
        // Light pulses running along the object, lit by its own peak slot.
        let slot = i32(fract(h.id * 7.0 + 0.5 * h.id) * 8.0) % 8;
        let run = pow(0.5 + 0.5 * sin(TAU * (h.along * 3.0 - 2.5 * u_flow() + h.id)), 10.0);
        col = col + base * run * (0.2 + 2.2 * u_peak_sal(slot) + 1.2 * u_pulse());
        col = col * (1.0 + 1.2 * u_pulse() * flow);
        // Each turn around the sphere dims the duplicate image.
        col = col * exp(-turns * (0.6 + 2.0 * F.extra[0].z)) * (0.8 + 0.6 * u_rms());
    }
    // Ripple: waves along the great circles from the eye.
    col = col * (1.0 + 0.3 * u_ripple() * sin(TAU * (s / max(u_curv_radius(), 0.1)) * 2.0 - F.time.x * 4.0));
    out.color = vec4(finite3(col), 1.0);
    return out;
}
