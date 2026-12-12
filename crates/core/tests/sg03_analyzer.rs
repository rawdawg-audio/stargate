//! SG-03: the feature analyzer against signals whose correct features are
//! known analytically. Every test drives the production `Analyzer`.

use sg_core::analysis::{Analyzer, AnalyzerConfig, FeatureFrame, BAND_EDGES};
use std::f64::consts::TAU;

fn sine(n: usize, rate: f64, hz: f64, amp: f64) -> Vec<f32> {
    (0..n).map(|i| (amp * (TAU * hz * i as f64 / rate).sin()) as f32).collect()
}

fn noise(n: usize, seed: u64) -> Vec<f32> {
    let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            ((s >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0) as f32 * 0.5
        })
        .collect()
}

/// Narrowband noise: white noise through a resonant two-pole band-pass.
fn narrow_noise(n: usize, rate: f64, hz: f64) -> Vec<f32> {
    let w = noise(n, 3);
    let r = 0.995f64;
    let c = 2.0 * r * (TAU * hz / rate).cos();
    let (mut y1, mut y2) = (0.0f64, 0.0f64);
    w.iter()
        .map(|x| {
            let y = *x as f64 + c * y1 - r * r * y2;
            y2 = y1;
            y1 = y;
            (y * 0.02) as f32
        })
        .collect()
}

fn analyse(l: &[f32], r: &[f32], rate: u32) -> Vec<FeatureFrame> {
    let mut a = Analyzer::new(rate);
    let mut frames = Vec::new();
    a.push(l, r, 0, 1, |f| frames.push(*f));
    frames
}

fn last(l: &[f32], r: &[f32], rate: u32) -> FeatureFrame {
    *analyse(l, r, rate).last().expect("at least one frame")
}

fn cents(a: f64, b: f64) -> f64 {
    1200.0 * (a / b).log2().abs()
}

#[test]
fn full_scale_sine_is_calibrated_at_every_rate() {
    for rate in [44_100u32, 48_000, 96_000, 192_000] {
        let x = sine(rate as usize, rate as f64, 997.0, 1.0);
        let f = last(&x, &x, rate);
        assert!(f.valid);
        assert!((f.rms_db + 3.0103).abs() < 0.2, "{rate} Hz: RMS {} dBFS", f.rms_db);
        assert!(f.peak_db <= 0.0 && f.peak_db > -0.1, "{rate} Hz: peak {} dBFS", f.peak_db);
        let cfg = AnalyzerConfig::for_rate(rate);
        assert_eq!(cfg.hop * 4, cfg.window);
        assert!(cfg.window <= 8192);
        // A tone inside a band (geometric centre of 1–3 kHz) puts the sine's
        // whole power there.
        let y = sine(rate as usize, rate as f64, 1732.0, 1.0);
        let g = last(&y, &y, rate);
        assert!((g.band_db[4] + 3.01).abs() < 0.2, "{rate} Hz: 1–3 kHz band {} dB", g.band_db[4]);
        let df = rate as f64 / cfg.window as f64;
        assert!((f.centroid_hz as f64 - 997.0).abs() < df, "{rate} Hz: centroid {}", f.centroid_hz);
    }
}

#[test]
fn tones_land_in_their_bands_and_the_centroid_follows() {
    let rate = 48_000;
    let cases = [(40.0, 0), (100.0, 1), (250.0, 2), (700.0, 3), (2000.0, 4), (5000.0, 5), (12_000.0, 6)];
    let mut prev_centroid = 0.0;
    for (hz, band) in cases {
        let x = sine(24_000, rate as f64, hz, 0.5);
        let f = last(&x, &x, rate);
        let loudest = (0..7).max_by(|a, b| f.band_db[*a].partial_cmp(&f.band_db[*b]).unwrap()).unwrap();
        assert_eq!(loudest, band, "{hz} Hz: bands {:?}", f.band_db);
        assert!(hz >= BAND_EDGES[band].0 && hz < BAND_EDGES[band].1);
        // Other bands are well below (no leakage across a decade).
        for b in 0..7 {
            if (b as i32 - band as i32).abs() > 1 {
                assert!(f.band_db[b] < f.band_db[band] - 30.0, "{hz} Hz leaks into band {b}: {:?}", f.band_db);
            }
        }
        assert!(f.centroid > prev_centroid, "centroid rises with frequency");
        prev_centroid = f.centroid;
    }
}

#[test]
fn entropy_orders_sine_narrow_noise_white_noise() {
    let rate = 48_000;
    let s = sine(24_000, rate as f64, 1000.0, 0.5);
    let nn = narrow_noise(24_000, rate as f64, 1000.0);
    let wn = noise(24_000, 9);
    let e = |x: &[f32]| last(x, x, rate).entropy;
    let (es, enn, ewn) = (e(&s), e(&nn), e(&wn));
    assert!(es < enn && enn < ewn, "entropy sine {es} < narrow noise {enn} < white noise {ewn}");
    assert!(ewn > 0.85, "white noise entropy {ewn}");
    assert!(es < 0.4, "sine entropy {es}");
    let silent = vec![0.0f32; 8192];
    let f = last(&silent, &silent, rate);
    assert_eq!(f.entropy, 0.0, "silence has entropy 0");
    assert_eq!(f.centroid, 0.5, "silence has the neutral centroid");
}

#[test]
fn monophonic_pitch_is_within_35_cents_and_gated() {
    let rate = 48_000;
    for hz in [82.41, 110.0, 220.0, 440.0, 1000.0, 1760.0] {
        let x = sine(12_000, rate as f64, hz, 0.4);
        let f = last(&x, &x, rate);
        assert!(f.pitch_hz > 0.0, "{hz} Hz: no pitch");
        assert!(cents(f.pitch_hz as f64, hz) < 35.0, "{hz} Hz detected as {} Hz", f.pitch_hz);
        assert!(f.pitch_confidence > 0.8, "{hz} Hz: confidence {}", f.pitch_confidence);
    }
    // A harmonic-rich tone (sawtooth-like) keeps its fundamental.
    let saw: Vec<f32> = (0..12_000)
        .map(|i| ((1..=12).map(|k| (TAU * 110.0 * k as f64 * i as f64 / rate as f64).sin() / k as f64).sum::<f64>() * 0.2) as f32)
        .collect();
    let f = last(&saw, &saw, rate);
    assert!(cents(f.pitch_hz as f64, 110.0) < 35.0, "sawtooth 110 Hz detected as {}", f.pitch_hz);
    // Silence, white noise and very quiet input: no pitch, no confidence.
    let silent = vec![0.0f32; 8192];
    let f = last(&silent, &silent, rate);
    assert_eq!((f.pitch_hz, f.pitch_confidence), (0.0, 0.0));
    let wn = noise(12_000, 4);
    let f = last(&wn, &wn, rate);
    assert_eq!(f.pitch_hz, 0.0, "white noise produced a pitch {}", f.pitch_hz);
    let quiet = sine(12_000, rate as f64, 440.0, 1.0e-4);
    let f = last(&quiet, &quiet, rate);
    assert_eq!(f.pitch_confidence, 0.0, "below the gate there is no pitch");
}

#[test]
fn a_cluster_gets_no_confident_invented_fundamental() {
    let rate = 48_000;
    // An equal-tempered cluster with a semitone (A4, B♭4, C#5, E5).
    let notes = [440.0, 466.16, 554.37, 659.26];
    let x: Vec<f32> =
        (0..12_000).map(|i| notes.iter().map(|hz| (TAU * hz * i as f64 / rate as f64).sin() * 0.2).sum::<f64>() as f32).collect();
    let f = last(&x, &x, rate);
    let single = last(&sine(12_000, rate as f64, 440.0, 0.4), &sine(12_000, rate as f64, 440.0, 0.4), rate);
    assert!(
        f.pitch_hz == 0.0 || f.pitch_confidence < single.pitch_confidence - 0.2,
        "cluster: pitch {} Hz with confidence {}",
        f.pitch_hz,
        f.pitch_confidence
    );
    for hz in notes {
        assert!(
            f.pitch_hz == 0.0 || cents(f.pitch_hz as f64, hz) > 50.0,
            "the cluster was labelled as one of its notes ({} Hz)",
            f.pitch_hz
        );
    }
}

#[test]
fn stereo_correlation_width_balance_and_antiphase_energy() {
    let rate = 48_000;
    let x = sine(12_000, rate as f64, 300.0, 0.5);
    let neg: Vec<f32> = x.iter().map(|v| -v).collect();
    let zero = vec![0.0f32; 12_000];
    let same = last(&x, &x, rate);
    assert!((same.correlation - 1.0).abs() < 1e-4 && same.width < 1e-4 && same.balance.abs() < 1e-4);
    let anti = last(&x, &neg, rate);
    assert!((anti.correlation + 1.0).abs() < 1e-4, "antiphase correlation {}", anti.correlation);
    assert!((anti.width - 1.0).abs() < 1e-4, "antiphase width {}", anti.width);
    // No energy is lost to cancellation: levels and bands equal L=R's.
    assert!((anti.rms_db - same.rms_db).abs() < 1e-3);
    for b in 0..7 {
        assert!((anti.band_db[b] - same.band_db[b]).abs() < 1e-3, "band {b}");
    }
    let left = last(&x, &zero, rate);
    assert!((left.balance + 1.0).abs() < 1e-6, "left-only balance {}", left.balance);
    let right = last(&zero, &x, rate);
    assert!((right.balance - 1.0).abs() < 1e-6, "right-only balance {}", right.balance);
    // Independent noise: correlation near 0, width near 0.5.
    let (a, b) = (noise(24_000, 1), noise(24_000, 2));
    let f = last(&a, &b, rate);
    assert!(f.correlation.abs() < 0.1 && (f.width - 0.5).abs() < 0.1, "independent: ρ {} width {}", f.correlation, f.width);
    // Silence: neutral, not undefined.
    let s = last(&zero, &zero, rate);
    assert_eq!((s.correlation, s.width, s.balance), (0.0, 0.0, 0.0));
}

#[test]
fn an_attack_is_an_onset_and_a_gap_is_not() {
    let rate = 48_000;
    // Silence, then a tone burst: one onset close to the attack.
    let mut x = vec![0.0f32; 24_000];
    x.extend(sine(24_000, rate as f64, 600.0, 0.5));
    let frames = analyse(&x, &x, rate);
    let first = frames.iter().find(|f| f.onsets > 0).expect("the attack produced an onset");
    assert!(first.sample_index >= 24_000 && first.sample_index <= 24_000 + 3 * 512 + 2048, "onset at {}", first.sample_index);
    let total = frames.last().unwrap().onsets;
    assert_eq!(total, 1, "a steady tone after the attack produced more onsets");
    // Steady noise interrupted by a capture gap: nothing fires.
    let n = noise(48_000, 5);
    let mut a = Analyzer::new(rate);
    let mut onsets = 0;
    a.push(&n[..20_000], &n[..20_000], 0, 1, |f| onsets = f.onsets);
    let before = onsets;
    // The next block starts 5000 samples later (frames were dropped).
    a.push(&n[25_000..], &n[25_000..], 25_000, 1, |f| onsets = f.onsets);
    assert_eq!(onsets, before, "a gap in steady noise produced a fake onset");
    assert_eq!(a.gaps(), 1);
    // A generation change (reset) is a discontinuity too.
    a.push(&n[..10_000], &n[..10_000], 0, 2, |f| onsets = f.onsets);
    assert_eq!(onsets, before);
    assert_eq!(a.gaps(), 2);
}

#[test]
fn a_discontinuity_needs_a_whole_fresh_window_and_invents_no_silence() {
    let rate = 48_000;
    let x = sine(10_000, rate as f64, 440.0, 0.5);
    let mut a = Analyzer::new(rate);
    let mut ends = Vec::new();
    a.push(&x[..5000], &x[..5000], 0, 1, |f| ends.push(f.sample_index));
    let before = ends.len();
    // 1000 frames after the gap: less than a window, no frame yet.
    a.push(&x[..1000], &x[..1000], 9_000, 1, |f| ends.push(f.sample_index));
    assert_eq!(ends.len(), before, "a frame was computed from a window spanning a gap");
    a.push(&x[1000..2048], &x[1000..2048], 10_000, 1, |f| ends.push(f.sample_index));
    assert_eq!(ends.len(), before + 1);
    assert_eq!(*ends.last().unwrap(), 9_000 + 2048, "the first frame after a gap ends exactly one window later");
    let f = a.last();
    assert!((f.rms_db - (-9.03)).abs() < 0.3, "the fresh window holds only real samples ({} dB)", f.rms_db);
}

#[test]
fn non_finite_and_absurd_input_gives_finite_features() {
    let rate = 48_000;
    let mut x = sine(12_000, rate as f64, 440.0, 0.5);
    for i in (0..x.len()).step_by(97) {
        x[i] = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX, -f32::MAX, f32::MIN_POSITIVE / 2.0][i % 6];
    }
    for f in analyse(&x, &x, rate) {
        let words = f.to_words();
        let back = FeatureFrame::from_words(&words);
        assert_eq!(back, f, "packing round-trips");
        for v in [
            f.rms_db,
            f.peak_db,
            f.centroid_hz,
            f.centroid,
            f.spread_hz,
            f.spread,
            f.entropy,
            f.flux,
            f.onset,
            f.pitch_hz,
            f.pitch_confidence,
            f.harmonicity,
            f.correlation,
            f.width,
            f.balance,
            f.evolution,
        ]
        .into_iter()
        .chain(f.band_db)
        {
            assert!(v.is_finite(), "non-finite feature in {f:?}");
        }
        assert!((0.0..=1.0).contains(&f.centroid) && (-1.0..=1.0).contains(&f.correlation) && (0.0..=1.0).contains(&f.entropy));
    }
}

#[test]
fn frames_do_not_depend_on_how_the_stream_is_partitioned() {
    let rate = 48_000;
    let l = noise(30_000, 7);
    let r = sine(30_000, rate as f64, 330.0, 0.3);
    let whole = analyse(&l, &r, rate);
    for pattern in [vec![1usize], vec![17], vec![64], vec![511, 3, 1024, 7], vec![4096]] {
        let mut a = Analyzer::new(rate);
        let mut frames = Vec::new();
        let (mut pos, mut k) = (0usize, 0usize);
        while pos < l.len() {
            let len = pattern[k % pattern.len()].min(l.len() - pos);
            a.push(&l[pos..pos + len], &r[pos..pos + len], pos as u64, 1, |f| frames.push(*f));
            pos += len;
            k += 1;
        }
        assert_eq!(frames, whole, "partition {pattern:?} changed the frames");
    }
}

#[test]
fn idle_is_entered_after_200_ms_below_minus_90_and_left_above_minus_84() {
    let rate = 48_000;
    let mut a = Analyzer::new(rate);
    let mut flags = Vec::new();
    let tone = |db: f64, n: usize| sine(n, rate as f64, 440.0, 10f64.powf(db / 20.0) * 2f64.sqrt());
    let loud = tone(-20.0, 24_000);
    a.push(&loud, &loud, 0, 1, |f| flags.push(f.idle));
    assert!(!*flags.last().unwrap(), "a -20 dB tone is not idle");
    let silent = vec![0.0f32; 24_000];
    let mut pos = 24_000u64;
    let mut idle: Vec<(u64, bool)> = Vec::new();
    a.push(&silent, &silent, pos, 1, |f| idle.push((f.sample_index - pos, f.idle)));
    pos += 24_000;
    let entered = idle.iter().find(|(_, i)| *i).map(|(t, _)| *t).expect("silence enters idle");
    assert!(entered as f64 >= 0.2 * rate as f64, "idle after only {entered} samples");
    // A -87 dB tone does not leave idle (hysteresis); -80 dB does.
    let mut last_idle = true;
    let q = tone(-87.0, 24_000);
    a.push(&q, &q, pos, 1, |f| last_idle = f.idle);
    pos += 24_000;
    assert!(last_idle, "-87 dBFS left idle");
    let q = tone(-80.0, 24_000);
    a.push(&q, &q, pos, 1, |f| last_idle = f.idle);
    assert!(!last_idle, "-80 dBFS did not leave idle");
}

#[test]
fn steady_noise_has_no_onsets_and_each_burst_of_a_train_has_one() {
    let rate = 48_000;
    let n = noise(10 * rate as usize, 31);
    let frames = analyse(&n, &n, rate);
    assert_eq!(frames.last().unwrap().onsets, 0, "10 s of steady white noise produced onsets");
    // Eight 100 ms bursts every 500 ms over a quiet bed.
    let bed = noise(5 * rate as usize, 8);
    let mut x: Vec<f32> = bed.iter().map(|v| v * 0.01).collect();
    for k in 0..8 {
        // After the first window and the onset warm-up (fresh data at the
        // start of analysis is never an attack).
        let start = (k * rate as usize) / 2 + 12_000;
        for i in 0..rate as usize / 10 {
            x[start + i] += (0.5 * (TAU * 330.0 * i as f64 / rate as f64).sin()) as f32;
        }
    }
    let frames = analyse(&x, &x, rate);
    assert_eq!(frames.last().unwrap().onsets, 8, "one onset per burst");
}
