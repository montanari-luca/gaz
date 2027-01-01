use super::frame::Frame;
use super::math::{Light, add, clouds, mix, noise, scale, smooth};

pub fn paint(frame: &mut Frame, sky: [Light; 3], lights: [Light; 4]) {
    let flow = frame.flow(0.016);
    let turn = frame.flow(0.011);
    let columns = frame.columns(|x| x);
    let height = frame.height as f32;
    frame.paint(|x, y| {
        let (u, v) = (columns[x], (y as f32 + 0.5) / height);
        let bend_x = noise(u * 1.3 + flow, v * 1.3 - turn);
        let bend_y = noise(u * 1.2 - turn + 9.0, v * 1.4 + flow);
        let (px, py) = (u + 0.55 * bend_x, v + 0.5 * bend_y);
        let dust = clouds(px * 1.9 + turn, py * 1.9, 3);
        let gas = noise(px * 1.25 - flow + 21.0, py * 1.25 + 5.0);
        let band = 1.0 - ((v - 0.5 + 0.34 * u + 0.25 * bend_y) * 1.55).abs().min(1.0);
        let band = band * band * (3.0 - 2.0 * band);
        let body = smooth(-0.38, 0.55, dust) * (0.22 + 0.9 * band);
        let warm = smooth(-0.12, 0.5, gas);
        let heart = smooth(0.1, 0.62, dust + 0.22 * band) * band;
        let cool = mix(lights[0], lights[1], smooth(-0.5, 0.5, bend_x));
        let mut glow = mix(sky[0], sky[1], smooth(0.0, 1.0, v));
        glow = add(glow, scale(mix(cool, lights[2], warm), body * 0.8));
        glow = add(glow, scale(mix(lights[1], lights[3], warm), heart * 0.5));
        let veil = smooth(0.05, 0.5, -dust) * band;
        mix(glow, sky[2], veil * 0.5)
    });
}
