use super::frame::Frame;
use super::math::{Light, add, mix, noise, scale, smooth, wave};
use super::style::Aurora;

const CURTAINS: usize = 3;

struct Curtain {
    base: Vec<f32>,
    height: Vec<f32>,
    power: Vec<f32>,
    low: Light,
    high: Light,
}

fn curtain(frame: &Frame, style: Aurora, at: usize, low: Light, high: Light) -> Curtain {
    let k = at as f32;
    let depth = 1.0 - k * 0.2;
    let sway = frame.phase(0.021 + 0.006 * at as f64, 0.31 * k);
    let curl = frame.phase(-0.034 + 0.011 * at as f64, 0.17 + 0.43 * k);
    let drift = frame.flow(0.045 + 0.012 * at as f64);
    let shimmer = frame.flow(0.33 + 0.07 * at as f64);
    let row = 40.0 * k + 3.0;
    let home = [0.64, 0.5, 0.76][at % 3];
    let fold = |x: f32| x + 0.1 * wave(x * 0.9 + curl) + 0.05 * wave(x * 2.3 - sway);
    let base = frame.columns(|x| {
        home + 0.1 * wave(x * 0.42 * depth + sway)
            + 0.05 * wave(x * 1.05 * depth + curl)
            + 0.02 * wave(x * 2.6 - sway * 2.0)
    });
    let rays = frame.columns(|x| {
        let x = fold(x);
        let broad = noise(x * 5.0 + row, shimmer * 0.6);
        let fine = noise(x * 15.0 - row, shimmer);
        (0.62 + 0.55 * broad + 0.3 * fine).clamp(0.06, 1.4)
    });
    let cover = frame.columns(|x| {
        let broad = noise(fold(x) * 1.1 + row, drift);
        smooth(-0.55, 0.5, broad) * 0.9 + 0.1
    });
    let height = rays
        .iter()
        .zip(&cover)
        .map(|(ray, cover)| style.reach * depth * (0.55 + 0.5 * ray) * (0.7 + 0.3 * cover))
        .collect();
    let power = rays
        .iter()
        .zip(&cover)
        .map(|(ray, cover)| ray * cover * [1.0, 0.75, 0.6][at % 3])
        .collect();
    Curtain {
        base,
        height,
        power,
        low,
        high,
    }
}

pub fn paint(frame: &mut Frame, style: Aurora, sky: [Light; 3], lights: [Light; 4]) {
    let curtains: [Curtain; CURTAINS] = [
        curtain(frame, style, 0, lights[0], lights[2]),
        curtain(frame, style, 1, lights[1], lights[3]),
        curtain(frame, style, 2, lights[1], lights[2]),
    ];
    let height = frame.height as f32;
    let width = frame.width;
    let per_unit = width as f32 / frame.aspect;
    let breath = 0.92 + 0.08 * wave(frame.phase(0.05, 0.0));
    frame.paint(|x, y| {
        let v = (y as f32 + 0.5) / height;
        let mut glow = if v < 0.55 {
            mix(sky[0], sky[1], smooth(0.0, 0.55, v))
        } else {
            mix(sky[1], sky[2], smooth(0.55, 1.0, v))
        };
        for curtain in &curtains {
            let slide = (v - 0.6) * style.lean * per_unit;
            let at = (x as f32 + slide).clamp(0.0, (width - 1) as f32);
            let left = at as usize;
            let right = (left + 1).min(width - 1);
            let t = at - left as f32;
            let read = |values: &[f32]| values[left] + (values[right] - values[left]) * t;
            let rise = read(&curtain.base) - v;
            let reach = read(&curtain.height);
            let power = read(&curtain.power) * breath;
            let haze = 1.0 / (1.0 + (rise - 0.08) * (rise - 0.08) * 26.0);
            glow = add(
                glow,
                scale(
                    mix(curtain.low, curtain.high, smooth(-0.1, 0.34, rise)),
                    haze * haze * power * style.glow * 0.34,
                ),
            );
            let up = rise / reach;
            if up > -0.3 && up < 1.5 {
                let fade = 1.0 - (up / 1.5).max(0.0);
                let body = smooth(-0.3, 0.12, up) * fade * fade * fade;
                glow = add(
                    glow,
                    scale(
                        mix(curtain.low, curtain.high, smooth(0.08, 0.8, up)),
                        body * power * style.glow,
                    ),
                );
            }
        }
        let peak = glow[0].max(glow[1]).max(glow[2]);
        let soft = 1.0 / (1.0 + (peak - 0.55).max(0.0) * 0.8);
        scale(glow, soft)
    });
}
