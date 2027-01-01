use crate::RgbaColor;
use std::sync::OnceLock;

pub type Light = [f32; 3];

const ENCODE_STEPS: usize = 4096;

pub fn add(a: Light, b: Light) -> Light {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn scale(a: Light, k: f32) -> Light {
    [a[0] * k, a[1] * k, a[2] * k]
}

pub fn mix(a: Light, b: Light, t: f32) -> Light {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

pub fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn wave(turns: f32) -> f32 {
    let t = turns - turns.floor() - 0.5;
    let y = t * (8.0 - 16.0 * t.abs());
    y * (0.775 + 0.225 * y.abs())
}

pub fn lab(color: RgbaColor) -> Light {
    let lab = color.to_oklab();
    [lab.l, lab.a, lab.b]
}

pub fn light_of_lab([l, a, b]: Light) -> Light {
    let l_ = l + 0.396_337_78 * a + 0.215_803_76 * b;
    let m_ = l - 0.105_561_346 * a - 0.063_854_17 * b;
    let s_ = l - 0.089_484_18 * a - 1.291_485_5 * b;
    let (l, m, s) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}

pub fn light(color: RgbaColor) -> Light {
    light_of_lab(lab(color))
}

fn hash(x: i32, y: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 13;
    h
}

pub fn chance(x: i32, y: i32) -> f32 {
    (hash(x, y) >> 8) as f32 / 16_777_216.0
}

pub fn noise(x: f32, y: f32) -> f32 {
    let (fx, fy) = (x.floor(), y.floor());
    let (ix, iy) = (fx as i32, fy as i32);
    let (tx, ty) = (x - fx, y - fy);
    let fade = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let corner = |dx: i32, dy: i32| {
        let h = hash(ix.wrapping_add(dx), iy.wrapping_add(dy));
        let gx = (h & 0xFFFF) as f32 / 32_768.0 - 1.0;
        let gy = (h >> 16) as f32 / 32_768.0 - 1.0;
        gx * (tx - dx as f32) + gy * (ty - dy as f32)
    };
    let (u, v) = (fade(tx), fade(ty));
    let top = corner(0, 0) + (corner(1, 0) - corner(0, 0)) * u;
    let bottom = corner(0, 1) + (corner(1, 1) - corner(0, 1)) * u;
    (top + (bottom - top) * v) * 1.3
}

pub fn clouds(x: f32, y: f32, octaves: u32) -> f32 {
    let (mut sum, mut amount, mut fx, mut fy) = (0.0, 0.5, x, y);
    for _ in 0..octaves {
        sum += noise(fx, fy) * amount;
        amount *= 0.5;
        (fx, fy) = (fx * 1.6 + fy * 1.2 + 7.1, fy * 1.6 - fx * 1.2 + 3.7);
    }
    sum
}

fn encode_table() -> &'static [f32; ENCODE_STEPS + 1] {
    static TABLE: OnceLock<Box<[f32; ENCODE_STEPS + 1]>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = Box::new([0.0; ENCODE_STEPS + 1]);
        for (step, value) in table.iter_mut().enumerate() {
            let root = step as f64 / ENCODE_STEPS as f64;
            let linear = root * root;
            let encoded = if linear <= 0.003_130_8 {
                linear * 12.92
            } else {
                1.055 * linear.powf(1.0 / 2.4) - 0.055
            };
            *value = (encoded * 255.0) as f32;
        }
        table
    })
}

pub struct Encoder(&'static [f32; ENCODE_STEPS + 1]);

impl Encoder {
    pub fn new() -> Self {
        Encoder(encode_table())
    }

    pub fn bgra(&self, light: Light, dither: f32) -> [u8; 4] {
        let channel = |v: f32| {
            let root = v.clamp(0.0, 1.0).sqrt() * ENCODE_STEPS as f32;
            let encoded = self.0[(root as usize).min(ENCODE_STEPS)];
            (encoded + dither).clamp(0.0, 255.0) as u8
        };
        [channel(light[2]), channel(light[1]), channel(light[0]), 255]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wave_repeats_every_turn_and_stays_within_one() {
        for step in -400..400 {
            let turns = step as f32 / 97.0;
            assert!(wave(turns).abs() <= 1.0 + 1e-5);
            assert!((wave(turns) - wave(turns + 1.0)).abs() < 1e-3);
        }
    }

    #[test]
    fn colors_come_back_from_light_unchanged() {
        let encoder = Encoder::new();
        for hex in [0x0A1A4A, 0x2F7BF6, 0xFFB38A, 0xFFFFFF, 0x000000] {
            let color = RgbaColor::hex(hex);
            let [b, g, r, _] = encoder.bgra(light(color), 0.5);
            let [r0, g0, b0, _] = color.to_u8();
            for (got, want) in [(r, r0), (g, g0), (b, b0)] {
                assert!(got.abs_diff(want) <= 1, "{hex:06X}: {got} for {want}");
            }
        }
    }

    #[test]
    fn noise_has_no_seams_between_cells() {
        for step in 0..200 {
            let y = step as f32 * 0.137;
            let gap = (noise(3.0 - 1e-4, y) - noise(3.0 + 1e-4, y)).abs();
            assert!(gap < 2e-3, "{gap} at {y}");
        }
    }
}
