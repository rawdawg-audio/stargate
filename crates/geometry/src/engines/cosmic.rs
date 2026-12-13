//! Engine 14 — Cosmic Odyssey (`shaders/cosmic.wgsl`, world model
//! `crate::cosmos`): a flight along the z axis through a seeded universe
//! streamed in chunks. The engine integrates the position with a smooth,
//! reversible speed of bounded acceleration, carries the camera through
//! the throats of Singularity Passage, keeps the chunk window around the
//! camera (rebuilt only when the camera changes chunk, positions relative
//! to the camera chunk's origin), turns the view toward passing bodies, and
//! turns musical events into a propulsion surge (with a cooldown), a
//! ripple through the stars and wider streaks.

use super::{
    look_at, set_camera, travel_sign, AttrFormat, Blend, DrawData, Engine, PassSpec, QualityLimits, SeedRng, Topology, FULLSCREEN,
};
use crate::cosmos::{
    chunk, chunk_of, passage, region_blend, Body, Chunk, Kind, AHEAD, BEHIND, BODY_SCALE_MAX, CHUNK_LEN, REGION_CHUNKS, SPIN_WRAP,
};
use crate::math::{dot3, norm3, sub3, V3};
use crate::uniforms::FrameUniforms;
use sg_core::scenes::SceneId;
use sg_core::sim::VisualState;
use sg_core::state::Quality;
use std::f64::consts::TAU;

/// Speed at Travel ±1 (units/s) per variant: Interstellar Drift,
/// Relativistic Flight, Beyond Andromeda, Singularity Passage.
pub const BASE_SPEED: [f64; 4] = [140.0, 700.0, 300.0, 200.0];
/// Largest acceleration over the variant's base speed (per second), and
/// with comfort.
pub const ACCEL: f64 = 0.8;
pub const ACCEL_COMFORT: f64 = 0.45;
/// Largest audio boost of the speed over the travel's own speed.
pub const BOOST_MAX: f64 = 1.2;
/// Least time between two propulsion surges (s).
pub const SURGE_COOLDOWN: f64 = 4.0;
/// Speed of a ripple through the stars (units/s).
pub const RIPPLE_SPEED: f64 = 160.0;

/// Body scale for the Scale control (0.71 … 1.3).
pub fn body_scale(scale: f64) -> f64 {
    scale.clamp(0.5, BODY_SCALE_MAX * BODY_SCALE_MAX).sqrt()
}

/// The speed the flight tends to (signed, units/s): the travel's own speed
/// plus the audio boost along its sign (none at Travel 0 or master 0).
pub fn target_speed(variant: usize, travel: f64, boost: f64, comfort: bool) -> f64 {
    let base = BASE_SPEED[variant.min(3)] * if comfort { 0.7 } else { 1.0 };
    let t = travel.clamp(-1.0, 1.0);
    base * (t + travel_sign(t) * boost.clamp(0.0, BOOST_MAX) * (0.3 + t.abs()) * 0.5)
}

/// Largest speed change per second.
pub fn max_accel(variant: usize, comfort: bool) -> f64 {
    BASE_SPEED[variant.min(3)] * if comfort { ACCEL_COMFORT } else { ACCEL }
}

const BODY_ATTRS: [(AttrFormat, u64, u32); 3] = [(AttrFormat::F32x4, 0, 0), (AttrFormat::F32x4, 16, 1), (AttrFormat::F32x4, 32, 2)];
const VEIL_ATTRS: [(AttrFormat, u64, u32); 2] = [(AttrFormat::F32x4, 0, 0), (AttrFormat::F32x4, 16, 1)];
const STAR_ATTRS: [(AttrFormat, u64, u32); 1] = [(AttrFormat::F32x4, 0, 0)];

const fn instanced(
    vs: &'static str,
    fs: &'static str,
    slot: usize,
    stride: u64,
    attrs: &'static [(AttrFormat, u64, u32)],
    blend: Blend,
) -> PassSpec {
    // Surfaces write depth (alpha only fades them out with distance);
    // glows do not.
    let opaque = !matches!(blend, Blend::Additive);
    PassSpec {
        vs_entry: vs,
        fs_entry: fs,
        topology: Topology::TriangleList,
        blend,
        depth_test: true,
        depth_write: opaque,
        slot: Some(slot),
        vertex_stride: 0,
        vertex_attrs: &[],
        instance_stride: stride,
        instance_attrs: attrs,
        vertices_per_instance: 6,
    }
}

/// Sky, bodies, asteroids (true depth, alpha-faded with distance so a
/// chunk entering the window never pops in), then veils and stars
/// (additive, depth-tested).
pub const PASSES: [PassSpec; 5] = [
    PassSpec { fs_entry: "fs_sky", ..FULLSCREEN },
    instanced("vs_body", "fs_body", 0, 48, &BODY_ATTRS, Blend::Alpha),
    instanced("vs_rock", "fs_rock", 1, 48, &BODY_ATTRS, Blend::Alpha),
    instanced("vs_veil", "fs_veil", 2, 32, &VEIL_ATTRS, Blend::Additive),
    instanced("vs_star", "fs_star", 3, 16, &STAR_ATTRS, Blend::Additive),
];

/// A star's fourth instance word: its brightness in 1/255 steps (integer
/// part) and a hash of its identity — chunk and index — in the fraction,
/// so its colour, twinkle and the Detail cull belong to the star, not to
/// its place in the buffer (which shifts with the window).
pub fn star_word(chunk: i64, index: usize, brightness: f64) -> f32 {
    let mut h = (chunk as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (index as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 32;
    let frac = (h >> 48) as f64 / 65536.0;
    ((brightness.clamp(0.0, 1.0) * 255.0).floor() + frac) as f32
}

/// Floats per instance of each slot.
pub const BODY_FLOATS: usize = 12;
pub const ROCK_FLOATS: usize = 12;
pub const VEIL_FLOATS: usize = 8;
pub const STAR_FLOATS: usize = 4;

#[derive(Clone, Debug)]
pub struct Cosmic {
    variant: usize,
    seed: u32,
    /// Position along the axis (world, f64) and the signed speed.
    z: f64,
    speed: f64,
    spin: f64,
    gaze: [f64; 2],
    roll: f64,
    surge: f64,
    since_surge: f64,
    last_change: f64,
    last_accent: f64,
    streak: f64,
    ripple_z: f64,
    ripple_age: f64,
    ripple_gain: f64,
    passage_env: f64,
    passages: u32,
    /// Chunk window: the camera chunk it was built for, its tier, and the
    /// chunks themselves (k, content).
    built: Option<(i64, Quality)>,
    chunks: Vec<(i64, Chunk)>,
    bodies: DrawData,
    rocks: DrawData,
    veils: DrawData,
    stars: DrawData,
    galaxy: V3,
}

impl Cosmic {
    pub fn new(variant: usize, seed: u32) -> Cosmic {
        let mut rng = SeedRng::new(seed, 14);
        let a = rng.range(0.0, TAU);
        let e = rng.range(0.15, 0.5);
        let variant = variant.min(3);
        // Singularity Passage opens on the approach to its first throat.
        let start = rng.range(0.0, CHUNK_LEN);
        let z = (0..64).find_map(|k| crate::cosmos::throat_of(variant, seed, k)).filter(|_| variant == 3).map_or(start, |zt| zt - 520.0);
        Cosmic {
            variant,
            seed,
            z,
            speed: 0.0,
            spin: rng.range(0.0, TAU),
            gaze: [0.0; 2],
            roll: 0.0,
            surge: 0.0,
            since_surge: SURGE_COOLDOWN,
            last_change: 0.0,
            last_accent: 0.0,
            streak: 0.0,
            ripple_z: 0.0,
            ripple_age: 100.0,
            ripple_gain: 0.0,
            passage_env: 0.0,
            passages: 0,
            built: None,
            chunks: Vec::new(),
            bodies: DrawData::default(),
            rocks: DrawData::default(),
            veils: DrawData::default(),
            stars: DrawData::default(),
            galaxy: [e.cos() * a.cos(), e.sin(), e.cos() * a.sin()],
        }
    }

    pub fn variant(&self) -> usize {
        self.variant
    }

    /// World position along the axis, signed speed, passages so far.
    pub fn position(&self) -> (f64, f64, u32) {
        (self.z, self.speed, self.passages)
    }

    /// The chunks alive (k, content).
    pub fn chunks(&self) -> &[(i64, Chunk)] {
        &self.chunks
    }

    /// Origin of the uploaded coordinates (z of the camera chunk's start).
    pub fn origin(&self) -> f64 {
        chunk_of(self.z) as f64 * CHUNK_LEN
    }

    fn bodies_alive(&self) -> impl Iterator<Item = &Body> {
        self.chunks.iter().flat_map(|(_, c)| c.bodies.iter())
    }

    fn rebuild(&mut self, tier: Quality) {
        let k = chunk_of(self.z);
        if self.built == Some((k, tier)) {
            return;
        }
        if self.built.is_some_and(|(_, t)| t != tier) {
            self.chunks.clear();
        }
        self.chunks.retain(|(j, _)| (k - BEHIND..=k + AHEAD).contains(j));
        for j in k - BEHIND..=k + AHEAD {
            if !self.chunks.iter().any(|(i, _)| *i == j) {
                self.chunks.push((j, chunk(self.variant, self.seed, j, tier)));
            }
        }
        self.chunks.sort_by_key(|(j, _)| *j);
        self.built = Some((k, tier));
        let o = k as f64 * CHUNK_LEN;
        let rel = |p: V3| [p[0] as f32, p[1] as f32, (p[2] - o) as f32];
        let version = self.bodies.version + 1;
        let (mut b, mut r, mut v, mut s) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for (j, c) in &self.chunks {
            for x in &c.bodies {
                let p = rel(x.centre);
                b.extend_from_slice(&[p[0], p[1], p[2], x.radius as f32]);
                b.extend_from_slice(&[x.normal[0] as f32, x.normal[1] as f32, x.normal[2] as f32, x.ring as f32]);
                b.extend_from_slice(&[x.kind as u32 as f32, x.tone as f32, if x.throat { 1.0 } else { 0.0 }, 0.0]);
                if x.kind == Kind::Star {
                    // Its corona (scaled with the body in the kernel).
                    v.extend_from_slice(&[p[0], p[1], p[2], (4.0 * x.radius) as f32, x.tone as f32, 1.0, 0.0, 0.0]);
                }
            }
            for x in &c.rocks {
                let p = rel(x.centre);
                r.extend_from_slice(&[p[0], p[1], p[2], x.radius as f32]);
                r.extend(x.quat.iter().map(|q| *q as f32));
                r.extend_from_slice(&[x.axes[0] as f32, x.axes[1] as f32, x.axes[2] as f32, x.spin as f32]);
            }
            for (i, (pos, size, tone)) in c.veils.iter().enumerate() {
                let p = rel(*pos);
                v.extend_from_slice(&[p[0], p[1], p[2], *size as f32, *tone as f32, 0.0, (i % 8) as f32, 0.0]);
            }
            for (i, (pos, bright)) in c.stars.iter().enumerate() {
                let p = rel(*pos);
                s.extend_from_slice(&[p[0], p[1], p[2], star_word(*j, i, *bright)]);
            }
        }
        self.bodies = DrawData { instances: b, version, ..DrawData::default() };
        self.rocks = DrawData { instances: r, version, ..DrawData::default() };
        self.veils = DrawData { instances: v, version, ..DrawData::default() };
        self.stars = DrawData { instances: s, version, ..DrawData::default() };
    }

    /// The body the view turns toward: the largest apparent extent ahead
    /// (in the travel direction) within 600 units; its direction (yaw,
    /// pitch) from the camera.
    fn landmark(&self, scale: f64) -> Option<[f64; 2]> {
        let dir = if self.speed < 0.0 { -1.0 } else { 1.0 };
        self.bodies_alive()
            .filter_map(|b| {
                let dz = (b.centre[2] - self.z) * dir;
                (dz > 20.0 && dz < 600.0).then(|| {
                    let lat = b.centre[0].hypot(b.centre[1]);
                    (b.extent(scale) / (dz * dz + lat * lat).sqrt(), [b.centre[0].atan2(dz), b.centre[1].atan2(dz)])
                })
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, d)| d)
    }

    /// The dark body whose lens is strongest from the camera (largest
    /// radius over distance), relative to the uploaded origin, and whether
    /// it is a throat.
    fn singularity(&self, scale: f64) -> Option<(V3, f64, bool)> {
        let eye = [0.0, 0.0, self.z];
        self.bodies_alive()
            .filter(|b| b.kind == Kind::DarkBody)
            .map(|b| {
                let d = sub3(b.centre, eye);
                (b.drawn_radius(scale) / dot3(d, d).sqrt().max(1e-6), b)
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, b)| ([b.centre[0], b.centre[1], b.centre[2] - self.origin()], b.drawn_radius(scale), b.throat))
    }

    /// Direction of the key light: a seeded direction that turns slowly
    /// with the distance travelled (continuous, so reversible).
    pub fn key_light(&self) -> V3 {
        let a = 0.7 * self.z / (CHUNK_LEN * REGION_CHUNKS as f64) + self.galaxy[0] * 3.0;
        norm3([0.75 * a.cos(), 0.45 + 0.2 * (0.37 * a).sin(), 0.75 * a.sin() - 0.2])
    }
}

impl Engine for Cosmic {
    fn scene(&self) -> SceneId {
        SceneId::CosmicOdyssey
    }

    fn advance(&mut self, vs: &VisualState, limits: &QualityLimits) {
        let c = &vs.controls;
        let d = &vs.direct;
        let dt = vs.dt;
        // Musical change: a propulsion surge, at most once per cooldown.
        self.since_surge += dt;
        if d.change > self.last_change + 0.3 && self.since_surge >= SURGE_COOLDOWN {
            self.surge = 1.0;
            self.since_surge = 0.0;
        }
        self.last_change = d.change;
        self.surge *= (-dt / 1.5).exp();
        // Speed: bounded acceleration toward the target (fast RMS, bass
        // and its attacks boost it along the travel's sign).
        let boost = 0.9 * d.fast_rms + 0.5 * d.bands[0].max(d.bands[1]) + 0.4 * d.bass_attack + 0.6 * self.surge;
        let target = target_speed(self.variant, c.travel, boost, vs.comfort);
        let dv = (target - self.speed).clamp(-max_accel(self.variant, vs.comfort) * dt, max_accel(self.variant, vs.comfort) * dt);
        self.speed += dv;
        let (z, passed) = passage(self.variant, self.seed, self.z, self.z + self.speed * dt);
        if passed {
            self.passages += 1;
            self.passage_env = 1.0;
        }
        self.z = z;
        self.passage_env *= (-dt / 0.6).exp();
        self.spin = (self.spin + dt * (0.15 + 0.5 * c.motion)).rem_euclid(SPIN_WRAP);
        // Transients: wider streaks, and a ripple through the stars.
        self.streak = self.streak.max(d.accent.max(d.high_attack)) * (-dt / 0.25).exp();
        if d.accent > self.last_accent + 0.25 {
            self.ripple_z = self.z;
            self.ripple_age = 0.0;
            self.ripple_gain = d.accent;
        }
        self.last_accent = d.accent;
        self.ripple_age = (self.ripple_age + dt).min(100.0);
        self.rebuild(limits.tier);
        // View: toward the landmark (Symmetry), smoothed; roll (signed).
        let scale = body_scale(c.scale);
        let strength = 0.6 * c.symmetry * if vs.comfort { 0.5 } else { 1.0 };
        let goal =
            self.landmark(scale).map_or([0.0, 0.0], |a| [(a[0] * strength).clamp(-0.45, 0.45), (a[1] * strength).clamp(-0.35, 0.35)]);
        let k = 1.0 - (-dt / if vs.comfort { 2.5 } else { 1.5 }).exp();
        self.gaze = [self.gaze[0] + (goal[0] - self.gaze[0]) * k, self.gaze[1] + (goal[1] - self.gaze[1]) * k];
        self.roll = (self.roll + dt * 0.15 * c.view_roll * if vs.comfort { 0.3 } else { 1.0 }).rem_euclid(TAU);
    }

    fn uniforms(&self, vs: &VisualState, _limits: &QualityLimits, u: &mut FrameUniforms) {
        let c = &vs.controls;
        let d = &vs.direct;
        let o = self.origin();
        let eye = [0.0, 0.0, self.z - o];
        let sway = 0.04 * c.motion;
        let yaw = self.gaze[0] + vs.view[0] + sway * (0.31 * self.spin).sin();
        let pitch = (self.gaze[1] + vs.view[1] + sway * (0.23 * self.spin).cos()).clamp(-1.2, 1.2);
        let fwd = [yaw.sin() * pitch.cos(), pitch.sin(), yaw.cos() * pitch.cos()];
        let (eye, frame) = look_at(eye, [eye[0] + fwd[0], eye[1] + fwd[1], eye[2] + fwd[2]], self.roll);
        set_camera(u, eye, &frame);
        let comfort = if vs.comfort { 0.5 } else { 1.0 };
        let base = BASE_SPEED[self.variant];
        // Streaks: an exposure of up to 60 ms (Deformation), wider on
        // transients; comfort halves them.
        let exposure = (0.06 * c.deformation * comfort).min(150.0 / self.speed.abs().max(1e-6));
        u.extra[0] = [self.speed as f32, exposure as f32, (0.25 + 0.75 * c.detail) as f32, self.variant as f32];
        let (here, next, blend) = region_blend(self.variant, self.seed, self.z);
        u.extra[1] = [here as u32 as f32, next as u32 as f32, blend as f32, c.density as f32];
        let scale = body_scale(c.scale);
        match self.singularity(scale) {
            Some((p, r, throat)) => {
                u.extra[2] = [p[0] as f32, p[1] as f32, p[2] as f32, r as f32];
                u.extra[3][3] = if throat { 1.0 } else { 0.0 };
            }
            None => u.extra[2] = [0.0; 4],
        }
        let l = self.key_light();
        u.extra[3][0] = l[0] as f32;
        u.extra[3][1] = l[1] as f32;
        u.extra[3][2] = l[2] as f32;
        // Aberration of the distant sky (Relativistic Flight): the cinematic
        // speed mapped to β ≤ 0.6, comfort less.
        let beta = if self.variant == 1 { (0.6 * self.speed.abs() / base).min(0.6) * comfort } else { 0.0 };
        let galaxy = [0.35, 0.25, 1.0, 0.3][self.variant];
        u.extra[4] = [scale as f32, self.spin as f32, (beta * self.speed.signum()) as f32, galaxy as f32];
        let rr = RIPPLE_SPEED * self.ripple_age;
        u.extra[5] = [0.0, 0.0, (self.ripple_z - o) as f32, rr as f32];
        let ripple = self.ripple_gain * (-self.ripple_age / 2.5).exp();
        u.extra[6] = [ripple as f32, (self.streak * comfort) as f32, self.passage_env as f32, if vs.comfort { 1.0 } else { 0.0 }];
        u.extra[7] = [self.galaxy[0] as f32, self.galaxy[1] as f32, self.galaxy[2] as f32, (self.seed % 997) as f32];
        // Low bands light the environment (volume); the surge glows.
        let illum = 0.6 * d.bands[0] + 0.4 * d.bands[1] + 0.3 * d.bands[2];
        u.extra[8] = [self.surge as f32, illum.min(1.5) as f32, 0.0, 0.0];
        u.phases[2] = 0.003;
    }

    fn passes(&self) -> &'static [PassSpec] {
        &PASSES
    }

    fn slot(&self, i: usize) -> Option<&DrawData> {
        match i {
            0 => Some(&self.bodies),
            1 => Some(&self.rocks),
            2 => Some(&self.veils),
            3 => Some(&self.stars),
            _ => None,
        }
    }
}
