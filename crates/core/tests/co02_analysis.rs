//! CO-02: the musical analysis on level-matched PCM fixtures
//! (`test-support/music.rs`). Every test drives the production `Analyzer`.
//! The limits are measured properties of these fixtures, with margins; the
//! printed values are the evidence.

#[path = "../../../test-support/music.rs"]
mod music;

use music::{Fixture, Segment};
use sg_core::analysis::{Analyzer, AnalyzerConfig, FeatureFrame, FRAME_WORDS};

fn frames(f: &Fixture) -> Vec<FeatureFrame> {
    let mut a = Analyzer::new(f.rate);
    let mut out = Vec::new();
    a.push(&f.left, &f.right, 0, 1, |x| out.push(*x));
    out
}

fn at(frames: &[FeatureFrame], rate: u32, t: f64) -> FeatureFrame {
    let idx = (t * rate as f64) as u64;
    *frames.iter().rev().find(|f| f.sample_index <= idx).expect("frame")
}

fn argmax(c: &[f32]) -> usize {
    (0..c.len()).max_by(|a, b| c[*a].partial_cmp(&c[*b]).unwrap()).unwrap()
}

fn top_classes(c: &[f32; 12], n: usize) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..12).collect();
    idx.sort_by(|a, b| c[*b].partial_cmp(&c[*a]).unwrap());
    idx.truncate(n);
    idx.sort();
    idx
}

/// Change events (sample times) in a run.
fn change_times(frames: &[FeatureFrame], rate: u32) -> Vec<f64> {
    let mut out = Vec::new();
    let mut prev = frames.first().map(|f| f.changes).unwrap_or(0);
    for f in frames {
        if f.changes != prev {
            out.push(f.sample_index as f64 / rate as f64);
            prev = f.changes;
        }
    }
    out
}

#[test]
fn the_tonal_fixtures_are_level_matched_within_a_quarter_db() {
    for f in music::catalogue(music::RATE) {
        if matches!(f.name.as_str(), "dynamics" | "bursts" | "reverb-tail") {
            continue;
        }
        let mut bounds = vec![0.0];
        bounds.extend(f.events.iter().cloned());
        bounds.push(f.seconds());
        let levels: Vec<f64> = bounds.windows(2).map(|w| music::steady_rms_db(&f, w[0] + 0.05, w[1] - 0.05)).collect();
        let (lo, hi) = levels.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(*x), b.max(*x)));
        println!("{:<16} segment RMS {:?}", f.name, levels.iter().map(|x| format!("{x:.3}")).collect::<Vec<_>>());
        assert!(hi - lo <= 0.25, "{}: segments differ by {:.3} dB", f.name, hi - lo);
    }
}

#[test]
fn chroma_names_the_pitch_classes_of_clean_notes_and_chords() {
    let rate = music::RATE;
    let cases: [(&[&str], &[usize]); 6] = [
        (&["A3"], &[9]),
        (&["D4"], &[2]),
        (&["F#4"], &[6]),
        (&["C4", "Eb4", "G4"], &[0, 3, 7]),
        (&["Eb4", "G4", "Bb4"], &[3, 7, 10]),
        (&["G3", "B3", "D4"], &[2, 7, 11]),
    ];
    for (notes, classes) in cases {
        let f = music::held("x", Segment::notes(notes, 1.5), -24.0, rate);
        let fr = at(&frames(&f), rate, 1.4);
        assert!(fr.long_valid);
        let top = top_classes(&fr.chroma, classes.len());
        let inside: f32 = classes.iter().map(|c| fr.chroma[*c]).sum();
        println!(
            "{notes:?}: top {top:?}, mass on expected classes {inside:.2}, confidence {:.2}, spread {:.2}",
            fr.chroma_confidence, fr.chroma_spread
        );
        assert_eq!(top, classes.to_vec(), "{notes:?} chroma {:?}", fr.chroma);
        assert!(inside >= 0.6, "{notes:?}: only {inside:.2} of the chroma on the notes");
        assert!(fr.chroma_confidence >= 0.35, "{notes:?}: confidence {}", fr.chroma_confidence);
        assert!((fr.chroma.iter().sum::<f32>() - 1.0).abs() < 1e-4);
    }
}

#[test]
fn an_octave_moves_the_register_not_the_pitch_class() {
    let rate = music::RATE;
    let a3 = at(&frames(&music::held("a3", Segment::notes(&["A3"], 1.5), -24.0, rate)), rate, 1.4);
    let a4 = at(&frames(&music::held("a4", Segment::notes(&["A4"], 1.5), -24.0, rate)), rate, 1.4);
    println!("register A3 {:.3}, A4 {:.3}", a3.register, a4.register);
    assert_eq!(argmax(&a3.chroma), 9);
    assert_eq!(argmax(&a4.chroma), 9);
    assert!((a4.register - a3.register - 0.125).abs() < 0.03, "one octave = 1/8 of the register range");
}

#[test]
fn equal_loudness_changes_fire_musical_changes_without_a_level_rise() {
    let rate = music::RATE;
    for name in ["notes", "octave", "chords", "common-tone", "added-interval", "inharmonic", "quarter-tones"] {
        let f = music::by_name(name, rate).unwrap();
        let fr = frames(&f);
        let changes = change_times(&fr, rate);
        let onsets = fr.last().unwrap().onsets;
        let mut lat = Vec::new();
        for e in &f.events {
            let hit = changes.iter().find(|t| **t >= *e && **t <= e + 0.45);
            lat.push(hit.map(|t| t - e));
        }
        println!("{name:<15} events {:?} changes {:?} latency {:?} rise-onsets {onsets}", f.events, changes, lat);
        for (e, l) in f.events.iter().zip(&lat) {
            assert!(l.is_some(), "{name}: no musical change within 450 ms of the change at {e} s");
        }
        // Nothing fires apart from the changes (no retrigger while held).
        assert!(changes.len() <= f.events.len(), "{name}: {} changes for {} events", changes.len(), f.events.len());
        // The rise-gated onset (unchanged) does not see these: no level rise.
        assert_eq!(onsets, 0, "{name}: the level-matched change produced rise-gated onsets");
    }
}

#[test]
fn a_held_chord_or_steady_noise_does_not_retrigger() {
    let rate = music::RATE;
    let held = music::held("held", Segment::notes(&["C4", "E4", "G4", "B4"], 6.0), -24.0, rate);
    let fr = frames(&held);
    let n = change_times(&fr, rate);
    let late: Vec<f32> = fr.iter().filter(|f| f.sample_index as f64 > 2.0 * rate as f64).map(|f| f.novelty).collect();
    let max_late = late.iter().cloned().fold(0.0, f32::max);
    println!("held chord: changes {n:?}, max novelty after 2 s {max_late:.3}");
    assert!(n.is_empty());
    assert!(max_late < 0.05, "a held chord keeps novelty {max_late}");
    // White noise: spectral peaks come and go, the reference averages them.
    let mut s = 0x5EEDu64;
    let mut noise = vec![0.0f32; 6 * rate as usize];
    for v in noise.iter_mut() {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        *v = ((s >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0) as f32 * 0.1;
    }
    let mut a = Analyzer::new(rate);
    let mut changes = 0;
    let mut last = 0;
    a.push(&noise, &noise, 0, 1, |f| {
        if f.changes != last {
            changes += 1;
            last = f.changes;
        }
    });
    println!("6 s of white noise: {changes} changes");
    assert!(changes <= 1, "steady noise fired {changes} musical changes");
}

#[test]
fn inharmonic_and_detuned_spectra_get_a_low_chroma_confidence() {
    let rate = music::RATE;
    let harmonic = at(&frames(&music::held("h", Segment::notes(&["D4", "A4"], 1.5), -24.0, rate)), rate, 1.4);
    let bell = Segment { hz: vec![music::hz("D4"), music::hz("A4")], seconds: 1.5, timbre: music::Timbre::Inharmonic(music::BELL) };
    let bell = at(&frames(&music::held("b", bell, -24.0, rate)), rate, 1.4);
    let qt = Segment { hz: vec![music::midi_hz(69.5)], seconds: 1.5, timbre: music::PAD };
    let qt = at(&frames(&music::held("q", qt, -24.0, rate)), rate, 1.4);
    println!(
        "confidence: harmonic dyad {:.2}, bell dyad {:.2}, quarter-tone A4+50c {:.2}",
        harmonic.chroma_confidence, bell.chroma_confidence, qt.chroma_confidence
    );
    assert!(harmonic.chroma_confidence >= 0.35);
    assert!(bell.chroma_confidence < 0.5 * harmonic.chroma_confidence);
    assert!(qt.chroma_confidence < 0.2, "a quarter tone is not a pitch class");
    // The quarter tone splits between A and A#; nothing claims a single note.
    assert!((qt.chroma[9] - qt.chroma[10]).abs() < 0.25, "{:?}", qt.chroma);
}

#[test]
fn salient_peaks_are_accurate_and_keep_their_slots() {
    let rate = music::RATE;
    let f = music::held("a3", Segment::notes(&["A3"], 3.0), -24.0, rate);
    let fr = frames(&f);
    let valid: Vec<&FeatureFrame> = fr.iter().filter(|x| x.long_valid && x.sample_index as f64 > 0.5 * rate as f64).collect();
    let first = valid[0];
    let slot = (0..8).find(|s| (first.peaks_hz[*s] - 220.0).abs() < 2.0).expect("a slot holds 220 Hz");
    for x in &valid {
        let cents = 1200.0 * (x.peaks_hz[slot] as f64 / 220.0).log2();
        assert!(cents.abs() < 5.0, "slot {slot}: {} Hz", x.peaks_hz[slot]);
        assert!(x.peaks_salience[slot] > 0.5);
        for k in [2.0f32, 3.0] {
            assert!(x.peaks_hz.iter().any(|h| (h / (220.0 * k) - 1.0).abs() < 0.003), "partial {k}");
        }
    }
    let silent = frames(&music::silence(1.0, rate));
    let l = silent.last().unwrap();
    assert!(l.peaks_salience.iter().all(|s| *s == 0.0) && l.chroma.iter().all(|c| *c == 0.0));
    assert_eq!(l.chroma_confidence, 0.0);
}

#[test]
fn a_gap_restarts_the_musical_path_and_fires_nothing() {
    let rate = music::RATE;
    let cm = music::held("cm", Segment::notes(&["C4", "Eb4", "G4"], 2.0), -24.0, rate);
    let eb = music::held("eb", Segment::notes(&["Eb4", "G4", "Bb4"], 2.0), -24.0, rate);
    let mut a = Analyzer::new(rate);
    let mut fr = Vec::new();
    a.push(&cm.left, &cm.right, 0, 1, |x| fr.push(*x));
    let before = fr.last().unwrap().changes;
    // Discontinuity (index jump), then a different chord.
    let mut after = Vec::new();
    a.push(&eb.left, &eb.right, 10 * rate as u64, 1, |x| after.push(*x));
    let cfg = AnalyzerConfig::for_rate(rate);
    let first_long = after.iter().find(|x| x.long_valid).unwrap();
    assert!(first_long.sample_index >= 10 * rate as u64 + cfg.long_window as u64, "long validity needs a whole fresh window");
    assert!(after.iter().all(|x| x.changes == before), "a new spectrum after a gap is not a change");
    assert!(after.iter().take_while(|x| !x.long_valid).all(|x| x.change == 0.0 && x.chroma_confidence == 0.0));
}

#[test]
fn new_features_do_not_depend_on_block_partitioning() {
    let rate = music::RATE;
    let f = music::by_name("chords", rate).unwrap();
    let whole = frames(&f);
    let mut a = Analyzer::new(rate);
    let mut parts = Vec::new();
    let mut i = 0usize;
    let mut k = 0usize;
    while i < f.left.len() {
        let n = [1usize, 7, 64, 333, 4096, 17][k % 6].min(f.left.len() - i);
        a.push(&f.left[i..i + n], &f.right[i..i + n], i as u64, 1, |x| parts.push(*x));
        i += n;
        k += 1;
    }
    assert_eq!(whole.len(), parts.len());
    for (x, y) in whole.iter().zip(&parts) {
        assert_eq!(x.to_words(), y.to_words());
    }
}

#[test]
fn dynamics_and_band_attacks_follow_level_steps_and_bursts() {
    let rate = music::RATE;
    let f = music::by_name("dynamics", rate).unwrap();
    let fr = frames(&f);
    let steady = fr.iter().filter(|x| (0.8..1.9).contains(&(x.sample_index as f64 / rate as f64))).map(|x| x.dynamics).fold(0.0, f32::max);
    let after = fr.iter().filter(|x| (2.0..2.15).contains(&(x.sample_index as f64 / rate as f64))).map(|x| x.dynamics).fold(0.0, f32::max);
    println!("dynamics: steady max {steady:.3}, after +12 dB {after:.3}");
    assert!(steady < 0.02 && after > 0.6);
    let b = music::by_name("bursts", rate).unwrap();
    let fr = frames(&b);
    for e in &b.events {
        let peak = fr
            .iter()
            .filter(|x| (*e..e + 0.08).contains(&(x.sample_index as f64 / rate as f64)))
            .map(|x| x.attack[5].max(x.attack[6]))
            .fold(0.0, f32::max);
        assert!(peak > 0.5, "burst at {e}: high attack {peak}");
    }
}

#[test]
fn every_supported_rate_has_a_bounded_musical_window_and_finds_a4() {
    for rate in [8_000u32, 44_100, 48_000, 96_000, 192_000, 384_000] {
        let cfg = AnalyzerConfig::for_rate(rate);
        assert_eq!(cfg.long_window, 4 * cfg.window);
        assert_eq!(cfg.long_hop, 2 * cfg.hop);
        assert!(cfg.long_window <= 32_768);
        let f = music::held("a4", Segment::notes(&["A4"], 2.0), -24.0, rate);
        let fr = frames(&f);
        let last = fr.last().unwrap();
        assert!(last.long_valid, "{rate}");
        assert_eq!(argmax(&last.chroma), 9, "{rate} Hz chroma {:?}", last.chroma);
        assert!(last.peaks_hz.iter().any(|h| (h / 440.0 - 1.0).abs() < 0.003), "{rate}");
    }
}

#[test]
fn the_mailbox_never_tears_a_whole_feature_frame() {
    use sg_core::worker::FeatureMailbox;
    let m = std::sync::Arc::new(FeatureMailbox::default());
    let w = m.clone();
    let frame_of = |k: u32| {
        let x = k as f32;
        FeatureFrame {
            valid: true,
            sample_index: k as u64,
            onsets: k,
            changes: k,
            chroma: [x; 12],
            peaks_hz: [x; 8],
            peaks_salience: [x; 8],
            attack: [x; 7],
            novelty: x,
            register: x,
            long_index: k as u64,
            ..FeatureFrame::default()
        }
    };
    // The writer goes on until the reader has seen enough: on a busy machine a fixed number of
    // writes can be over before the reader gets a turn.
    let enough = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop = enough.clone();
    let writer = std::thread::spawn(move || {
        let mut k = 0u32;
        while k < 100_000 || !stop.load(std::sync::atomic::Ordering::Relaxed) {
            k += 1;
            w.publish(&frame_of(k));
        }
        k
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let (mut distinct, mut last, mut torn) = (0, 0, None);
    while !writer.is_finished() {
        match m.latest() {
            Some((f, seq)) => {
                if f.to_words() != frame_of(seq as u32).to_words() {
                    torn = torn.or(Some(seq));
                }
                distinct += u32::from(seq != last);
                last = seq;
            }
            None => std::thread::yield_now(),
        }
        if distinct >= 20 || torn.is_some() || std::time::Instant::now() > deadline {
            enough.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
    let written = writer.join().unwrap();
    assert_eq!(torn, None, "torn frame (sequence number)");
    assert!(distinct >= 20, "only {distinct} frames read during {written} writes");
    let (f, seq) = m.latest().unwrap();
    assert_eq!((f.to_words(), seq), (frame_of(written).to_words(), written as u64), "the last write is the one that stays");
    const { assert!(FRAME_WORDS >= 75) };
}

#[test]
fn a_new_chord_over_a_long_tail_is_a_change_and_the_tail_alone_is_not() {
    let rate = music::RATE;
    let f = music::by_name("reverb-tail", rate).unwrap();
    let fr = frames(&f);
    let changes = change_times(&fr, rate);
    println!("reverb tail: changes at {changes:?} (strike over the tail at {:?})", f.events);
    // The first strike is not a change (fresh start); the decaying tail
    // fires nothing; the second chord over the tail does, promptly.
    assert!(changes.iter().all(|t| *t >= 3.0), "the decay alone fired at {changes:?}");
    let hit = changes.iter().find(|t| (3.0..3.45).contains(*t));
    assert!(hit.is_some(), "no change for the chord struck over the tail");
    assert!(changes.len() <= 2);
}
