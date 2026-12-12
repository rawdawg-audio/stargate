// Engine 11 — Quasicrystal (tiles from `crate::quasi`): each instance is a
// tile triangle (A, B, C) in the ground plane (x, z); AB and AC are tile
// edges, BC the internal diagonal. The vertex shader raises it as a prism:
// the top face and the side walls under AB and AC.
//
// instance: a = (A, B), b = (C, kind, star) — kind 0 thin, 1 thick
// (Penrose), 2 square, 3 rhomb (Ammann–Beenker); star = closeness to a
// sun/star centre (0…1).
// extra[0]: edge length, relief, star emphasis, edge glow
// extra[1]: variant, view radius

struct TOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    // Barycentric coordinates (top face; distances to AB and AC follow).
    @location(2) @interpolate(perspective) bary: vec3<f32>,
    @location(3) @interpolate(flat) heights: vec2<f32>,
    // kind, star weight, 1 on the top face / 0 on a wall (flat: helper
    // pixels beyond the triangle see the same value, unlike a barycentric
    // sign test, which made fwidth blow up along the internal diagonal).
    @location(4) @interpolate(flat) info: vec3<f32>,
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

fn tile_height(kind: f32, star: f32) -> f32 {
    let edge = F.extra[0].x;
    let relief = F.extra[0].y;
    if (probe_on()) { return 0.0; }
    let k = i32(kind + 0.5);
    let base = select(0.15, 0.45, k == 1 || k == 2);
    let band = u_band(1 + k);
    return edge * relief * (base + 0.9 * F.extra[0].z * star * (0.6 + u_onset()) + 0.5 * band);
}

@vertex
fn vs_tile(@builtin(vertex_index) vi: u32, @location(0) a: vec4<f32>, @location(1) b: vec4<f32>) -> TOut {
    let pa = a.xy;
    let pb = a.zw;
    let pc = b.xy;
    let h = tile_height(b.z, b.w);
    var o: TOut;
    o.info = vec3(b.z, b.w, 0.0);
    // Triangle heights from C onto AB and from B onto AC (for edge distances).
    let area2 = abs((pb.x - pa.x) * (pc.y - pa.y) - (pb.y - pa.y) * (pc.x - pa.x));
    o.heights = vec2(area2 / max(length(pb - pa), 1.0e-6), area2 / max(length(pc - pa), 1.0e-6));
    var p: vec3<f32>;
    if (vi < 3u) {
        let corners = array<vec2<f32>, 3>(pa, pb, pc);
        let c = corners[vi];
        p = vec3(c.x, h, c.y);
        o.normal = vec3(0.0, 1.0, 0.0);
        o.bary = vec3(f32(vi == 0u), f32(vi == 1u), f32(vi == 2u));
        o.info.z = 1.0;
    } else {
        // Wall under AB (vi 3…8) or AC (vi 9…14), from the ground to h.
        let wall = (vi - 3u) / 6u;
        let k = (vi - 3u) % 6u;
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
        o.bary = vec3(1.0);
    }
    o.world = p;
    o.pos = to_clip(p);
    return o;
}

@fragment
fn fs_tile(in: TOut) -> FsOut {
    var out: FsOut;
    let top = in.info.z > 0.5;
    // Distance (world units) to the nearer tile edge, on the top face.
    let d_ab = in.bary.z * in.heights.x;
    let d_ac = in.bary.y * in.heights.y;
    let d_raw = min(d_ab, d_ac);
    let d_edge = select(1.0e3, d_raw, top);
    if (probe_on()) {
        out.color = vec4(select(-2.0, in.info.x, top), in.info.y, d_edge, 1.0);
        return out;
    }
    let edge = F.extra[0].x;
    let kind = i32(in.info.x + 0.5);
    let star = in.info.y * F.extra[0].z;
    let n = normalize(in.normal);
    let key = normalize(vec3(-0.4, 0.8, 0.3));
    let diff = max(dot(n, key), 0.0);
    // Geometry: tile kind and orientation; depth: distance to the eye.
    var base = color_at(select(0.25, 0.55, kind == 1 || kind == 2) + 0.08 * f32(kind / 2), in.info.y * 0.5 + f32(kind) * 0.25, length(in.world - F.cam_pos.xyz));
    base = mix(base, palette(0.9), 0.6 * star);
    var col = base * (0.18 + 0.8 * diff) * (0.6 + 0.8 * u_band(2 + kind));
    // Edge glow (density), anti-aliased by the screen-space derivative.
    let w = max(0.02 * edge, fwidth(d_raw) * 1.5);
    let line = 1.0 - smoothstep(0.0, w, d_edge);
    col = col + palette(0.95) * line * (0.15 + 1.4 * F.extra[0].w) * (0.5 + u_band(5));
    col = col * (0.75 + 0.6 * u_rms() + 0.5 * star * u_onset());
    col = col + palette(0.95) * line * 1.4 * u_pulse();
    // Ripple: rings spreading across the tiling from the eye.
    col = col * (1.0 + 0.3 * u_ripple() * sin(length(in.world - F.cam_pos.xyz) * 2.0 - F.time.x * 4.0));
    let dist = length(in.world - F.cam_pos.xyz);
    col = fog_mix(col, dist, 2.2 / max(F.extra[1].y, 1.0));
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
    let col = mix(F.palette[0].rgb * 0.6, F.palette[1].rgb * 0.35, smoothstep(-0.2, 0.6, ray.rd.y));
    out.color = vec4(finite3(col), 1.0);
    return out;
}
