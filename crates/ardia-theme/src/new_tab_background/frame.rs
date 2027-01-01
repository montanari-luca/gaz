use super::math::{Encoder, Light, chance};

const TILE: usize = 64;

pub struct Frame<'a> {
    pub width: usize,
    pub height: usize,
    pub aspect: f32,
    pub seconds: f64,
    pub seed: f32,
    pub out: &'a mut [u8],
}

impl Frame<'_> {
    pub fn across(&self, x: usize) -> f32 {
        ((x as f32 + 0.5) / self.width as f32 - 0.5) * self.aspect
    }

    pub fn phase(&self, turns_per_second: f64, offset: f32) -> f32 {
        (self.seconds * turns_per_second + f64::from(offset + self.seed)).rem_euclid(1.0) as f32
    }

    pub fn flow(&self, per_second: f64) -> f32 {
        (self.seconds * per_second).rem_euclid(65_536.0) as f32 + self.seed * 17.0
    }

    pub fn columns(&self, value: impl Fn(f32) -> f32) -> Vec<f32> {
        (0..self.width).map(|x| value(self.across(x))).collect()
    }

    pub fn paint(&mut self, pixel: impl Fn(usize, usize) -> Light) {
        let encoder = Encoder::new();
        let dither: Vec<f32> = (0..TILE * TILE)
            .map(|at| chance((at % TILE) as i32, (at / TILE) as i32 + 911))
            .collect();
        for (y, row) in self.out.chunks_exact_mut(self.width * 4).enumerate() {
            let shade = &dither[(y % TILE) * TILE..][..TILE];
            for (x, out) in row.chunks_exact_mut(4).enumerate() {
                out.copy_from_slice(&encoder.bgra(pixel(x, y), shade[x % TILE]));
            }
        }
    }
}
