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
//!
//! Two time scales (Chromatic Odyssey addendum §4, ADR 0005 decision 1):
//!
//! * **Fast** (every hop, the window above): levels, bands, flux, the
//!   rise-gated onset, YIN pitch, plus the level of the newest hop alone,
//!   positive level change against a 0.4 s baseline (`dynamics`) and
//!   positive per-band change against 0.15 s baselines (`attack`).
//! * **Musical** (a 4× longer window, every second hop: 8192/1024 at
//!   48 kHz, 171 ms / 21 ms, 5.9 Hz bins): spectral peaks with parabolic
//!   interpolation, a 12-class chroma, slot-stable salient peaks, register,
//!   and a gain-independent novelty — the cosine distance between a
//!   quarter-tone pitch spectrum (log magnitude relative to its own maximum)
//!   and its 0.8 s reference. A musical change fires on novelty alone: an
//!   equal-loudness chord change needs no level rise. Valid only after a
//!   whole contiguous long window; the fast path is valid first.
//!
//! Chroma is an energy signature of the pitch classes present, not a
//! transcription: overtones count, two notes a semitone apart in the bass
//! are barely resolved (5.9 Hz bins against a 6.5 Hz semitone at A2), and
//! inharmonic or detuned spectra get a low confidence instead of note names.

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

/// Pitch classes of the chroma.
pub const CHROMA_BINS: usize = 12;
/// Published salient peaks (slot-stable).
pub const MAX_PEAKS: usize = 8;
/// Peak candidates kept per musical frame (chroma and register use them all).
const PEAK_CANDIDATES: usize = 24;
/// Quarter-tone bins of the pitch spectrum from [`PITCH_BASE_HZ`]: 8 octaves.
pub const PITCH_BINS: usize = 192;
pub const PITCH_BASE_HZ: f64 = 27.5;
/// Frequency range of the musical descriptors.
pub const MUSIC_LO_HZ: f64 = 40.0;
pub const MUSIC_HI_HZ: f64 = 7040.0;
/// Chroma uses peaks in this range.
pub const CHROMA_LO_HZ: f64 = 50.0;
pub const CHROMA_HI_HZ: f64 = 5000.0;
/// Below this long-window level the musical descriptors rest.
pub const MUSIC_GATE_DB: f32 = -66.0;
/// Musical change: refractory time, warm-up (musical frames after a gap or
/// a gate) and the smallest novelty that can fire.
pub const CHANGE_REFRACTORY_S: f64 = 0.25;
pub const CHANGE_WARMUP: u32 = 4;
pub const CHANGE_MIN_NOVELTY: f64 = 0.08;
/// Time constants of the novelty: current spectrum, reference.
pub const NOVELTY_CURRENT_S: f64 = 0.04;
pub const NOVELTY_REFERENCE_S: f64 = 0.8;
/// Decay of the musical-change and dynamics envelopes.
pub const CHANGE_DECAY_S: f64 = 0.35;
/// Full scale of `dynamics` and `attack` (dB of rise) and their dead zone.
pub const RISE_FULL_DB: f64 = 12.0;
pub const RISE_DEAD_DB: f64 = 1.5;

/// Window and hop for a sample rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnalyzerConfig {
    pub sample_rate: u32,
    pub window: usize,
    pub hop: usize,
    /// Musical window (4 × `window`) and hop (2 × `hop`).
    pub long_window: usize,
    pub long_hop: usize,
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
        AnalyzerConfig { sample_rate: sr, window, hop: window / 4, long_window: 4 * window, long_hop: window / 2 }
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
    // Fast additions (every hop).
    /// Stereo RMS of the newest hop alone, dBFS.
    pub fast_rms_db: f32,
    /// Rise of `fast_rms_db` over its 0.4 s baseline, 0…1 (1.5 dB = 0, 12 dB = 1).
    pub dynamics: f32,
    /// Rise of each band over its 0.15 s baseline, 0…1 (1.5 dB = 0, 12 dB = 1).
    pub attack: [f32; 7],
    // Musical additions (long window; held between musical frames).
    /// A whole contiguous long window has been analysed.
    pub long_valid: bool,
    /// Absolute index one past the long window's last sample.
    pub long_index: u64,
    pub long_rms_db: f32,
    /// Pitch-class energy, sums to 1 when audible (C = 0 … B = 11).
    pub chroma: [f32; 12],
    /// 0…1: concentrated and in tune (0 for diffuse, inharmonic, detuned).
    pub chroma_confidence: f32,
    /// Normalized entropy of the chroma 0…1 (1 = all classes equal).
    pub chroma_spread: f32,
    /// Salient peaks; a slot keeps its peak while it lasts (0 Hz = empty).
    pub peaks_hz: [f32; 8],
    /// Relative magnitude of each slot's peak 0…1 (0 = empty).
    pub peaks_salience: [f32; 8],
    /// Magnitude-weighted mean log frequency of the peaks over 27.5 Hz …
    /// 7040 Hz (8 octaves), 0…1; 0.5 when nothing is audible.
    pub register: f32,
    /// Weighted spread of the peaks in octaves / 3, 0…1.
    pub register_spread: f32,
    /// Octave span of the salient peaks / 8, 0…1.
    pub peak_spread: f32,
    /// Gain-independent spectral novelty 0…1 (continuous).
    pub novelty: f32,
    /// Musical-change envelope 0…1 (1 at a change, decaying).
    pub change: f32,
    /// Musical changes detected since the analyzer was created.
    pub changes: u32,
}

/// Number of `u64` words of a packed [`FeatureFrame`].
pub const FRAME_WORDS: usize = 76;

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
        w[0] |= (self.long_valid as u64) << 2;
        w[28] = f(self.fast_rms_db);
        w[29] = f(self.dynamics);
        for i in 0..7 {
            w[30 + i] = f(self.attack[i]);
        }
        w[37] = self.long_index;
        w[38] = f(self.long_rms_db);
        for i in 0..12 {
            w[39 + i] = f(self.chroma[i]);
        }
        w[51] = f(self.chroma_confidence);
        w[52] = f(self.chroma_spread);
        for i in 0..8 {
            w[53 + i] = f(self.peaks_hz[i]);
            w[61 + i] = f(self.peaks_salience[i]);
        }
        w[69] = f(self.register);
        w[70] = f(self.register_spread);
        w[71] = f(self.peak_spread);
        w[72] = f(self.novelty);
        w[73] = f(self.change);
        w[74] = self.changes as u64;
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
            long_valid: w[0] & 4 != 0,
            fast_rms_db: f(w[28]),
            dynamics: f(w[29]),
            attack: std::array::from_fn(|i| f(w[30 + i])),
            long_index: w[37],
            long_rms_db: f(w[38]),
            chroma: std::array::from_fn(|i| f(w[39 + i])),
            chroma_confidence: f(w[51]),
            chroma_spread: f(w[52]),
            peaks_hz: std::array::from_fn(|i| f(w[53 + i])),
            peaks_salience: std::array::from_fn(|i| f(w[61 + i])),
            register: f(w[69]),
            register_spread: f(w[70]),
            peak_spread: f(w[71]),
            novelty: f(w[72]),
            change: f(w[73]),
            changes: w[74] as u32,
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
            fast_rms_db: DB_FLOOR,
            long_rms_db: DB_FLOOR,
            register: 0.5,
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
    // Fast additions.
    fast_init: bool,
    dyn_base: f64,
    band_base: [f64; 7],
    // Musical path.
    long_fft: Arc<dyn RealToComplex<f64>>,
    long_window: Vec<f64>,
    long_window_power: f64,
    long_buf: Vec<f64>,
    long_spec_l: Vec<Complex<f64>>,
    long_spec_r: Vec<Complex<f64>>,
    long_power: Vec<f64>,
    /// Pitch-spectrum bin of each FFT bin (−1 outside the musical band).
    long_bin_q: Vec<i16>,
    pitch_spec: [f64; PITCH_BINS],
    nov_cur: [f64; PITCH_BINS],
    nov_ref: [f64; PITCH_BINS],
    nov_init: bool,
    nov_base: f64,
    nov_var: f64,
    change_armed: bool,
    /// Lowest novelty since the last change (a new change must rise from it).
    nov_trough: f64,
    nov_climbing: bool,
    nov_prev: f64,
    change_warmup: u32,
    last_change: Option<u64>,
    change_env: f64,
    changes: u32,
    slot_hz: [f64; MAX_PEAKS],
    slot_on: [bool; MAX_PEAKS],
    long: FeatureFrame,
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
        let ln = cfg.long_window;
        let long_fft = planner.plan_fft_forward(ln);
        let long_window: Vec<f64> = (0..ln).map(|i| 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / ln as f64).cos()).collect();
        let long_window_power = long_window.iter().map(|w| w * w).sum();
        let ldf = cfg.sample_rate as f64 / ln as f64;
        let hi = MUSIC_HI_HZ.min(0.45 * cfg.sample_rate as f64);
        let long_bin_q: Vec<i16> = (0..ln / 2 + 1)
            .map(|k| {
                let f = k as f64 * ldf;
                if f < MUSIC_LO_HZ || f >= hi {
                    return -1;
                }
                let q = (24.0 * (f / PITCH_BASE_HZ).log2()).floor();
                if (0.0..PITCH_BINS as f64).contains(&q) {
                    q as i16
                } else {
                    -1
                }
            })
            .collect();
        Analyzer {
            long_spec_l: long_fft.make_output_vec(),
            long_spec_r: long_fft.make_output_vec(),
            long_fft,
            long_window,
            long_window_power,
            long_buf: vec![0.0; ln],
            long_power: vec![0.0; ln / 2 + 1],
            long_bin_q,
            pitch_spec: [0.0; PITCH_BINS],
            nov_cur: [0.0; PITCH_BINS],
            nov_ref: [0.0; PITCH_BINS],
            nov_init: false,
            nov_base: 0.0,
            nov_var: 0.0,
            change_armed: true,
            nov_trough: 0.0,
            nov_climbing: false,
            nov_prev: 0.0,
            change_warmup: CHANGE_WARMUP,
            last_change: None,
            change_env: 0.0,
            changes: 0,
            slot_hz: [0.0; MAX_PEAKS],
            slot_on: [false; MAX_PEAKS],
            long: FeatureFrame::silent(cfg.sample_rate),
            fast_init: false,
            dyn_base: DB_FLOOR as f64,
            band_base: [DB_FLOOR as f64; 7],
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
            hist_l: vec![0.0; ln],
            hist_r: vec![0.0; ln],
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
        // The musical path restarts separately: no descriptor, comparison,
        // peak track or pending envelope survives a gap.
        self.reset_musical();
        self.fast_init = false;
    }

    fn reset_musical(&mut self) {
        self.nov_init = false;
        self.change_armed = true;
        self.nov_climbing = false;
        self.change_warmup = CHANGE_WARMUP;
        self.change_env = 0.0;
        self.slot_on = [false; MAX_PEAKS];
        self.slot_hz = [0.0; MAX_PEAKS];
        let keep = self.long.changes;
        self.long = FeatureFrame::silent(self.cfg.sample_rate);
        self.long.changes = keep;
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
        let ring = self.cfg.long_window;
        for i in 0..n {
            self.hist_l[self.pos] = sanitize(left[i]);
            self.hist_r[self.pos] = sanitize(right[i]);
            self.pos = (self.pos + 1) % ring;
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
        let ring = self.cfg.long_window;
        // Linearize the newest window of the history (oldest first).
        let first = (self.pos + ring - n) % ring;
        for k in 0..n {
            let j = (first + k) % ring;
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

        // Fast additions: the newest hop's level and positive changes of
        // the level and of each band against short baselines.
        let hop = self.cfg.hop;
        let mut sh = 0.0;
        for k in n - hop..n {
            sh += self.lin_l[k] * self.lin_l[k] + self.lin_r[k] * self.lin_r[k];
        }
        let fast_rms_db = db_power(sh / (2.0 * hop as f64));
        // 1.5 dB dead zone: slow beating of a held chord is not an accent.
        let rise = |x: f64, base: f64, gate: bool| {
            if gate {
                ((x - base - RISE_DEAD_DB) / (RISE_FULL_DB - RISE_DEAD_DB)).clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        let (dynamics, attack) = if !self.fast_init {
            self.fast_init = true;
            self.dyn_base = fast_rms_db as f64;
            for b in 0..7 {
                self.band_base[b] = band_db[b] as f64;
            }
            (0.0, [0.0f32; 7])
        } else {
            let d = rise(fast_rms_db as f64, self.dyn_base, fast_rms_db > FLUX_GATE_DB);
            let att: [f32; 7] = std::array::from_fn(|b| rise(band_db[b] as f64, self.band_base[b], band_db[b] > FLUX_GATE_DB) as f32);
            self.dyn_base += (1.0 - (-hop_s / 0.4).exp()) * (fast_rms_db as f64 - self.dyn_base);
            let ab = 1.0 - (-hop_s / 0.15).exp();
            for b in 0..7 {
                self.band_base[b] += ab * (band_db[b] as f64 - self.band_base[b]);
            }
            (d, att)
        };

        // Musical path: every second hop once a whole long window is in.
        self.change_env *= (-hop_s / CHANGE_DECAY_S).exp();
        let lw = self.cfg.long_window as u64;
        if self.filled >= lw && (self.filled - lw) % self.cfg.long_hop as u64 == 0 {
            self.compute_long(end_index);
        }
        let mut frame = self.long;
        frame.change = self.change_env.clamp(0.0, 1.0) as f32;
        frame.changes = self.changes;

        FeatureFrame {
            fast_rms_db,
            dynamics: dynamics as f32,
            attack,
            long_valid: frame.long_valid,
            long_index: frame.long_index,
            long_rms_db: frame.long_rms_db,
            chroma: frame.chroma,
            chroma_confidence: frame.chroma_confidence,
            chroma_spread: frame.chroma_spread,
            peaks_hz: frame.peaks_hz,
            peaks_salience: frame.peaks_salience,
            register: frame.register,
            register_spread: frame.register_spread,
            peak_spread: frame.peak_spread,
            novelty: frame.novelty,
            change: frame.change,
            changes: frame.changes,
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

    /// The musical descriptors of the whole long window (see the module
    /// documentation). Stores them in `self.long`.
    fn compute_long(&mut self, end_index: u64) {
        let ln = self.cfg.long_window;
        let sr = self.cfg.sample_rate as f64;
        let hop_s = self.cfg.long_hop as f64 / sr;
        // The ring holds exactly the long window; `pos` is its oldest sample.
        let mut ms = 0.0;
        for ch in 0..2 {
            for k in 0..ln {
                let j = (self.pos + k) % ln;
                let x = if ch == 0 { self.hist_l[j] } else { self.hist_r[j] };
                ms += x * x;
                self.long_buf[k] = x * self.long_window[k];
            }
            let out = if ch == 0 { &mut self.long_spec_l } else { &mut self.long_spec_r };
            let _ = self.long_fft.process(&mut self.long_buf, out);
        }
        let long_rms_db = db_power(ms / (2.0 * ln as f64));
        let bins = ln / 2 + 1;
        let scale = 2.0 / (ln as f64 * self.long_window_power);
        for k in 0..bins {
            let p = 0.5 * (self.long_spec_l[k].norm_sqr() + self.long_spec_r[k].norm_sqr()) * scale;
            self.long_power[k] = if p.is_finite() { p } else { 0.0 };
        }
        let mut out = FeatureFrame::silent(self.cfg.sample_rate);
        out.long_valid = true;
        out.long_index = end_index;
        out.long_rms_db = long_rms_db;
        out.changes = self.changes;
        if long_rms_db < MUSIC_GATE_DB {
            // Resting: no descriptor, and the next audible frame starts a
            // fresh comparison (it cannot look like a change).
            self.nov_init = false;
            self.change_warmup = CHANGE_WARMUP;
            self.change_armed = true;
            self.slot_on = [false; MAX_PEAKS];
            self.long = out;
            return;
        }
        let df = sr / ln as f64;
        let hi = MUSIC_HI_HZ.min(0.45 * sr);
        let k_lo = ((MUSIC_LO_HZ / df).ceil() as usize).max(2);
        let k_hi = ((hi / df).floor() as usize).min(bins - 3);

        // Peak candidates: local maxima at least 6 dB above their
        // neighbourhood (±8 bins, main lobe excluded) and within 60 dB of the
        // strongest, parabolically interpolated on log power. Fixed-size,
        // strongest first.
        let pmax = self.long_power[k_lo..=k_hi].iter().cloned().fold(0.0, f64::max);
        let floor = pmax * 1e-6;
        let mut cand: [(f64, f64); PEAK_CANDIDATES] = [(0.0, 0.0); PEAK_CANDIDATES];
        let mut ncand = 0usize;
        for k in k_lo..=k_hi {
            let p = self.long_power[k];
            if p <= floor || p <= self.long_power[k - 1] || p < self.long_power[k + 1] {
                continue;
            }
            let (a0, a1) = (k.saturating_sub(8).max(1), (k + 8).min(bins - 1));
            let mut sum = 0.0;
            let mut cnt = 0.0;
            for j in a0..=a1 {
                if j + 2 < k || j > k + 2 {
                    sum += self.long_power[j];
                    cnt += 1.0;
                }
            }
            if p < 4.0 * sum / f64::max(cnt, 1.0) {
                continue;
            }
            let (a, b, c) = (self.long_power[k - 1].max(1e-300).ln(), p.ln(), self.long_power[k + 1].max(1e-300).ln());
            let den = a - 2.0 * b + c;
            let d = if den.abs() > 1e-12 { (0.5 * (a - c) / den).clamp(-0.5, 0.5) } else { 0.0 };
            let hz = (k as f64 + d) * df;
            let power = self.long_power[k - 1] + p + self.long_power[k + 1];
            // Merge a candidate closer than 0.3 semitone to a stronger one.
            if let Some(i) = cand[..ncand].iter().position(|(h, _)| (12.0 * (hz / h).log2()).abs() < 0.3) {
                if power > cand[i].1 {
                    cand[i] = (hz, power);
                }
                continue;
            }
            if ncand < PEAK_CANDIDATES {
                cand[ncand] = (hz, power);
                ncand += 1;
            } else if let Some(i) =
                (0..PEAK_CANDIDATES).min_by(|x, y| cand[*x].1.partial_cmp(&cand[*y].1).unwrap_or(std::cmp::Ordering::Equal))
            {
                if power > cand[i].1 {
                    cand[i] = (hz, power);
                }
            }
        }
        cand[..ncand].sort_by(|x, y| {
            y.1.partial_cmp(&x.1).unwrap_or(std::cmp::Ordering::Equal).then(x.0.partial_cmp(&y.0).unwrap_or(std::cmp::Ordering::Equal))
        });

        // Chroma, tuning deviation and register from the candidates
        // (magnitude weighting compresses the partials' range).
        let mut chroma = [0.0f64; CHROMA_BINS];
        let (mut wsum, mut dev, mut lsum, mut l2sum, mut rsum) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for &(hz, power) in &cand[..ncand] {
            let w = power.sqrt();
            let oct = (hz / PITCH_BASE_HZ).log2();
            lsum += w * oct;
            l2sum += w * oct * oct;
            rsum += w;
            if !(CHROMA_LO_HZ..=CHROMA_HI_HZ).contains(&hz) {
                continue;
            }
            let pc = (69.0 + 12.0 * (hz / 440.0).log2()).rem_euclid(12.0);
            let k0 = pc.floor();
            let frac = pc - k0;
            chroma[k0 as usize % 12] += w * (1.0 - frac);
            chroma[(k0 as usize + 1) % 12] += w * frac;
            dev += w * frac.min(1.0 - frac);
            wsum += w;
        }
        if wsum > 0.0 {
            let mut h = 0.0;
            for c in chroma.iter_mut() {
                *c /= wsum;
                if *c > 0.0 {
                    h -= *c * c.ln();
                }
            }
            let spread = (h / (CHROMA_BINS as f64).ln()).clamp(0.0, 1.0);
            let in_tune = (1.0 - (dev / wsum) / 0.2).clamp(0.0, 1.0);
            let level = ((long_rms_db as f64 - MUSIC_GATE_DB as f64) / 12.0).clamp(0.0, 1.0);
            out.chroma = chroma.map(|c| c as f32);
            out.chroma_spread = spread as f32;
            out.chroma_confidence = ((1.0 - spread).sqrt() * in_tune * level).clamp(0.0, 1.0) as f32;
        }
        if rsum > 0.0 {
            let mean = lsum / rsum;
            let var = (l2sum / rsum - mean * mean).max(0.0);
            out.register = (mean / 8.0).clamp(0.0, 1.0) as f32;
            out.register_spread = (var.sqrt() / 3.0).clamp(0.0, 1.0) as f32;
        }

        // Slot-stable salient peaks: a slot keeps the peak nearest its last
        // frequency (within 0.6 semitone); new peaks take free slots,
        // strongest first.
        let top = ncand.min(MAX_PEAKS);
        let mut used = [false; MAX_PEAKS];
        let mut slot_new: [Option<usize>; MAX_PEAKS] = [None; MAX_PEAKS];
        for s in 0..MAX_PEAKS {
            if !self.slot_on[s] {
                continue;
            }
            let mut best: Option<(usize, f64)> = None;
            for (i, (hz, _)) in cand[..top].iter().enumerate() {
                let d = (12.0 * (hz / self.slot_hz[s]).log2()).abs();
                if !used[i] && d < 0.6 && best.is_none_or(|(_, bd)| d < bd) {
                    best = Some((i, d));
                }
            }
            if let Some((i, _)) = best {
                used[i] = true;
                slot_new[s] = Some(i);
            }
        }
        for i in 0..top {
            if !used[i] {
                if let Some(s) = (0..MAX_PEAKS).find(|s| slot_new[*s].is_none() && !self.slot_on[*s]) {
                    slot_new[s] = Some(i);
                    used[i] = true;
                } else if let Some(s) = (0..MAX_PEAKS).find(|s| slot_new[*s].is_none()) {
                    slot_new[s] = Some(i);
                    used[i] = true;
                }
            }
        }
        let pmax_peak = cand[..top].iter().map(|c| c.1).fold(0.0, f64::max).max(1e-300);
        let (mut lo, mut hi_oct) = (f64::INFINITY, f64::NEG_INFINITY);
        for s in 0..MAX_PEAKS {
            match slot_new[s] {
                Some(i) => {
                    let (hz, power) = cand[i];
                    let sal = (power / pmax_peak).sqrt();
                    self.slot_on[s] = true;
                    self.slot_hz[s] = hz;
                    out.peaks_hz[s] = hz as f32;
                    out.peaks_salience[s] = sal as f32;
                    if sal >= 0.1 {
                        let o = (hz / PITCH_BASE_HZ).log2();
                        lo = lo.min(o);
                        hi_oct = hi_oct.max(o);
                    }
                }
                None => {
                    self.slot_on[s] = false;
                    self.slot_hz[s] = 0.0;
                }
            }
        }
        if hi_oct >= lo {
            out.peak_spread = ((hi_oct - lo) / 8.0).clamp(0.0, 1.0) as f32;
        }

        // Pitch spectrum: the strongest magnitude in each quarter-tone bin,
        // in dB relative to the frame's maximum over a 40 dB range. Scaling
        // the input changes nothing.
        self.pitch_spec = [0.0; PITCH_BINS];
        for k in k_lo..=k_hi {
            let q = self.long_bin_q[k];
            if q >= 0 {
                let m = self.long_power[k];
                let slot = &mut self.pitch_spec[q as usize];
                *slot = slot.max(m);
            }
        }
        let qmax = self.pitch_spec.iter().cloned().fold(0.0, f64::max).max(1e-300);
        for v in self.pitch_spec.iter_mut() {
            *v = if *v > 0.0 { (1.0 + 10.0 * (*v / qmax).log10() / 40.0).max(0.0) } else { 0.0 };
        }
        // Novelty: cosine distance between the lightly smoothed current
        // spectrum and a slow reference. A held sound converges to 0.
        let mut novelty = 0.0;
        if !self.nov_init {
            self.nov_cur = self.pitch_spec;
            self.nov_ref = self.pitch_spec;
            self.nov_init = true;
            self.nov_base = 0.0;
            self.nov_var = 0.0;
        } else {
            let a = 1.0 - (-hop_s / NOVELTY_CURRENT_S).exp();
            for q in 0..PITCH_BINS {
                self.nov_cur[q] += a * (self.pitch_spec[q] - self.nov_cur[q]);
            }
            let (mut dot, mut na, mut nb) = (0.0, 0.0, 0.0);
            for q in 0..PITCH_BINS {
                dot += self.nov_cur[q] * self.nov_ref[q];
                na += self.nov_cur[q] * self.nov_cur[q];
                nb += self.nov_ref[q] * self.nov_ref[q];
            }
            novelty = if na > 0.0 && nb > 0.0 { (1.0 - dot / (na * nb).sqrt()).clamp(0.0, 1.0) } else { 0.0 };
            let r = 1.0 - (-hop_s / NOVELTY_REFERENCE_S).exp();
            for q in 0..PITCH_BINS {
                self.nov_ref[q] += r * (self.nov_cur[q] - self.nov_ref[q]);
            }
        }
        // A musical change: novelty well above its own running statistics
        // and risen by as much from its lowest value since the last change.
        // A held chord's novelty only decays after its change, so it never
        // fires twice; the next change rises again from the trough.
        let sigma = self.nov_var.sqrt();
        let threshold = CHANGE_MIN_NOVELTY.max(self.nov_base + 4.0 * sigma);
        let rise = CHANGE_MIN_NOVELTY.max(4.0 * sigma);
        let refractory_ok = self.last_change.is_none_or(|t| end_index.saturating_sub(t) as f64 >= CHANGE_REFRACTORY_S * sr);
        if !self.change_armed {
            // While the new sound is still filling the long window the
            // novelty keeps climbing: the trough is searched only after
            // that peak.
            if self.nov_climbing {
                if novelty < self.nov_prev {
                    self.nov_climbing = false;
                    self.nov_trough = novelty;
                }
            } else {
                self.nov_trough = self.nov_trough.min(novelty);
                if novelty - self.nov_trough > rise {
                    self.change_armed = true;
                }
            }
        }
        if self.change_warmup == 0 && self.change_armed && refractory_ok && novelty > threshold {
            self.change_env = 1.0;
            self.changes = self.changes.wrapping_add(1);
            self.last_change = Some(end_index);
            self.change_armed = false;
            self.nov_climbing = true;
            self.nov_trough = novelty;
        }
        self.nov_prev = novelty;
        if self.change_warmup > 0 {
            self.change_warmup -= 1;
        }
        // The statistics describe the quiescent novelty (noise, vibrato,
        // beating): they follow it slowly and only while no change is in
        // progress, so a run of musical changes cannot raise its own bar.
        if self.change_armed && novelty <= threshold {
            let b = 1.0 - (-hop_s / 2.0).exp();
            let d = novelty - self.nov_base;
            self.nov_base += b * d;
            self.nov_var = (1.0 - b) * (self.nov_var + b * d * d);
        }
        out.novelty = (novelty / 0.5).clamp(0.0, 1.0) as f32;
        out.changes = self.changes;
        self.long = out;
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
