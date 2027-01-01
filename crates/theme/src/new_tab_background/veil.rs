use super::background::Background;
use super::raster::Raster;
use crate::RgbaColor;
use std::sync::OnceLock;

pub const VEIL: (usize, usize) = (64, 40);

const WEIGHTS: [f32; 3] = [0.2126, 0.7152, 0.0722];
const BLUR: [f32; 5] = [0.06, 0.24, 0.4, 0.24, 0.06];
const BLUR_ROUNDS: usize = 3;
const SHADE_ROUNDS: usize = 2;
const FEATHER: f32 = 220.0;
const LEGIBLE_CONTRAST: f32 = 4.8;
const LEGIBLE_STEPS: u32 = 20;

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

    const fn ground_share(self) -> f32 {
        match self {
            Tone::Dark => 0.5,
            Tone::Light => 0.55,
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
        grey_at(self.shade_limit())
    }

    pub fn legible_on_frost(self, ink: RgbaColor) -> RgbaColor {
        let ground = grey_at(self.frost_limit());
        let away = Tone::of(!self.dark()).utmost();
        steps()
            .map(|share| away.with_alpha(share).over(ink))
            .find(|shown| shown.contrast_ratio(ground) >= LEGIBLE_CONTRAST)
            .unwrap_or(away)
    }

    pub fn calm_on_frost(self, fill: RgbaColor, ink: RgbaColor) -> RgbaColor {
        let ground = grey_at(self.frost_limit());
        let reads = |fill: &RgbaColor| {
            let row = fill.over(ground);
            ink.over(row).contrast_ratio(row) >= LEGIBLE_CONTRAST
        };
        let calmed = |share| {
            let color = self.utmost().with_alpha(share).over(fill.opaque());
            color.with_alpha(fill.a)
        };
        steps()
            .map(calmed)
            .find(reads)
            .unwrap_or_else(|| calmed(1.0))
    }

    fn utmost(self) -> RgbaColor {
        let [r, g, b] = self.extreme();
        RgbaColor::new(r, g, b, 1.0)
    }
}

fn grey_at(luminance: f32) -> RgbaColor {
    let grey = luminance.powf(1.0 / 2.2);
    RgbaColor::new(grey, grey, grey, 1.0)
}

fn steps() -> impl Iterator<Item = f32> {
    (0..=LEGIBLE_STEPS).map(|step| step as f32 / LEGIBLE_STEPS as f32)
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
    let most = color.into_iter().fold(0.0, f32::max);
    let least = color.into_iter().fold(1.0, f32::min);
    let pale = 1.0 - (most - least);
    let strength = 1.0 + (strength - 1.0) * pale * pale;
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

    pub fn frosted_grounds(&self, tone: Tone, tint: [RgbaColor; 2]) -> [RgbaColor; 2] {
        let frost = self.veil(1.6, super::THUMBNAIL_SECONDS).ground(tone, tint);
        let cells = frost.as_chunks::<4>().0;
        let mean = |channel: usize| {
            let sum: f32 = cells.iter().map(|cell| f32::from(cell[channel])).sum();
            sum / (255 * cells.len().max(1)) as f32
        };
        [
            RgbaColor::new(mean(2), mean(1), mean(0), 1.0),
            grey_at(tone.frost_limit()),
        ]
    }
}

impl Veil {
    pub fn frost(&self, tone: Tone, tint: RgbaColor) -> Vec<u8> {
        self.glazed(tone, [tint; 2], tone.frost_share())
    }

    pub fn ground(&self, tone: Tone, tint: [RgbaColor; 2]) -> Vec<u8> {
        self.glazed(tone, tint, tone.ground_share())
    }

    fn glazed(&self, tone: Tone, tint: [RgbaColor; 2], strength: f32) -> Vec<u8> {
        let [top, bottom] = tint.map(|tint| [tint.r, tint.g, tint.b]);
        let (width, height) = VEIL;
        self.soft
            .iter()
            .enumerate()
            .flat_map(|(at, color)| {
                let down = (at / width) as f32 / (height - 1) as f32;
                let color = vivid(*color, tone.frost_vividness());
                let tinted = toward(color, toward(top, bottom, down), strength);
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
    pub fn shade(&self, top: f32, window: [f32; 2]) -> Vec<u8> {
        let (width, height) = VEIL;
        let row = window[1] / height as f32;
        let ink = if self.tone.dark() { 0 } else { 255 };
        self.shares
            .chunks_exact(width)
            .enumerate()
            .flat_map(|(y, shares)| {
                let down = (y as f32 + 0.5) * row;
                let edge = if top <= 0.0 {
                    0.0
                } else {
                    1.0 - super::math::smooth(top + row, top + row + FEATHER, down)
                };
                shares
                    .iter()
                    .flat_map(move |[share]| [ink, ink, ink, byte(share * edge)])
            })
            .collect()
    }
}
