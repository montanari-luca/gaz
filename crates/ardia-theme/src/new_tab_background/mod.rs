mod aurora;
mod background;
mod catalog;
mod drift;
mod fit;
mod folds;
mod frame;
mod math;
mod nebula;
mod star;
mod style;
mod waves;

#[cfg(test)]
mod tests;

pub use background::{Background, Category};
pub use catalog::ALL;
pub use star::Star;
pub use style::Style;

use frame::Frame;

pub const THUMBNAIL_SECONDS: f64 = 24.0;
const LONGEST_SIDE: f32 = 2_560.0;

pub fn find(id: &str) -> Option<&'static Background> {
    ALL.iter().find(|background| background.id == id)
}

impl Background {
    pub fn pixels(&self, width: f32, height: f32, scale: f32) -> (usize, usize) {
        let wanted = match (self.category, self.style) {
            (Category::Animated, style) => style.pixels_per_point(),
            (Category::Still, Style::Waves(_)) => scale,
            (Category::Still, _) => 1.0,
        };
        let density = wanted.min(LONGEST_SIDE / width.max(height).max(1.0));
        let side = |points: f32| (points * density).ceil().max(1.0) as usize;
        (side(width), side(height))
    }

    pub fn render(&self, (width, height): (usize, usize), seconds: f64) -> Vec<u8> {
        let mut out = vec![0; width * height * 4];
        self.render_into((width, height), seconds, &mut out);
        out
    }

    pub fn render_into(&self, (width, height): (usize, usize), seconds: f64, out: &mut [u8]) {
        if width == 0 || height == 0 || out.len() < width * height * 4 {
            return;
        }
        let mut frame = Frame {
            width,
            height,
            aspect: width as f32 / height as f32,
            seconds,
            seed: self.seed,
            out: &mut out[..width * height * 4],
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
