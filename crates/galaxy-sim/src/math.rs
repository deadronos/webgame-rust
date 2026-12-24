use glam::DVec3;

/// Fast, deterministic SplitMix64 PRNG for procedural universe generation.
#[derive(Clone, Debug)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self {
            state: seed ^ 0x9E37_79B9_7F4A_7C15,
        }
    }

    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform float in [0.0, 1.0).
    #[inline]
    pub fn next_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
    }

    #[inline]
    pub fn next_f32(&mut self) -> f32 {
        self.next_f64() as f32
    }

    #[inline]
    pub fn range_f64(&mut self, min: f64, max: f64) -> f64 {
        min + (max - min) * self.next_f64()
    }

    #[inline]
    pub fn range_f32(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.next_f32()
    }

    /// Approximate Gaussian (mean 0, std 1) via Box-Muller transform.
    #[inline]
    pub fn next_gaussian(&mut self) -> f64 {
        let u1 = self.next_f64().max(1e-12);
        let u2 = self.next_f64();
        (-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos()
    }
}

#[inline]
pub fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

#[inline]
fn hash_coords(x: i32, y: i32, z: i32, seed: u64) -> u64 {
    let mut h = seed
        ^ (x as i64 as u64).wrapping_mul(0x9E37_79B1_85EB_CA87)
        ^ (y as i64 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ (z as i64 as u64).wrapping_mul(0x1656_67B1_9E37_79F9);
    h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^ (h >> 31)
}

#[inline]
fn grad3(hash: u64, dx: f64, dy: f64, dz: f64) -> f64 {
    match (hash & 15) as u8 {
        0 => dx + dy,
        1 => -dx + dy,
        2 => dx - dy,
        3 => -dx - dy,
        4 => dx + dz,
        5 => -dx + dz,
        6 => dx - dz,
        7 => -dx - dz,
        8 => dy + dz,
        9 => -dy + dz,
        10 => dy - dz,
        11 => -dy - dz,
        12 => dx + dy,
        13 => -dy + dz,
        14 => -dx + dy,
        _ => -dy - dz,
    }
}

#[inline]
fn quintic(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// High-precision `f64` 3D gradient (Perlin-style) noise in roughly [-1.0, 1.0].
pub fn noise3d(p: DVec3, seed: u64) -> f64 {
    let fx = p.x.floor();
    let fy = p.y.floor();
    let fz = p.z.floor();

    let ix = fx as i32;
    let iy = fy as i32;
    let iz = fz as i32;

    let dx = p.x - fx;
    let dy = p.y - fy;
    let dz = p.z - fz;

    let u = quintic(dx);
    let v = quintic(dy);
    let w = quintic(dz);

    let g000 = grad3(hash_coords(ix, iy, iz, seed), dx, dy, dz);
    let g100 = grad3(hash_coords(ix + 1, iy, iz, seed), dx - 1.0, dy, dz);
    let g010 = grad3(hash_coords(ix, iy + 1, iz, seed), dx, dy - 1.0, dz);
    let g110 = grad3(
        hash_coords(ix + 1, iy + 1, iz, seed),
        dx - 1.0,
        dy - 1.0,
        dz,
    );
    let g001 = grad3(hash_coords(ix, iy, iz + 1, seed), dx, dy, dz - 1.0);
    let g101 = grad3(
        hash_coords(ix + 1, iy, iz + 1, seed),
        dx - 1.0,
        dy,
        dz - 1.0,
    );
    let g011 = grad3(
        hash_coords(ix, iy + 1, iz + 1, seed),
        dx,
        dy - 1.0,
        dz - 1.0,
    );
    let g111 = grad3(
        hash_coords(ix + 1, iy + 1, iz + 1, seed),
        dx - 1.0,
        dy - 1.0,
        dz - 1.0,
    );

    let x00 = lerp(g000, g100, u);
    let x10 = lerp(g010, g110, u);
    let x01 = lerp(g001, g101, u);
    let x11 = lerp(g011, g111, u);

    let y0 = lerp(x00, x10, v);
    let y1 = lerp(x01, x11, v);

    lerp(y0, y1, w)
}

/// Standard fractional Brownian motion in [-1.0, 1.0].
pub fn fbm3d(p: DVec3, seed: u64, octaves: u32, lacunarity: f64, gain: f64) -> f64 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut freq = 1.0;
    let mut norm = 0.0;

    for i in 0..octaves {
        sum += amp * noise3d(p * freq, seed.wrapping_add(i as u64 * 1013));
        norm += amp;
        freq *= lacunarity;
        amp *= gain;
    }
    if norm > 0.0 { sum / norm } else { 0.0 }
}

/// Ridged multifractal noise in [0.0, 1.0] for Alpine mountain chains and canyons.
pub fn ridged_fbm3d(p: DVec3, seed: u64, octaves: u32, lacunarity: f64, gain: f64) -> f64 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut freq = 1.0;
    let mut weight = 1.0;
    let mut norm = 0.0;

    for i in 0..octaves {
        let mut signal = 1.0 - noise3d(p * freq, seed.wrapping_add(i as u64 * 2027)).abs();
        signal = signal * signal * weight;
        weight = (signal * 1.8).clamp(0.15, 1.0);
        sum += signal * amp;
        norm += amp;
        freq *= lacunarity;
        amp *= gain;
    }
    if norm > 0.0 {
        (sum / norm).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Cellular / Worley-based crater field returning height contribution in [-1.0, 0.5].
pub fn crater_field(p: DVec3, seed: u64, frequency: f64) -> f64 {
    let scaled = p * frequency;
    let cell = scaled.floor();
    let ix = cell.x as i32;
    let iy = cell.y as i32;
    let iz = cell.z as i32;

    let mut min_dist_sq = 1e9_f64;
    let mut crater_radius = 0.35_f64;
    let mut crater_strength = 0.0_f64;

    for dz in -1..=1 {
        for dy in -1..=1 {
            for dx in -1..=1 {
                let cx = ix + dx;
                let cy = iy + dy;
                let cz = iz + dz;
                let h = hash_coords(cx, cy, cz, seed);
                // Only ~40% of cells spawn a visible crater
                if (h & 7) > 2 {
                    continue;
                }
                let ox = ((h >> 8) & 0xFFFF) as f64 / 65535.0;
                let oy = ((h >> 24) & 0xFFFF) as f64 / 65535.0;
                let oz = ((h >> 40) & 0xFFFF) as f64 / 65535.0;

                let center = DVec3::new(cx as f64 + ox, cy as f64 + oy, cz as f64 + oz);
                let d_sq = (scaled - center).length_squared();
                if d_sq < min_dist_sq {
                    min_dist_sq = d_sq;
                    let r_hash = ((h >> 56) & 0xFF) as f64 / 255.0;
                    crater_radius = 0.22 + r_hash * 0.36;
                    crater_strength = 0.45 + r_hash * 0.55;
                }
            }
        }
    }

    if crater_strength <= 0.0 {
        return 0.0;
    }

    let dist = min_dist_sq.sqrt();
    let r = dist / crater_radius;
    if r >= 1.45 {
        return 0.0;
    }

    // Parabolic bowl + raised rim + subtle central rebound peak
    let bowl = if r < 1.0 {
        let b = r * r - 1.0;
        let central = (-r * r * 18.0).exp() * 0.22;
        (b + central) * 0.72
    } else {
        0.0
    };

    let rim = if r > 0.75 && r < 1.45 {
        let t = (r - 1.0) / 0.32;
        (-t * t).exp() * 0.24
    } else {
        0.0
    };

    (bowl + rim) * crater_strength
}

/// Convert blackbody-ish spectral index [0..1] (0 = hot O-blue, 0.5 = G-gold, 1.0 = M-crimson) to linear RGB.
pub fn spectral_color(temp_norm: f32) -> [f32; 3] {
    let t = temp_norm.clamp(0.0, 1.0);
    if t < 0.25 {
        let k = t / 0.25;
        [0.62 + 0.34 * k, 0.78 + 0.20 * k, 1.0]
    } else if t < 0.55 {
        let k = (t - 0.25) / 0.30;
        [0.96 + 0.04 * k, 0.98 - 0.08 * k, 1.0 - 0.26 * k]
    } else if t < 0.80 {
        let k = (t - 0.55) / 0.25;
        [1.0, 0.90 - 0.22 * k, 0.74 - 0.36 * k]
    } else {
        let k = (t - 0.80) / 0.20;
        [1.0, 0.68 - 0.30 * k, 0.38 - 0.20 * k]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(actual: f64, expected: f64, eps: f64) {
        assert!(
            (actual - expected).abs() <= eps,
            "expected {actual} to be within {eps} of {expected}"
        );
    }

    #[test]
    fn rng_is_deterministic_for_a_given_seed() {
        let mut a = Rng::new(0xDEAD_BEEF);
        let mut b = Rng::new(0xDEAD_BEEF);
        for _ in 0..64 {
            assert_eq!(a.next_u64(), b.next_u64());
        }

        let mut c = Rng::new(0xDEAD_BEEF);
        let mut d = Rng::new(0xCAFE_BABE);
        assert_ne!(c.next_u64(), d.next_u64());
    }

    #[test]
    fn rng_float_ranges_stay_within_bounds() {
        let mut rng = Rng::new(42);
        for _ in 0..500 {
            let u = rng.next_f64();
            assert!((0.0..1.0).contains(&u), "next_f64 out of range: {u}");
            let f = rng.next_f32();
            assert!((0.0..=1.0).contains(&f), "next_f32 out of range: {f}");
            let r = rng.range_f64(-2.5, 4.5);
            assert!((-2.5..=4.5).contains(&r), "range_f64 out of range: {r}");
            let rf = rng.range_f32(10.0, 20.0);
            assert!((10.0..=20.0).contains(&rf), "range_f32 out of range: {rf}");
        }
    }

    #[test]
    fn rng_gaussian_has_unit_like_moments() {
        let mut rng = Rng::new(12345);
        let samples: Vec<f64> = (0..20_000).map(|_| rng.next_gaussian()).collect();
        assert!(samples.iter().all(|v| v.is_finite()));
        let mean = samples.iter().sum::<f64>() / samples.len() as f64;
        let variance =
            samples.iter().map(|v| (v - mean) * (v - mean)).sum::<f64>() / samples.len() as f64;
        assert!(mean.abs() < 0.05, "unexpected gaussian mean {mean}");
        assert!(
            (0.85..1.15).contains(&variance),
            "unexpected gaussian variance {variance}"
        );
    }

    #[test]
    fn interpolation_helpers_clamp_and_interpolate() {
        assert_close(smoothstep(0.0, 1.0, -1.0), 0.0, 1e-12);
        assert_close(smoothstep(0.0, 1.0, 0.0), 0.0, 1e-12);
        assert_close(smoothstep(0.0, 1.0, 0.5), 0.5, 1e-12);
        assert_close(smoothstep(0.0, 1.0, 1.0), 1.0, 1e-12);
        assert_close(smoothstep(0.0, 1.0, 2.0), 1.0, 1e-12);
        // Descending edges are used for biome masks: smoothstep(0.28, 0.02, x).
        assert_close(smoothstep(0.28, 0.02, 0.28), 0.0, 1e-12);
        assert_close(smoothstep(0.28, 0.02, 0.02), 1.0, 1e-12);

        assert_close(lerp(-4.0, 6.0, 0.0), -4.0, 1e-12);
        assert_close(lerp(-4.0, 6.0, 0.25), -1.5, 1e-12);
        assert_close(lerp(-4.0, 6.0, 1.0), 6.0, 1e-12);
    }

    #[test]
    fn noise3d_is_deterministic_finite_and_continuous() {
        let p = DVec3::new(1.25, -3.75, 8.5);
        assert_eq!(noise3d(p, 7), noise3d(p, 7));
        assert_ne!(noise3d(p, 7), noise3d(p, 8));

        let mut rng = Rng::new(99);
        for _ in 0..1000 {
            let q = DVec3::new(
                rng.range_f64(-50.0, 50.0),
                rng.range_f64(-50.0, 50.0),
                rng.range_f64(-50.0, 50.0),
            );
            let n = noise3d(q, 2026);
            assert!(n.is_finite());
            assert!(n.abs() <= 1.05, "noise3d exceeded expected range: {n}");
        }

        // A tiny step must only produce a tiny change in the field.
        let a = noise3d(p, 7);
        let b = noise3d(p + DVec3::new(1e-4, 0.0, 0.0), 7);
        assert!((a - b).abs() < 1e-3, "noise discontinuity: {a} vs {b}");
    }

    #[test]
    fn fractal_noise_stays_within_documented_bounds() {
        let p = DVec3::new(0.7, -1.3, 2.1);
        assert_eq!(fbm3d(p, 3, 0, 2.0, 0.5), 0.0);
        assert_eq!(ridged_fbm3d(p, 3, 0, 2.0, 0.5), 0.0);

        let mut rng = Rng::new(777);
        for _ in 0..300 {
            let q = DVec3::new(
                rng.range_f64(-20.0, 20.0),
                rng.range_f64(-20.0, 20.0),
                rng.range_f64(-20.0, 20.0),
            );
            let fbm = fbm3d(q, 17, 5, 2.0, 0.5);
            assert!(fbm.is_finite());
            assert!(fbm.abs() <= 1.0 + 1e-9, "fbm out of bounds: {fbm}");

            let ridged = ridged_fbm3d(q, 17, 5, 2.0, 0.5);
            assert!(ridged.is_finite());
            assert!(
                (0.0..=1.0).contains(&ridged),
                "ridged out of bounds: {ridged}"
            );

            let crater = crater_field(q, 17, 4.5);
            assert!(crater.is_finite());
            assert!(
                (-1.0..=0.5).contains(&crater),
                "crater field out of bounds: {crater}"
            );
        }
    }

    #[test]
    fn crater_field_is_deterministic_and_location_dependent() {
        let p = DVec3::new(1.2, 2.3, -0.4);
        assert_eq!(crater_field(p, 55, 3.2), crater_field(p, 55, 3.2));
        let samples: Vec<f64> = (0..64)
            .map(|i| crater_field(p + DVec3::splat(i as f64 * 0.37), 55, 3.2))
            .collect();
        assert!(
            samples.iter().any(|v| v.abs() > 1e-6),
            "crater field should not be identically zero over a region"
        );
    }

    #[test]
    fn spectral_color_spans_supported_range() {
        for i in 0..=100 {
            let t = i as f32 / 100.0;
            let c = spectral_color(t);
            assert!(c.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)));
        }
        let blue = spectral_color(0.0);
        assert_eq!(blue, [0.62, 0.78, 1.0]);
        let crimson = spectral_color(1.0);
        assert_close(crimson[0] as f64, 1.0, 1e-6);
        assert_close(crimson[1] as f64, 0.38, 1e-6);
        assert_close(crimson[2] as f64, 0.18, 1e-6);
        assert_eq!(spectral_color(-5.0), spectral_color(0.0));
        assert_eq!(spectral_color(5.0), spectral_color(1.0));
    }
}
