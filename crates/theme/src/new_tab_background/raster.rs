use super::background::{Background, Category};
use super::style::Style;

const LONGEST_SIDE: f32 = 2_560.0;
const BYTES: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Raster {
    pub width: usize,
    pub height: usize,
    pub aspect: f32,
}

impl Raster {
    pub fn square(width: usize, height: usize) -> Self {
        Raster {
            width,
            height,
            aspect: width as f32 / height.max(1) as f32,
        }
    }

    pub fn size(self) -> (usize, usize) {
        (self.width, self.height)
    }

    pub fn bytes(self) -> usize {
        self.width * self.height * BYTES
    }

    pub fn within(self, side: usize) -> Self {
        let longest = self.width.max(self.height).max(1);
        if longest <= side {
            return self;
        }
        let shrunk = |pixels: usize| (pixels * side / longest).max(1);
        Raster {
            width: shrunk(self.width),
            height: shrunk(self.height),
            aspect: self.aspect,
        }
    }
}

impl Background {
    pub fn raster(&self, width: f32, height: f32, scale: f32) -> Raster {
        let [across, down] = match (self.category, self.style) {
            (Category::Animated, style) => style.pixels_per_point(),
            (Category::Still, Style::Waves(_)) => [scale; 2],
            (Category::Still, _) => [1.0; 2],
        };
        let most = LONGEST_SIDE / width.max(height).max(1.0);
        let side = |points: f32, density: f32| (points * density.min(most)).ceil().max(1.0);
        Raster {
            width: side(width, across) as usize,
            height: side(height, down) as usize,
            aspect: width.max(1.0) / height.max(1.0),
        }
    }
}
