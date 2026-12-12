//! The feature analyzer (TDD §2.3). Runs on the analysis worker (live) or
//! synchronously in the headless renderer; never on the audio thread.
//!
//! Input is a contiguous stereo stream with absolute sample indices. Frames
//! are computed at fixed hop boundaries counted from the last
//! discontinuity, so the result does not depend on how the stream was
//! partitioned into blocks or chunks. A discontinuity (gap, generation
//! change) clears the history: the next frame needs a complete fresh window,
//! flux and onset comparisons restart, and no silence is invented.
//!
//! Units and calibration:
//!
//! * Levels are dBFS of the stereo mean square, floor −100 dB, so a
//!   full-scale sine reads −3.01 dB RMS and 0 dB peak.
//! * The spectrum is the Hann-windowed FFT of L and R separately; the
//!   combined power is `(|L|² + |R|²) / 2`, scaled by `2 / (N·Σw²)` so that
//!   integrating it gives the mean square (Parseval). Antiphase content does
//!   not cancel.
//! * Bands: 20–60 / 60–150 / 150–400 / 400–1000 / 1–3k / 3–8k / 8–20k Hz,
//!   with fractional bin edges, clipped at Nyquist.
//! * Window: 2048 samples up to 48 kHz, 4096 up to 96 kHz, 8192 above;
//!   hop = window / 4. Frequency resolution `sr / window` (23.4 Hz at
//!   48 kHz), time resolution `hop / sr` (10.7 ms at 48 kHz).

use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};
use std::sync::Arc;

/// Band edges in Hz.
pub const BAND_EDGES: [(f64, f64); 7] =
    [(20.0, 60.0), (60.0, 150.0), (150.0, 400.0), (400.0, 1000.0), (1000.0, 3000.0), (3000.0, 8000.0), (8000.0, 20000.0)];
/// Band names (sub … air).
pub const BAND_NAMES: [&str; 7] = ["Sub", "Bass", "Low-mid", "Mid", "High-mid", "Presence", "Air"];
/// dB floor of every level feature.
pub const DB_FLOOR: f32 = -100.0;
/// dB ceiling (a finite input far beyond full scale still gives a finite value).
pub const DB_CEIL: f32 = 60.0;
/// Idle is entered after this long below [`IDLE_ENTER_DB`]…
pub const IDLE_HOLD_S: f64 = 0.2;
pub const IDLE_ENTER_DB: f32 = -90.0;
/// …and left above this level (hysteresis).
pub const IDLE_EXIT_DB: f32 = -84.0;
/// Below this level pitch, harmonicity and flux are not evaluated.
pub const PITCH_GATE_DB: f32 = -60.0;
pub const FLUX_GATE_DB: f32 = -70.0;
/// YIN threshold on the cumulative mean normalized difference.
pub const YIN_THRESHOLD: f64 = 0.15;
/// Highest fundamental searched.
pub const PITCH_MAX_HZ: f64 = 2000.0;
/// Hops after a discontinuity during which no onset can fire.
pub const ONSET_WARMUP_HOPS: u32 = 8;
/// Minimum time between onsets.
pub const ONSET_REFRACTORY_S: f64 = 0.1;
/// An onset needs the level to rise this far over its 0.3 s average.
pub const ONSET_RISE_DB: f64 = 1.5;

/// Window and hop for a sample rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnalyzerConfig {
    pub sample_rate: u32,
    pub window: usize,
    pub hop: usize,
}

/// Lowest and highest sample rates the analyzer accepts.
pub const MIN_RATE: u32 = 8_000;
pub const MAX_RATE: u32 = 384_000;

impl AnalyzerConfig {
    pub fn for_rate(sample_rate: u32) -> AnalyzerConfig {
        let sr = sample_rate.clamp(MIN_RATE, MAX_RATE);
        let window = if sr <= 48_000 {
            2048
        } else if sr <= 96_000 {
            4096
        } else {
            8192
        };
        AnalyzerConfig { sample_rate: sr, window, hop: window / 4 }
    }
}

/// One analysis frame. All values are finite.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FeatureFrame {
    /// Computed from a complete window of real input.
    pub valid: bool,
    /// Absolute index one past the window's last sample.
    pub sample_index: u64,
    pub generation: u32,
    pub sample_rate: u32,
    /// Stereo RMS and peak over the window, dBFS.
    pub rms_db: f32,
    pub peak_db: f32,
    pub band_db: [f32; 7],
    pub centroid_hz: f32,
    /// log2(centroid / 20 Hz) / log2(1000), neutral 0.5 on silence.
    pub centroid: f32,
    pub spread_hz: f32,
    /// spread / (half the analysis band), 0…1.
    pub spread: f32,
    /// Normalized spectral entropy 0…1 (0 on silence).
    pub entropy: f32,
    /// Normalized positive magnitude difference 0…1.
    pub flux: f32,
    /// Onset envelope 0…1 (1 at a detected attack, decaying).
    pub onset: f32,
    /// Onsets detected since the analyzer was created.
    pub onsets: u32,
    /// Fundamental in Hz, 0 when no reliable single pitch.
    pub pitch_hz: f32,
    pub pitch_confidence: f32,
    /// Periodicity 1 − min(d′) 0…1, independent of level above the gate.
    pub harmonicity: f32,
    /// L/R correlation −1…1 (0 when near-silent).
    pub correlation: f32,
    /// Side / (mid + side) energy 0…1 (0 when near-silent).
    pub width: f32,
    /// (R − L) / (R + L) energy −1…1 (0 when near-silent).
    pub balance: f32,
    /// Slow spectral evolution 0…1 (rate of change over ~6 s).
    pub evolution: f32,
    /// Silence below −90 dBFS for 200 ms (left above −84 dBFS).
    pub idle: bool,
    /// Discontinuities seen so far.
    pub gaps: u32,
}

/// Number of `u64` words of a packed [`FeatureFrame`].
pub const FRAME_WORDS: usize = 34;

impl FeatureFrame {
    pub fn to_words(&self) -> [u64; FRAME_WORDS] {
        let mut w = [0u64; FRAME_WORDS];
        let f = |x: f32| x.to_bits() as u64;
        w[0] = self.valid as u64 | (self.idle as u64) << 1;
        w[1] = self.sample_index;
        w[2] = self.generation as u64 | (self.sample_rate as u64) << 32;
        w[3] = f(self.rms_db);
        w[4] = f(self.peak_db);
        for i in 0..7 {
            w[5 + i] = f(self.band_db[i]);
        }
        w[12] = f(self.centroid_hz);
        w[13] = f(self.centroid);
        w[14] = f(self.spread_hz);
        w[15] = f(self.spread);
        w[16] = f(self.entropy);
        w[17] = f(self.flux);
        w[18] = f(self.onset);
        w[19] = self.onsets as u64;
        w[20] = f(self.pitch_hz);
        w[21] = f(self.pitch_confidence);
        w[22] = f(self.harmonicity);
        w[23] = f(self.correlation);
        w[24] = f(self.width);
        w[25] = f(self.balance);
        w[26] = f(self.evolution);
        w[27] = self.gaps as u64;
        w
    }

    pub fn from_words(w: &[u64; FRAME_WORDS]) -> FeatureFrame {
        let f = |x: u64| f32::from_bits(x as u32);
        FeatureFrame {
            valid: w[0] & 1 != 0,
            idle: w[0] & 2 != 0,
            sample_index: w[1],
            generation: w[2] as u32,
            sample_rate: (w[2] >> 32) as u32,
            rms_db: f(w[3]),
            peak_db: f(w[4]),
            band_db: std::array::from_fn(|i| f(w[5 + i])),
            centroid_hz: f(w[12]),
            centroid: f(w[13]),
            spread_hz: f(w[14]),
            spread: f(w[15]),
            entropy: f(w[16]),
            flux: f(w[17]),
            onset: f(w[18]),
            onsets: w[19] as u32,
            pitch_hz: f(w[20]),
            pitch_confidence: f(w[21]),
            harmonicity: f(w[22]),
            correlation: f(w[23]),
            width: f(w[24]),
            balance: f(w[25]),
            evolution: f(w[26]),
            gaps: w[27] as u32,
        }
    }

    /// The neutral frame used before any input.
    pub fn silent(sample_rate: u32) -> FeatureFrame {
        FeatureFrame {
            sample_rate,
            rms_db: DB_FLOOR,
            peak_db: DB_FLOOR,
            band_db: [DB_FLOOR; 7],
            centroid: 0.5,
            idle: true,
            ..FeatureFrame::default()
        }
    }
}

fn db_power(ms: f64) -> f32 {
    if ms > 0.0 && ms.is_finite() {
        ((10.0 * ms.log10()) as f32).clamp(DB_FLOOR, DB_CEIL)
    } else if ms.is_infinite() {
        DB_CEIL
    } else {
        DB_FLOOR
    }
}

fn db_amp(a: f64) -> f32 {
    if a > 0.0 && a.is_finite() {
        ((20.0 * a.log10()) as f32).clamp(DB_FLOOR, DB_CEIL)
    } else if a.is_infinite() {
        DB_CEIL
    } else {
        DB_FLOOR
    }
}

/// Replaces non-finite analysis input by 0 and bounds absurd magnitudes, so
/// sums stay finite. Applies to the analysis copy only.
#[inline]
pub fn sanitize(x: f32) -> f64 {
    if x.is_finite() {
        (x as f64).clamp(-1.0e6, 1.0e6)
    } else {
        0.0
    }
}

/// Streaming analyzer. Allocates in [`Analyzer::new`] only.
pub struct Analyzer {
    cfg: AnalyzerConfig,
    fft: Arc<dyn RealToComplex<f64>>,
    pitch_fft: Arc<dyn RealToComplex<f64>>,
    pitch_ifft: Arc<dyn realfft::ComplexToReal<f64>>,
    window: Vec<f64>,
    window_power: f64,
    hist_l: Vec<f64>,
    hist_r: Vec<f64>,
    /// Next write position in the history rings.
    pos: usize,
    /// Contiguous samples since the last discontinuity.
    filled: u64,
    since_hop: usize,
    next_index: Option<u64>,
    generation: u32,
    // Scratch.
    lin_l: Vec<f64>,
    lin_r: Vec<f64>,
    buf: Vec<f64>,
    spec_l: Vec<Complex<f64>>,
    spec_r: Vec<Complex<f64>>,
    power: Vec<f64>,
    mag: Vec<f64>,
    prev_mag: Vec<f64>,
    prev_valid: bool,
    pbuf: Vec<f64>,
    pspec_a: Vec<Complex<f64>>,
    pspec_b: Vec<Complex<f64>>,
    pcorr: Vec<f64>,
    diff: Vec<f64>,
    // Onset state.
    flux_baseline: f64,
    flux_var: f64,
    level_slow: f64,
    prev_flux: f64,
    onset_env: f64,
    onsets: u32,
    warmup: u32,
    last_onset: Option<u64>,
    // Idle state.
    below_since: Option<u64>,
    idle: bool,
    // Evolution state.
    slow_bands: [f64; 7],
    slow_centroid: f64,
    slow_init: bool,
    evolution: f64,
    gaps: u32,
    last: FeatureFrame,
}

impl std::fmt::Debug for Analyzer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Analyzer").field("cfg", &self.cfg).field("filled", &self.filled).finish()
    }
}

impl Analyzer {
    pub fn new(sample_rate: u32) -> Analyzer {
        let cfg = AnalyzerConfig::for_rate(sample_rate);
        let n = cfg.window;
        let mut planner = RealFftPlanner::<f64>::new();
        let fft = planner.plan_fft_forward(n);
        let pitch_fft = planner.plan_fft_forward(2 * n);
        let pitch_ifft = planner.plan_fft_inverse(2 * n);
        // Periodic Hann.
        let window: Vec<f64> = (0..n).map(|i| 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / n as f64).cos()).collect();
        let window_power = window.iter().map(|w| w * w).sum();
        let bins = n / 2 + 1;
        Analyzer {
            cfg,
            spec_l: fft.make_output_vec(),
            spec_r: fft.make_output_vec(),
            pspec_a: pitch_fft.make_output_vec(),
            pspec_b: pitch_fft.make_output_vec(),
            fft,
            pitch_fft,
            pitch_ifft,
            window,
            window_power,
            hist_l: vec![0.0; n],
            hist_r: vec![0.0; n],
            pos: 0,
            filled: 0,
            since_hop: 0,
            next_index: None,
            generation: 0,
            lin_l: vec![0.0; n],
            lin_r: vec![0.0; n],
            buf: vec![0.0; n],
            power: vec![0.0; bins],
            mag: vec![0.0; bins],
            prev_mag: vec![0.0; bins],
            prev_valid: false,
            pbuf: vec![0.0; 2 * n],
            pcorr: vec![0.0; 2 * n],
            diff: vec![0.0; n / 2 + 1],
            flux_baseline: 0.0,
            flux_var: 0.0,
            level_slow: DB_FLOOR as f64,
            prev_flux: 0.0,
            onset_env: 0.0,
            onsets: 0,
            warmup: ONSET_WARMUP_HOPS,
            last_onset: None,
            below_since: None,
            idle: true,
            slow_bands: [0.0; 7],
            slow_centroid: 0.5,
            slow_init: false,
            evolution: 0.0,
            gaps: 0,
            last: FeatureFrame::silent(cfg.sample_rate),
        }
    }

    pub fn config(&self) -> AnalyzerConfig {
        self.cfg
    }

    /// The most recent frame (the silent frame before the first one).
    pub fn last(&self) -> &FeatureFrame {
        &self.last
    }

    pub fn gaps(&self) -> u32 {
        self.gaps
    }

    /// A discontinuity: history, flux comparison and onset baseline restart.
    /// The onset envelope decays naturally from where it was; nothing new
    /// can fire until the warm-up has passed.
    pub fn discontinuity(&mut self) {
        self.filled = 0;
        self.since_hop = 0;
        self.prev_valid = false;
        self.warmup = ONSET_WARMUP_HOPS;
        self.next_index = None;
        self.gaps = self.gaps.wrapping_add(1);
    }

    /// Feeds a block starting at absolute index `start` of generation
    /// `generation`. Calls `emit` for every completed frame, in order.
    pub fn push(&mut self, left: &[f32], right: &[f32], start: u64, generation: u32, mut emit: impl FnMut(&FeatureFrame)) {
        if self.next_index != Some(start) || self.generation != generation {
            if self.next_index.is_some() {
                self.discontinuity();
            }
            self.generation = generation;
        }
        let n = left.len().min(right.len());
        let w = self.cfg.window;
        for i in 0..n {
            self.hist_l[self.pos] = sanitize(left[i]);
            self.hist_r[self.pos] = sanitize(right[i]);
            self.pos = (self.pos + 1) % w;
            self.filled += 1;
            self.since_hop += 1;
            if self.filled >= w as u64 && self.since_hop >= self.cfg.hop {
                self.since_hop = 0;
                let frame = self.compute(start + i as u64 + 1);
                self.last = frame;
                emit(&frame);
            } else if self.filled < w as u64 {
                // Until the first full window the hop counter only starts
                // when the window completes, so frames sit at
                // window, window + hop, … after every discontinuity.
                self.since_hop = self.since_hop.min(self.cfg.hop);
            }
        }
        self.next_index = Some(start + n as u64);
    }

    fn compute(&mut self, end_index: u64) -> FeatureFrame {
        let n = self.cfg.window;
        let sr = self.cfg.sample_rate as f64;
        // Linearize the history (oldest first).
        for k in 0..n {
            let j = (self.pos + k) % n;
            self.lin_l[k] = self.hist_l[j];
            self.lin_r[k] = self.hist_r[j];
        }
        // Time-domain level and stereo statistics.
        let (mut sll, mut srr, mut slr, mut peak) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        for k in 0..n {
            let (l, r) = (self.lin_l[k], self.lin_r[k]);
            sll += l * l;
            srr += r * r;
            slr += l * r;
            peak = peak.max(l.abs()).max(r.abs());
        }
        let ms = (sll + srr) / (2.0 * n as f64);
        let rms_db = db_power(ms);
        let peak_db = db_amp(peak);
        let eps = 1.0e-9 * n as f64;
        let (correlation, width, balance) = if sll > eps && srr > eps {
            let corr = (slr / (sll * srr).sqrt()).clamp(-1.0, 1.0);
            let em = (sll + 2.0 * slr + srr) / 4.0;
            let es = (sll - 2.0 * slr + srr) / 4.0;
            let wdt = (es / (em + es).max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
            (corr, wdt, ((srr - sll) / (srr + sll)).clamp(-1.0, 1.0))
        } else if sll + srr > 2.0 * eps {
            // One channel only: correlation and width undefined, balance known.
            (0.0, 0.0, ((srr - sll) / (srr + sll)).clamp(-1.0, 1.0))
        } else {
            (0.0, 0.0, 0.0)
        };

        // Spectrum.
        for k in 0..n {
            self.buf[k] = self.lin_l[k] * self.window[k];
        }
        let _ = self.fft.process(&mut self.buf, &mut self.spec_l);
        for k in 0..n {
            self.buf[k] = self.lin_r[k] * self.window[k];
        }
        let _ = self.fft.process(&mut self.buf, &mut self.spec_r);
        let bins = n / 2 + 1;
        let scale = 2.0 / (n as f64 * self.window_power);
        for k in 0..bins {
            let edge = if k == 0 || k == bins - 1 { 0.5 } else { 1.0 };
            let p = 0.5 * (self.spec_l[k].norm_sqr() + self.spec_r[k].norm_sqr()) * scale * edge;
            self.power[k] = if p.is_finite() { p } else { 0.0 };
            self.mag[k] = self.power[k].sqrt();
        }
        let df = sr / n as f64;
        let nyq = sr / 2.0;
        let mut band_db = [DB_FLOOR; 7];
        for (b, (lo, hi)) in BAND_EDGES.iter().enumerate() {
            let hi = hi.min(nyq);
            if *lo >= hi {
                continue;
            }
            let mut e = 0.0;
            let k0 = ((lo / df) - 0.5).floor().max(0.0) as usize;
            let k1 = (((hi / df) + 0.5).ceil() as usize).min(bins - 1);
            for k in k0..=k1 {
                let (a, z) = ((k as f64 - 0.5) * df, (k as f64 + 0.5) * df);
                let overlap = (z.min(hi) - a.max(*lo)).max(0.0) / df;
                e += self.power[k] * overlap.min(1.0);
            }
            band_db[b] = db_power(e);
        }
        // Centroid, spread, entropy over the analysis band.
        let f_lo = 20.0;
        let f_hi = 20_000f64.min(nyq);
        let k_lo = (f_lo / df).ceil() as usize;
        let k_hi = ((f_hi / df).floor() as usize).min(bins - 1);
        let mut sp = 0.0;
        let mut sfp = 0.0;
        for k in k_lo..=k_hi {
            sp += self.power[k];
            sfp += k as f64 * df * self.power[k];
        }
        let audible = sp > 1.0e-12;
        let (centroid_hz, spread_hz, entropy) = if audible {
            let c = sfp / sp;
            let mut var = 0.0;
            let mut h = 0.0;
            for k in k_lo..=k_hi {
                let f = k as f64 * df;
                var += (f - c) * (f - c) * self.power[k];
                let p = self.power[k] / sp;
                if p > 0.0 {
                    h -= p * p.ln();
                }
            }
            let count = (k_hi + 1 - k_lo).max(2) as f64;
            (c, (var / sp).sqrt(), (h / count.ln()).clamp(0.0, 1.0))
        } else {
            (0.0, 0.0, 0.0)
        };
        let centroid = if audible { ((centroid_hz / 20.0).max(1.0).log2() / 1000f64.log2()).clamp(0.0, 1.0) } else { 0.5 };
        let spread = if audible { (spread_hz / (0.5 * f_hi)).clamp(0.0, 1.0) } else { 0.0 };

        // Flux and onset.
        let hop_s = self.cfg.hop as f64 / sr;
        let mut flux = 0.0;
        if self.prev_valid && rms_db > FLUX_GATE_DB {
            let mut up = 0.0;
            let mut total = 0.0;
            for k in k_lo..=k_hi {
                up += (self.mag[k] - self.prev_mag[k]).max(0.0);
                total += self.mag[k];
            }
            if total > 1.0e-9 {
                flux = (up / total).clamp(0.0, 1.0);
            }
        }
        self.prev_mag.copy_from_slice(&self.mag);
        let first_after_gap = !self.prev_valid;
        self.prev_valid = true;
        self.onset_env *= (-hop_s / 0.25).exp();
        if first_after_gap {
            // Fresh data after a discontinuity: both baselines restart from
            // it, so it can never look like an attack.
            self.flux_baseline = flux;
            self.flux_var = 0.0;
            self.level_slow = rms_db as f64;
        } else {
            // An onset needs (a) spectral novelty well above the running
            // statistics of the flux and (b) an energy rise over the slow
            // level: stationary noise has (a) by chance but never (b).
            let refractory_ok = self.last_onset.is_none_or(|t| end_index.saturating_sub(t) as f64 >= ONSET_REFRACTORY_S * sr);
            let novelty = flux > self.flux_baseline + (3.0 * self.flux_var.sqrt()).max(0.08) && flux > 0.15 && flux > self.prev_flux;
            let rise = rms_db as f64 - self.level_slow > ONSET_RISE_DB;
            if self.warmup == 0 && refractory_ok && novelty && rise {
                self.onset_env = 1.0;
                self.onsets = self.onsets.wrapping_add(1);
                self.last_onset = Some(end_index);
            }
            let a = 1.0 - (-hop_s / 0.5).exp();
            let d = flux - self.flux_baseline;
            self.flux_baseline += a * d;
            self.flux_var = (1.0 - a) * (self.flux_var + a * d * d);
            let b = 1.0 - (-hop_s / 0.3).exp();
            self.level_slow += b * (rms_db as f64 - self.level_slow);
        }
        self.warmup = self.warmup.saturating_sub(1);
        self.prev_flux = flux;

        // Pitch (YIN on the sum of both channels' difference functions).
        let (pitch_hz, pitch_confidence, harmonicity) = if rms_db > PITCH_GATE_DB { self.yin() } else { (0.0, 0.0, 0.0) };

        // Idle with hysteresis, on the calibrated (unadjusted) level.
        if rms_db < IDLE_ENTER_DB {
            let since = *self.below_since.get_or_insert(end_index);
            if end_index.saturating_sub(since) as f64 >= IDLE_HOLD_S * sr {
                self.idle = true;
            }
        } else {
            self.below_since = None;
            if rms_db > IDLE_EXIT_DB {
                self.idle = false;
            }
        }

        // Slow evolution: rate of change of 1.5 s-smoothed band levels and
        // centroid, averaged over ~6 s.
        let norm = |db: f32| ((db as f64 + 72.0) / 66.0).clamp(0.0, 1.0);
        let a_slow = 1.0 - (-hop_s / 1.5).exp();
        let a_evo = 1.0 - (-hop_s / 6.0).exp();
        let mut change = 0.0;
        if !self.slow_init {
            for b in 0..7 {
                self.slow_bands[b] = norm(band_db[b]);
            }
            self.slow_centroid = centroid;
            self.slow_init = true;
        } else {
            for b in 0..7 {
                let prev = self.slow_bands[b];
                self.slow_bands[b] += a_slow * (norm(band_db[b]) - prev);
                change += (self.slow_bands[b] - prev).abs();
            }
            let prev = self.slow_centroid;
            self.slow_centroid += a_slow * (centroid - prev);
            change += (self.slow_centroid - prev).abs();
        }
        let rate = change / hop_s; // normalized units per second
        self.evolution += a_evo * ((rate * 1.5).min(1.0) - self.evolution);

        FeatureFrame {
            valid: true,
            sample_index: end_index,
            generation: self.generation,
            sample_rate: self.cfg.sample_rate,
            rms_db,
            peak_db,
            band_db,
            centroid_hz: centroid_hz as f32,
            centroid: centroid as f32,
            spread_hz: spread_hz as f32,
            spread: spread as f32,
            entropy: entropy as f32,
            flux: flux as f32,
            onset: self.onset_env.clamp(0.0, 1.0) as f32,
            onsets: self.onsets,
            pitch_hz: pitch_hz as f32,
            pitch_confidence: pitch_confidence as f32,
            harmonicity: harmonicity as f32,
            correlation: correlation as f32,
            width: width as f32,
            balance: balance as f32,
            evolution: self.evolution.clamp(0.0, 1.0) as f32,
            idle: self.idle,
            gaps: self.gaps,
        }
    }

    /// YIN with an FFT cross-correlation. Returns (Hz or 0, confidence,
    /// periodicity).
    fn yin(&mut self) -> (f64, f64, f64) {
        let n = self.cfg.window;
        let sr = self.cfg.sample_rate as f64;
        let w = n / 2;
        let tau_max = n / 2;
        let tau_min = ((sr / PITCH_MAX_HZ).floor() as usize).max(2);
        self.diff.iter_mut().for_each(|d| *d = 0.0);
        for ch in 0..2 {
            let x: &Vec<f64> = if ch == 0 { &self.lin_l } else { &self.lin_r };
            // C(τ) = Σ_{j<W} x_j x_{j+τ} via FFT of zero-padded signals.
            self.pbuf.iter_mut().for_each(|v| *v = 0.0);
            self.pbuf[..n].copy_from_slice(&x[..n]);
            let _ = self.pitch_fft.process(&mut self.pbuf, &mut self.pspec_a);
            self.pbuf.iter_mut().for_each(|v| *v = 0.0);
            self.pbuf[..w].copy_from_slice(&x[..w]);
            let _ = self.pitch_fft.process(&mut self.pbuf, &mut self.pspec_b);
            for (a, b) in self.pspec_a.iter_mut().zip(self.pspec_b.iter()) {
                *a *= b.conj();
            }
            // The inverse requires a real DC and Nyquist bin.
            self.pspec_a[0].im = 0.0;
            if let Some(last) = self.pspec_a.last_mut() {
                last.im = 0.0;
            }
            let _ = self.pitch_ifft.process(&mut self.pspec_a, &mut self.pcorr);
            let norm = 1.0 / (2 * n) as f64;
            // Energies: A = Σ_{j<W} x_j², B(τ) = Σ_{j<W} x_{j+τ}².
            let a0: f64 = x[..w].iter().map(|v| v * v).sum();
            let mut b = a0;
            for tau in 0..=tau_max {
                if tau > 0 {
                    b += x[w + tau - 1] * x[w + tau - 1] - x[tau - 1] * x[tau - 1];
                }
                let c = self.pcorr[tau] * norm;
                self.diff[tau] += (a0 + b - 2.0 * c).max(0.0);
            }
        }
        // Cumulative mean normalized difference.
        let mut running = 0.0;
        self.diff[0] = 1.0;
        let mut best: Option<usize> = None;
        let mut min_val = f64::INFINITY;
        for tau in 1..=tau_max {
            running += self.diff[tau];
            let d = if running > 0.0 { self.diff[tau] * tau as f64 / running } else { 1.0 };
            self.diff[tau] = d;
        }
        for tau in tau_min..=tau_max {
            min_val = min_val.min(self.diff[tau]);
        }
        let mut tau = tau_min;
        while tau < tau_max {
            if self.diff[tau] < YIN_THRESHOLD {
                while tau + 1 < tau_max && self.diff[tau + 1] < self.diff[tau] {
                    tau += 1;
                }
                best = Some(tau);
                break;
            }
            tau += 1;
        }
        let periodicity = (1.0 - min_val).clamp(0.0, 1.0);
        match best {
            Some(t) if t > tau_min && t < tau_max => {
                let (a, b, c) = (self.diff[t - 1], self.diff[t], self.diff[t + 1]);
                let den = a - 2.0 * b + c;
                let shift = if den.abs() > 1.0e-12 { (0.5 * (a - c) / den).clamp(-1.0, 1.0) } else { 0.0 };
                let tau_f = t as f64 + shift;
                ((sr / tau_f), (1.0 - b).clamp(0.0, 1.0), periodicity)
            }
            _ => (0.0, 0.0, periodicity),
        }
    }
}
