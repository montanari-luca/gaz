use super::frame::Frame;
use super::math::{Light, add, light_of_lab, scale, wave};
use super::style::Drift;

const HOMES: [[f32; 2]; 7] = [
    [0.14, 0.12],
    [0.86, 0.16],
    [0.5, 0.5],
    [0.1, 0.84],
    [0.88, 0.86],
    [0.48, 0.02],
    [0.52, 1.0],
];
const GROUND: f32 = 0.02;

pub fn paint(frame: &mut Frame, style: Drift, sky: [Light; 3], lights: [Light; 4]) {
    let reach = frame.aspect.clamp(0.8, 1.9);
    let colors = [
        sky[0], lights[0], lights[1], lights[2], lights[3], sky[1], sky[2],
    ];
    let pools: [([f32; 2], Light, f32); 7] = std::array::from_fn(|at| {
        let k = at as f32;
        let [x, y] = HOMES[at];
        let around = frame.phase(0.013 + 0.0035 * at as f64, 0.137 * k);
        let along = frame.phase(-0.017 + 0.0022 * at as f64, 0.37 + 0.211 * k);
        let swell = frame.phase(0.011 + 0.002 * at as f64, 0.61 * k);
        let center = [
            (x - 0.5 + 0.13 * wave(around)) * reach,
            y + 0.15 * wave(along),
        ];
        let size = style.spread * (1.0 + 0.16 * wave(swell));
        (center, colors[at], 1.0 / (size * size * 4.0))
    });
    let bend = style.bend;
    let (first, second, third) = (
        frame.phase(0.019, 0.0),
        frame.phase(-0.015, 0.4),
        frame.phase(0.023, 0.7),
    );
    let (width, height) = (frame.width as f32, frame.height as f32);
    let columns: Vec<f32> = (0..frame.width)
        .map(|x| ((x as f32 + 0.5) / width - 0.5) * reach)
        .collect();
    let lifts: Vec<f32> = columns
        .iter()
        .map(|x| bend * wave(x * 0.62 + second))
        .collect();
    frame.paint(|x, y| {
        let v = (y as f32 + 0.5) / height;
        let px = columns[x] + bend * wave(v * 0.8 + first);
        let py = v + lifts[x];
        let curl = bend * 0.6 * wave(px * 0.9 + py * 0.7 + third);
        let (px, py) = (px + curl, py - curl);
        let mut total = GROUND;
        let mut lab = scale(colors[5], GROUND);
        for (center, color, falloff) in &pools {
            let (dx, dy) = (px - center[0], py - center[1]);
            let near = (1.0 - (dx * dx + dy * dy) * falloff).max(0.0);
            let near = near * near;
            let weight = near * near * near;
            total += weight;
            lab = add(lab, scale(*color, weight));
        }
        light_of_lab(scale(lab, 1.0 / total))
    });
}
