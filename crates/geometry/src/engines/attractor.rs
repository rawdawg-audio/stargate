//! Engine 9 — Chaotic Attractor (`shaders/attractor.wgsl`, CPU reference
//! `crate::attractors`): a preallocated pool of seeded particles integrated
//! with fixed-step RK4 on the documented ODEs. Each particle keeps a short
//! ring of its own past states; the trails drawn are those real trajectory
//! samples (no random walk, no smoothing). A particle that escapes or turns
//! non-finite is reset deterministically to the state of a living one.

use super::{look_at, orbit, set_camera, AttrFormat, Blend, DrawData, Engine, PassSpec, QualityLimits, SeedRng, Topology};
use crate::attractors::{rk4, System};
use crate::math::{add3, V3};
use crate::uniforms::FrameUniforms;
use sg_core::scenes::SceneId;
use sg_core::sim::VisualState;
use sg_core::state::Quality;
use std::f64::consts::TAU;

/// The pool, allocated once (TDD: ≤ 32768 on the desktop tier).
pub const POOL: usize = 32768;
/// Past samples kept per particle (trail segments drawn per particle).
pub const HISTORY: usize = 5;
/// RK4 steps per frame are capped; time beyond the cap is dropped (the
/// motion slows instead of the frame stalling).
pub const MAX_STEPS_PER_FRAME: usize = 24;
/// Particle-steps per frame are capped too (CPU budget on the render
/// thread); like the step cap, the excess slows the motion.
pub const MAX_PARTICLE_STEPS: usize = 131_072;
/// Floats per trail instance: (p0, age0), (p1, age1).
pub const INSTANCE_FLOATS: usize = 8;

const TRAIL_ATTRS: [(AttrFormat, u64, u32); 2] = [(AttrFormat::F32x4, 0, 0), (AttrFormat::F32x4, 16, 1)];

pub const PASSES: [PassSpec; 1] = [PassSpec {
    vs_entry: "vs_trail",
    fs_entry: "fs_trail",
    topology: Topology::TriangleList,
    blend: Blend::Additive,
    depth_test: false,
    depth_write: false,
    slot: Some(0),
    vertex_stride: 0,
    vertex_attrs: &[],
    instance_stride: (INSTANCE_FLOATS * 4) as u64,
    instance_attrs: &TRAIL_ATTRS,
    vertices_per_instance: 6,
}];

/// Particle cap of a quality tier.
pub fn tier_cap(tier: Quality) -> usize {
    match tier {
        Quality::Low => 8192,
        Quality::Medium => 16384,
        Quality::High => POOL,
    }
}

/// Active particles for the detail control within the tier's cap.
pub fn active_count(tier: Quality, detail: f64) -> usize {
    let cap = tier_cap(tier);
    ((cap as f64 * (0.15 + 0.85 * detail.clamp(0.0, 1.0))).round() as usize).clamp(256, cap)
}

#[derive(Clone, Debug)]
pub struct Attractor {
    system: System,
    states: Vec<V3>,
    /// `HISTORY` past samples per particle, oldest at `head`.
    history: Vec<[f32; 3]>,
    head: usize,
    active: usize,
    /// System time not yet integrated (fixed step accumulator).
    pending: f64,
    /// Steps since the last history sample, and the sampling interval.
    since_sample: usize,
    every: usize,
    resets: u64,
    centre: V3,
    radius: f64,
    yaw: f64,
    data: DrawData,
    version: u64,
}

impl Attractor {
    pub fn new(variant: usize, seed: u32) -> Attractor {
        let system = System::of_variant(variant);
        let p0 = system.param_for_scale(1.0);
        let h = system.step();
        let mut rng = SeedRng::new(seed, 9);
        // One long reference trajectory (after a transient) supplies every
        // particle's start; a seeded shuffle spreads any prefix of the pool
        // over the whole attractor, and a tiny jitter separates them.
        let mut v = system.start();
        v = add3(v, [rng.range(-1e-3, 1e-3), rng.range(-1e-3, 1e-3), rng.range(-1e-3, 1e-3)]);
        for _ in 0..(100.0 / h) as usize {
            v = rk4(system, p0, v, h);
        }
        let spacing = 3;
        let mut states = Vec::with_capacity(POOL);
        for _ in 0..POOL {
            for _ in 0..spacing {
                v = rk4(system, p0, v, h);
            }
            states.push(v);
        }
        for i in (1..POOL).rev() {
            let j = (rng.next_u64() % (i as u64 + 1)) as usize;
            states.swap(i, j);
        }
        for s in &mut states {
            let j = 1e-6 * (1.0 + len_scale(system));
            *s = add3(*s, [rng.range(-j, j), rng.range(-j, j), rng.range(-j, j)]);
        }
        let history = states.iter().flat_map(|s| std::iter::repeat_n(f32x3(*s), HISTORY)).collect();
        let (centre, radius) = bounds(&states[..4096]);
        Attractor {
            system,
            states,
            history,
            head: 0,
            active: 0,
            pending: 0.0,
            since_sample: 0,
            every: 1,
            resets: 0,
            centre,
            radius,
            yaw: rng.range(0.0, TAU),
            data: DrawData::default(),
            version: 0,
        }
    }

    pub fn system(&self) -> System {
        self.system
    }

    pub fn states(&self) -> &[V3] {
        &self.states
    }

    /// For tests: corrupt particle states to exercise the reset.
    pub fn states_mut(&mut self) -> &mut [V3] {
        &mut self.states
    }

    pub fn active(&self) -> usize {
        self.active
    }

    pub fn resets(&self) -> u64 {
        self.resets
    }

    /// Integrates `steps` fixed RK4 steps of every active particle at
    /// parameter `p`, sampling the history every `every` steps.
    pub fn integrate(&mut self, p: f64, steps: usize, every: usize) {
        let h = self.system.step();
        for _ in 0..steps {
            for i in 0..self.active {
                self.states[i] = rk4(self.system, p, self.states[i], h);
            }
            self.since_sample += 1;
            if self.since_sample >= every {
                self.since_sample = 0;
                for i in 0..self.active {
                    self.history[i * HISTORY + self.head] = f32x3(self.states[i]);
                }
                self.head = (self.head + 1) % HISTORY;
            }
        }
        self.reset_escaped(p);
    }

    /// Deterministic reset: an escaped or non-finite particle takes the
    /// state of the nearest following living particle, and its trail
    /// collapses onto that state (no streak across the jump).
    fn reset_escaped(&mut self, p: f64) {
        let n = self.active;
        for i in 0..n {
            if !self.system.escaped(p, self.states[i]) {
                continue;
            }
            let donor = (1..n).map(|k| (i + k) % n).find(|&j| !self.system.escaped(p, self.states[j]));
            let s = match donor {
                Some(j) => self.states[j],
                None => self.system.start(),
            };
            // Offset so the copy separates from its donor (chaos does the rest).
            let e = 1e-6 * (1.0 + len_scale(self.system)) * (1.0 + (i % 7) as f64);
            self.states[i] = add3(s, [e, -e, e]);
            for k in 0..HISTORY {
                self.history[i * HISTORY + k] = f32x3(self.states[i]);
            }
            self.resets += 1;
        }
    }

    fn activate(&mut self, n: usize) {
        // Newly active particles were frozen: collapse their trails.
        for i in self.active..n {
            for k in 0..HISTORY {
                self.history[i * HISTORY + k] = f32x3(self.states[i]);
            }
        }
        self.active = n;
    }

    fn build(&mut self) {
        let n = self.active;
        let mut inst = std::mem::take(&mut self.data.instances);
        inst.clear();
        inst.reserve(n * HISTORY * INSTANCE_FLOATS);
        let (c, r) = (self.centre, 1.0 / self.radius.max(1e-9));
        let world = |v: [f32; 3]| -> [f32; 3] {
            // System z is up on screen: (x, y, z) → (x, z, −y), a rotation
            // (a swap would mirror the attractor and flip its handedness).
            [((v[0] as f64 - c[0]) * r) as f32, ((v[2] as f64 - c[2]) * r) as f32, (-(v[1] as f64 - c[1]) * r) as f32]
        };
        for i in 0..n {
            let ring = &self.history[i * HISTORY..(i + 1) * HISTORY];
            // Oldest → newest, then newest → the current state.
            let mut prev = world(ring[self.head]);
            for k in 1..=HISTORY {
                let (next, age) = if k < HISTORY {
                    (world(ring[(self.head + k) % HISTORY]), 1.0 - k as f32 / HISTORY as f32)
                } else {
                    (world(f32x3(self.states[i])), 0.0)
                };
                let age0 = age + 1.0 / HISTORY as f32;
                inst.extend([prev[0], prev[1], prev[2], age0, next[0], next[1], next[2], age]);
                prev = next;
            }
        }
        self.version += 1;
        self.data = DrawData { instances: inst, version: self.version, ..DrawData::default() };
    }
}

fn len_scale(s: System) -> f64 {
    match s {
        System::Lorenz | System::Rossler => 10.0,
        System::Aizawa => 1.0,
        System::Thomas => 3.0,
    }
}

fn f32x3(v: V3) -> [f32; 3] {
    [v[0] as f32, v[1] as f32, v[2] as f32]
}

/// Centre of the bounding box and its half-diagonal-ish radius (the largest
/// half extent), over finite states.
fn bounds(states: &[V3]) -> (V3, f64) {
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for s in states.iter().filter(|s| s.iter().all(|x| x.is_finite())) {
        for k in 0..3 {
            lo[k] = lo[k].min(s[k]);
            hi[k] = hi[k].max(s[k]);
        }
    }
    if lo[0] > hi[0] {
        return ([0.0; 3], 1.0);
    }
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
    let r = (0..3).map(|k| (hi[k] - lo[k]) / 2.0).fold(1e-6, f64::max);
    (c, r)
}

impl Engine for Attractor {
    fn scene(&self) -> SceneId {
        SceneId::ChaoticAttractor
    }

    fn advance(&mut self, vs: &VisualState, limits: &QualityLimits) {
        let c = &vs.controls;
        let s = self.system;
        let p = s.param_for_scale(c.scale);
        let n = active_count(limits.tier, c.detail);
        if n != self.active {
            if n > self.active {
                self.activate(n);
            } else {
                self.active = n;
            }
        }
        // Integration speed: turns of the attractor per second.
        let turns = 0.06 + 0.6 * c.deformation.clamp(0.0, 1.0) + 0.15 * c.motion.clamp(0.0, 2.0);
        let h = s.step();
        self.pending += vs.dt.max(0.0) * turns * s.turn_time();
        let budget = (MAX_PARTICLE_STEPS / self.active.max(1)).max(1);
        let steps = ((self.pending / h).floor() as usize).min(MAX_STEPS_PER_FRAME).min(budget);
        self.pending = (self.pending - steps as f64 * h).min(h * MAX_STEPS_PER_FRAME as f64);
        // Trail persistence: the ring spans 0.04 … 0.5 of a turn.
        let span = (0.04 + 0.46 * c.density.clamp(0.0, 1.0)) * s.turn_time();
        let every = ((span / HISTORY as f64 / h).round() as usize).max(1);
        self.every = every;
        if steps > 0 {
            self.integrate(p, steps, every);
        }
        // Frame the cloud: its bounding box, followed smoothly.
        let (bc, br) = bounds(&self.states[..self.active.min(4096)]);
        let k = 1.0 - (-vs.dt.max(0.0) / 1.5).exp();
        self.centre = std::array::from_fn(|i| self.centre[i] + (bc[i] - self.centre[i]) * k);
        self.radius += (br - self.radius) * k;
        self.yaw = (self.yaw + vs.dt * (0.02 + 0.25 * c.symmetry + 0.05 * c.motion)).rem_euclid(TAU);
        self.build();
    }

    fn uniforms(&self, vs: &VisualState, _limits: &QualityLimits, u: &mut FrameUniforms) {
        let c = &vs.controls;
        // A slow orbit that breathes in and out (parallax between the layers
        // of filaments), its pitch drifting over and under the cloud.
        let comfort = if vs.comfort { 0.6 } else { 1.0 };
        let dist = 2.4 + 0.4 * (0.37 * self.yaw).sin() - 0.5 * c.travel.abs();
        let pitch = 0.22 + comfort * 0.28 * (self.yaw * 0.5).sin() + vs.view[1];
        let eye = orbit([0.0, 0.0, 0.0], dist, self.yaw + vs.view[0], pitch);
        let (eye, frame) = look_at(eye, [0.0, 0.0, 0.0], 0.15 * c.view_roll);
        set_camera(u, eye, &frame);
        // Brightness per segment falls with the particle count (additive
        // blending: the sum grows with it).
        let gain = 45.0 * (self.active.max(1) as f64).powf(-0.85);
        // Phase within the sampling interval: the trail ages continuously
        // (the oldest segment fades out as the next sample approaches), so
        // the total brightness does not pulse at the sampling rate.
        let phase = (self.since_sample as f64 / self.every.max(1) as f64).clamp(0.0, 1.0);
        u.extra[0] = [gain as f32, HISTORY as f32, self.active as f32, phase as f32];
    }

    fn passes(&self) -> &'static [PassSpec] {
        &PASSES
    }

    fn slot(&self, i: usize) -> Option<&DrawData> {
        (i == 0).then_some(&self.data)
    }
}
