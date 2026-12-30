use ardia_otp::{Draft, Generator, google};

use crate::authenticator::pictures::{draw, is_picture, setup_links_in};

const LINK: &str =
    "otpauth://totp/GitHub:me@example.com?secret=JBSWY3DPEHPK3PXP&issuer=GitHub&digits=6";

fn recoloured(change: impl Fn(u8) -> [u8; 4]) -> Vec<u8> {
    let drawn = draw(LINK).unwrap();
    let grey = image::load_from_memory(&drawn.bytes).unwrap().to_luma8();
    let changed = image::RgbaImage::from_fn(grey.width(), grey.height(), |x, y| {
        image::Rgba(change(grey.get_pixel(x, y).0[0]))
    });
    let mut bytes = Vec::new();
    changed
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
    bytes
}

#[test]
fn a_drawn_code_reads_back() {
    let drawn = draw(LINK).unwrap();
    assert!(is_picture(&drawn.bytes));
    assert_eq!(setup_links_in(&drawn.bytes).unwrap(), [LINK]);
}

#[test]
fn a_code_on_a_see_through_background_reads_as_if_on_white() {
    let see_through = recoloured(|light| match light {
        0 => [0, 0, 0, 255],
        _ => [0, 0, 0, 0],
    });
    assert_eq!(setup_links_in(&see_through).unwrap(), [LINK]);
}

#[test]
fn a_page_with_no_code_and_a_file_that_is_no_picture_give_nothing() {
    let blank = recoloured(|_| [255; 4]);
    assert!(setup_links_in(&blank).unwrap().is_empty());
    assert!(setup_links_in(b"not a picture").is_none());
    assert!(!is_picture(b"not a picture"));
}

#[test]
fn the_fullest_google_export_still_fits_and_reads_back() {
    let accounts: Vec<_> = (0..25u8)
        .map(|at| {
            let key = ardia_otp::base32::encode(&[at; 32]);
            let name = format!("someone.with.a.long.name.{at}@example.com");
            Draft::new("A Service", &name, Generator::from_key(&key).unwrap())
                .save_as(format!("{at}"), 1)
        })
        .collect();
    let written = google::write(&accounts).unwrap();
    let mut read = Vec::new();
    for link in &written.links {
        read.extend(setup_links_in(&draw(link).unwrap().bytes).unwrap());
    }
    let links: Vec<_> = written.links.iter().map(|link| link.to_string()).collect();
    assert_eq!(read, links);
}
