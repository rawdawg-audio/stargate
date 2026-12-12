//! Deterministic test signals (generated here; no third-party audio).
#![allow(dead_code)]

/// SplitMix64.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed ^ 0x5DEE_CE66_D1CE_4E5B)
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

pub fn impulse_pair(n: usize) -> [Vec<f32>; 2] {
    let mut l = vec![0.0f32; n];
    let mut r = vec![0.0f32; n];
    if n > 0 {
        l[0] = 1.0;
        r[n / 2] = -1.0;
    }
    [l, r]
}

pub fn sine_pair(n: usize, rate: f64, hz: f64, amp: f64) -> [Vec<f32>; 2] {
    let l: Vec<f32> = (0..n).map(|i| (amp * (std::f64::consts::TAU * hz * i as f64 / rate).sin()) as f32).collect();
    [l.clone(), l]
}

pub fn antiphase_pair(n: usize, rate: f64, hz: f64) -> [Vec<f32>; 2] {
    let l: Vec<f32> = (0..n).map(|i| (0.7 * (std::f64::consts::TAU * hz * i as f64 / rate).sin()) as f32).collect();
    let r = l.iter().map(|x| -x).collect();
    [l, r]
}

/// Arbitrary `f32` bit patterns: every class (normal, subnormal, ±0, ±inf,
/// quiet and signalling NaN with payloads) is present.
pub fn random_bits_pair(n: usize, seed: u64) -> [Vec<f32>; 2] {
    let special = [
        0x0000_0000u32,
        0x8000_0000,
        0x7f80_0000,
        0xff80_0000,
        0x7fc0_0000,
        0x7fa0_1234,
        0xffc0_0042,
        0x7f80_0001,
        0x0000_0001,
        0x807f_ffff,
        0x3f80_0000,
        0xbf80_0000,
        0x7f7f_ffff,
    ];
    let mut rng = Rng::new(seed);
    let mut ch = || -> Vec<f32> {
        (0..n)
            .map(|i| {
                let bits = if i % 7 == 0 { special[(rng.next() % special.len() as u64) as usize] } else { rng.next() as u32 };
                f32::from_bits(bits)
            })
            .collect()
    };
    let l = ch();
    let r = ch();
    [l, r]
}
