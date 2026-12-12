//! Original synthetic test audio (no third-party recordings): every fixture
//! is generated here, deterministically.

use std::f64::consts::TAU;

pub const KINDS: [&str; 10] = ["sine", "chord", "drone", "tail", "noise", "dual-band", "bursts", "sweep", "silence", "cluster"];

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }
}

fn db(x: f64) -> f64 {
    10f64.powf(x / 20.0)
}

/// Synthesizes `kind` for `seconds` at `rate`. Returns (left, right).
pub fn synth(kind: &str, seconds: f64, rate: u32) -> Result<(Vec<f32>, Vec<f32>), String> {
    let n = (seconds * rate as f64).round() as usize;
    let fs = rate as f64;
    let t = |i: usize| i as f64 / fs;
    let mut l = vec![0.0f64; n];
    let mut r = vec![0.0f64; n];
    let mut rng = Rng(0x2001_5EED);
    match kind {
        "sine" => {
            for i in 0..n {
                let v = db(-12.0) * (TAU * 440.0 * t(i)).sin();
                l[i] = v;
                r[i] = v;
            }
        }
        "chord" | "cluster" => {
            // A minor add9 voicing (or a semitone cluster) with soft attack
            // and slight stereo detune.
            let notes: &[f64] = if kind == "chord" { &[220.0, 261.63, 329.63, 493.88] } else { &[440.0, 466.16, 554.37, 659.26] };
            for i in 0..n {
                let env = (t(i) / 0.4).min(1.0);
                let (mut a, mut b) = (0.0, 0.0);
                for (k, hz) in notes.iter().enumerate() {
                    let d = 1.0 + 0.0015 * (k as f64 - 1.5);
                    a += (TAU * hz * t(i)).sin() + 0.3 * (TAU * 2.0 * hz * t(i)).sin();
                    b += (TAU * hz * d * t(i)).sin() + 0.3 * (TAU * 2.0 * hz * d * t(i)).sin();
                }
                l[i] = db(-20.0) * env * a;
                r[i] = db(-20.0) * env * b;
            }
        }
        "drone" => {
            // A sustained low cluster whose partials breathe slowly and whose
            // stereo image widens and narrows: an evolving ambient pad.
            let partials = [55.0, 82.5, 110.0, 164.8, 220.0, 329.6, 440.0, 659.3];
            for i in 0..n {
                let tt = t(i);
                let env = (tt / 2.0).min(1.0);
                let width = 0.5 + 0.5 * (TAU * tt / 11.0).sin();
                let (mut a, mut b) = (0.0, 0.0);
                for (k, hz) in partials.iter().enumerate() {
                    let amp = (0.6 + 0.4 * (TAU * tt / (5.0 + 2.3 * k as f64) + k as f64).sin()) / (1.0 + k as f64 * 0.6);
                    let ph = TAU * hz * tt;
                    a += amp * ph.sin();
                    b += amp * (ph + width * 0.8 * k as f64).sin();
                }
                l[i] = db(-16.0) * env * a;
                r[i] = db(-16.0) * env * b;
            }
        }
        "tail" => {
            // Two seconds of chord, then a decaying, decorrelated diffuse
            // tail (filtered noise with an exponential envelope).
            let (ch_l, ch_r) = synth("chord", seconds.min(2.0), rate)?;
            let (mut fl, mut fr) = (0.0f64, 0.0f64);
            for i in 0..n {
                let tt = t(i);
                let dry = if i < ch_l.len() { (ch_l[i] as f64, ch_r[i] as f64) } else { (0.0, 0.0) };
                let env = if tt < 0.5 { tt / 0.5 } else { (-(tt - 0.5) / 2.2).exp() };
                fl += 0.05 * (rng.next() - fl);
                fr += 0.05 * (rng.next() - fr);
                l[i] = dry.0 * if tt < 2.0 { 1.0 } else { 0.0 } + db(-14.0) * env * fl * 4.0;
                r[i] = dry.1 * if tt < 2.0 { 1.0 } else { 0.0 } + db(-14.0) * env * fr * 4.0;
            }
        }
        "noise" => {
            for i in 0..n {
                l[i] = db(-20.0) * rng.next();
                r[i] = db(-20.0) * rng.next();
            }
        }
        "dual-band" => {
            // Two independent controls: a sub pulse on the left at 0.5 Hz and
            // high hats on the right at 4 Hz.
            for i in 0..n {
                let tt = t(i);
                let sub = (0.5 * tt).fract();
                let sub_env = (-sub / 0.4).exp();
                l[i] = db(-8.0) * sub_env * (TAU * 50.0 * tt).sin();
                let hat = (4.0 * tt).fract();
                r[i] = db(-14.0) * (-hat / 0.03).exp() * rng.next();
            }
        }
        "bursts" => {
            for i in 0..n {
                let tt = t(i);
                let ph = (2.0 * tt).fract();
                let env = if ph < 0.15 { 1.0 } else { 0.0 };
                let v = db(-10.0) * env * (TAU * 330.0 * tt).sin();
                l[i] = v;
                r[i] = v;
            }
        }
        "sweep" => {
            let (f0, f1) = (20.0f64, 20_000f64.min(fs * 0.45));
            let k = (f1 / f0).ln() / seconds.max(1e-3);
            for i in 0..n {
                let ph = TAU * f0 * ((k * t(i)).exp() - 1.0) / k;
                let v = db(-12.0) * ph.sin();
                l[i] = v;
                r[i] = v;
            }
        }
        "silence" => {}
        other => return Err(format!("unknown fixture kind `{other}` (one of {})", KINDS.join(", "))),
    }
    Ok((l.into_iter().map(|v| v as f32).collect(), r.into_iter().map(|v| v as f32).collect()))
}

pub fn write_wav(path: &std::path::Path, rate: u32, l: &[f32], r: &[f32]) -> Result<(), String> {
    let spec = hound::WavSpec { channels: 2, sample_rate: rate, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(path, spec).map_err(|e| format!("{}: {e}", path.display()))?;
    for (a, b) in l.iter().zip(r) {
        w.write_sample(*a).map_err(|e| e.to_string())?;
        w.write_sample(*b).map_err(|e| e.to_string())?;
    }
    w.finalize().map_err(|e| e.to_string())
}

/// Reads a mono or stereo WAV (integer or float) as f32.
pub fn read_wav(path: &std::path::Path) -> Result<(u32, Vec<f32>, Vec<f32>), String> {
    let mut rd = hound::WavReader::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let spec = rd.spec();
    let ch = spec.channels as usize;
    if !(1..=2).contains(&ch) {
        return Err(format!("{} channels; mono or stereo expected", ch));
    }
    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => rd.samples::<f32>().collect::<Result<_, _>>().map_err(|e| e.to_string())?,
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f32;
            rd.samples::<i32>().map(|s| s.map(|v| v as f32 * scale)).collect::<Result<_, _>>().map_err(|e| e.to_string())?
        }
    };
    let frames = samples.len() / ch;
    let l: Vec<f32> = (0..frames).map(|i| samples[i * ch]).collect();
    let r: Vec<f32> = (0..frames).map(|i| samples[i * ch + ch - 1]).collect();
    Ok((spec.sample_rate, l, r))
}
