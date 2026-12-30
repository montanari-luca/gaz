use rqrr::PreparedImage;

const LARGEST_SIDE: usize = 8_192;
const MOST_CODES: usize = 16;

pub struct Greyscale<'a> {
    pub width: usize,
    pub height: usize,
    pub pixels: &'a [u8],
}

fn read(image: &Greyscale<'_>, step: usize, inverted: bool, out: &mut Vec<String>) {
    let (width, height) = (image.width / step, image.height / step);
    if width == 0 || height == 0 {
        return;
    }
    let flip = if inverted { 255 } else { 0 };
    let mut prepared = PreparedImage::prepare_from_greyscale(width, height, |x, y| {
        let mut sum = 0u32;
        for dy in 0..step {
            for dx in 0..step {
                let at = (y * step + dy) * image.width + x * step + dx;
                sum += u32::from(image.pixels.get(at).copied().unwrap_or(u8::MAX));
            }
        }
        (sum / (step * step) as u32) as u8 ^ flip
    });
    for grid in prepared.detect_grids() {
        if let Ok((_, text)) = grid.decode() {
            if out.len() < MOST_CODES && !out.contains(&text) {
                out.push(text);
            }
        }
    }
}

pub fn texts(image: &Greyscale<'_>) -> Vec<String> {
    let mut out = Vec::new();
    let expected = image.width.checked_mul(image.height);
    if image.width.max(image.height) > LARGEST_SIDE || expected != Some(image.pixels.len()) {
        return out;
    }
    for inverted in [false, true] {
        for step in [1, 2, 3] {
            read(image, step, inverted, &mut out);
        }
    }
    out
}

pub fn setup_texts(image: &Greyscale<'_>) -> Vec<String> {
    texts(image)
        .into_iter()
        .filter(|text| crate::uri::is_setup_link(text) || crate::google::is_export_link(text))
        .collect()
}
