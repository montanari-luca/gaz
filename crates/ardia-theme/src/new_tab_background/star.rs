use super::background::Background;
use super::math::chance;
use crate::RgbaColor;

pub const STAR: RgbaColor = RgbaColor::hex(0xEAF3FF);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Star {
    pub across: f32,
    pub down: f32,
    pub size: f32,
    pub glow: f32,
}

impl Background {
    pub fn stars(&self) -> impl Iterator<Item = Star> {
        let row = (self.seed * 1_000.0) as i32;
        (0..i32::from(self.stars)).map(move |at| {
            let draw = |salt: i32| chance(at * 7 + salt, row);
            let bright = draw(3) * draw(4);
            Star {
                across: draw(0),
                down: draw(1) * 0.94,
                size: 0.9 + 1.3 * bright,
                glow: 0.2 + 0.65 * bright,
            }
        })
    }
}
