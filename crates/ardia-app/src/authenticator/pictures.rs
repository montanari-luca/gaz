use std::sync::Arc;

use ardia_otp::qr::{self, Greyscale};
use gpui::{Image, ImageFormat};
use qrcodegen::{QrCode, QrCodeEcc};

const LARGEST_SIDE: u32 = 8_192;
const MOST_MEMORY: u64 = 512 << 20;
const DOT: u32 = 6;
const QUIET: u32 = 4;

pub fn is_picture(bytes: &[u8]) -> bool {
    image::guess_format(bytes).is_ok()
}

pub fn setup_links_in(bytes: &[u8]) -> Option<Vec<String>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(LARGEST_SIDE * 2);
    limits.max_image_height = Some(LARGEST_SIDE * 2);
    limits.max_alloc = Some(MOST_MEMORY);
    reader.limits(limits);
    let mut picture = reader.decode().ok()?;
    if picture.width().max(picture.height()) > LARGEST_SIDE {
        picture = picture.thumbnail(LARGEST_SIDE, LARGEST_SIDE);
    }
    let grey = on_white(&picture);
    Some(qr::setup_texts(&Greyscale {
        width: grey.width() as usize,
        height: grey.height() as usize,
        pixels: grey.as_raw(),
    }))
}

fn on_white(picture: &image::DynamicImage) -> image::GrayImage {
    if !picture.color().has_alpha() {
        return picture.to_luma8();
    }
    let seen = picture.to_luma_alpha8();
    image::GrayImage::from_fn(seen.width(), seen.height(), |x, y| {
        let [light, alpha] = seen.get_pixel(x, y).0;
        let (light, alpha) = (u32::from(light), u32::from(alpha));
        image::Luma([((light * alpha + 255 * (255 - alpha)) / 255) as u8])
    })
}

pub fn draw(link: &str) -> Option<Arc<Image>> {
    let code = QrCode::encode_text(link, QrCodeEcc::Low).ok()?;
    let size = code.size() as u32;
    let side = (size + QUIET * 2) * DOT;
    let drawn = image::GrayImage::from_fn(side, side, |x, y| {
        let (x, y) = (
            (x / DOT) as i32 - QUIET as i32,
            (y / DOT) as i32 - QUIET as i32,
        );
        image::Luma([if code.get_module(x, y) { 0 } else { 255 }])
    });
    let mut bytes = Vec::new();
    drawn
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .ok()?;
    Some(Arc::new(Image::from_bytes(ImageFormat::Png, bytes)))
}
