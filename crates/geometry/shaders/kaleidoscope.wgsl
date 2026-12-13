// Engine 13 — Kaleidoscopic Infinity (CPU twin: `crate::kaleido`). Each
// screen point p = rot2(θ_g)·uv·scale has log-polar coordinates ρ = ln r, θ;
// after a log-spiral twist θ − twist·ρ the angle is folded into one mirror
// wedge of D_N, f(θ) = |mod(θ + α, 2α) − α|, α = π/N, and every field reads
// only (ρ, folded angle): the picture is invariant under the N rotations and
// N reflections of D_N (acting on the twisted coordinates). A change of N
// cross-fades two exact patterns (two bounded evaluations; the mixture is
// not D_N and is not claimed to be). The centre is finite: below the core
// radius the field is constant and fades out.
//
// extra[0]: N on screen, N faded to, fade, layers
// extra[1]: global rotation, twist, scale, density
// extra[2]: log-depth travel, ripple age (s), ripple gain
// extra[3]: Julia c (x, y), iterations
//
// Colour: each layer / chamber / orbit band takes its own palette coordinate
// and spectral region, lit by its own spectral peak (layer i ↔ peak slot i);
// transients send a ripple ring outward; everything is emission on black.

const CORE: f32 = 0.02;
const MAX_LAYERS: i32 = 6;
const PRISM_ITERS: i32 = 20;

fn kfold(theta: f32, n: f32) -> f32 {
    let a = PI / n;
    let m = theta + a - 2.0 * a * floor((theta + a) / (2.0 * a));
    return abs(m - a);
}

fn kline(v: f32, sharp: f32) -> f32 {
    return pow(max(1.0 - abs(2.0 * v - 1.0), 0.0), sharp);
}

struct KOut {
    col: vec3<f32>,
    f: f32,
    tf: f32,
};

// One exact D_N pattern for order n at point p.
fn kfield(p: vec2<f32>, n: f32) -> KOut {
    var o: KOut;
    let r = max(length(p), CORE);
    let rho = log(r);
    let theta = atan2(p.y, p.x) - F.extra[1].y * rho;
    let tf = kfold(theta, n);
    let alpha = PI / n;
    let a = tf / alpha;
    let dens = F.extra[1].w;
    let travel = F.extra[2].x;
    let v = u_variant();
    var col = vec3(0.0);
    var f = 0.0;
    if (v == 0) {
        // Chromatic Mandala: nested contour layers on log scales.
        let layers = min(i32(F.extra[0].w), MAX_LAYERS);
        for (var i = 0; i < MAX_LAYERS; i = i + 1) {
            if (i >= layers) { break; }
            let fi = f32(i);
            let rho_i = rho * (1.0 + 0.25 * fi) - travel * (0.6 + 0.2 * fi) + 0.37 * fi;
            let rc = rho_i * (0.6 + 1.2 * dens);
            let ring = fract(rc);
            let petal = cos(PI * a * (1.0 + f32(i % 3)));
            let vv = 0.5 + 0.5 * sin(TAU * ring + 2.0 * petal);
            let l = kline(vv, 3.0);
            f = f + l;
            // Contours finer than about two pixels fade (near the centre the
            // log scale compresses them): colour only, the field is exact.
            let aa = clamp(0.25 / max(fwidth(rc), 1.0e-4), 0.0, 1.0);
            let ci = color_at(fract(fi / f32(max(layers, 1)) + 0.3 * a + 0.08 * rho_i), fract(0.137 * fi + 0.31 * a), -rho);
            col = col + ci * (l * aa + 0.06 * vv) * (0.3 + 2.0 * u_peak_sal(i) + 1.2 * u_pulse()) / (1.0 + 0.3 * fi);
        }
    } else if (v == 1) {
        // Infinite Mirror Tunnel: nested regular N-gon chambers in log depth.
        let z = -rho + travel;
        let dd = 1.2 + 2.0 * dens;
        let idx = floor(z * dd);
        let turned = kfold(tf + idx * alpha, n);
        let poly = log(cos(alpha - turned) / cos(alpha));
        let w = (z * dd - idx) - poly * dd;
        let wall = kline(fract(w), 8.0);
        let spoke = kline(cos(PI * a) * 0.5 + 0.5, 12.0);
        f = wall + 0.5 * spoke;
        // Deeper chambers (toward the centre) dim into the distance.
        let depth = clamp(-rho * 0.35, 0.0, 1.0);
        let slot = i32(abs(idx)) % 8;
        let cw = color_at(fract(0.17 * idx + 0.2 * a), fract(0.137 * idx + 0.05), -rho);
        col = cw * wall * (0.4 + 2.0 * u_peak_sal(slot) + 1.2 * u_pulse()) * (0.35 + 0.65 * (1.0 - depth));
        col = col + palette(0.85) * spoke * 0.25 * (0.4 + u_band(5));
    } else {
        // Fractal Prism: a bounded Julia iteration on the folded point.
        var z = vec2(r * cos(tf), r * sin(tf)) * 1.6;
        let c = F.extra[3].xy;
        var trap = 1.0e9;
        var it = 0.0;
        for (var i = 0; i < PRISM_ITERS; i = i + 1) {
            z = vec2(z.x * z.x - z.y * z.y, 2.0 * z.x * z.y) + c;
            let m = dot(z, z);
            trap = min(trap, sqrt(m));
            it = it + 1.0;
            if (m > 16.0) { break; }
        }
        f = exp(-trap * 2.5);
        let band = i32(it) % 8;
        let cp = color_at(fract(0.3 * f + it * 0.05 + 0.2 * a), fract(it * 0.0625 + 0.1 * a), -rho);
        col = cp * (f * (0.6 + 2.0 * u_peak_sal(band) + 1.2 * u_pulse()) + 0.08 * exp(-it * 0.2));
    }
    // The finite centre.
    let core = smoothstep(CORE, 4.0 * CORE, length(p));
    o.col = col * core;
    o.f = f;
    o.tf = tf;
    return o;
}

@fragment
fn fs_main(in: VsFull) -> FsOut {
    var out: FsOut;
    let uv = screen_uv(in.pos);
    let p = rot2(F.extra[1].x) * uv * F.extra[1].z;
    let fade = F.extra[0].z;
    let n_main = select(F.extra[0].x, F.extra[0].y, fade >= 1.0);
    let a = kfield(p, n_main);
    if (probe_on()) {
        out.color = vec4(a.f, n_main, a.tf, 1.0);
        return out;
    }
    var col = a.col;
    // Crossing to another N: a second exact pattern, faded in.
    if (fade < 1.0 && F.extra[0].y != F.extra[0].x) {
        let b = kfield(p, F.extra[0].y);
        col = mix(col, b.col, fade);
    }
    // A transient's ripple ring running outward, and the routed ripple.
    let r = length(p);
    let age = F.extra[2].y;
    let rr = 0.08 * exp(2.2 * age);
    let ring = exp(-pow((log(max(r, CORE)) - log(rr)) / 0.08, 2.0)) * F.extra[2].z * exp(-age * 1.2);
    col = col + palette(0.9) * ring * 1.5;
    col = col * (1.0 + 0.35 * u_ripple() * sin(log(max(r, CORE)) * 8.0 - 3.0 * u_flow()));
    col = col * (0.75 + 0.5 * u_rms());
    out.color = vec4(finite3(col), 1.0);
    return out;
}
