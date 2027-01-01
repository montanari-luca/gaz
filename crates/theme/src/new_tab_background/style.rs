#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Style {
    Aurora(Aurora),
    Drift(Drift),
    Waves(Waves),
    Nebula,
    Folds(Folds),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aurora {
    pub reach: f32,
    pub lean: f32,
    pub glow: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drift {
    pub spread: f32,
    pub bend: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Waves {
    pub layers: usize,
    pub height: f32,
    pub edge: f32,
    pub sharpness: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Folds {
    pub turns: f32,
    pub tilt: f32,
    pub sheen: f32,
}

impl Style {
    pub const fn pixels_per_point(self) -> [f32; 2] {
        match self {
            Style::Aurora(_) => [0.17, 0.09],
            Style::Waves(_) => [0.1, 0.2],
            Style::Drift(_) | Style::Nebula | Style::Folds(_) => [0.09, 0.09],
        }
    }
}
