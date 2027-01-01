use super::style::Style;
use super::veil::Tone;
use crate::RgbaColor;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Animated,
    Still,
}

#[derive(Debug, PartialEq)]
pub struct Background {
    pub id: &'static str,
    pub name: &'static str,
    pub category: Category,
    pub style: Style,
    pub sky: [RgbaColor; 3],
    pub lights: [RgbaColor; 4],
    pub theme: [RgbaColor; 3],
    pub chrome: Tone,
    pub stars: u16,
    pub seed: f32,
}
