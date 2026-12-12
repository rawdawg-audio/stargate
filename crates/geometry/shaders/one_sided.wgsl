// Engine 7 — One-Sided Universe: the Möbius strip (u ∈ [0,2π), v ∈ [−1,1],
// seam (u+2π, v) ~ (u, −v)) and two Klein bottle immersions (figure-8 with
// (u+2π, v) ~ (u, −v); the classic bottle with (u+π, v) ~ (u, π−v)). The
// mesh comes from the CPU parametrization; the vertex shader adds a ripple
// that is odd across the seam (sin(3πu/period + φ)), so the displaced
// surface still closes. Faces are lit from both sides; markers travel along
// u and switch sides each time they cross the seam.
//
// extra[0]: strip width, ripple amplitude, ripple phase, opacity (density)
// extra[1]: surface kind, u period

struct SOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) n: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) world: vec3<f32>,
};

fn to_clip(p: vec3<f32>) -> vec4<f32> {
    let rel = p - F.cam_pos.xyz;
    let x = dot(rel, F.cam[0].xyz);
    let y = dot(rel, F.cam[1].xyz);
    let z = max(dot(rel, F.cam[2].xyz), 0.05);
    let focal = 1.6 * max(u_zoom(), 0.05);
    let aspect = F.resolution.x / F.resolution.y;
    return vec4(x * focal / aspect, y * focal, clamp((z - 0.05) / 40.0, 0.0, 1.0) * z, z);
}

fn ripple(uv: vec2<f32>) -> f32 {
    let kind = i32(F.extra[1].x + 0.5);
    let period = F.extra[1].y;
    let u = uv.x * period;
    let k = TAU / period;
    let along = sin(1.5 * k * u + F.extra[0].z);
    var across: f32;
    if (kind == 0) {
        across = cos(0.5 * PI * (uv.y * 2.0 - 1.0));
    } else if (kind == 1) {
        across = cos(uv.y * TAU) + 0.3;
    } else {
        across = cos(uv.y * TAU - 0.5 * PI) + 0.3;
    }
    return along * across;
}

@vertex
fn vs_surface(@location(0) p: vec3<f32>, @location(1) n: vec3<f32>, @location(2) uv: vec2<f32>) -> SOut {
    let amp = F.extra[0].y * (0.5 + u_band(2));
    let q = p + n * amp * ripple(uv);
    var o: SOut;
    o.pos = to_clip(q);
    o.n = n;
    o.uv = uv;
    o.world = q;
    return o;
}

@fragment
fn fs_surface(in: SOut, @builtin(front_facing) front: bool) -> FsOut {
    // Two-sided lighting: the surface has only one side globally, so the
    // visible face is decided by the view, which is continuous everywhere.
    var n = normalize(in.n);
    let view = normalize(F.cam_pos.xyz - in.world);
    if (dot(n, view) < 0.0) { n = -n; }
    let light = normalize(vec3(0.4, 0.8, 0.3));
    let diff = max(dot(n, light), 0.0);
    let rim = pow(1.0 - max(dot(n, view), 0.0), 3.0);
    // Grid lines in parameter space: u lines run across the seam.
    let gu = abs(fract(in.uv.x * 24.0) - 0.5);
    let gv = abs(fract(in.uv.y * 8.0) - 0.5);
    let grid = smoothstep(0.42, 0.5, max(gu, gv));
    // Geometry: across the strip (v); depth: distance from the eye.
    let base = color_at(0.2 + 0.7 * fract(in.uv.x + 0.1 * u_centroid()), in.uv.y, length(in.world - F.cam_pos.xyz));
    let side_tint = select(0.75, 1.0, front);
    var col = base * (0.12 + 0.9 * diff) * side_tint * (0.6 + 0.7 * u_band(3));
    col = col + palette(0.95) * grid * (0.25 + 0.9 * u_band(5)) + palette(0.8) * rim * 0.5;
    var o: FsOut;
    if (probe_on()) {
        o.color = vec4(in.uv, select(-1.0, 1.0, front), 1.0);
        return o;
    }
    o.color = vec4(finite3(col), clamp(F.extra[0].w, 0.0, 1.0));
    return o;
}

struct MOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) q: vec2<f32>,
    @location(1) color: vec3<f32>,
};

@vertex
fn vs_marker(@builtin(vertex_index) vi: u32, @location(0) a: vec4<f32>, @location(1) b: vec4<f32>) -> MOut {
    let corner = array<vec2<f32>, 6>(vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0));
    let c = corner[vi];
    let clip = to_clip(a.xyz);
    let size = (0.06 + 0.04 * u_onset()) * F.resolution.y / F.resolution.y;
    var o: MOut;
    o.pos = vec4(clip.xy + c * size * vec2(F.resolution.y / F.resolution.x, 1.0) * 1.6 * max(u_zoom(), 0.05), clip.z, clip.w);
    o.q = c;
    // Side +1 and side −1 get complementary colours: after a loop the
    // marker returns with the other colour (it is on the other face).
    let hue = select(0.85, 0.35, a.w > 0.0);
    o.color = palette(hue) * (1.5 + 1.5 * u_rms()) * (0.7 + 0.3 * b.x);
    return o;
}

@fragment
fn fs_marker(in: MOut) -> FsOut {
    if (probe_on()) { discard; }
    let r = length(in.q);
    let g = exp(-r * r * 4.0) * step(r, 1.0);
    var o: FsOut;
    o.color = vec4(finite3(in.color * g), 1.0);
    return o;
}
