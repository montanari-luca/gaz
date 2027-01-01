#![cfg(feature = "qr")]

use qrcodegen::{QrCode, QrCodeEcc};

use super::{account, KEY};
use crate::google;
use crate::qr::{setup_texts, texts, Greyscale};

fn draw(codes: &[&str], module: usize, dark: u8, light: u8) -> (usize, usize, Vec<u8>) {
    let drawn: Vec<QrCode> = codes
        .iter()
        .map(|text| QrCode::encode_text(text, QrCodeEcc::Low).unwrap())
        .collect();
    let side = drawn
        .iter()
        .map(|code| code.size() as usize + 8)
        .max()
        .unwrap()
        * module;
    let (width, height) = (side * drawn.len(), side);
    let mut pixels = vec![light; width * height];
    for (at, code) in drawn.iter().enumerate() {
        for y in 0..code.size() as usize * module {
            for x in 0..code.size() as usize * module {
                if code.get_module((x / module) as i32, (y / module) as i32) {
                    pixels[(y + 4 * module) * width + at * side + x + 4 * module] = dark;
                }
            }
        }
    }
    (width, height, pixels)
}

fn read(codes: &[&str], module: usize, dark: u8, light: u8) -> Vec<String> {
    let (width, height, pixels) = draw(codes, module, dark, light);
    setup_texts(&Greyscale {
        width,
        height,
        pixels: &pixels,
    })
}

#[test]
fn a_setup_picture_reads_at_every_size_and_in_dark_mode() {
    let link = format!("otpauth://totp/GitHub:luca?secret={KEY}&issuer=GitHub");
    for module in [2, 3, 5, 9] {
        assert_eq!(read(&[&link], module, 0, 255).join(" "), link, "{module}");
        assert_eq!(
            read(&[&link], module, 230, 20).join(" "),
            link,
            "dark {module}"
        );
    }
}

#[test]
fn a_full_google_export_picture_reads() {
    let accounts: Vec<_> = (0..10)
        .map(|i| {
            account(
                &format!("A longer service name {i}"),
                "someone@example.com",
                &[i; 20],
            )
        })
        .collect();
    let link = google::write(&accounts).unwrap().links[0].to_string();
    let found = read(&[&link], 4, 0, 255);
    assert_eq!(google::parse(&found[0]).unwrap().imported.drafts.len(), 10);
}

#[test]
fn other_codes_in_the_picture_are_ignored() {
    let link = format!("otpauth://totp/a?secret={KEY}");
    assert_eq!(read(&["https://example.com", &link], 5, 0, 255), [link]);
}

#[test]
fn pictures_with_wrong_sizes_are_refused() {
    for (width, height, length) in [
        (0, 0, 0),
        (10, 10, 99),
        (usize::MAX, 2, 4),
        (9_000, 1, 9_000),
    ] {
        let pixels = vec![0; length];
        assert!(texts(&Greyscale {
            width,
            height,
            pixels: &pixels
        })
        .is_empty());
    }
}
