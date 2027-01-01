use super::frame::Frame;
use super::math::{Light, light_of_lab, mix, smooth, wave};
use super::style::Folds;

pub fn paint(frame: &mut Frame, style: Folds, sky: [Light; 3], lights: [Light; 4]) {
    let colors = [sky[0], lights[0], lights[1], lights[2], lights[3], sky[2]];
    let columns = frame.columns(|x| x);
    let height = frame.height as f32;
    let (one, two, three) = (
        frame.phase(0.008, 0.0),
        frame.phase(-0.011, 0.35),
        frame.phase(0.007, 0.7),
    );
    let cloth = |u: f32, v: f32| {
        let along = u * 0.55 + v * style.tilt;
        let a = wave(along * 0.8 + 0.22 * wave(v * 0.55 - u * 0.3 + one) + two);
        let b = wave(u * 0.34 - v * 0.62 + 0.2 * a + three);
        let c = wave(along * style.turns + 0.34 * a + 0.22 * b + one);
        0.5 + 0.27 * b + 0.16 * a + 0.1 * c
    };
    let ripple = |u: f32, v: f32| {
        let along = u * 0.55 + v * style.tilt;
        let a = wave(along * 0.8 + 0.22 * wave(v * 0.55 - u * 0.3 + one) + two);
        wave(along * style.turns * 1.6 + 0.6 * a + 0.25 * wave(v * 0.8 + u * 0.5 + three))
    };
    frame.paint(|x, y| {
        let (u, v) = (columns[x], (y as f32 + 0.5) / height);
        let tone = cloth(u, v).clamp(0.0, 1.0) * (colors.len() - 1) as f32;
        let left = (tone as usize).min(colors.len() - 2);
        let t = tone - left as f32;
        let mut lab = mix(colors[left], colors[left + 1], t * t * (3.0 - 2.0 * t));
        let slope = ripple(u, v) - ripple(u + 0.03, v + 0.02);
        let lit = smooth(-0.9, 0.9, slope) - 0.5;
        lab[0] += style.sheen * lit;
        light_of_lab(lab)
    });
}
