// Engine 6 — Hyperspace: genuine 4D polytopes. Each vertex v is rotated by
// the 4×4 matrix `aux` (a product of rotations in the six coordinate
// planes), projected 4D→3D by
//   P(v) = mix(v.xyz · d / (d − v.w), v.xyz, ortho)
// with an eye at distance d on the +w axis (points near the pole w → d are
// faded out instead of blowing up), then drawn through the 3D camera as
// instanced glowing edge quads and vertex sprites (additive, HDR).
//
// extra[0]: 4D eye distance d, ortho blend (symmetry), edge width px,
//           vertex glow (deformation)
// extra[1]: brightness (density), vertex count

struct Proj {
    p: vec3<f32>,
    vis: f32,
    w: f32,
};

fn project4(v: vec4<f32>) -> Proj {
    let r = F.aux * v;
    let d = F.extra[0].x;
    let denom = d - r.w;
    let pole = clamp(denom / (0.25 * d), 0.0, 1.0);
    let k = d / max(denom, 0.25 * d);
    let o = clamp(F.extra[0].y, 0.0, 1.0);
    var pr: Proj;
    pr.p = mix(r.xyz * k, r.xyz, o);
    pr.vis = max(pole, o);
    pr.w = r.w;
    return pr;
}

// World point -> clip space through the Euclidean camera.
fn to_clip(p: vec3<f32>) -> vec4<f32> {
    let rel = p - F.cam_pos.xyz;
    let x = dot(rel, F.cam[0].xyz);
    let y = dot(rel, F.cam[1].xyz);
    let z = max(dot(rel, F.cam[2].xyz), 0.05);
    let focal = 1.6 * max(u_zoom(), 0.05);
    let aspect = F.resolution.x / F.resolution.y;
    let near = 0.05;
    let far = 40.0;
    return vec4(x * focal / aspect, y * focal, clamp((z - near) / (far - near), 0.0, 1.0) * z, z);
}

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) across: f32,
    @location(1) color: vec3<f32>,
};

fn shade(w_avg: f32, vis: f32) -> vec3<f32> {
    // Colour by the 4D depth: the fourth coordinate becomes hue.
    let t = clamp(0.5 + 0.45 * w_avg, 0.0, 1.0);
    let lvl = 0.35 + 0.9 * u_rms() + 0.6 * u_band(4);
    // Geometry: the 4D depth itself folded twice; depth: the 4D eye distance.
    return color_at(0.3 + 0.65 * t, 0.5 + 0.9 * w_avg, 2.0 + w_avg) * vis * lvl * (0.4 + 1.2 * F.extra[1].x);
}

@vertex
fn vs_edge(@builtin(vertex_index) vi: u32, @location(0) a: vec4<f32>, @location(1) b: vec4<f32>) -> VOut {
    let pa = project4(a);
    let pb = project4(b);
    let ca = to_clip(pa.p);
    let cb = to_clip(pb.p);
    let sa = ca.xy / ca.w;
    let sb = cb.xy / cb.w;
    var dir = sb - sa;
    if (length(dir) < 1.0e-6) { dir = vec2(1.0, 0.0); }
    let n = normalize(vec2(-dir.y, dir.x));
    let px = 2.0 / F.resolution.y;
    let half_w = F.extra[0].z * px;
    // Two triangles: corners (end, side).
    let corner = array<vec2<f32>, 6>(vec2(0.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0), vec2(0.0, -1.0), vec2(1.0, 1.0), vec2(0.0, 1.0));
    let c = corner[vi];
    let cs = mix(ca, cb, c.x);
    let s = mix(sa, sb, c.x) + n * c.y * half_w * vec2(F.resolution.y / F.resolution.x, 1.0) * 2.0;
    var o: VOut;
    o.pos = vec4(s * cs.w, cs.z, cs.w);
    o.across = c.y;
    let vis = min(pa.vis, pb.vis);
    o.color = shade(mix(pa.w, pb.w, c.x), vis);
    return o;
}

@vertex
fn vs_vertex(@builtin(vertex_index) vi: u32, @location(0) v: vec4<f32>) -> VOut {
    let pv = project4(v);
    let cv = to_clip(pv.p);
    let corner = array<vec2<f32>, 6>(vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0));
    let c = corner[vi];
    let size = (3.0 + 9.0 * F.extra[0].w + 6.0 * u_onset()) * 2.0 / F.resolution.y;
    var o: VOut;
    o.pos = vec4(cv.xy + c * size * vec2(F.resolution.y / F.resolution.x, 1.0) * cv.w, cv.z, cv.w);
    o.across = length(c);
    o.color = shade(pv.w, pv.vis) * (0.6 + 1.5 * F.extra[0].w);
    return o;
}

@fragment
fn fs_glow(in: VOut) -> FsOut {
    let k = clamp(1.0 - abs(in.across), 0.0, 1.0);
    let glow = k * k * (3.0 - 2.0 * k);
    var o: FsOut;
    if (probe_on()) {
        o.color = vec4(glow, 0.0, 0.0, 1.0);
        return o;
    }
    o.color = vec4(finite3(in.color * glow * 0.6), 1.0);
    return o;
}

// Full-screen background pass is not used; the HDR target is cleared.
