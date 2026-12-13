// Engine 2 — Mandelbulb: spherical-power recurrence with a derivative
// distance *estimate*, sphere-traced conservatively (step factor 0.6–0.9,
// pixel-cone hit threshold, fixed upper bounds on steps and iterations).
//
// extra[0]: power, iterations, polar twist, field scale
// extra[1]: hit epsilon, step limit, trap colouring (symmetry), fog (density)
// extra[2]: step factor (power-dependent, see `bulb::step_factor`)

const MAX_ITERS: i32 = 12;
const MAX_STEPS: i32 = 160;

fn bulb(p_in: vec3<f32>) -> vec2<f32> {
    let n = F.extra[0].x;
    let iters = i32(F.extra[0].y);
    let twist = F.extra[0].z;
    let p = p_in;
    var z = p;
    var dr = 1.0;
    var trap = 1.0e9;
    for (var i = 0; i < MAX_ITERS; i = i + 1) {
        if (i >= iters) { break; }
        let r = length(z);
        if (r > 2.0) { break; }
        trap = min(trap, r);
        let theta = acos(clamp(z.z / max(r, 1.0e-20), -1.0, 1.0)) + twist;
        let phi = atan2(z.y, z.x);
        dr = pow(r, n - 1.0) * n * dr + 1.0;
        let zr = pow(r, n);
        z = zr * vec3(sin(theta * n) * cos(phi * n), sin(theta * n) * sin(phi * n), cos(theta * n)) + p;
    }
    let r = max(length(z), 1.0e-20);
    return vec2(0.5 * max(log(r), 0.0) * r / max(dr, 1.0e-20), trap);
}

fn de(p: vec3<f32>) -> vec2<f32> {
    let s = max(F.extra[0].w, 0.05);
    let d = bulb(p / s);
    return vec2(d.x * s, d.y);
}

fn normal_at(p: vec3<f32>, h: f32) -> vec3<f32> {
    let k = vec2(1.0, -1.0);
    return normalize(k.xyy * de(p + k.xyy * h).x + k.yyx * de(p + k.yyx * h).x + k.yxy * de(p + k.yxy * h).x + k.xxx * de(p + k.xxx * h).x);
}

@fragment
fn fs_main(in: VsFull) -> FsOut {
    let ray = camera_ray(in.pos);
    let eps = F.extra[1].x;
    let limit = min(i32(F.extra[1].y), MAX_STEPS);
    var t = 0.5;
    var hit = false;
    var trap = 0.0;
    var steps = 0;
    for (var i = 0; i < MAX_STEPS; i = i + 1) {
        if (i >= limit) { break; }
        let p = ray.ro + ray.rd * t;
        let d = de(p);
        steps = i;
        if (d.x < eps * t) {
            hit = true;
            trap = d.y;
            break;
        }
        t = t + F.extra[2].x * d.x;
        if (t > 8.0) { break; }
    }
    var out: FsOut;
    if (probe_on()) {
        out.color = vec4(select(-1.0, t, hit), f32(steps), trap, 1.0);
        return out;
    }
    let sky = mix(F.palette[0].rgb, F.palette[1].rgb * 0.25, 0.5 + 0.5 * ray.rd.y);
    var col = sky * (0.6 + 0.8 * u_band(0));
    if (hit) {
        let p = ray.ro + ray.rd * t;
        let nrm = normal_at(p, max(eps * t * 0.5, 1.0e-4));
        let light = normalize(vec3(0.6, 0.8, -0.3));
        let diff = max(dot(nrm, light), 0.0);
        // Ambient occlusion from five DE samples along the normal.
        var ao = 0.0;
        for (var k = 1; k <= 5; k = k + 1) {
            let h = 0.02 * f32(k);
            ao = ao + (h - de(p + nrm * h).x) / f32(k);
        }
        ao = clamp(1.0 - 4.0 * ao, 0.0, 1.0);
        // Geometry: azimuth spiralling outward around the bulb; depth: ray length.
        let tcol = color_at(clamp(0.2 + 0.75 * fract(trap * (1.0 + 2.0 * F.extra[1].z) + 0.1 * u_centroid()), 0.0, 1.0),
            atan2(p.z, p.x) / TAU + 0.6 * length(p), t);
        let rim = pow(1.0 - max(dot(nrm, -ray.rd), 0.0), 3.0);
        col = tcol * (0.12 + 1.1 * diff) * ao + palette(0.9) * rim * (0.2 + 0.8 * u_band(5));
        col = col * (0.8 + 0.6 * u_rms());
        col = fog_mix(col, t - 1.0, 0.05 + 0.4 * F.extra[1].w);
    }
    col = col * (1.0 + 0.15 * u_ripple() * sin(t * 20.0 - F.time.x * 4.0));
    out.color = vec4(finite3(col), 1.0);
    return out;
}
