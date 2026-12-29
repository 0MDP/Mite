//! Landscapes for windows in miniature: nobody's photos should show up in there.

use crate::decode::Pixels;

/// The sky above and at the horizon, the farthest and the nearest ridge, and where
/// the sun is.
type Mood = ([f32; 3], [f32; 3], [f32; 3], [f32; 3], (f32, f32));

const MOODS: [Mood; 6] = [
    // Dusk, a clear day, night, mist in the morning, a desert, winter.
    ([0.17, 0.20, 0.43], [1.00, 0.66, 0.45], [0.74, 0.44, 0.50], [0.07, 0.08, 0.17], (0.68, 0.50)),
    ([0.20, 0.47, 0.82], [0.82, 0.92, 0.98], [0.50, 0.66, 0.78], [0.09, 0.25, 0.20], (0.24, 0.20)),
    ([0.03, 0.04, 0.12], [0.18, 0.24, 0.44], [0.13, 0.18, 0.34], [0.02, 0.03, 0.07], (0.75, 0.22)),
    ([0.62, 0.74, 0.72], [0.95, 0.93, 0.82], [0.70, 0.79, 0.74], [0.12, 0.27, 0.23], (0.35, 0.40)),
    ([0.36, 0.55, 0.74], [0.99, 0.85, 0.66], [0.90, 0.62, 0.45], [0.38, 0.16, 0.13], (0.55, 0.38)),
    ([0.52, 0.66, 0.86], [0.97, 0.90, 0.94], [0.78, 0.82, 0.93], [0.24, 0.34, 0.52], (0.80, 0.44)),
];

const RIDGES: usize = 5;

/// The one with number `n`, as large as asked for.
pub fn landscape(n: usize, w: u32, h: u32) -> Pixels {
    let (above, horizon, far, near, sun) = MOODS[n % MOODS.len()];
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t);
    // How high each ridge is in each column: slow waves with finer ones on top.
    let ridge = |k: usize, x: u32| {
        let u = x as f32 / w as f32;
        let seed = n as f32 * 3.1 + k as f32 * 2.3;
        let (mut y, mut size, mut often) = (0.0, 1.0, 2.6 + k as f32 * 0.5);
        for i in 0..6 {
            // Pointed at the top, like mountains.
            let wave = (u * often + seed * (1.0 + i as f32)).sin();
            y += (1.0 - 2.0 * wave.abs()) * size;
            (size, often) = (size * 0.5, often * 2.17);
        }
        let t = k as f32 / (RIDGES - 1) as f32;
        (0.56 + 0.30 * t - y * (0.085 - 0.03 * t)) * h as f32
    };
    let ridges: Vec<Vec<f32>> =
        (0..RIDGES).map(|k| (0..w).map(|x| ridge(k, x)).collect()).collect();
    let wide = w as f32 / h as f32;
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let v = y as f32 / h as f32;
        let sky = mix(above, horizon, (v / 0.62).min(1.0).powf(1.3));
        for x in 0..w {
            let d = ((x as f32 / w as f32 - sun.0) * wide).hypot(v - sun.1);
            let light = (-d * 5.0).exp() * 0.45;
            let disc = ((0.045 - d) * h as f32).clamp(0.0, 1.0);
            let mut c = mix(sky, [1.0, 0.96, 0.86], (light + disc).min(1.0));
            for (k, line) in ridges.iter().enumerate() {
                let over = (y as f32 - line[x as usize]).clamp(0.0, 1.0);
                if over > 0.0 {
                    // Mist gathers in the valleys.
                    let depth =
                        ((y as f32 / h as f32 - line[x as usize] / h as f32) * 5.0).min(1.0);
                    let own = mix(far, near, k as f32 / (RIDGES - 1) as f32);
                    c = mix(c, mix(own, horizon, 0.30 * depth * (1.0 - k as f32 / 4.0)), over);
                }
            }
            data.extend([c[2], c[1], c[0], 1.0].map(|c: f32| (c * 255.0) as u8));
        }
    }
    Pixels { w, h, data }
}
