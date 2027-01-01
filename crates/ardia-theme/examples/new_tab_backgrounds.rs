use ardia_theme::new_tab_background::{ALL, Background, Category, THUMBNAIL_SECONDS};
use image::{RgbaImage, imageops};
use std::time::Instant;

fn picture(background: &Background, width: u32, height: u32, seconds: f64) -> RgbaImage {
    let size = background.raster(width as f32, height as f32, 2.0);
    let started = Instant::now();
    let mut pixels = background.render(size, seconds);
    let took = started.elapsed().as_secs_f64() * 1_000.0;
    println!(
        "{:<16} {:>4}x{:<4} {took:.2} ms",
        background.id, size.width, size.height
    );
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let small =
        RgbaImage::from_raw(size.width as u32, size.height as u32, pixels).expect("whole picture");
    let mut large = imageops::resize(&small, width, height, imageops::FilterType::Triangle);
    for star in background.stars() {
        let at = (
            (star.across * width as f32) as u32,
            (star.down * height as f32) as u32,
        );
        if let Some(pixel) = large.get_pixel_mut_checked(at.0, at.1) {
            for channel in &mut pixel.0[..3] {
                *channel += ((255 - *channel) as f32 * star.glow) as u8;
            }
        }
    }
    large
}

fn main() {
    let mut args = std::env::args().skip(1);
    let folder = std::path::PathBuf::from(args.next().expect("a folder for the pictures"));
    let side = |value: Option<String>, fallback| value.map_or(fallback, |n| n.parse().unwrap());
    let (width, height) = (side(args.next(), 1_200), side(args.next(), 780));
    std::fs::create_dir_all(&folder).expect("the folder");
    for background in &ALL {
        picture(background, width, height, THUMBNAIL_SECONDS)
            .save(folder.join(format!("{}.png", background.id)))
            .expect("the picture");
        if background.category == Category::Animated {
            picture(background, width, height, THUMBNAIL_SECONDS + 6.0)
                .save(folder.join(format!("{}-later.png", background.id)))
                .expect("the later picture");
        }
    }
}
