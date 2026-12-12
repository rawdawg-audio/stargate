//! The portal graph of Impossible Cathedral: rigid transforms that glue
//! doorways of one Euclidean chart to each other, so that a closed walk
//! composes to a *non-identity* isometry — a spatial contradiction no
//! Euclidean building can have. This is an explicitly non-physical
//! identification (TDD §3), not an embedding of impossible stairs.
//!
//! * Variant 0, "Ascending loop": a square ring of four ascending stair
//!   flights (each rising H/4) around an open courtyard. One portal at the
//!   last landing glues height H to height 0: going once around composes to
//!   a vertical translation by −H (H, the rise, is a control). Walking
//!   forward, you climb forever.
//! * Variant 1, "Two right turns": a U of three corridors with two right
//!   turns, closed by a portal that rotates by 180°: the loop's holonomy is
//!   a half turn, so you return to the start after turning right only twice.
//! * Variant 2, "Monumental cross halls" (0.2): a nave of square section
//!   (half size [`HALL_A`]) along +x, length [`HALL_L`]. Its end doorway — a
//!   square [`HALL_DOOR`] centred on the axis, so invariant under the roll —
//!   is glued to its start by a quarter roll about the axis: walking through
//!   once turns gravity onto the next face (every face is a walkable floor
//!   with its own architecture), and only four laps close the loop. The
//!   camera's up-vector is transported with the pose ([`camera_frame`]).

use crate::math::{add3, dot3, len3, scale3, sub3, V3};

/// Rays cross at most this many portals (the kernel's bound).
pub const MAX_TRAVERSALS: u32 = 6;
/// Half side of the ring's centreline square.
pub const S: f64 = 7.0;
/// Half width of the walkways.
pub const W: f64 = 1.6;
/// Half size of the cross halls' square section, their length and the half
/// size of their square doorway (variant 2).
pub const HALL_A: f64 = 6.0;
pub const HALL_L: f64 = 28.0;
pub const HALL_DOOR: f64 = 5.0;
/// Eye height above the walked face in the cross halls.
pub const HALL_EYE: f64 = 1.7;

/// The quarter roll about the hall axis (+x): y → z, z → −y.
pub fn quarter_roll() -> Rigid {
    Rigid { r: [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]], t: [0.0; 3] }
}

/// Rise per loop of the ascending variant: `rise(deformation)`.
pub fn rise(deformation: f64) -> f64 {
    3.0 + 9.0 * deformation.clamp(0.0, 1.0)
}

/// `x' = R x + t`, `R` a rotation (columns).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rigid {
    pub r: [V3; 3],
    pub t: V3,
}

impl Rigid {
    pub fn identity() -> Rigid {
        Rigid { r: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], t: [0.0; 3] }
    }

    pub fn translation(t: V3) -> Rigid {
        Rigid { t, ..Rigid::identity() }
    }

    /// Rotation by `a` about the vertical axis through `c`.
    pub fn yaw_about(a: f64, c: V3) -> Rigid {
        let (s, co) = a.sin_cos();
        let r = [[co, 0.0, -s], [0.0, 1.0, 0.0], [s, 0.0, co]];
        let rc = rot(&r, c);
        Rigid { r, t: sub3(c, rc) }
    }

    pub fn point(&self, p: V3) -> V3 {
        add3(rot(&self.r, p), self.t)
    }

    pub fn dir(&self, d: V3) -> V3 {
        rot(&self.r, d)
    }

    pub fn inverse(&self) -> Rigid {
        let rt = [
            [self.r[0][0], self.r[1][0], self.r[2][0]],
            [self.r[0][1], self.r[1][1], self.r[2][1]],
            [self.r[0][2], self.r[1][2], self.r[2][2]],
        ];
        let t = scale3(rot(&rt, self.t), -1.0);
        Rigid { r: rt, t }
    }

    /// `self ∘ other`.
    pub fn compose(&self, other: &Rigid) -> Rigid {
        Rigid { r: std::array::from_fn(|c| rot(&self.r, other.r[c])), t: self.point(other.t) }
    }

    /// Orthonormal columns with determinant +1.
    pub fn is_rigid(&self, eps: f64) -> bool {
        let c = &self.r;
        let ortho = (0..3).all(|i| (0..3).all(|j| (dot3(c[i], c[j]) - if i == j { 1.0 } else { 0.0 }).abs() < eps));
        let det = dot3(c[0], crate::math::cross(c[1], c[2]));
        ortho && (det - 1.0).abs() < eps
    }

    pub fn is_identity(&self, eps: f64) -> bool {
        let i = Rigid::identity();
        (0..3).all(|c| (0..3).all(|k| (self.r[c][k] - i.r[c][k]).abs() < eps)) && len3(self.t) < eps
    }
}

fn rot(r: &[V3; 3], v: V3) -> V3 {
    add3(add3(scale3(r[0], v[0]), scale3(r[1], v[1])), scale3(r[2], v[2]))
}

/// A one-way doorway: a rectangle on a plane; rays crossing it along
/// `normal` are moved by `to`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Portal {
    pub center: V3,
    pub normal: V3,
    /// Half extents along the in-plane axes `u` (horizontal) and vertical.
    pub half_u: f64,
    pub half_v: f64,
    pub u: V3,
    pub to: Rigid,
}

impl Portal {
    /// If the segment `p → p + d·len` crosses the doorway along the normal,
    /// returns the distance to the crossing.
    pub fn crossing(&self, p: V3, d: V3, len: f64) -> Option<f64> {
        let dn = dot3(d, self.normal);
        if dn <= 1e-9 {
            return None;
        }
        let t = dot3(sub3(self.center, p), self.normal) / dn;
        if t < 0.0 || t > len {
            return None;
        }
        let q = sub3(add3(p, scale3(d, t)), self.center);
        let (a, b) = (dot3(q, self.u), q[1]);
        (a.abs() <= self.half_u && b.abs() <= self.half_v).then_some(t)
    }
}

/// Path parameter at which the camera crosses the ascending loop's portal.
pub const T0: f64 = W / (2.0 * S);

/// The portals of a variant: the glued doorway and its reverse.
pub fn portals(variant: usize, h: f64) -> Vec<Portal> {
    if variant == 2 {
        // The end doorway (plane x = L, heading +x) → the start (x = 0),
        // rolled a quarter turn about the axis.
        let to = Rigid { t: [-HALL_L, 0.0, 0.0], ..quarter_roll() };
        let src =
            Portal { center: [HALL_L, 0.0, 0.0], normal: [1.0, 0.0, 0.0], half_u: HALL_DOOR, half_v: HALL_DOOR, u: [0.0, 0.0, 1.0], to };
        let dst = Portal {
            center: [0.0, 0.0, 0.0],
            normal: [-1.0, 0.0, 0.0],
            half_u: HALL_DOOR,
            half_v: HALL_DOOR,
            u: [0.0, 0.0, 1.0],
            to: to.inverse(),
        };
        return vec![src, dst];
    }
    let (src, to) = if variant == 0 {
        // Top landing (height H, corner (−S, −S)) → start of flight 0
        // (height 0), across the plane x = −S + W heading +x.
        let to = Rigid::translation([0.0, -h, 0.0]);
        (Portal { center: [-S + W, h + 1.6, -S], normal: [1.0, 0.0, 0.0], half_u: W * 0.85, half_v: 1.6, u: [0.0, 0.0, 1.0], to }, to)
    } else {
        // End of corridor 2 (heading −x at z = +S) → start of corridor 0
        // (heading +x at z = −S): a half turn about the vertical axis
        // through (−S + W, ·, 0).
        let to = Rigid::yaw_about(std::f64::consts::PI, [-S + W, 0.0, 0.0]);
        (Portal { center: [-S + W, 1.6, S], normal: [-1.0, 0.0, 0.0], half_u: W * 0.85, half_v: 1.6, u: [0.0, 0.0, 1.0], to }, to)
    };
    let dst = Portal {
        center: to.point(src.center),
        normal: scale3(to.dir(src.normal), -1.0),
        half_u: src.half_u,
        half_v: src.half_v,
        u: to.dir(src.u),
        to: to.inverse(),
    };
    vec![src, dst]
}

/// The isometry a walk once around the loop composes to.
pub fn loop_holonomy(variant: usize, h: f64) -> Rigid {
    // The loop crosses the source portal exactly once.
    portals(variant, h)[0].to
}

/// CPU reference of the kernel's ray transport: advances `dist` along the
/// ray in steps, crossing at most `MAX_TRAVERSALS` portals. Returns the
/// final point, direction and the number of portals crossed.
pub fn transport(variant: usize, h: f64, p: V3, d: V3, dist: f64, step: f64) -> (V3, V3, u32) {
    transport_through(&portals(variant, h), p, d, dist, step)
}

/// [`transport`] through an arbitrary portal set (tests use a portal that
/// feeds a ray back into itself to exercise the traversal cap).
pub fn transport_through(ps: &[Portal], mut p: V3, mut d: V3, dist: f64, step: f64) -> (V3, V3, u32) {
    let mut left = dist;
    let mut crossed = 0;
    while left > 1e-12 {
        let len = step.min(left);
        let mut moved = false;
        if crossed < MAX_TRAVERSALS {
            for portal in ps {
                if let Some(t) = portal.crossing(p, d, len) {
                    let q = add3(p, scale3(d, t + 1e-6));
                    p = portal.to.point(q);
                    d = portal.to.dir(d);
                    left -= t + 1e-6;
                    crossed += 1;
                    moved = true;
                    break;
                }
            }
        }
        if !moved {
            p = add3(p, scale3(d, len));
            left -= len;
        }
    }
    (p, d, crossed)
}

/// Number of sides of a variant's loop (its path parameter's period). In
/// the cross halls a "side" is one lap of the nave, and the camera's path
/// closes after four (the roll's order).
pub fn sides(variant: usize) -> f64 {
    match variant {
        0 => 4.0,
        1 => 3.0,
        _ => 4.0,
    }
}

/// The camera's floor point, heading and up at path parameter `tau`. In
/// variants 0 and 1 up is +y; in the cross halls lap `k = ⌊tau⌋` walks the
/// face rolled k quarter turns, `HALL_EYE` above it on its centre line, and
/// crossing the doorway maps the end of lap k onto the start of lap k + 1
/// exactly (the portal's transform applied to the whole pose).
pub fn camera_frame(variant: usize, h: f64, tau: f64) -> (V3, V3, V3) {
    if variant != 2 {
        let (p, d) = camera_path(variant, h, tau);
        return (p, d, [0.0, 1.0, 0.0]);
    }
    let t = tau.rem_euclid(4.0);
    let lap = (t.floor() as usize).min(3);
    let x = HALL_L * (t - lap as f64);
    let mut point = [x, -HALL_A, 0.0];
    let mut up = [0.0, 1.0, 0.0];
    let r = quarter_roll();
    for _ in 0..lap {
        point = r.point(point);
        up = r.dir(up);
    }
    (point, [1.0, 0.0, 0.0], up)
}

const HEADINGS: [V3; 4] = [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [0.0, 0.0, -1.0]];

/// Floor position and heading of the camera at path parameter `tau`
/// (wrapped by the loop's period: wrapping is the portal crossing). The
/// heading turns smoothly through each corner; the height follows the
/// stairs' ramp in variant 0.
pub fn camera_path(variant: usize, h: f64, tau: f64) -> (V3, V3) {
    if variant == 2 {
        let (p, d, _) = camera_frame(variant, h, tau);
        return (p, d);
    }
    let t = tau.rem_euclid(sides(variant));
    let side = (t.floor() as usize).min(3);
    let f = t - side as f64;
    let mut pos = if variant == 0 {
        match side {
            0 => [-S + 2.0 * S * f, 0.0, -S],
            1 => [S, 0.0, -S + 2.0 * S * f],
            2 => [S - 2.0 * S * f, 0.0, S],
            _ => [-S, 0.0, S - 2.0 * S * f],
        }
    } else {
        // Corridor 0 starts at the doorway (x = −S + W); corridor 2 ends there.
        let l = 2.0 * S - W;
        match side {
            0 => [-S + W + l * f, 0.0, -S],
            1 => [S, 0.0, -S + 2.0 * S * f],
            _ => [S - l * f, 0.0, S],
        }
    };
    let mut dir = HEADINGS[side];
    // Turning through corner k (between sides k−1 and k), |t − k| < T0.
    let corners: &[f64] = if variant == 0 { &[0.0, 1.0, 2.0, 3.0, 4.0] } else { &[1.0, 2.0] };
    for &k in corners {
        if (t - k).abs() < T0 {
            let a = (t - (k - T0)) / (2.0 * T0);
            let a = a * a * (3.0 - 2.0 * a);
            let (i, o) = (HEADINGS[(k as usize + 3) % 4], HEADINGS[k as usize % 4]);
            let ang = a * std::f64::consts::FRAC_PI_2;
            dir = add3(scale3(i, ang.cos()), scale3(o, ang.sin()));
        }
    }
    if variant == 0 {
        pos[1] = stair_ramp(t, h);
    }
    (pos, dir)
}

/// The camera's floor height on the ascending loop of rise `h`: landings
/// at corner k at h·k/4 (the top landing, corner 0, at h until the portal
/// at T0), and a straight ramp along each flight (within one riser of the
/// kernel's twelve steps).
pub fn stair_ramp(t: f64, h: f64) -> f64 {
    let t = t.rem_euclid(4.0);
    if t < T0 || t > 4.0 - T0 {
        return h;
    }
    let k = t.round();
    if (t - k).abs() < T0 {
        return h * k / 4.0;
    }
    let side = t.floor();
    let f = ((t - side - T0) / (1.0 - 2.0 * T0)).clamp(0.0, 1.0);
    h * (side + f) / 4.0
}

/// CPU twin of the kernel's `hall_sdf` (variant 2): a lower bound of the
/// distance from `p` to the cross halls' solid for column spacing
/// `spacing` (the kernel's `extra[12].y`). Tests use it to prove the eye's
/// clearance and to check the GPU's hits.
pub fn hall_distance(p: V3, spacing: f64) -> f64 {
    let (u, w, face) = hall_face(p);
    let mut d = u;
    let xin = (1.2 - p[0]).max(p[0] - (HALL_L - 1.2));
    let sp = spacing * 1.6;
    let cell = p[0] - sp * ((p[0] / sp).floor() + 0.5);
    let mut dec: f64 = 1.0e3;
    match face {
        0 => {
            let spring = 2.4;
            let col = ((cell * cell + (w.abs() - 2.2).powi(2)).sqrt() - 0.25).max(u - spring);
            let arch = (((w.abs() - 0.35).powi(2) + (u - spring).max(0.0).powi(2)).sqrt() - 1.85).abs() - 0.12;
            let rib = arch.max(cell.abs() - 0.14).max(spring - 0.05 - u);
            dec = col.min(rib);
        }
        2 => {
            let bay = sp * 2.0;
            let xb = p[0] - bay * (p[0] / bay).floor();
            let k = (xb / bay * 6.0).floor();
            let len = bay / 6.0;
            for dk in -1..=1 {
                let kk = (k + dk as f64).clamp(0.0, 5.0);
                let hgt = 0.35 * (kk + 1.0);
                let qx = xb - (kk + 0.5) * len;
                let qy = u - 0.5 * hgt;
                let (dx, dy) = (qx.abs() - 0.5 * len, qy.abs() - 0.5 * hgt);
                let b = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0);
                dec = dec.min(b.max((w.abs() - 2.3).abs() - 0.75));
            }
        }
        _ => {
            dec = (cell.abs() - 0.15).max(w.abs() - 4.8).max(u - 0.45);
        }
    }
    dec = dec.max(xin);
    d = d.min(dec);
    d = d.min((HALL_A - u - w.abs()) * std::f64::consts::FRAC_1_SQRT_2 + 0.35);
    let door = HALL_DOOR - p[1].abs().max(p[2].abs());
    let endw = ((p[0] - HALL_L + 0.2).abs() - 0.4).min((p[0] + 0.2).abs() - 0.4).max(door);
    d.min(endw)
}

/// Face-local coordinates in the cross halls: height above the nearest
/// face, position across it, face index (0: y = −A, 1: z = −A, 2: y = +A,
/// 3: z = +A); the quarter roll maps face k's (u, w) onto face k + 1's.
pub fn hall_face(p: V3) -> (f64, f64, usize) {
    if p[1].abs() >= p[2].abs() {
        if p[1] < 0.0 {
            (p[1] + HALL_A, p[2], 0)
        } else {
            (HALL_A - p[1], -p[2], 2)
        }
    } else if p[2] < 0.0 {
        (p[2] + HALL_A, -p[1], 1)
    } else {
        (HALL_A - p[2], p[1], 3)
    }
}
