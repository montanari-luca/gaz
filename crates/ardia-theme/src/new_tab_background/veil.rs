use super::background::Background;
use super::raster::Raster;
use crate::RgbaColor;
use std::sync::OnceLock;

pub const VEIL: (usize, usize) = (64, 40);

const WEIGHTS: [f32; 3] = [0.2126, 0.7152, 0.0722];
const BLUR: [f32; 5] = [0.06, 0.24, 0.4, 0.24, 0.06];
const BLUR_ROUNDS: usize = 3;
const SHADE_ROUNDS: usize = 2;
const FEATHER: f32 = 260.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tone {
    Dark,
    Light,
}

impl Tone {
    pub const fn of(dark: bool) -> Tone {
        if dark { Tone::Dark } else { Tone::Light }
    }

    pub const fn dark(self) -> bool {
        matches!(self, Tone::Dark)
    }

    const fn shade_limit(self) -> f32 {
        match self {
            Tone::Dark => 0.15,
            Tone::Light => 0.27,
        }
    }

    const fn frost_limit(self) -> f32 {
        match self {
            Tone::Dark => 0.07,
            Tone::Light => 0.5,
        }
    }

    const fn frost_share(self) -> f32 {
        match self {
            Tone::Dark => 0.28,
            Tone::Light => 0.4,
        }
    }

    const fn frost_vividness(self) -> f32 {
        match self {
            Tone::Dark => 2.2,
            Tone::Light => 1.5,
        }
    }

    const fn extreme(self) -> Shade {
        match self {
            Tone::Dark => [0.0; 3],
            Tone::Light => [1.0; 3],
        }
    }

    fn hardest(self) -> RgbaColor {
        let grey = self.shade_limit().powf(1.0 / 2.2);
        RgbaColor::new(grey, grey, grey, 1.0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reach {
    pub left: f32,
    pub top: f32,
    pub right: f32,
}

type Shade = [f32; 3];

pub struct Veil {
    sharp: Vec<Shade>,
    soft: Vec<Shade>,
}

fn light(color: Shade) -> f32 {
    WEIGHTS
        .iter()
        .zip(color)
        .map(|(weight, channel)| weight * channel * channel)
        .sum()
}

fn cover(color: Shade, tone: Tone, limit: f32) -> f32 {
    match tone {
        Tone::Dark => {
            let now = light(color);
            if now <= limit {
                0.0
            } else {
                1.0 - (limit / now).sqrt()
            }
        }
        Tone::Light => {
            let limit = limit.powf(2.0 / 2.35);
            let (mut a, mut b, mut c) = (0.0, 0.0, -limit);
            for (weight, channel) in WEIGHTS.iter().zip(color) {
                let room = 1.0 - channel;
                a += weight * room * room;
                b += 2.0 * weight * channel * room;
                c += weight * channel * channel;
            }
            if c >= 0.0 || a <= f32::EPSILON {
                0.0
            } else {
                ((b * b - 4.0 * a * c).sqrt() - b) / (2.0 * a)
            }
        }
    }
    .clamp(0.0, 1.0)
}

fn toward(color: Shade, target: Shade, share: f32) -> Shade {
    std::array::from_fn(|i| color[i] + (target[i] - color[i]) * share)
}

fn vivid(color: Shade, strength: f32) -> Shade {
    let grey = WEIGHTS
        .iter()
        .zip(color)
        .map(|(weight, channel)| weight * channel)
        .sum();
    toward([grey; 3], color, strength).map(|channel| channel.clamp(0.0, 1.0))
}

type Taps = Vec<[usize; 5]>;

fn taps() -> &'static [Taps; 2] {
    static TAPS: OnceLock<[Taps; 2]> = OnceLock::new();
    TAPS.get_or_init(|| {
        let (width, height) = VEIL;
        let clamped = |at: usize, step: usize, last: usize| (at + step).saturating_sub(2).min(last);
        let cells = |from: &dyn Fn(usize, usize, usize) -> usize| {
            (0..width * height)
                .map(|at| std::array::from_fn(|step| from(at % width, at / width, step)))
                .collect()
        };
        [
            cells(&|x, y, step| y * width + clamped(x, step, width - 1)),
            cells(&|x, y, step| clamped(y, step, height - 1) * width + x),
        ]
    })
}

fn blurred<const N: usize>(cells: &[[f32; N]]) -> Vec<[f32; N]> {
    let along = |cells: &[[f32; N]], taps: &Taps| -> Vec<[f32; N]> {
        taps.iter()
            .map(|from| {
                let mut sum = [0.0; N];
                for (at, weight) in from.iter().zip(BLUR) {
                    for (sum, cell) in sum.iter_mut().zip(cells[*at]) {
                        *sum += cell * weight;
                    }
                }
                sum
            })
            .collect()
    };
    let [across, down] = taps();
    along(&along(cells, across), down)
}

fn widened(cells: &[f32]) -> Vec<f32> {
    let (width, height) = VEIL;
    (0..width * height)
        .map(|at| {
            let (x, y) = (at % width, at / width);
            let rows = y.saturating_sub(1)..=(y + 1).min(height - 1);
            rows.flat_map(|row| {
                let columns = x.saturating_sub(1)..=(x + 1).min(width - 1);
                columns.map(move |column| cells[row * width + column])
            })
            .fold(0.0, f32::max)
        })
        .collect()
}

fn byte(channel: f32) -> u8 {
    (channel.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

impl Background {
    pub fn veil(&self, aspect: f32, seconds: f64) -> Veil {
        let (width, height) = VEIL;
        let pixels = self.render(
            Raster {
                width,
                height,
                aspect,
            },
            seconds,
        );
        let sharp: Vec<Shade> = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|[b, g, r, _]| [*r, *g, *b].map(|channel| f32::from(channel) / 255.0))
            .collect();
        let soft = (0..BLUR_ROUNDS).fold(sharp.clone(), |cells, _| blurred(&cells));
        Veil { sharp, soft }
    }

    pub fn grounds(&self) -> [RgbaColor; 2] {
        let tone = self.chrome;
        let mean = self.veil(1.6, super::THUMBNAIL_SECONDS).mean();
        let share = cover(mean, tone, tone.shade_limit());
        let [r, g, b] = toward(mean, tone.extreme(), share);
        [RgbaColor::new(r, g, b, 1.0), tone.hardest()]
    }
}

impl Veil {
    pub fn frost(&self, tone: Tone, tint: RgbaColor) -> Vec<u8> {
        let tint = [tint.r, tint.g, tint.b];
        self.soft
            .iter()
            .flat_map(|color| {
                let tinted = toward(
                    vivid(*color, tone.frost_vividness()),
                    tint,
                    tone.frost_share(),
                );
                let share = cover(tinted, tone, tone.frost_limit());
                let [r, g, b] = toward(tinted, tone.extreme(), share).map(byte);
                [b, g, r, 255]
            })
            .collect()
    }

    pub fn cover(&self, tone: Tone) -> Cover {
        let needed: Vec<f32> = self
            .sharp
            .iter()
            .map(|color| cover(*color, tone, tone.shade_limit()))
            .collect();
        let wide: Vec<[f32; 1]> = widened(&widened(&needed))
            .into_iter()
            .map(|share| [share])
            .collect();
        Cover {
            tone,
            shares: (0..SHADE_ROUNDS).fold(wide, |cells, _| blurred(&cells)),
        }
    }

    fn mean(&self) -> Shade {
        let count = self.soft.len().max(1) as f32;
        let sum = self.soft.iter().fold([0.0; 3], |sum: Shade, color| {
            std::array::from_fn(|i| sum[i] + color[i])
        });
        sum.map(|channel| channel / count)
    }
}

pub struct Cover {
    tone: Tone,
    shares: Vec<[f32; 1]>,
}

impl Cover {
    pub fn shade(&self, reach: Reach, window: [f32; 2]) -> Vec<u8> {
        let (width, height) = VEIL;
        let cell = [window[0] / width as f32, window[1] / height as f32];
        let edge = |reach: f32, from_edge: f32, cell: f32| {
            if reach <= 0.0 {
                0.0
            } else {
                1.0 - super::math::smooth(reach + cell, reach + cell + FEATHER, from_edge)
            }
        };
        let columns: Vec<f32> = (0..width)
            .map(|x| {
                let across = (x as f32 + 0.5) * cell[0];
                edge(reach.left, across, cell[0]).max(edge(
                    reach.right,
                    window[0] - across,
                    cell[0],
                ))
            })
            .collect();
        let ink = if self.tone.dark() { 0 } else { 255 };
        self.shares
            .chunks_exact(width)
            .enumerate()
            .flat_map(|(y, row)| {
                let top = edge(reach.top, (y as f32 + 0.5) * cell[1], cell[1]);
                row.iter()
                    .zip(&columns)
                    .flat_map(move |([share], side)| [ink, ink, ink, byte(share * side.max(top))])
            })
            .collect()
    }
}
