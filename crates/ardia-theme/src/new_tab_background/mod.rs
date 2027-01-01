mod aurora;
mod background;
mod catalog;
mod drift;
mod fit;
mod folds;
mod frame;
mod math;
mod nebula;
mod raster;
mod star;
mod style;
mod veil;
mod waves;

#[cfg(test)]
mod readability_tests;
#[cfg(test)]
mod tests;

pub use background::{Background, Category};
pub use catalog::ALL;
pub use raster::Raster;
pub use star::{STAR, Star};
pub use style::Style;
pub use veil::{Cover, Reach, Tone, VEIL, Veil};

use frame::Frame;

pub const THUMBNAIL_SECONDS: f64 = 24.0;

pub fn find(id: &str) -> Option<&'static Background> {
    ALL.iter().find(|background| background.id == id)
}

impl Background {
    pub fn render(&self, raster: Raster, seconds: f64) -> Vec<u8> {
        let mut out = vec![0; raster.bytes()];
        self.render_into(raster, seconds, &mut out);
        out
    }

    pub fn render_into(&self, raster: Raster, seconds: f64, out: &mut [u8]) {
        let Raster {
            width,
            height,
            aspect,
        } = raster;
        if width == 0 || height == 0 || out.len() < raster.bytes() {
            return;
        }
        let mut frame = Frame {
            width,
            height,
            aspect,
            seconds,
            seed: self.seed,
            out: &mut out[..raster.bytes()],
        };
        match self.style {
            Style::Aurora(style) => aurora::paint(
                &mut frame,
                style,
                self.sky.map(math::light),
                self.lights.map(math::light),
            ),
            Style::Nebula => nebula::paint(
                &mut frame,
                self.sky.map(math::light),
                self.lights.map(math::light),
            ),
            Style::Drift(style) => drift::paint(
                &mut frame,
                style,
                self.sky.map(math::lab),
                self.lights.map(math::lab),
            ),
            Style::Waves(style) => waves::paint(
                &mut frame,
                style,
                self.sky.map(math::lab),
                self.lights.map(math::lab),
            ),
            Style::Folds(style) => folds::paint(
                &mut frame,
                style,
                self.sky.map(math::lab),
                self.lights.map(math::lab),
            ),
        }
    }
}
