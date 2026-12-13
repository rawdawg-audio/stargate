// Engine 11 — Quasicrystal (tiles from `crate::quasi`): each instance is a
// tile triangle (A, B, C) in the ground plane (x, z); AB and AC are tile
// edges, BC the internal diagonal. The vertex shader raises it as a prism:
// the top face and the side walls under AB and AC.
//
// instance: a = (A, B), b = (C, kind, star) — kind 0 thin, 1 thick
// (Penrose), 2 square, 3 rhomb (Ammann–Beenker); star = closeness to a
// sun/star centre (0…1); c = (orientation class, district φ², district φ⁴
// or window depth, 0).
// extra[0]: edge length, relief, star emphasis, edge glow
// extra[1]: variant, view radius, tallest tower (world units)
//
// 0.2: the top is a tapered cap — two faces over the tile edges AB and AC
// meeting at an apex over the rhomb's centre (the midpoint of BC), so the
// internal diagonal is a fold, never an edge, and never glows. Heights:
// tile kind, the tile's districts (exact tiles of the inflated tilings,
// or its window depth), the music's pitch-class energy dealt over the
// orientation classes, stars, bands; capped at extra[1].z. Probe mode
// draws everything flat. Colour waves run along each orientation class
// with the flow (artistic).

struct TOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    // The tile triangle's corners (flat: exact edge distances anywhere on
    // the cap, and the same in helper pixels, so fwidth stays small).
    @location(2) @interpolate(flat) ab: vec4<f32>,
    @location(3) @interpolate(flat) cc: vec2<f32>,
    // kind, star weight, orientation class, 1 on the cap / 0 on a wall.
    @location(4) @interpolate(flat) info: vec4<f32>,
    // district, class energy.
    @location(5) @interpolate(flat) tower: vec2<f32>,
};

fn to_clip(p: vec3<f32>) -> vec4<f32> {
    let rel = p - F.cam_pos.xyz;
    let x = dot(rel, F.cam[0].xyz);
    let y = dot(rel, F.cam[1].xyz);
    let z = max(dot(rel, F.cam[2].xyz), 0.02);
    let focal = 1.6 * max(u_zoom(), 0.05);
    let aspect = F.resolution.x / F.resolution.y;
    return vec4(x * focal / aspect, y * focal, clamp((z - 0.02) / 200.0, 0.0, 1.0) * z, z);
}

fn n_classes() -> i32 {
    return select(5, 8, i32(F.extra[1].x + 0.5) == 1);
}

// The music's pitch-class energy dealt over the orientation classes.
fn class_energy(cls: f32) -> f32 {
    let n = n_classes();
    let c = i32(cls + 0.5);
    var e = 0.0;
    for (var b = 0; b < 12; b = b + 1) {
        if (b % n == c) {
            e = e + u_chroma(b);
        }
    }
    return e;
}

fn district(h2: f32, h4: f32) -> f32 {
    return h4 * h4 * h4 + 0.6 * h2 * h2 * h2 * h2;
}

fn tile_height(kind: f32, star: f32, energy: f32, dist: f32) -> f32 {
    let edge = F.extra[0].x;
    let relief = F.extra[0].y;
    if (probe_on()) { return 0.0; }
    let k = i32(kind + 0.5);
    let base = select(0.15, 0.45, k == 1 || k == 2);
    let band = u_band(1 + k);
    let h = edge * relief * (base + dist * (2.6 + 1.2 * u_change()) + 5.0 * energy + 1.6 * F.extra[0].z * star * (0.6 + u_onset()) + 0.5 * band);
    return min(h, F.extra[1].z * 0.8);
}

@vertex
fn vs_tile(@builtin(vertex_index) vi: u32, @location(0) a: vec4<f32>, @location(1) b: vec4<f32>, @location(2) c: vec4<f32>) -> TOut {
    let pa = a.xy;
    let pb = a.zw;
    let pc = b.xy;
    let dist = district(c.y, c.z);
    let energy = class_energy(c.x);
    let h = tile_height(b.z, b.w, energy, dist);
    let edge = F.extra[0].x;
    let relief = F.extra[0].y;
    let apex = select(min(h + edge * relief * (0.25 + 0.6 * dist + 0.8 * energy), F.extra[1].z), 0.0, probe_on());
    let pm = 0.5 * (pb + pc);
    var o: TOut;
    o.ab = vec4(pa, pb);
    o.cc = pc;
    o.info = vec4(b.z, b.w, c.x, 0.0);
    o.tower = vec2(dist, energy);
    var p: vec3<f32>;
    if (vi < 6u) {
        // Cap faces (A, B, M') and (A, M', C).
        let face = vi / 3u;
        let k = vi % 3u;
        let q0 = vec3(pa.x, h, pa.y);
        let q1 = select(vec3(pb.x, h, pb.y), vec3(pm.x, apex, pm.y), face == 1u);
        let q2 = select(vec3(pm.x, apex, pm.y), vec3(pc.x, h, pc.y), face == 1u);
        p = select(select(q2, q1, k == 1u), q0, k == 0u);
        var n = normalize(cross(q1 - q0, q2 - q0) + vec3(0.0, 1.0e-6, 0.0));
        if (n.y < 0.0) { n = -n; }
        o.normal = n;
        o.info.w = 1.0;
    } else {
        // Wall under AB (vi 6…11) or AC (vi 12…17), from the ground to h.
        let wall = (vi - 6u) / 6u;
        let k = (vi - 6u) % 6u;
        let e1 = select(pb, pc, wall == 1u);
        let other = select(pc, pb, wall == 1u);
        let q = array<vec2<f32>, 6>(vec2(0.0, 1.0), vec2(1.0, 1.0), vec2(1.0, 0.0), vec2(0.0, 1.0), vec2(1.0, 0.0), vec2(0.0, 0.0));
        let s = q[k];
        let g = mix(pa, e1, s.x);
        p = vec3(g.x, h * s.y, g.y);
        let along = normalize(e1 - pa);
        var n2 = vec2(-along.y, along.x);
        if (dot(n2, other - pa) > 0.0) { n2 = -n2; }
        o.normal = vec3(n2.x, 0.0, n2.y);
    }
    o.world = p;
    o.pos = to_clip(p);
    return o;
}

fn seg_dist(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let ab = b - a;
    let t = clamp(dot(p - a, ab) / max(dot(ab, ab), 1.0e-12), 0.0, 1.0);
    return length(p - a - ab * t);
}

@fragment
fn fs_tile(in: TOut) -> FsOut {
    var out: FsOut;
    let top = in.info.w > 0.5;
    // Distance (world units) to the nearer tile edge (AB or AC), on the cap.
    let g = in.world.xz;
    let d_raw = min(seg_dist(g, in.ab.xy, in.ab.zw), seg_dist(g, in.ab.xy, in.cc));
    let d_edge = select(1.0e3, d_raw, top);
    if (probe_on()) {
        out.color = vec4(select(-2.0, in.info.x, top), in.info.y, d_edge, 1.0);
        return out;
    }
    let edge = F.extra[0].x;
    let kind = i32(in.info.x + 0.5);
    let star = in.info.y * F.extra[0].z;
    let cls = in.info.z;
    let n = normalize(in.normal);
    let key = normalize(vec3(-0.4, 0.8, 0.3));
    let diff = max(dot(n, key), 0.0);
    let dist = length(in.world - F.cam_pos.xyz);
    let nc = f32(n_classes());
    // Geometry: orientation class and district; depth: distance to the eye.
    var base = color_at(select(0.25, 0.55, kind == 1 || kind == 2) + 0.08 * f32(kind / 2) + 0.3 * in.tower.x, cls / nc + 0.37 * in.tower.x, dist);
    base = mix(base, palette(0.9), 0.6 * star);
    // Crystal: darker walls, brighter faceted caps; height brightens.
    let lift = clamp(in.world.y / max(F.extra[1].z, 1.0e-3), 0.0, 1.0);
    var col = base * (0.08 + 0.8 * diff) * select(0.4, 1.0, top) * (0.6 + 0.8 * u_band(2 + kind % 4)) * (0.7 + 0.8 * lift);
    // Colour waves along each orientation class, travelling with the flow;
    // brighter where the music feeds that class.
    let ang = PI * cls / nc;
    let wdir = vec2(cos(ang), sin(ang));
    let wave = pow(0.5 + 0.5 * sin(TAU * (dot(g, wdir) / (7.0 * edge) - 1.2 * u_flow())), 10.0);
    let wcol = color_at(fract(cls / nc + 0.5 * in.tower.x), fract(cls / nc + 0.13), dist);
    col = col + wcol * wave * (0.2 + 2.5 * in.tower.y + 1.2 * u_pulse()) * select(0.35, 1.0, top);
    // Edge glow (density), anti-aliased by the screen-space derivative.
    let w = max(0.02 * edge, fwidth(d_raw) * 1.5);
    let line = 1.0 - smoothstep(0.0, w, d_edge);
    col = col + palette(0.95) * line * (0.15 + 1.4 * F.extra[0].w) * (0.5 + u_band(5));
    col = col * (0.75 + 0.6 * u_rms() + 0.5 * star * u_onset());
    col = col + palette(0.95) * line * 1.4 * u_pulse();
    // Ripple: rings spreading across the tiling from the eye.
    col = col * (1.0 + 0.3 * u_ripple() * sin(dist * 2.0 / max(edge, 0.05) - F.time.x * 4.0));
    // Haze toward the horizon tone of the sky.
    let haze = F.palette[0].rgb * 0.5 + palette(0.65) * 0.035;
    col = mix(haze, col, exp(-dist * 2.0 / max(F.extra[1].y, 1.0)));
    out.color = vec4(finite3(col), 1.0);
    return out;
}

@fragment
fn fs_sky(in: VsFull) -> FsOut {
    var out: FsOut;
    if (probe_on()) {
        out.color = vec4(-1.0, 0.0, 0.0, 1.0);
        return out;
    }
    let ray = camera_ray(in.pos);
    let rd = ray.rd;
    // Deep sky, a glowing horizon, slow aurora curtains and a few stars.
    var col = mix(F.palette[0].rgb * 0.5 + palette(0.65) * 0.035, F.palette[0].rgb * 0.15, smoothstep(-0.05, 0.45, rd.y));
    let az = atan2(rd.z, rd.x);
    let curtain = pow(0.5 + 0.5 * sin(az * 5.0 + 0.8 * u_flow() + 2.0 * sin(az * 2.0)), 6.0) * smoothstep(0.05, 0.25, rd.y) * smoothstep(0.7, 0.3, rd.y);
    col = col + palette(fract(az / TAU + 0.3)) * curtain * (0.06 + 0.25 * u_band(4));
    let cell = floor(vec2(az * 120.0, rd.y * 120.0));
    let star = step(0.997, hash1(cell + u_seed()));
    col = col + palette(0.95) * star * 0.6 * smoothstep(0.1, 0.3, rd.y);
    out.color = vec4(finite3(col), 1.0);
    return out;
}
