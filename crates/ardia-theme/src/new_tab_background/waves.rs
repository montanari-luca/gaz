use super::frame::Frame;
use super::math::{Light, light_of_lab, mix, noise, smooth, wave};
use super::style::Waves;

struct Layer {
    top: Vec<f32>,
    crest: Light,
    body: Light,
    shadow: Light,
}

fn ramp(colors: &[Light], t: f32) -> Light {
    let at = t.clamp(0.0, 1.0) * (colors.len() - 1) as f32;
    let left = (at as usize).min(colors.len() - 2);
    mix(colors[left], colors[left + 1], at - left as f32)
}

fn layer(frame: &Frame, style: Waves, at: usize, colors: &[Light; 5]) -> Layer {
    let k = at as f32;
    let depth = (k + 1.0) / style.layers as f32;
    let speed = 0.018 + 0.006 * (at % 3) as f64;
    let heading = if at.is_multiple_of(2) { 1.0 } else { -1.0 };
    let long = frame.phase(heading * speed, 0.23 * k);
    let short = frame.phase(-heading * speed * 1.7, 0.57 * k);
    let swell = frame.phase(0.03, 0.19 * k);
    let crease = frame.flow(0.02);
    let home = 0.2 + 0.68 * depth;
    let height = style.height * (1.0 + 0.3 * wave(swell));
    let top = frame.columns(|x| {
        let slow = wave(x * (0.34 + 0.05 * k) + long);
        let quick = wave(x * (0.72 + 0.09 * k) + short);
        let ridge = noise(x * 1.9 + k * 9.0, crease + k * 4.0);
        let ridge = 0.5 - ridge.abs();
        home - height
            * (0.62 * slow + 0.38 * quick * (1.0 - style.sharpness) + 0.7 * ridge * style.sharpness)
    });
    let crest = ramp(colors, depth * 0.84 + 0.16);
    Layer {
        top,
        crest,
        body: ramp(colors, depth * 0.84 - 0.04),
        shadow: [
            crest[0] * if at == 0 { 1.0 } else { 0.84 },
            crest[1],
            crest[2],
        ],
    }
}

pub fn paint(frame: &mut Frame, style: Waves, sky: [Light; 3], lights: [Light; 4]) {
    let colors = [lights[0], lights[1], lights[2], lights[3], sky[2]];
    let layers: Vec<Layer> = (0..style.layers)
        .map(|at| layer(frame, style, at, &colors))
        .collect();
    let height = frame.height as f32;
    let pixel = 1.0 / height;
    let edge = style.edge.max(pixel);
    frame.paint(|x, y| {
        let v = (y as f32 + 0.5) / height;
        let mut lab = mix(sky[0], sky[1], smooth(0.0, 0.5, v));
        for layer in &layers {
            let below = v - layer.top[x];
            if below < -0.12 {
                continue;
            }
            let shade = smooth(-0.12, 0.0, below);
            lab = mix(lab, layer.shadow, 0.3 * shade * shade);
            let cover = smooth(-edge, edge, below);
            if cover <= 0.0 {
                continue;
            }
            let fall = (below.max(0.0) / 0.42).min(1.0);
            let fall = 1.0 - (1.0 - fall) * (1.0 - fall);
            let mut fill = mix(layer.crest, layer.body, fall);
            let rim = 1.0 - smooth(0.0, 0.05, below.abs());
            fill[0] += 0.045 * rim;
            lab = mix(lab, fill, cover);
        }
        light_of_lab(lab)
    });
}
