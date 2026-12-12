//! Colour transfer (ADR 0005 decision 3, addendum §6).
//!
//! * The eight classic palettes (IDs 0…7) are unchanged: four linear-RGB
//!   stops interpolated in the shader, rotated by the hue control and
//!   tilted by the warmth modulation.
//! * Seven transfer maps (effective IDs 8…14, `palette_extension` 1…7) are
//!   sampled into one 256-entry linear-RGB table ([`lut`]) built once per
//!   selection: designed as stops in OKLCh (perceptual lightness, chroma,
//!   hue), interpolated in OKLCh along the stated hue direction, and
//!   brought into the sRGB gamut by reducing chroma only (lightness and hue
//!   kept). Cyclic maps repeat seamlessly; the others mirror when the phase
//!   moves them past an end. Original stop sets: "inspired" maps borrow a
//!   family resemblance, not published tables.
//! * Every palette, classic ones included, reaches the shader as one
//!   256-entry table (a classic palette's stops fall exactly on entries 0,
//!   85, 170, 255) plus one colour matrix built here from the hue rotation,
//!   the warmth tilt and the saturation ([`color_matrix`]), so the lookup
//!   is one short path in every kernel. The shader applies, to classic and
//!   new palettes alike: reverse, spread, phase (colour motion + audio
//!   offset) — neutral by default, so a classic palette with default
//!   controls is the release v0.2.0 colour (to float rounding).
//!
//! A display can show only an approximation of spectral colours: "Full
//! Spectrum" is a vivid sRGB rendering of the hue order of the visible
//! spectrum, not a reproduction of wavelengths.

/// Linear-RGB stops, dark to bright.
pub const PALETTES: [[[f32; 3]; 4]; 8] = [
    // Deep indigo / cyan / gold
    [[0.012, 0.008, 0.06], [0.09, 0.10, 0.50], [0.12, 0.70, 0.82], [1.00, 0.70, 0.24]],
    // Ember
    [[0.015, 0.004, 0.0], [0.42, 0.05, 0.02], [0.95, 0.35, 0.05], [1.00, 0.86, 0.56]],
    // Glacier
    [[0.0, 0.015, 0.04], [0.08, 0.28, 0.52], [0.52, 0.84, 0.95], [0.95, 0.98, 1.00]],
    // Aurora
    [[0.0, 0.015, 0.025], [0.04, 0.42, 0.33], [0.33, 0.94, 0.52], [0.74, 0.45, 1.00]],
    // Monolith
    [[0.008, 0.008, 0.01], [0.16, 0.16, 0.18], [0.52, 0.53, 0.57], [0.94, 0.94, 0.91]],
    // Nebula violet
    [[0.015, 0.0, 0.04], [0.28, 0.05, 0.43], [0.84, 0.30, 0.74], [1.00, 0.86, 0.95]],
    // Solar
    [[0.025, 0.008, 0.0], [0.52, 0.19, 0.02], [1.00, 0.62, 0.12], [1.00, 0.97, 0.80]],
    // Abyssal green
    [[0.0, 0.015, 0.012], [0.02, 0.24, 0.19], [0.09, 0.68, 0.53], [0.80, 1.00, 0.85]],
];

/// Native hue of the palettes in degrees: the hue control rotates by
/// `hue − NATIVE_HUE`, so the default leaves a palette as designed.
pub const NATIVE_HUE_DEG: f64 = 215.0;

/// Entries of a transfer table.
pub const LUT_SIZE: usize = 256;
/// Effective index of the first transfer map.
pub const FIRST_MAP: u32 = 8;

/// The four stops of classic palette `index` as `vec4`s for the uniform
/// block (the classic entry for a transfer map index is its dark end, so
/// fog toward `palette[0]` stays meaningful).
pub fn stops(index: u32) -> [[f32; 4]; 4] {
    if index >= FIRST_MAP {
        if let Some((table, _)) = lut(index) {
            let pick = |t: f32| {
                let c = table[((t * (LUT_SIZE - 1) as f32) as usize).min(LUT_SIZE - 1)];
                [c[0], c[1], c[2], 1.0]
            };
            // Fog and shadows use stop 0: a dark version of the map's start.
            let mut s0 = pick(0.0);
            for v in s0.iter_mut().take(3) {
                *v *= 0.08;
            }
            return [s0, pick(0.33), pick(0.67), pick(1.0)];
        }
    }
    let p = PALETTES[(index as usize).min(PALETTES.len() - 1)];
    std::array::from_fn(|i| [p[i][0], p[i][1], p[i][2], 1.0])
}

/// One OKLCh stop: lightness 0…1, chroma, hue in degrees.
#[derive(Clone, Copy, Debug)]
pub struct Lch(pub f64, pub f64, pub f64);

/// A transfer map: stops at equal spacing, hue interpolated by the signed
/// difference to the next stop as written (so a map can go the long way
/// round), and whether it repeats.
#[derive(Clone, Copy, Debug)]
pub struct MapDef {
    pub name: &'static str,
    pub stops: &'static [Lch],
    pub cyclic: bool,
}

/// The seven maps, in `palette_extension` order 1…7.
pub const MAPS: [MapDef; 7] = [
    MapDef {
        name: "Full Spectrum",
        // violet → blue → cyan → green → yellow → orange → red
        stops: &[
            Lch(0.52, 0.25, 300.0),
            Lch(0.55, 0.23, 262.0),
            Lch(0.80, 0.15, 205.0),
            Lch(0.78, 0.24, 142.0),
            Lch(0.93, 0.20, 108.0),
            Lch(0.76, 0.19, 58.0),
            Lch(0.62, 0.25, 29.0),
        ],
        cyclic: false,
    },
    MapDef {
        name: "Plasma",
        // Hues written unwrapped: violet → magenta → red-pink → orange → yellow.
        stops: &[Lch(0.28, 0.16, 285.0), Lch(0.50, 0.25, 320.0), Lch(0.64, 0.22, 362.0), Lch(0.76, 0.19, 410.0), Lch(0.93, 0.18, 460.0)],
        cyclic: false,
    },
    MapDef {
        name: "Turbo-inspired",
        stops: &[
            Lch(0.32, 0.15, 272.0),
            Lch(0.56, 0.21, 258.0),
            Lch(0.80, 0.15, 205.0),
            Lch(0.84, 0.22, 145.0),
            Lch(0.91, 0.19, 108.0),
            Lch(0.74, 0.19, 58.0),
            Lch(0.58, 0.22, 32.0),
            Lch(0.42, 0.16, 26.0),
        ],
        cyclic: false,
    },
    MapDef {
        name: "Inferno-inspired",
        stops: &[Lch(0.14, 0.06, 300.0), Lch(0.33, 0.15, 318.0), Lch(0.52, 0.20, 378.0), Lch(0.72, 0.19, 412.0), Lch(0.95, 0.16, 462.0)],
        cyclic: false,
    },
    MapDef {
        name: "Iridescence",
        stops: &[
            Lch(0.74, 0.16, 0.0),
            Lch(0.80, 0.15, 60.0),
            Lch(0.84, 0.15, 120.0),
            Lch(0.80, 0.14, 180.0),
            Lch(0.72, 0.16, 240.0),
            Lch(0.70, 0.17, 300.0),
            Lch(0.74, 0.16, 360.0),
        ],
        cyclic: true,
    },
    MapDef {
        name: "Cosmic Aurora",
        // indigo → violet → magenta, back through a light blue to cyan, then gold.
        stops: &[
            Lch(0.30, 0.15, 275.0),
            Lch(0.50, 0.21, 300.0),
            Lch(0.63, 0.24, 345.0),
            Lch(0.72, 0.14, 250.0),
            Lch(0.82, 0.14, 195.0),
            Lch(0.87, 0.17, 85.0),
        ],
        cyclic: false,
    },
    MapDef {
        name: "Psychedelic Cycles",
        // Three full hue turns (twelve 90° steps), lightness breathing
        // between them; the last stop equals the first, so it wraps.
        stops: &[
            Lch(0.66, 0.22, 0.0),
            Lch(0.84, 0.2, 90.0),
            Lch(0.66, 0.22, 180.0),
            Lch(0.84, 0.2, 270.0),
            Lch(0.66, 0.22, 360.0),
            Lch(0.84, 0.2, 450.0),
            Lch(0.66, 0.22, 540.0),
            Lch(0.84, 0.2, 630.0),
            Lch(0.66, 0.22, 720.0),
            Lch(0.84, 0.2, 810.0),
            Lch(0.66, 0.22, 900.0),
            Lch(0.84, 0.2, 990.0),
            Lch(0.66, 0.22, 1080.0),
        ],
        cyclic: true,
    },
];

/// OKLab → linear sRGB (Ottosson 2020).
pub fn oklab_to_linear(l: f64, a: f64, b: f64) -> [f64; 3] {
    let l_ = l + 0.396_337_777_4 * a + 0.215_803_757_3 * b;
    let m_ = l - 0.105_561_345_8 * a - 0.063_854_172_8 * b;
    let s_ = l - 0.089_484_177_5 * a - 1.291_485_548 * b;
    let (l3, m3, s3) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
    [
        4.076_741_662_1 * l3 - 3.307_711_591_3 * m3 + 0.230_969_929_2 * s3,
        -1.268_438_004_6 * l3 + 2.609_757_401_1 * m3 - 0.341_319_396_5 * s3,
        -0.004_196_086_3 * l3 - 0.703_418_614_7 * m3 + 1.707_614_701 * s3,
    ]
}

/// OKLCh → linear sRGB inside the gamut: chroma is reduced (bisection)
/// until every channel is in 0…1; lightness and hue are kept.
pub fn lch_to_linear_in_gamut(c: Lch) -> [f64; 3] {
    let h = c.2.to_radians();
    let at = |chroma: f64| oklab_to_linear(c.0, chroma * h.cos(), chroma * h.sin());
    let inside = |rgb: [f64; 3]| rgb.iter().all(|v| (-1e-9..=1.0 + 1e-9).contains(v));
    if inside(at(c.1)) {
        return at(c.1).map(|v| v.clamp(0.0, 1.0));
    }
    let (mut lo, mut hi) = (0.0, c.1);
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        if inside(at(mid)) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    at(lo).map(|v| v.clamp(0.0, 1.0))
}

/// Samples a map at `t` in 0…1 (stops equally spaced).
pub fn sample_map(m: &MapDef, t: f64) -> [f64; 3] {
    let n = m.stops.len() - 1;
    let x = t.clamp(0.0, 1.0) * n as f64;
    let i = (x.floor() as usize).min(n - 1);
    let f = x - i as f64;
    let (a, b) = (m.stops[i], m.stops[i + 1]);
    let lch = Lch(a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f, a.2 + (b.2 - a.2) * f);
    lch_to_linear_in_gamut(lch)
}

/// Whether effective palette `index` is a cyclic transfer map (cheap; no table).
pub fn is_cyclic(index: u32) -> bool {
    index.checked_sub(FIRST_MAP).and_then(|i| MAPS.get(i as usize)).is_some_and(|m| m.cyclic)
}

/// The 256-entry linear-RGB table of effective palette `index` (0…14) and
/// whether it is cyclic; `None` past 14. A classic palette's table is its
/// four stops interpolated linearly: the stops sit exactly on entries 0,
/// 85, 170 and 255, so the shader's linear lookup reproduces the release
/// v0.2.0 piecewise-linear colour.
pub fn lut(index: u32) -> Option<([[f32; 4]; LUT_SIZE], bool)> {
    if index < FIRST_MAP {
        let p = PALETTES[index as usize];
        let table = std::array::from_fn(|i| {
            let seg = (i / 85).min(2);
            let f = (i - 85 * seg) as f32 / 85.0;
            let (a, b) = (p[seg], p[seg + 1]);
            [a[0] * (1.0 - f) + b[0] * f, a[1] * (1.0 - f) + b[1] * f, a[2] * (1.0 - f) + b[2] * f, 1.0]
        });
        return Some((table, false));
    }
    let m = MAPS.get(index.checked_sub(FIRST_MAP)? as usize)?;
    let table = std::array::from_fn(|i| {
        // A cyclic table spans one period exactly: entry 255 is one step
        // before entry 0, so wrapping is seamless.
        let t = if m.cyclic { i as f64 / LUT_SIZE as f64 } else { i as f64 / (LUT_SIZE - 1) as f64 };
        let c = sample_map(m, t);
        [c[0] as f32, c[1] as f32, c[2] as f32, 1.0]
    });
    Some((table, m.cyclic))
}

/// The colour matrix applied after the table lookup: hue rotation by `a`
/// radians about the grey axis, then the warmth tilt
/// `1 + (warmth − ½)·(0.30, 0.02, −0.30)`, then saturation toward Rec. 709
/// luminance. Column-major 4×4 (the 3×3 in the upper left) for WGSL.
pub fn color_matrix(hue_rad: f64, warmth: f64, saturation: f64) -> [[f32; 4]; 4] {
    let k = 1.0 / 3f64.sqrt();
    let (sa, ca) = hue_rad.sin_cos();
    // Rodrigues: R = cos·I + sin·[k]× + (1 − cos)·k kᵀ, with k = (1,1,1)/√3.
    let mut r = [[0.0f64; 3]; 3];
    for (i, row) in r.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            let cross = match (i, j) {
                (0, 1) => -k,
                (0, 2) => k,
                (1, 0) => k,
                (1, 2) => -k,
                (2, 0) => -k,
                (2, 1) => k,
                _ => 0.0,
            };
            *v = if i == j { ca } else { 0.0 } + sa * cross + (1.0 - ca) * k * k;
        }
    }
    let w = warmth - 0.5;
    let tilt = [1.0 + 0.30 * w, 1.0 + 0.02 * w, 1.0 - 0.30 * w];
    let lum = [0.2126, 0.7152, 0.0722];
    let s = saturation.clamp(0.0, 1.0);
    // M = S · W · R, rows.
    let mut m = [[0.0f64; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            let wr = |a: usize| tilt[a] * r[a][j];
            let grey: f64 = (0..3).map(|a| lum[a] * wr(a)).sum();
            m[i][j] = s * wr(i) + (1.0 - s) * grey;
        }
    }
    let mut out = [[0.0f32; 4]; 4];
    for col in 0..3 {
        for row in 0..3 {
            out[col][row] = m[row][col] as f32;
        }
    }
    out[3][3] = 1.0;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn to_oklab(c: [f32; 4]) -> [f64; 3] {
        let (r, g, b) = (c[0] as f64, c[1] as f64, c[2] as f64);
        let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
        let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
        let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
        [
            0.210_454_255_3 * l + 0.793_617_785 * m - 0.004_072_046_8 * s,
            1.977_998_495_1 * l - 2.428_592_205 * m + 0.450_593_709_9 * s,
            0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766 * s,
        ]
    }

    fn de(a: [f32; 4], b: [f32; 4]) -> f64 {
        let (x, y) = (to_oklab(a), to_oklab(b));
        ((x[0] - y[0]).powi(2) + (x[1] - y[1]).powi(2) + (x[2] - y[2]).powi(2)).sqrt()
    }

    #[test]
    fn tables_are_in_gamut_finite_and_continuous() {
        for i in FIRST_MAP..FIRST_MAP + 7 {
            let (t, cyclic) = lut(i).unwrap();
            assert!(is_cyclic(i) == cyclic);
            for c in t.iter() {
                assert!(c.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)), "map {i}: {c:?}");
            }
            let worst = t.windows(2).map(|w| de(w[0], w[1])).fold(0.0, f64::max);
            assert!(worst < 0.03, "map {i} ({}) jumps by ΔE {worst}", MAPS[(i - 8) as usize].name);
            if cyclic {
                let seam = de(t[LUT_SIZE - 1], t[0]);
                assert!(seam < 0.03, "map {i}: wrap seam ΔE {seam}");
            }
        }
        assert!(lut(15).is_none());
    }

    #[test]
    fn full_spectrum_spans_violet_to_red_in_hue_order() {
        let (t, _) = lut(FIRST_MAP).unwrap();
        let hue = |c: [f32; 4]| {
            let l = to_oklab(c);
            l[2].atan2(l[1]).to_degrees().rem_euclid(360.0)
        };
        // Monotonically decreasing OKLCh hue from violet (~300°) to red (~29°).
        let hs: Vec<f64> = t.iter().map(|c| hue(*c)).collect();
        assert!(hs[0] > 280.0 && hs[255] < 40.0, "{} … {}", hs[0], hs[255]);
        for w in hs.windows(2) {
            assert!(w[1] <= w[0] + 2.0, "hue reverses: {} → {}", w[0], w[1]);
        }
        // Twelve 30° sectors: at least nine visited (sRGB cannot reach the rest at these lightnesses).
        let mut sectors = [false; 12];
        for h in &hs {
            sectors[(*h / 30.0) as usize % 12] = true;
        }
        assert!(sectors.iter().filter(|x| **x).count() >= 9);
    }

    #[test]
    fn classic_palettes_are_untouched() {
        assert_eq!(stops(0)[2], [0.12, 0.70, 0.82, 1.0]);
        assert_eq!(stops(7)[3], [0.80, 1.00, 0.85, 1.0]);
        // The table holds the four stops exactly and is linear between them.
        for i in 0..8u32 {
            let (t, cyclic) = lut(i).unwrap();
            assert!(!cyclic);
            for (k, e) in [(0usize, 0usize), (1, 85), (2, 170), (3, 255)] {
                let s = PALETTES[i as usize][k];
                assert_eq!([t[e][0], t[e][1], t[e][2]], s, "palette {i} stop {k}");
            }
            let mid = t[42];
            let want = PALETTES[i as usize][0][0] + (PALETTES[i as usize][1][0] - PALETTES[i as usize][0][0]) * (42.0 / 85.0);
            assert!((mid[0] - want).abs() < 1e-6);
        }
    }

    #[test]
    fn the_colour_matrix_is_the_release_hue_rotation_and_warmth() {
        let rot = |c: [f64; 3], a: f64| {
            let k = 1.0 / 3f64.sqrt();
            let d = k * (c[0] + c[1] + c[2]);
            let cr = [k * (c[2] - c[1]), k * (c[0] - c[2]), k * (c[1] - c[0])];
            let (s, co) = a.sin_cos();
            [0, 1, 2].map(|i| c[i] * co + cr[i] * s + k * d * (1.0 - co))
        };
        for (a, w) in [(0.0, 0.5), (1.3, 0.2), (-2.0, 0.9), (3.0, 0.0)] {
            let m = color_matrix(a, w, 1.0);
            for c in [[0.3, 0.6, 0.1], [1.0, 0.0, 0.0], [0.05, 0.02, 0.9]] {
                let r = rot(c, a);
                let want = [0, 1, 2].map(|i| r[i].max(0.0) * (1.0 + (w - 0.5) * [0.30, 0.02, -0.30][i]));
                let got = [0, 1, 2].map(|i| (0..3).map(|j| m[j][i] as f64 * c[j]).sum::<f64>().max(0.0));
                for i in 0..3 {
                    assert!((got[i] - want[i]).abs() < 1e-6, "a={a} w={w} c={c:?}: {got:?} vs {want:?}");
                }
            }
        }
        // Saturation 0 gives grey (equal channels).
        let m = color_matrix(0.7, 0.5, 0.0);
        let g = [0, 1, 2].map(|i| (0..3).map(|j| m[j][i] as f64 * [0.9, 0.1, 0.3][j]).sum::<f64>());
        assert!((g[0] - g[1]).abs() < 1e-6 && (g[1] - g[2]).abs() < 1e-6);
    }
}
