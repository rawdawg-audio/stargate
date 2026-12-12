//! Deterministic musical fixtures (original synthesis, no recordings): notes,
//! chords, inharmonic clusters, dynamics, bursts and a synthetic decaying
//! tail, with known event times. Shared by the tests (`#[path]`) and by
//! `cargo xtask co-measure`, so the measurements and the tests hear the same
//! audio.
//!
//! Level matching: every segment of a [`sequence`] is normalized to the same
//! stereo RMS `(L² + R²)/2` over its steady interior (the cross-fades
//! excluded), so a change between segments is a change of pitch content, not
//! of loudness. [`steady_rms_db`] measures it.
#![allow(dead_code)]

use std::f64::consts::TAU;

/// Default fixture sample rate.
pub const RATE: u32 = 48_000;
/// Cross-fade between segments (equal power).
pub const XFADE_S: f64 = 0.025;

pub fn midi_hz(m: f64) -> f64 {
    440.0 * 2f64.powf((m - 69.0) / 12.0)
}

/// Note name → MIDI number (C4 = 60), e.g. "A3", "F#4", "Eb4".
pub fn note(name: &str) -> f64 {
    let b = name.as_bytes();
    let pc = match b[0] {
        b'C' => 0,
        b'D' => 2,
        b'E' => 4,
        b'F' => 5,
        b'G' => 7,
        b'A' => 9,
        b'B' => 11,
        _ => panic!("bad note {name}"),
    };
    let (acc, rest) = match b.get(1) {
        Some(b'#') => (1, &name[2..]),
        Some(b'b') => (-1, &name[2..]),
        _ => (0, &name[1..]),
    };
    let oct: i32 = rest.parse().expect("octave");
    (12 * (oct + 1) + pc + acc) as f64
}

pub fn hz(name: &str) -> f64 {
    midi_hz(note(name))
}

/// Spectral make-up of a voice.
#[derive(Clone, Copy, Debug)]
pub enum Timbre {
    /// `partials` harmonics with amplitude `k^-tilt`.
    Harmonic { partials: usize, tilt: f64 },
    /// Partials at the given ratios of the fundamental (bells, metal), amplitude `1/(1+i)`.
    Inharmonic(&'static [f64]),
}

/// A bell-like inharmonic partial set (original ratios, not a measured instrument).
pub const BELL: &[f64] = &[1.0, 2.76, 5.40, 8.93, 13.34];
/// A soft synth pad voice.
pub const PAD: Timbre = Timbre::Harmonic { partials: 8, tilt: 1.2 };

/// One steady segment.
#[derive(Clone, Debug)]
pub struct Segment {
    pub hz: Vec<f64>,
    pub seconds: f64,
    pub timbre: Timbre,
}

impl Segment {
    pub fn notes(names: &[&str], seconds: f64) -> Segment {
        Segment { hz: names.iter().map(|n| hz(n)).collect(), seconds, timbre: PAD }
    }
}

/// Stereo audio with the sample times of its events.
#[derive(Clone, Debug)]
pub struct Fixture {
    pub name: String,
    pub rate: u32,
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    /// Event times in seconds (segment changes, bursts, level steps).
    pub events: Vec<f64>,
    pub note: String,
}

impl Fixture {
    pub fn seconds(&self) -> f64 {
        self.left.len() as f64 / self.rate as f64
    }
}

fn phase_of(f: f64, k: usize, ch: usize) -> f64 {
    // Deterministic, frequency-dependent start phase.
    let x = (f * 1000.0) as u64 ^ (k as u64) << 20 ^ (ch as u64) << 40;
    let mut z = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    (z >> 11) as f64 / (1u64 << 53) as f64 * TAU
}

/// Synthesizes a voice set for `n` samples starting at absolute time `t0`.
fn voices(hz: &[f64], timbre: Timbre, t0: f64, n: usize, rate: u32) -> (Vec<f64>, Vec<f64>) {
    let fs = rate as f64;
    let nyq = 0.45 * fs;
    let mut l = vec![0.0; n];
    let mut r = vec![0.0; n];
    for (v, &f0) in hz.iter().enumerate() {
        // Slight stereo detune and spread give a real stereo image.
        let detune = 1.0 + 0.0012 * (v as f64 - 0.5 * (hz.len() as f64 - 1.0));
        let partials: Vec<(f64, f64)> = match timbre {
            Timbre::Harmonic { partials, tilt } => (1..=partials).map(|k| (f0 * k as f64, (k as f64).powf(-tilt))).collect(),
            Timbre::Inharmonic(ratios) => ratios.iter().enumerate().map(|(i, q)| (f0 * q, 1.0 / (1.0 + i as f64))).collect(),
        };
        for (k, (f, a)) in partials.iter().enumerate() {
            if *f >= nyq {
                continue;
            }
            let (pl, pr) = (phase_of(*f, k, 0), phase_of(*f, k, 1));
            let wl = TAU * f / fs;
            let wr = TAU * f * detune / fs;
            for i in 0..n {
                let t = t0 * fs + i as f64;
                l[i] += a * (wl * t + pl).sin();
                r[i] += a * (wr * t + pr).sin();
            }
        }
    }
    (l, r)
}

fn ms(l: &[f64], r: &[f64]) -> f64 {
    let n = l.len().max(1) as f64;
    l.iter().zip(r).map(|(a, b)| 0.5 * (a * a + b * b)).sum::<f64>() / n
}

/// Renders `segs` back to back, each normalized to `rms_dbfs` over its
/// steady interior, joined by equal-power cross-fades centred on the
/// boundaries. Events = boundary times.
pub fn sequence(name: &str, segs: &[Segment], rms_dbfs: f64, rate: u32) -> Fixture {
    let fs = rate as f64;
    let xf = (XFADE_S * fs).round() as usize;
    let total: usize = segs.iter().map(|s| (s.seconds * fs).round() as usize).sum();
    let mut l = vec![0.0f64; total];
    let mut r = vec![0.0f64; total];
    let target = 10f64.powf(rms_dbfs / 10.0);
    let mut start = 0usize;
    let mut events = Vec::new();
    for (i, s) in segs.iter().enumerate() {
        let len = (s.seconds * fs).round() as usize;
        // Extend by half a cross-fade on each inner side.
        let pre = if i == 0 { 0 } else { xf / 2 };
        let post = if i + 1 == segs.len() { 0 } else { xf - xf / 2 };
        let a = start - pre;
        let n = len + pre + post;
        let (mut vl, mut vr) = voices(&s.hz, s.timbre, a as f64 / fs, n, rate);
        let g = (target / ms(&vl[pre..pre + len], &vr[pre..pre + len]).max(1e-30)).sqrt();
        for j in 0..n {
            // Equal-power fades over the overlap.
            let mut w = 1.0;
            if j < 2 * pre && i > 0 {
                w *= (0.5 * std::f64::consts::PI * j as f64 / (2 * pre) as f64).sin();
            }
            let from_end = n - 1 - j;
            if from_end < 2 * post && i + 1 < segs.len() {
                w *= (0.5 * std::f64::consts::PI * from_end as f64 / (2 * post) as f64).sin();
            }
            vl[j] *= g * w;
            vr[j] *= g * w;
        }
        for j in 0..n {
            let k = a + j;
            if k < total {
                l[k] += vl[j];
                r[k] += vr[j];
            }
        }
        if i > 0 {
            events.push(start as f64 / fs);
        }
        start += len;
    }
    let to32 = |v: Vec<f64>| v.into_iter().map(|x| x as f32).collect();
    Fixture {
        name: name.into(),
        rate,
        left: to32(l),
        right: to32(r),
        events,
        note: format!("{} segments at {rms_dbfs} dBFS stereo RMS", segs.len()),
    }
}

/// `base` unchanged before `at − XFADE_S/2`, then an equal-power cross-fade
/// into `seg` (normalized to the RMS `base` has just before `at`) for the
/// rest of the fixture. Paired renders of `base` and the result are
/// therefore bit-identical up to the change, which is what makes the
/// matched-time comparison and the latency measurement exact.
pub fn switched(base: &Fixture, at: f64, seg: &Segment) -> Fixture {
    let fs = base.rate as f64;
    let xf = (XFADE_S * fs).round() as usize;
    let c = (at * fs).round() as usize;
    let a = c - xf / 2;
    let n = base.left.len();
    let (vl, vr) = voices(&seg.hz, seg.timbre, a as f64 / fs, n - a, base.rate);
    let probe = (0.5 * fs) as usize;
    let target = 10f64.powf(steady_rms_db(base, (c - probe) as f64 / fs, (c - xf) as f64 / fs) / 10.0);
    let g = (target / ms(&vl[xf..], &vr[xf..]).max(1e-30)).sqrt();
    let mut out = base.clone();
    for j in 0..n - a {
        let x = (j as f64 / xf as f64).min(1.0);
        let (w_in, w_out) = ((0.5 * std::f64::consts::PI * x).sin(), (0.5 * std::f64::consts::PI * x).cos());
        let k = a + j;
        out.left[k] = (base.left[k] as f64 * w_out + g * vl[j] * w_in) as f32;
        out.right[k] = (base.right[k] as f64 * w_out + g * vr[j] * w_in) as f32;
    }
    out.events.push(at);
    out.name = format!("{}>{}", base.name, seg.hz.iter().map(|h| format!("{h:.0}")).collect::<Vec<_>>().join("+"));
    out
}

/// One held segment for the whole duration (the control of a pair).
pub fn held(name: &str, seg: Segment, rms_dbfs: f64, rate: u32) -> Fixture {
    sequence(name, &[seg], rms_dbfs, rate)
}

/// Stereo RMS in dBFS of `[t0, t1)` seconds.
pub fn steady_rms_db(f: &Fixture, t0: f64, t1: f64) -> f64 {
    let a = (t0 * f.rate as f64) as usize;
    let b = ((t1 * f.rate as f64) as usize).min(f.left.len());
    let mut s = 0.0;
    for i in a..b {
        let (x, y) = (f.left[i] as f64, f.right[i] as f64);
        s += 0.5 * (x * x + y * y);
    }
    10.0 * (s / (b - a).max(1) as f64).log10()
}

/// Adds a short percussive burst (noise + click, 60 ms decay) at each time.
pub fn add_bursts(f: &mut Fixture, times: &[f64], peak_dbfs: f64) {
    let fs = f.rate as f64;
    let amp = 10f64.powf(peak_dbfs / 20.0);
    let mut seed = 0x0B0E_5EEDu64;
    for &t in times {
        let a = (t * fs) as usize;
        for j in 0..(0.25 * fs) as usize {
            let k = a + j;
            if k >= f.left.len() {
                break;
            }
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let noise = (seed >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0;
            let env = (-(j as f64) / (0.06 * fs)).exp();
            let click = if j < 48 { 1.0 - j as f64 / 48.0 } else { 0.0 };
            let v = amp * (0.7 * noise * env + 0.3 * click);
            f.left[k] += v as f32;
            f.right[k] += (v * 0.9) as f32;
        }
        f.events.push(t);
    }
    f.events.sort_by(|a, b| a.partial_cmp(b).unwrap());
}

/// Multiplies the signal by `gain_db` from time `t` on (5 ms ramp).
pub fn step_gain(f: &mut Fixture, t: f64, gain_db: f64) {
    let fs = f.rate as f64;
    let a = (t * fs) as usize;
    let ramp = (0.005 * fs) as usize;
    let g = 10f64.powf(gain_db / 20.0);
    for k in a..f.left.len() {
        let w = ((k - a) as f64 / ramp as f64).min(1.0);
        let m = 1.0 + (g - 1.0) * w;
        f.left[k] = (f.left[k] as f64 * m) as f32;
        f.right[k] = (f.right[k] as f64 * m) as f32;
    }
    f.events.push(t);
}

/// Silence of the same length.
pub fn silence(seconds: f64, rate: u32) -> Fixture {
    let n = (seconds * rate as f64).round() as usize;
    Fixture { name: "silence".into(), rate, left: vec![0.0; n], right: vec![0.0; n], events: vec![], note: "digital silence".into() }
}

/// A struck chord with long per-partial decay plus a diffuse noise tail: a
/// synthetic stand-in for a reverberant (Event Horizon-like) signal, not
/// that plugin's output. A second chord is struck at `t2` over the tail.
pub fn reverb_tail(a: &[&str], b: &[&str], t2: f64, seconds: f64, rate: u32) -> Fixture {
    let fs = rate as f64;
    let n = (seconds * fs) as usize;
    let mut l = vec![0.0f64; n];
    let mut r = vec![0.0f64; n];
    let mut seed = 0x7A11_5EEDu64;
    let mut lp = (0.0f64, 0.0f64);
    for (names, t0) in [(a, 0.0), (b, t2)] {
        let hzs: Vec<f64> = names.iter().map(|x| hz(x)).collect();
        let a0 = (t0 * fs) as usize;
        let (vl, vr) = voices(&hzs, PAD, t0, n - a0, rate);
        for j in 0..n - a0 {
            let t = j as f64 / fs;
            let env = (1.0 - (-t / 0.01).exp()) * (-t * 6.91 / 6.0).exp(); // T60 = 6 s
            l[a0 + j] += 0.25 * env * vl[j];
            r[a0 + j] += 0.25 * env * vr[j];
        }
    }
    // Diffuse tail: low-passed noise with a 4 s decay after each strike.
    for k in 0..n {
        let t = k as f64 / fs;
        let e = (-t * 6.91 / 4.0).exp() + if t >= t2 { (-(t - t2) * 6.91 / 4.0).exp() } else { 0.0 };
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let x = (seed >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0;
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let y = (seed >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0;
        lp.0 += 0.05 * (x - lp.0);
        lp.1 += 0.05 * (y - lp.1);
        l[k] += 0.08 * e * lp.0;
        r[k] += 0.08 * e * lp.1;
    }
    let to32 = |v: Vec<f64>| v.into_iter().map(|x| x as f32).collect();
    Fixture {
        name: "reverb-tail".into(),
        rate,
        left: to32(l),
        right: to32(r),
        events: vec![t2],
        note: "synthetic decaying chord + diffuse noise tail (not Event Horizon output)".into(),
    }
}

/// The named fixture catalogue (TDD §4.3 / §13.1). Every tonal sequence is
/// level matched; `events` lists the changes.
pub fn catalogue(rate: u32) -> Vec<Fixture> {
    let s = |n: &[&str], d: f64| Segment::notes(n, d);
    let bell = |n: &[&str], d: f64| Segment { hz: n.iter().map(|x| hz(x)).collect(), seconds: d, timbre: Timbre::Inharmonic(BELL) };
    let mut out = vec![
        sequence("notes", &[s(&["A3"], 1.5), s(&["D4"], 1.5), s(&["F#4"], 1.5)], -24.0, rate),
        sequence("octave", &[s(&["A3"], 2.0), s(&["A4"], 2.0)], -24.0, rate),
        sequence("chords", &[s(&["C4", "Eb4", "G4"], 1.5), s(&["Eb4", "G4", "Bb4"], 1.5), s(&["G3", "B3", "D4"], 1.5)], -24.0, rate),
        sequence("common-tone", &[s(&["C4", "E4", "G4"], 2.0), s(&["C4", "F4", "A4"], 2.0)], -24.0, rate),
        sequence("added-interval", &[s(&["C4", "G4"], 2.0), s(&["C4", "G4", "D5"], 2.0)], -24.0, rate),
        sequence("inharmonic", &[bell(&["D4", "A4"], 2.0), bell(&["D4", "E4", "F4", "G#4"], 2.0)], -24.0, rate),
    ];
    // Quarter-tone steps: 50 cents every 0.5 s from A4.
    let qt: Vec<Segment> = (0..6).map(|k| Segment { hz: vec![midi_hz(69.0 + 0.5 * k as f64)], seconds: 0.5, timbre: PAD }).collect();
    out.push(sequence("quarter-tones", &qt, -24.0, rate));
    let mut dyn_ = sequence("dynamics", &[s(&["D3", "A3", "F4"], 4.0)], -36.0, rate);
    step_gain(&mut dyn_, 2.0, 12.0);
    dyn_.name = "dynamics".into();
    dyn_.note = "D minor pad at -36 dBFS, +12 dB step at 2.0 s".into();
    out.push(dyn_);
    let mut bursts = sequence("bursts", &[s(&["D2", "A2", "D3"], 4.0)], -30.0, rate);
    add_bursts(&mut bursts, &[1.0, 1.5, 2.0, 2.75, 3.5], -10.0);
    bursts.note = "D drone at -30 dBFS with five percussive bursts".into();
    out.push(bursts);
    out.push(reverb_tail(&["C3", "G3", "E4"], &["Ab2", "Eb3", "C4"], 3.0, 6.0, rate));
    out
}

pub fn by_name(name: &str, rate: u32) -> Option<Fixture> {
    catalogue(rate).into_iter().find(|f| f.name == name)
}
