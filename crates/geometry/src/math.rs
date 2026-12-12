//! Small f64 linear algebra for the CPU references (no external crate).

pub type V3 = [f64; 3];
pub type V4 = [f64; 4];
/// Column-major 4×4 matrix: `m[c][r]`.
pub type M4 = [[f64; 4]; 4];

#[inline]
pub fn add3(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
#[inline]
pub fn sub3(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
#[inline]
pub fn scale3(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
#[inline]
pub fn dot3(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
#[inline]
pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
#[inline]
pub fn len3(a: V3) -> f64 {
    dot3(a, a).sqrt()
}
pub fn norm3(a: V3) -> V3 {
    let l = len3(a);
    if l > 1e-300 {
        scale3(a, 1.0 / l)
    } else {
        [0.0, 0.0, 1.0]
    }
}

#[inline]
pub fn add4(a: V4, b: V4) -> V4 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]]
}
#[inline]
pub fn sub4(a: V4, b: V4) -> V4 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]]
}
#[inline]
pub fn scale4(a: V4, s: f64) -> V4 {
    [a[0] * s, a[1] * s, a[2] * s, a[3] * s]
}
#[inline]
pub fn dot4(a: V4, b: V4) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]
}
#[inline]
pub fn len4(a: V4) -> f64 {
    dot4(a, a).sqrt()
}
pub fn norm4(a: V4) -> V4 {
    let l = len4(a);
    if l > 1e-300 {
        scale4(a, 1.0 / l)
    } else {
        [1.0, 0.0, 0.0, 0.0]
    }
}

pub fn identity4() -> M4 {
    let mut m = [[0.0; 4]; 4];
    for (i, col) in m.iter_mut().enumerate() {
        col[i] = 1.0;
    }
    m
}

/// `m · v`.
pub fn mul_mv(m: &M4, v: V4) -> V4 {
    let mut r = [0.0; 4];
    for (c, col) in m.iter().enumerate() {
        for row in 0..4 {
            r[row] += col[row] * v[c];
        }
    }
    r
}

/// `a · b`.
pub fn mul_mm(a: &M4, b: &M4) -> M4 {
    let mut r = [[0.0; 4]; 4];
    for c in 0..4 {
        r[c] = mul_mv(a, b[c]);
    }
    r
}

pub fn transpose(m: &M4) -> M4 {
    let mut r = [[0.0; 4]; 4];
    for c in 0..4 {
        for row in 0..4 {
            r[c][row] = m[row][c];
        }
    }
    r
}

/// Rotation by `angle` in the coordinate plane (`i`, `j`).
pub fn plane_rotation(i: usize, j: usize, angle: f64) -> M4 {
    let mut m = identity4();
    let (s, c) = angle.sin_cos();
    m[i][i] = c;
    m[j][j] = c;
    m[i][j] = s;
    m[j][i] = -s;
    m
}

/// Gram–Schmidt on the columns (keeps an orthonormal frame orthonormal
/// against drift).
pub fn orthonormalize(m: &M4) -> M4 {
    let mut r = *m;
    for c in 0..4 {
        let mut v = r[c];
        for p in 0..c {
            v = sub4(v, scale4(r[p], dot4(v, r[p])));
        }
        r[c] = norm4(v);
    }
    r
}

pub fn to_f32_m4(m: &M4) -> [[f32; 4]; 4] {
    std::array::from_fn(|c| std::array::from_fn(|r| m[c][r] as f32))
}

/// Largest absolute deviation of `mᵀm` from the identity.
pub fn orthogonality_error(m: &M4) -> f64 {
    let p = mul_mm(&transpose(m), m);
    let mut worst: f64 = 0.0;
    for c in 0..4 {
        for r in 0..4 {
            worst = worst.max((p[c][r] - if c == r { 1.0 } else { 0.0 }).abs());
        }
    }
    worst
}
