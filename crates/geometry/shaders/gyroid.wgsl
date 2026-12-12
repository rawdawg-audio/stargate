// Engine 10 — Gyroid Ocean (CPU reference: `crate::periodic`). Walls are the
// solid |f − c| < t of a periodic level set in cell coordinates q = k·p:
//   gyroid  f = sin x cos y + sin y cos z + sin z cos x      |∇f| ≤ √6
//   P       f = cos x + cos y + cos z                          |∇f| ≤ √3
//   D       f = cos(x − y) sin z + sin(x + y) cos z            |∇f| ≤ √6
//   helicoid F = x sin(z/a) − y cos(z/a)        |∇F|² ≤ 1 + r²/a² (local),
//            bounded to r < R: the step is also at least r − R
// f is not a distance: each step is the bound g/L with g = |f − c| − t and
// L a bound of |∇f| over the step, and the ray has hit once that bound is
// below the hit tolerance — no step is ever longer than the bound, so no
// wall is stepped over. A sample found inside (rounding) is refined by
// bisection against the previous one.
//
// extra[0]: k (cell frequency), c (level), t (half thickness)
// extra[1]: kind (0 G, 1 P, 2 D, 3 helicoid), steps, max distance (cells), hit tolerance
// extra[2]: helicoid radius R, helicoid a, hit tolerance growth per cell

const MAX_STEPS: i32 = 160;
const BISECTIONS: i32 = 8;
const HELIX_A: f32 = 1.0;

fn kind() -> i32 { return i32(F.extra[1].x + 0.5); }

fn field(q: vec3<f32>) -> f32 {
    let k = kind();
    if (k == 0) { return sin(q.x) * cos(q.y) + sin(q.y) * cos(q.z) + sin(q.z) * cos(q.x); }
    if (k == 1) { return cos(q.x) + cos(q.y) + cos(q.z); }
    if (k == 2) { return cos(q.x - q.y) * sin(q.z) + sin(q.x + q.y) * cos(q.z); }
    return q.x * sin(q.z / HELIX_A) - q.y * cos(q.z / HELIX_A);
}

fn grad(q: vec3<f32>) -> vec3<f32> {
    let k = kind();
    if (k == 0) {
        return vec3(cos(q.x) * cos(q.y) - sin(q.z) * sin(q.x), -sin(q.x) * sin(q.y) + cos(q.y) * cos(q.z), -sin(q.y) * sin(q.z) + cos(q.z) * cos(q.x));
    }
    if (k == 1) { return -sin(q); }
    if (k == 2) {
        let a = sin(q.x - q.y) * sin(q.z);
        let b = cos(q.x + q.y) * cos(q.z);
        return vec3(b - a, a + b, cos(q.x - q.y) * cos(q.z) - sin(q.x + q.y) * sin(q.z));
    }
    let s = sin(q.z / HELIX_A);
    let c = cos(q.z / HELIX_A);
    return vec3(s, -c, (q.x * c + q.y * s) / HELIX_A);
}

fn lip(q: vec3<f32>, reach: f32) -> f32 {
    let k = kind();
    if (k == 1) { return 1.7320508; }
    if (k == 3) {
        let r = length(q.xy) + reach;
        return sqrt(1.0 + r * r / (HELIX_A * HELIX_A));
    }
    return 2.4494897;
}

fn wall(q: vec3<f32>) -> f32 {
    let g = abs(field(q) - F.extra[0].y) - F.extra[0].z;
    if (kind() == 3) { return max(g, length(q.xy) - F.extra[2].x); }
    return g;
}

// A lower bound of the distance to the walls from outside them.
fn step_bound(q: vec3<f32>) -> f32 {
    if (kind() == 3) {
        let g = abs(field(q)) - F.extra[0].z;
        let guess = g / lip(q, 0.0);
        return max(g / lip(q, guess), length(q.xy) - F.extra[2].x);
    }
    return wall(q) / lip(q, 0.0);
}

@fragment
fn fs_main(in: VsFull) -> FsOut {
    let ray = camera_ray(in.pos);
    let k = F.extra[0].x;
    let ro = ray.ro * k;
    let rd = ray.rd;
    let n_steps = i32(F.extra[1].y);
    let max_dist = F.extra[1].z;
    let hit_base = F.extra[1].w;
    let hit_growth = F.extra[2].z;
    var s = 0.0;
    var prev = 0.0;
    var hit = false;
    var used = 0;
    for (var i = 0; i < MAX_STEPS; i = i + 1) {
        if (i >= n_steps) { break; }
        used = i;
        let p = ro + rd * s;
        if (wall(p) < 0.0) {
            if (i > 0) {
                var lo = prev;
                var hi = s;
                for (var j = 0; j < BISECTIONS; j = j + 1) {
                    let mid = 0.5 * (lo + hi);
                    if (wall(ro + rd * mid) < 0.0) { hi = mid; } else { lo = mid; }
                }
                s = hi;
            }
            hit = true;
            break;
        }
        let bound = step_bound(p);
        if (bound < hit_base * (1.0 + hit_growth * s)) {
            hit = true;
            break;
        }
        prev = s;
        s = s + bound;
        if (s > max_dist) { break; }
    }
    var out: FsOut;
    // A ray that found nothing (distance bound or steps spent) is fogged
    // fully: fogging it where its march happened to stop would band.
    let dist = select(max_dist, s, hit) / k;
    if (probe_on()) {
        out.color = vec4(select(-1.0, dist, hit), f32(used), 0.0, 1.0);
        return out;
    }
    // Deep water beyond the walls.
    var col = mix(F.palette[0].rgb * 0.2, F.palette[1].rgb * 0.35, 0.5 + 0.5 * rd.z);
    if (hit) {
        let q = ro + rd * s;
        let side = sign(field(q) - F.extra[0].y);
        let n = normalize(grad(q) * side + vec3(1.0e-6));
        let key = normalize(vec3(0.3, 0.5, 0.8));
        let diff = max(dot(n, key), 0.0);
        let back = max(dot(n, -key), 0.0);
        let rim = pow(1.0 - abs(dot(n, rd)), 3.0);
        // The two labyrinths the surface separates get their own colours.
        // Geometry: periodic coordinate along the cells; depth: ray length.
        let base = color_at(select(0.3, 0.7, side > 0.0) + 0.1 * u_centroid(), dot(q, vec3(0.13, 0.21, 0.08)), dist);
        // Occlusion from the field itself: how much room there is in front
        // of the wall (bounded by the same Lipschitz constant).
        let room = wall(q + n * 0.35) / (0.35 * lip(q, 0.35));
        let ao = 0.35 + 0.65 * clamp(room, 0.0, 1.0);
        col = base * (0.12 + 0.8 * diff + 0.2 * back) * ao * (0.6 + 0.8 * u_band(2));
        col = col + palette(0.9) * rim * ao * (0.25 + 0.9 * u_band(4));
        col = col * (0.75 + 0.6 * u_rms() + 0.4 * u_onset());
    }
    col = fog_mix(col, dist, 0.02 + 0.03 / max(k, 0.05));
    out.color = vec4(finite3(col), 1.0);
    return out;
}
