//! Eight original procedural palettes: four linear-RGB stops each,
//! interpolated in the shader, rotated by the hue control and tilted by the
//! warmth modulation. No image assets.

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

/// The four stops of palette `index` as `vec4`s for the uniform block.
pub fn stops(index: u32) -> [[f32; 4]; 4] {
    let p = PALETTES[(index as usize).min(PALETTES.len() - 1)];
    std::array::from_fn(|i| [p[i][0], p[i][1], p[i][2], 1.0])
}
