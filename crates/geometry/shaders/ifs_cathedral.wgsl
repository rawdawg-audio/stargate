// Engine 3 — Mandelbox / IFS Cathedral: box fold + sphere fold + scale
// (Mandelbox) or the Menger sponge IFS, at most 12 iterations, rendered by
// sphere tracing a conservative distance estimate.
//
// extra[0]: scale, box fold limit, minimum radius, fixed radius
// extra[1]: iterations, step limit, hit epsilon, fog (density)

const MAX_DEPTH: i32 = 12;
const MAX_STEPS: i32 = 160;

fn mandelbox(p: vec3<f32>) -> vec2<f32> {
    let s = F.extra[0].x;
    let lim = F.extra[0].y;
    let mr2 = F.extra[0].z * F.extra[0].z;
    let fr2 = F.extra[0].w * F.extra[0].w;
    let iters = i32(F.extra[1].x);
    var z = p;
    var dr = 1.0;
    var trap = 1.0e9;
    for (var i = 0; i < MAX_DEPTH; i = i + 1) {
        if (i >= iters) { break; }
        z = clamp(z, vec3(-lim), vec3(lim)) * 2.0 - z;
        let r2 = dot(z, z);
        var k = 1.0;
        if (r2 < mr2) {
            k = fr2 / mr2;
        } else if (r2 < fr2) {
            k = fr2 / r2;
        }
        z = z * k * s + p;
        dr = dr * k * abs(s) + 1.0;
        trap = min(trap, dot(z, z));
    }
    return vec2(length(z) / abs(dr), sqrt(trap));
}

fn sd_box(q: vec3<f32>, b: f32) -> f32 {
    let d = abs(q) - vec3(b);
    return length(max(d, vec3(0.0))) + min(max(d.x, max(d.y, d.z)), 0.0);
}

fn menger(p_in: vec3<f32>) -> vec2<f32> {
    // Infinite corridor: the sponge repeats every 2 units along z.
    let p = vec3(p_in.xy, p_in.z - 2.0 * floor(p_in.z * 0.5 + 0.5));
    let iters = i32(F.extra[1].x);
    var d = sd_box(p, 1.0);
    var s = 1.0;
    var trap = 0.0;
    for (var i = 0; i < MAX_DEPTH; i = i + 1) {
        if (i >= iters) { break; }
        let a = (p * s - 2.0 * floor(p * s * 0.5)) - vec3(1.0);
        s = s * 3.0;
        let r = abs(vec3(1.0) - 3.0 * abs(a));
        let da = max(r.x, r.y);
        let db = max(r.y, r.z);
        let dc = max(r.z, r.x);
        let c = (min(da, min(db, dc)) - 1.0) / s;
        if (c > d) { trap = f32(i); }
        d = max(d, c);
    }
    // The central corridor (|x|, |y| < 1/3) is empty for every z.
    return vec2(d, trap / 6.0);
}

fn de(p: vec3<f32>) -> vec2<f32> {
    if (u_variant() == 2) {
        return menger(p);
    }
    return mandelbox(p);
}

// The four tetrahedral sample directions.
fn tetra(j: i32) -> vec3<f32> {
    if (j == 0) { return vec3(1.0, -1.0, -1.0); }
    if (j == 1) { return vec3(-1.0, -1.0, 1.0); }
    if (j == 2) { return vec3(-1.0, 1.0, -1.0); }
    return vec3(1.0, 1.0, 1.0);
}

// Tetrahedral gradient. The samples share one loop, so the distance
// estimate (two fold loops) is inlined once here, not four times: HLSL
// compilers inline every call, and WARP compiles a shader on its first
// run, on the GPU timeline, where an older WARP lost the device.
fn normal_at(p: vec3<f32>, h: f32) -> vec3<f32> {
    var g = vec3(0.0);
    for (var j = 0; j < 4; j = j + 1) {
        let k = tetra(j);
        g = g + k * de(p + k * h).x;
    }
    return normalize(g);
}

@fragment
fn fs_main(in: VsFull) -> FsOut {
    let ray = camera_ray(in.pos);
    let limit = min(i32(F.extra[1].y), MAX_STEPS);
    let eps = F.extra[1].z;
    let cone = 0.5 * pixel_angle();
    var t = 0.0;
    var hit = false;
    var trap = 0.0;
    var steps = 0;
    for (var i = 0; i < MAX_STEPS; i = i + 1) {
        if (i >= limit) { break; }
        let d = de(ray.ro + ray.rd * t);
        steps = i;
        // Hit within the analytic tolerance or half a pixel's cone, which-
        // ever is larger: sub-pixel fractal detail is not resolved, so it
        // cannot shimmer as the camera moves.
        if (abs(d.x) < max(eps * (1.0 + t), cone * t)) {
            hit = true;
            trap = d.y;
            break;
        }
        t = t + 0.85 * abs(d.x);
        if (t > 24.0) { break; }
    }
    var out: FsOut;
    if (probe_on()) {
        out.color = vec4(select(-1.0, t, hit), f32(steps), trap, 1.0);
        return out;
    }
    var col = F.palette[0].rgb * 0.5;
    if (hit) {
        let p = ray.ro + ray.rd * t;
        let nrm = normal_at(p, max(max(eps * (1.0 + t) * 0.5, cone * t), 1.0e-4));
        // Light shafts from "windows": a key light and the camera's lamp.
        let key = normalize(vec3(0.3, 0.9, 0.2));
        let diff = max(dot(nrm, key), 0.0);
        let lamp = max(dot(nrm, -ray.rd), 0.0);
        var ao = 0.0;
        for (var k = 1; k <= 5; k = k + 1) {
            let h = 0.015 * f32(k);
            ao = ao + (h - abs(de(p + nrm * h).x)) / f32(k);
        }
        ao = clamp(1.0 - 5.0 * ao, 0.0, 1.0);
        // Smooth in the orbit trap (a fract() here made hard colour bands
        // that aliased).
        // Geometry: smooth orbit-trap bands; depth: ray length.
        let stone = color_at(0.18 + 0.55 * (0.5 + 0.5 * sin(TAU * (trap * 0.35 + 0.1 * u_centroid()))), trap * 0.35, t);
        col = stone * (0.08 + 0.9 * diff + 0.5 * lamp) * ao;
        // Gilded edges catch the high bands.
        let edge = pow(1.0 - lamp, 4.0);
        col = col + palette(0.95) * edge * (0.15 + 1.2 * u_band(5) + 1.6 * u_pulse()) * ao;
        col = col * (0.75 + 0.7 * u_rms());
    }
    col = fog_mix(col, select(t, t * 0.25, u_variant() == 1), 0.06 + 0.45 * F.extra[1].w);
    col = col * (1.0 + 0.35 * u_asym() * screen_uv(in.pos).x);
    out.color = vec4(finite3(col), 1.0);
    return out;
}
