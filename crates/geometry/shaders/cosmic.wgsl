// Engine 14 — Cosmic Odyssey (world from `crate::cosmos`, engine
// `engines/cosmic.rs`). Coordinates are relative to the camera chunk's
// origin, so they stay small however far the flight goes. Five passes:
//   fs_sky   the distant sky by direction: two star layers, nebula, a
//            galactic band or (Beyond Andromeda) a spiral galaxy, the
//            region's look blended toward the next; the aberration of
//            Relativistic Flight; the softened point-lens deflection of the
//            strongest dark body; the throat's view of the next region.
//   bodies   (alpha-faded with distance) analytic spheres with rings or disks, ray-cast in camera-facing
//            quads, true depth (frag_depth): planets, moons, gas giants,
//            stars, dark bodies.
//   rocks    ellipsoid asteroids, tumbling, true depth.
//   veils    nebula veils and star coronas, additive, depth-tested.
//   stars    world-anchored near stars drawn as motion streaks (the segment
//            between where the star is and where it was one exposure ago).
// The lensing, disk temperature and aberration use the textbook formulas
// on artistic scales; the speed is cinematic. Not an astrophysical render.
//
// extra[0]: signed speed (units/s), streak exposure (s), star fraction, variant
// extra[1]: region here, region next, blend 0…1, nebula density
// extra[2]: strongest dark body (centre, radius; radius 0: none)
// extra[3]: key light direction, dark body is a throat (1)
// extra[4]: body scale, spin phase, aberration β (signed), galaxy strength
// extra[5]: ripple origin, ripple radius
// extra[6]: transient ripple gain (× the Ripple destination in the kernel),
//           streak widening, passage glow, comfort
// extra[7]: galactic pole direction, seed
// extra[8]: propulsion surge, environment light (low bands)

const NEAR: f32 = 0.5;
const FAR: f32 = 2400.0;
const DISK_IN: f32 = 2.2;
const RING_IN: f32 = 1.2;

fn lin_depth(z: f32) -> f32 {
    return (z - NEAR) / (FAR - NEAR);
}

// Everything world-anchored fades out before the far edge of the chunk
// window (at least 960 units ahead), so a chunk entering the window never
// pops in.
fn far_fade(d: f32) -> f32 {
    return 1.0 - smoothstep(560.0, 940.0, d);
}

// World point -> clip space. w = view depth and z = linear depth · w, so
// the hardware clips behind the near plane and points behind the eye.
fn to_clip(p: vec3<f32>) -> vec4<f32> {
    let rel = p - F.cam_pos.xyz;
    let x = dot(rel, F.cam[0].xyz);
    let y = dot(rel, F.cam[1].xyz);
    let z = dot(rel, F.cam[2].xyz);
    let focal = 1.6 * max(u_zoom(), 0.05);
    let aspect = F.resolution.x / F.resolution.y;
    return vec4(x * focal / aspect, y * focal, lin_depth(z) * z, z);
}

fn body_scale() -> f32 { return F.extra[4].x; }
fn spin_phase() -> f32 { return F.extra[4].y; }
fn key_light() -> vec3<f32> { return F.extra[3].xyz; }
fn env_light() -> f32 { return F.extra[8].y; }

// 3D value noise and a three-octave sum (bounded loops).
fn vnoise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(hash3(i), hash3(i + vec3(1.0, 0.0, 0.0)), u.x);
    let b = mix(hash3(i + vec3(0.0, 1.0, 0.0)), hash3(i + vec3(1.0, 1.0, 0.0)), u.x);
    let c = mix(hash3(i + vec3(0.0, 0.0, 1.0)), hash3(i + vec3(1.0, 0.0, 1.0)), u.x);
    let d = mix(hash3(i + vec3(0.0, 1.0, 1.0)), hash3(i + vec3(1.0, 1.0, 1.0)), u.x);
    return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}
fn fbm3(p: vec3<f32>) -> f32 {
    var s = 0.0;
    var amp = 0.5;
    var q = p;
    for (var i = 0; i < 3; i = i + 1) {
        s = s + amp * vnoise3(q);
        q = q * 2.03 + vec3(7.1, 3.7, 1.9);
        amp = amp * 0.5;
    }
    return s / 0.875;
}

// ---------------------------------------------------------------- sky

// Per region: nebula, star density, brightness, palette offset.
fn region_look(r: i32) -> vec4<f32> {
    var l = vec4(0.25, 1.0, 1.0, 0.0);
    if (r == 1) { l = vec4(0.2, 0.7, 0.9, 0.17); }
    if (r == 2) { l = vec4(0.3, 0.6, 0.9, 0.33); }
    if (r == 3) { l = vec4(1.0, 0.5, 1.0, 0.5); }
    if (r == 4) { l = vec4(0.5, 0.6, 0.8, 0.67); }
    if (r == 5) { l = vec4(0.04, 0.15, 0.5, 0.83); }
    return l;
}

// One layer of direction-seeded stars: one candidate per cell of a grid of
// spacing 1/k around the unit sphere. The grid is never finer than the
// pixels allow — a star sits at least three of its own widths inside its
// cell, so none is cut at a border or aliased as the view turns — and the
// chance per cell grows as the cells do, keeping the stars per steradian.
fn far_stars(rd: vec3<f32>, k_max: f32, dens_max: f32, salt: u32) -> vec2<f32> {
    let pa = pixel_angle();
    let k = min(k_max, 0.09 / pa);
    let dens = min(dens_max * (k_max / k) * (k_max / k), 0.9);
    let cell = floor(rd * k);
    let q = vec3<u32>(vec3<i32>(cell) + vec3(4096));
    // One hash of the cell, then a chain for its values.
    let h0 = hash_u(q.x ^ hash_u(q.y ^ hash_u(q.z ^ salt)));
    let h1 = hash_u(h0);
    let h2 = hash_u(h1);
    let h3 = hash_u(h2);
    let inv = 1.0 / 4294967295.0;
    if (f32(h0) * inv > dens) {
        return vec2(0.0);
    }
    let j = vec3(f32(h1), f32(h2), f32(h3)) * inv;
    let s = normalize(cell + 0.25 + 0.5 * j);
    let ang = length(cross(rd, s));
    let w = 1.3 * pa;
    let b = f32(h1 ^ h3) * inv;
    return vec2(exp(-ang * ang / (w * w)) * (0.08 + 1.4 * b * b * b * b), fract(j.x * 13.7 + b));
}

// The spiral galaxy of Beyond Andromeda: a tilted disk around direction S
// (gnomonic coordinates), two logarithmic arms, a bulge; clumped by noise.
fn galaxy(rd: vec3<f32>, s_dir: vec3<f32>) -> f32 {
    let c = dot(rd, s_dir);
    if (c < 0.2) {
        return 0.0;
    }
    let e1 = normalize(cross(s_dir, vec3(0.0, 1.0, 0.0)));
    let e2 = cross(s_dir, e1);
    var q = vec2(dot(rd, e1), dot(rd, e2)) / c;
    q = rot2(0.6) * q;
    q.y = q.y / 0.42;
    let r = length(q) / 0.38;
    let phi = atan2(q.y, q.x);
    let arm = 0.5 + 0.5 * cos(2.0 * (phi - log(max(r, 1.0e-3)) / 0.32) + 0.3 * spin_phase());
    let clump = vnoise(q * 9.0);
    let disk = exp(-2.4 * r) * (0.25 + 0.75 * arm * arm * arm) * (0.5 + clump);
    let bulge = exp(-(r * r) / 0.012);
    return disk + 1.6 * bulge;
}

// The sky in direction rd with the region look `w_next` of the way to the
// next region.
fn sky(rd: vec3<f32>, w_next: f32) -> vec3<f32> {
    let la = region_look(i32(F.extra[1].x + 0.5));
    let lb = region_look(i32(F.extra[1].y + 0.5));
    let l = mix(la, lb, w_next);
    let off = mix(la.w, lb.w, w_next);
    // Nebula: three octaves of noise on the direction.
    let n = fbm3(rd * 2.3 + vec3(F.extra[7].w * 0.37));
    let n2 = vnoise3(rd * 5.1 + vec3(3.0, 1.0, F.extra[7].w * 0.11));
    let neb = smoothstep(0.45, 0.9, n) * (0.3 + 0.7 * n2) * l.x * (0.3 + 1.4 * F.extra[1].w) * (0.6 + 0.8 * env_light());
    var col = color_at(fract(off + 0.35 * n + 0.2 * n2), fract(off + n2), 400.0 * n) * neb * 0.22;
    // The galactic band, or the spiral galaxy.
    let gp = F.extra[7].xyz;
    let band = exp(-pow(dot(rd, gp) / 0.15, 2.0)) * (0.4 + 0.6 * n2);
    let s_dir = normalize(cross(gp, vec3(0.0, 0.0, 1.0)) + vec3(0.0, 0.25, 0.9));
    let gal = select(0.0, galaxy(rd, s_dir), i32(F.extra[0].w + 0.5) == 2);
    col = col + palette(fract(0.6 + off + 0.2 * n2)) * (band * 0.08 + gal * 0.35) * F.extra[4].w * l.z;
    // Two star layers.
    let s1 = far_stars(rd, 90.0, 0.12 * l.y, 3u);
    let s2 = far_stars(rd, 230.0, 0.05 * l.y + 0.3 * gal, 9u);
    col = col + palette(0.55 + 0.45 * s1.y) * s1.x * l.z + palette(0.4 + 0.6 * s2.y) * s2.x * 0.5 * l.z;
    return col + F.palette[0].rgb * 0.015;
}

// Aberration: the observed direction rd seen at speed β along the axis
// comes from the rest-frame direction with cos θ' = (cos θ − β)/(1 − β cos θ).
fn aberrate(rd: vec3<f32>, beta: f32) -> vec3<f32> {
    if (abs(beta) < 1.0e-4) {
        return rd;
    }
    let m = vec3(0.0, 0.0, sign(beta));
    let b = abs(beta);
    let c = dot(rd, m);
    let c2 = (c - b) / (1.0 - b * c);
    let perp = rd - m * c;
    let pl = length(perp);
    if (pl < 1.0e-5) {
        return rd;
    }
    return m * c2 + perp / pl * sqrt(max(1.0 - c2 * c2, 0.0));
}

struct Lens {
    rd: vec3<f32>,
    // 1 inside the shadow (or throat), photon-ring glow.
    inside: f32,
    ring: f32,
};

// Softened point lens of the strongest dark body: observed angle θ from
// its centre maps to the source angle β = θ − θE²·θ/(θ² + θc²), on the
// same great circle (β < 0: the other side). Bounded: θE ≤ 0.6 rad.
fn lens(rd: vec3<f32>) -> Lens {
    var o: Lens;
    o.rd = rd;
    o.inside = 0.0;
    o.ring = 0.0;
    let r = F.extra[2].w;
    if (r <= 0.0) {
        return o;
    }
    let to = F.extra[2].xyz - F.cam_pos.xyz;
    let d = length(to);
    let u = to / d;
    let ts = asin(clamp(r / d, 0.0, 0.999));
    let te = min(1.8 * ts, 0.6);
    let tc = 0.35 * ts;
    let c = clamp(dot(rd, u), -1.0, 1.0);
    let th = acos(c);
    let perp = rd - u * c;
    let pl = length(perp);
    if (pl < 1.0e-6 || th > 1.4) {
        return o;
    }
    let b = th - te * te * th / (th * th + tc * tc);
    o.rd = u * cos(b) + perp / pl * sin(b);
    o.inside = 1.0 - smoothstep(ts * 0.985, ts * 1.015, th);
    let g = (th - 1.06 * ts) / (0.07 * ts + pixel_angle());
    o.ring = exp(-g * g);
    return o;
}

@fragment
fn fs_sky(@builtin(position) frag: vec4<f32>) -> FsOut {
    var o: FsOut;
    if (probe_on()) {
        o.color = vec4(0.0, 0.0, 0.0, 1.0);
        return o;
    }
    let ray = camera_ray(frag);
    let ab = aberrate(ray.rd, F.extra[4].z);
    let ln = lens(ab);
    let throat = F.extra[3].w > 0.5;
    // Inside the shadow: nothing (a dark body), or the region beyond (a
    // throat, which the passage crosses) — one sky evaluation either way.
    let inside_throat = select(0.0, ln.inside, throat);
    var col = sky(ln.rd, mix(F.extra[1].z, 1.0, inside_throat));
    col = col * mix(1.0, select(0.0, 1.15, throat), ln.inside);
    let ring_c = palette(0.85);
    col = col + ring_c * ln.ring * (0.8 + 0.6 * u_pulse());
    // The passage: an explicit glow from the throat's centre, fading over
    // ~0.6 s — a soft bloom, never a full-screen flash (halved by comfort).
    let uv = screen_uv(frag);
    let glow = F.extra[6].z * exp(-1.8 * dot(uv, uv)) * mix(0.45, 0.22, F.extra[6].w);
    col = col + palette(0.9) * glow;
    o.color = vec4(finite3(col), 1.0);
    return o;
}

// ------------------------------------------------------------- bodies

struct BOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) @interpolate(flat) cr: vec4<f32>,
    @location(2) @interpolate(flat) nr: vec4<f32>,
    @location(3) @interpolate(flat) info: vec4<f32>,
};

struct DOut {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};

// A quad facing the camera that covers a sphere of radius `ext` around c
// (the tangent cone's section through c), or the whole view when the eye
// is close (the throat's disk): then every pixel ray-casts.
fn cover_quad(vi: u32, c: vec3<f32>, ext: f32) -> vec3<f32> {
    let corner = array<vec2<f32>, 6>(vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0));
    let k = corner[vi];
    let to = c - F.cam_pos.xyz;
    let d = length(to);
    if (d < ext * 1.05 + NEAR) {
        let focal = 1.6 * max(u_zoom(), 0.05);
        let aspect = F.resolution.x / F.resolution.y;
        let s = 2.0 * NEAR;
        return F.cam_pos.xyz + (F.cam[0].xyz * k.x * aspect * 1.1 / focal + F.cam[1].xyz * k.y * 1.1 / focal + F.cam[2].xyz) * s;
    }
    let f = to / d;
    let up0 = select(vec3(0.0, 1.0, 0.0), vec3(1.0, 0.0, 0.0), abs(f.y) > 0.9);
    let right = normalize(cross(up0, f));
    let up = cross(f, right);
    let half = ext * d / sqrt(d * d - ext * ext);
    return c + (right * k.x + up * k.y) * half;
}

@vertex
fn vs_body(@builtin(vertex_index) vi: u32, @location(0) a: vec4<f32>, @location(1) b: vec4<f32>, @location(2) c: vec4<f32>) -> BOut {
    let r = select(a.w * body_scale(), a.w, c.z > 0.5);
    let ext = r * max(b.w, 1.0);
    let p = cover_quad(vi, a.xyz, ext);
    var o: BOut;
    o.pos = to_clip(p);
    o.world = p;
    o.cr = vec4(a.xyz, r);
    o.nr = b;
    o.info = c;
    return o;
}

fn sphere_hit(ro: vec3<f32>, rd: vec3<f32>, c: vec3<f32>, r: f32) -> f32 {
    let oc = ro - c;
    let hb = dot(oc, rd);
    let disc = hb * hb - (dot(oc, oc) - r * r);
    if (disc < 0.0) {
        return -1.0;
    }
    return -hb - sqrt(disc);
}

// Rotation of v about the unit axis k by angle a (Rodrigues).
fn axis_rot(v: vec3<f32>, k: vec3<f32>, a: f32) -> vec3<f32> {
    let ca = cos(a);
    return v * ca + cross(k, v) * sin(a) + k * dot(k, v) * (1.0 - ca);
}

@fragment
fn fs_body(in: BOut) -> DOut {
    let ro = F.cam_pos.xyz;
    let rd = normalize(in.world - ro);
    let c = in.cr.xyz;
    let r = in.cr.w;
    let kind = i32(in.info.x + 0.5);
    let tone = in.info.y;
    let throat = in.info.z > 0.5;
    let ts = sphere_hit(ro, rd, c, r);
    var t = select(1.0e9, ts, ts > 0.0);
    var on_ring = false;
    var rr = 0.0;
    let axis = normalize(in.nr.xyz);
    let inner = select(RING_IN, DISK_IN, kind == 4);
    if (in.nr.w > 1.0) {
        let dn = dot(rd, axis);
        if (abs(dn) > 1.0e-6) {
            let tp = -dot(ro - c, axis) / dn;
            let rq = length(ro + rd * tp - c) / r;
            var keep = tp > 0.0 && rq >= inner && rq <= in.nr.w && tp < t;
            // Gaps of a ring (not of a disk) let the planet through.
            if (keep && kind != 4 && !probe_on()) {
                let x = (rq - inner) / (in.nr.w - inner);
                let dens = 0.5 + 0.5 * sin(x * 37.0 + 3.0 * sin(x * 11.0 + tone * 20.0));
                keep = dens > 0.22 && x > 0.02 && x < 0.98;
            }
            if (keep) {
                t = tp;
                on_ring = true;
                rr = rq;
            }
        }
    }
    if (t >= 1.0e9) {
        discard;
    }
    // The throat shows the space beyond (the sky pass draws it).
    if (throat && !on_ring) {
        discard;
    }
    let p = ro + rd * t;
    var o: DOut;
    o.depth = clamp(lin_depth(t * dot(rd, F.cam[2].xyz)), 0.0, 1.0);
    if (probe_on()) {
        o.color = vec4(t, f32(kind) + select(1.0, 11.0, on_ring), 0.0, 1.0);
        return o;
    }
    let n = normalize(p - c);
    let nb = axis_rot(n, axis, spin_phase() * (0.05 + 0.1 * tone));
    let seedv = vec3(tone * 31.0, tone * 17.0, tone * 7.0);
    let q = p - c;
    let e1 = normalize(cross(axis, select(vec3(1.0, 0.0, 0.0), vec3(0.0, 1.0, 0.0), abs(axis.x) > 0.9)));
    let phi = atan2(dot(q, cross(axis, e1)), dot(q, e1));
    let x = (rr - inner) / (in.nr.w - inner);
    let kepler = 2.0 * pow(DISK_IN / max(rr, DISK_IN), 1.5);
    // Stage 1: where each kind samples its two noises.
    var pa = nb * select(2.6, 3.0, kind == 2) + seedv;
    var pb = nb * select(4.5, 11.0, kind == 1) + seedv + vec3(spin_phase() * 0.05);
    if (kind == 3) {
        pb = axis_rot(n, axis, spin_phase() * 0.2) * 14.0 + vec3(tone * 40.0);
    }
    if (on_ring) {
        pb = select(vec3(x * 23.0, tone * 9.0, 0.0), vec3(rr * 1.4, (phi - kepler * spin_phase()) * 3.0, tone * 5.0), kind == 4);
    }
    // Stage 2: the noises, once.
    let fa = fbm3(pa);
    let fb = vnoise3(pb);
    // Stage 3: palette coordinates, light and rim per kind; one lookup.
    var tn = tone;
    var g = fract(tone + 0.3 * fa);
    var light = 1.0;
    var rim_k = 0.0;
    let nl = dot(n, key_light());
    let day = smoothstep(-0.08, 0.3, nl);
    let surface_light = 0.03 + 0.05 * env_light() + 1.1 * day * max(nl, 0.0) + 0.15 * day;
    if (on_ring && kind == 4) {
        // Disk: temperature ∝ r^(−3/4) (thin-disk scaling), streaks
        // turning at the Kepler rate ∝ r^(−3/2), the approaching side
        // brighter (Doppler-like, artistic).
        let temp = pow(DISK_IN / rr, 0.75);
        let beam = 1.0 + 0.55 * dot(cross(axis, normalize(q)), -rd);
        tn = 0.3 + 0.7 * temp;
        g = fract(tone + phi / TAU);
        light = (0.25 + 1.5 * temp) * beam * (0.55 + 0.9 * fb) * (1.0 + 0.8 * u_pulse() + 0.5 * F.extra[8].x);
        // Edges soft; and no wall of light filling the view up close.
        light = light * smoothstep(0.0, 0.08, x) * (1.0 - smoothstep(0.85, 1.0, x)) * (0.25 + 0.75 * smoothstep(6.0, 45.0, t));
    } else if (on_ring) {
        // Ring: bands lit by the key light, in the planet's shadow where
        // the sphere blocks the light.
        let shadow = select(1.0, 0.12, sphere_hit(p + key_light() * 0.01, key_light(), c, r) > 0.0);
        tn = fract(tone + 0.1 + 0.3 * fb);
        g = fract(tone + x);
        light = (0.25 + 0.75 * abs(dot(axis, key_light()))) * shadow * (0.5 + 0.7 * fb);
    } else if (kind == 3) {
        // A star: limb-darkened, granulated, emissive.
        tn = 0.78 + 0.2 * fb;
        g = fract(tone);
        light = (0.4 + 0.6 * max(dot(n, -rd), 0.0)) * (2.4 + 1.2 * u_pulse() + 0.8 * env_light());
    } else if (kind == 4) {
        // The shadow of a dark body.
        light = 0.0;
    } else if (kind == 2) {
        // Gas giant: latitude bands bent by turbulence.
        let lat = dot(nb, axis);
        let v = lat * (5.0 + 5.0 * tone) + 1.6 * fa;
        tn = fract(tone + 0.16 * sin(v * 3.0) + 0.08 * fa);
        g = fract(tone + 0.5 * lat);
        light = surface_light;
        rim_k = 1.0;
    } else if (kind == 1) {
        // Moon: grey highlands and dark maria, craters as noise pits.
        tn = 0.08 + 0.25 * fa;
        light = surface_light * (0.45 + 0.55 * fa - 0.25 * smoothstep(0.55, 0.75, fb));
        rim_k = 0.25;
    } else {
        // Planet: seas and land, moving clouds.
        let land = smoothstep(0.47, 0.53, fa);
        tn = fract(tone + mix(0.45, 0.15 + 0.25 * fa, land));
        light = surface_light * (1.0 + 1.2 * smoothstep(0.55, 0.8, fb));
        rim_k = 1.0;
    }
    let mu = max(dot(n, -rd), 0.0);
    let rim = pow(1.0 - mu, 3.0) * (0.25 + 0.75 * smoothstep(-0.3, 0.4, nl)) * rim_k * (0.8 + 0.8 * u_pulse());
    let col = color_at(tn, g, t) * light + palette(fract(tone + 0.5)) * rim;
    o.color = vec4(finite3(col), far_fade(t));
    return o;
}

// -------------------------------------------------------------- rocks

struct ROut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) @interpolate(flat) cr: vec4<f32>,
    @location(2) @interpolate(flat) m0: vec3<f32>,
    @location(3) @interpolate(flat) m1: vec3<f32>,
    @location(4) @interpolate(flat) m2: vec3<f32>,
    @location(5) @interpolate(flat) axes: vec4<f32>,
};

fn quat_rot(q: vec4<f32>, v: vec3<f32>) -> vec3<f32> {
    let t = 2.0 * cross(q.xyz, v);
    return v + q.w * t + cross(q.xyz, t);
}

@vertex
fn vs_rock(@builtin(vertex_index) vi: u32, @location(0) a: vec4<f32>, @location(1) q: vec4<f32>, @location(2) ax: vec4<f32>) -> ROut {
    // Rock frame → world: tumble about the local z, then the quaternion.
    let an = ax.w * spin_phase();
    let ca = cos(an);
    let sa = sin(an);
    var o: ROut;
    o.m0 = quat_rot(q, vec3(ca, sa, 0.0));
    o.m1 = quat_rot(q, vec3(-sa, ca, 0.0));
    o.m2 = quat_rot(q, vec3(0.0, 0.0, 1.0));
    let p = cover_quad(vi, a.xyz, a.w);
    o.pos = to_clip(p);
    o.world = p;
    o.cr = a;
    o.axes = ax;
    return o;
}

@fragment
fn fs_rock(in: ROut) -> DOut {
    let ro = F.cam_pos.xyz;
    let rd = normalize(in.world - ro);
    let s = in.axes.xyz * in.cr.w;
    let oc = ro - in.cr.xyz;
    // World → rock frame (the columns are orthonormal), then the unit
    // sphere.
    let ol = vec3(dot(oc, in.m0), dot(oc, in.m1), dot(oc, in.m2)) / s;
    let dl = vec3(dot(rd, in.m0), dot(rd, in.m1), dot(rd, in.m2)) / s;
    let aa = dot(dl, dl);
    let hb = dot(ol, dl);
    let disc = hb * hb - aa * (dot(ol, ol) - 1.0);
    if (disc < 0.0) {
        discard;
    }
    let t = (-hb - sqrt(disc)) / aa;
    if (t <= 0.0) {
        discard;
    }
    var o: DOut;
    o.depth = clamp(lin_depth(t * dot(rd, F.cam[2].xyz)), 0.0, 1.0);
    if (probe_on()) {
        o.color = vec4(t, 21.0, 0.0, 1.0);
        return o;
    }
    let pl = ol + dl * t;
    let nl = pl / s;
    let n = normalize(in.m0 * nl.x + in.m1 * nl.y + in.m2 * nl.z);
    let h = in.axes.w * 3.1 + in.cr.w;
    let bump = fbm3(pl * 3.0 + vec3(h));
    let pits = smoothstep(0.6, 0.8, vnoise3(pl * 7.0 + vec3(h * 2.0)));
    let albedo = 0.35 + 0.5 * bump - 0.25 * pits;
    let nlv = dot(n, key_light());
    let lit = 0.04 + 0.05 * env_light() + 1.1 * max(nlv, 0.0) * smoothstep(-0.1, 0.25, nlv);
    let rim = pow(1.0 - max(dot(n, -rd), 0.0), 3.0) * (0.3 + 0.9 * u_pulse());
    let col = color_at(0.12 + 0.3 * bump, fract(0.3 * h + 0.2 * bump), t) * albedo * lit * 0.6 + palette(0.85) * rim * 0.2;
    o.color = vec4(finite3(col), far_fade(t));
    return o;
}

// -------------------------------------------------------------- veils

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec3<f32>,
    @location(2) @interpolate(flat) kind: f32,
};

// Brightness of the ripple shell (radius R around the origin) at point p.
fn ripple_at(p: vec3<f32>, width: f32) -> f32 {
    let g = F.extra[6].x;
    if (g <= 0.0) {
        return 0.0;
    }
    let x = (length(p - F.extra[5].xyz) - F.extra[5].w) / width;
    return g * (0.35 + 1.5 * u_ripple()) * exp(-x * x);
}

@vertex
fn vs_veil(@builtin(vertex_index) vi: u32, @location(0) a: vec4<f32>, @location(1) b: vec4<f32>) -> VOut {
    let corona = b.y > 0.5;
    let size = select(a.w, a.w * body_scale(), corona);
    let corner = array<vec2<f32>, 6>(vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0));
    let k = corner[vi];
    let to = a.xyz - F.cam_pos.xyz;
    let d = length(to);
    let f = to / max(d, 1.0e-3);
    let up0 = select(vec3(0.0, 1.0, 0.0), vec3(1.0, 0.0, 0.0), abs(f.y) > 0.9);
    let right = normalize(cross(up0, f));
    let up = cross(f, right);
    let p = a.xyz + (right * k.x + up * k.y) * size;
    var o: VOut;
    o.pos = to_clip(p);
    o.uv = k;
    o.kind = b.y;
    // Fade as the camera enters a veil and with distance.
    let near = smoothstep(0.3 * size, 1.2 * size, d);
    let far = far_fade(d);
    let slot = i32(b.z + 0.5);
    var col: vec3<f32>;
    if (corona) {
        col = color_at(0.85, fract(b.x), d) * (1.6 + u_pulse());
    } else {
        // Spectral peaks light their own veils; low bands the volume.
        let lit = 0.35 + 0.7 * env_light() + 1.6 * u_peak_sal(slot) + 2.0 * ripple_at(a.xyz, 60.0);
        col = color_at(fract(b.x + 0.1 * f32(slot)), fract(b.x + 0.125 * f32(slot)), d) * lit * (0.15 + 0.85 * F.extra[1].w) * 0.12;
    }
    o.color = col * near * far * select(1.0, 0.0, probe_on());
    return o;
}

@fragment
fn fs_veil(in: VOut) -> FsOut {
    let r2 = dot(in.uv, in.uv);
    var o: FsOut;
    if (r2 > 1.0) {
        discard;
    }
    var k: f32;
    if (in.kind > 0.5) {
        // Corona: bright core falling off as 1/r² past the star's disk.
        k = 0.06 / (r2 + 0.06) * (1.0 - r2);
    } else {
        let n = vnoise3(vec3(in.uv * 2.5, in.color.r * 3.0));
        k = exp(-3.2 * r2) * (0.4 + 0.9 * n) * (1.0 - r2);
    }
    o.color = vec4(finite3(in.color * k), 1.0);
    return o;
}

// -------------------------------------------------------------- stars

@vertex
fn vs_star(@builtin(vertex_index) vi: u32, @location(0) a: vec4<f32>) -> VOut {
    var o: VOut;
    o.kind = 0.0;
    o.uv = vec2(0.0);
    o.color = vec3(0.0);
    // The star's own identity hash and brightness (see `star_word`).
    let h = fract(a.w);
    let b = floor(a.w) / 255.0;
    // Stars drawn: a fraction of the tier's cap (Detail).
    if (h > F.extra[0].z || probe_on()) {
        o.pos = vec4(2.0, 2.0, 2.0, 1.0);
        return o;
    }
    // The segment from where the star is to where it was one exposure ago
    // (the camera moved speed · exposure along z), clipped at the near
    // plane.
    let now = a.xyz;
    var was = a.xyz + vec3(0.0, 0.0, F.extra[0].x * F.extra[0].y);
    let fwd = F.cam[2].xyz;
    let zn = dot(now - F.cam_pos.xyz, fwd);
    var zw = dot(was - F.cam_pos.xyz, fwd);
    let near = 2.0 * NEAR;
    if (zn < near) {
        o.pos = vec4(2.0, 2.0, 2.0, 1.0);
        return o;
    }
    if (zw < near) {
        was = now + (was - now) * ((zn - near) / (zn - zw));
        zw = near;
    }
    let ca = to_clip(now);
    let cb = to_clip(was);
    let sa = ca.xy / ca.w;
    let sb = cb.xy / cb.w;
    let px = vec2(2.0 / F.resolution.x, 2.0 / F.resolution.y);
    var dir = (sb - sa) / px;
    let len = length(dir);
    dir = select(vec2(1.0, 0.0), dir / max(len, 1.0e-6), len > 1.0e-3);
    let side = vec2(-dir.y, dir.x);
    // At least ~0.6 px of Gaussian sigma: a sprite that small keeps its
    // summed brightness as it moves by fractions of a pixel (no shimmer).
    let width = 1.5 + 1.2 * b + 2.5 * F.extra[6].y;
    let corner = array<vec2<f32>, 6>(vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0));
    let k = corner[vi];
    // Along: from a half-width behind the star to a half-width past where
    // it was; across: the width.
    let t = 0.5 + 0.5 * k.x;
    let s = sa + (dir * (mix(-width, len + width, t)) + side * k.y * width) * px;
    let cw = mix(ca.w, cb.w, t);
    let cz = mix(ca.z / ca.w, cb.z / cb.w, t);
    o.pos = vec4(s * cw, cz * cw, cw);
    // In units of the width: along the streak, across it; its length.
    o.uv = vec2(mix(-width, len + width, t), k.y * width) / width;
    o.kind = len / width;
    // Colour: temperature-like by brightness; peaks light their stars;
    // the ripple shell sweeps through them; fainter far away. A longer
    // streak spreads the same light.
    let slot = i32(h * 8.0) % 8;
    let d = length(now - F.cam_pos.xyz);
    let tw = 0.85 + 0.15 * sin(spin_phase() * (2.0 + 5.0 * h) + 40.0 * h);
    // Inverse-square dimming with distance (softened at 120 units): the
    // stars piling up toward the vanishing point stay faint.
    let lit = (0.03 + 1.3 * b * b * b * b) * tw / (1.0 + d * d / 14400.0) * (1.0 + 2.5 * u_peak_sal(slot) + 3.0 * ripple_at(now, 25.0) + 0.6 * u_pulse());
    // Near stars fade out over a distance that grows with the speed (a
    // few frames at any speed), far ones before the window's edge.
    let fade = far_fade(d) * smoothstep(2.0, 24.0 + 0.2 * abs(F.extra[0].x), zn);
    let spread = width / (width + 0.35 * len);
    o.color = color_at(0.5 + 0.5 * fract(h * 7.31), fract(h * 3.7), d) * lit * fade * spread * (1.0 - 0.4 * F.extra[6].w * smoothstep(0.0, 60.0, len));
    return o;
}

@fragment
fn fs_star(in: VOut) -> FsOut {
    // Distance (in widths) to the segment from (0, 0) to (len, 0).
    let x = clamp(in.uv.x, 0.0, in.kind);
    let dw = length(vec2(in.uv.x - x, in.uv.y));
    var o: FsOut;
    o.color = vec4(finite3(in.color * exp(-3.0 * dw * dw)), 1.0);
    return o;
}
