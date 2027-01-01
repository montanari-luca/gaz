use super::*;
use crate::profile_theme::{ProfileTheme, pad_position};
use crate::tokens::ProfileColor;
use crate::{RgbaColor, ThemeColor, ThemeLook, ThemeMode, ThemeStop, ThemeTexture};
use std::collections::HashSet;

const SMALL: Raster = Raster {
    width: 72,
    height: 46,
    aspect: 72.0 / 46.0,
};

fn colors(pixels: &[u8]) -> Vec<RgbaColor> {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| RgbaColor::rgb8(p[2], p[1], p[0]))
        .collect()
}

fn theme_of(colors: &[RgbaColor]) -> ProfileTheme {
    let stops = colors
        .iter()
        .map(|color| {
            let color = ThemeColor::from_rgba(*color);
            let (x, y) = pad_position(color);
            ThemeStop { color, x, y }
        })
        .collect();
    ProfileTheme {
        look: ThemeLook {
            stops,
            intensity: 0.4,
            grain: 0.3,
            texture: ThemeTexture::Denim,
            translucency: 0.7,
            angle: Some(20.0),
        },
        mode: ThemeMode::Dark,
        dark: None,
    }
}

#[test]
fn both_categories_offer_the_same_choice_under_ids_that_never_repeat() {
    let ids: HashSet<&str> = ALL.iter().map(|b| b.id).collect();
    let names: HashSet<&str> = ALL.iter().map(|b| b.name).collect();
    assert_eq!((ids.len(), names.len()), (ALL.len(), ALL.len()));
    for category in [Category::Animated, Category::Still] {
        assert_eq!(ALL.iter().filter(|b| b.category == category).count(), 8);
    }
    for background in &ALL {
        assert_eq!(find(background.id), Some(background));
        assert!(
            background
                .id
                .bytes()
                .all(|b| b == b'-' || b.is_ascii_lowercase())
        );
    }
    assert_eq!(find("gone-in-a-later-version"), None);
}

#[test]
fn every_background_shows_several_colors_and_never_a_flat_fill() {
    for background in &ALL {
        for seconds in [0.0, THUMBNAIL_SECONDS, 300.0] {
            let labs: Vec<_> = colors(&background.render(SMALL, seconds))
                .into_iter()
                .map(RgbaColor::to_oklab)
                .collect();
            let mut distinct: Vec<crate::Oklab> = Vec::new();
            for lab in &labs {
                let apart = |seen: &crate::Oklab| {
                    (seen.l - lab.l).hypot((seen.a - lab.a).hypot(seen.b - lab.b)) > 0.07
                };
                if distinct.iter().all(apart) {
                    distinct.push(*lab);
                }
            }
            assert!(
                distinct.len() >= 3,
                "{} at {seconds} s shows {} colors",
                background.id,
                distinct.len()
            );
            let hues = |lab: &crate::Oklab| (lab.a, lab.b);
            let widest = distinct
                .iter()
                .flat_map(|one| distinct.iter().map(move |two| (hues(one), hues(two))))
                .map(|((a, b), (c, d))| (a - c).hypot(b - d))
                .fold(0.0_f32, f32::max);
            assert!(
                widest > 0.06,
                "{} at {seconds} s is one hue: {widest}",
                background.id
            );
        }
    }
}

#[test]
fn the_same_moment_always_draws_the_same_picture() {
    for background in &ALL {
        assert_eq!(
            background.render(SMALL, 12.5),
            background.render(SMALL, 12.5),
            "{}",
            background.id
        );
    }
}

#[test]
fn animated_backgrounds_move_slowly_and_never_jump() {
    const FRAME: f64 = 1.0 / 30.0;
    for background in ALL.iter().filter(|b| b.category == Category::Animated) {
        let apart = |one: f64, two: f64| {
            background
                .render(SMALL, one)
                .iter()
                .zip(&background.render(SMALL, two))
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap_or_default()
        };
        assert!(apart(4.0, 9.0) > 12, "{} stands still", background.id);
        for from in [0.0, 47.6, 999.99, 86_400.0, 2_000_000.0] {
            let step = apart(from, from + FRAME);
            assert!(step <= 12, "{} jumps by {step} at {from} s", background.id);
        }
    }
}

#[test]
fn any_size_draws_opaque_pixels_and_a_short_buffer_is_left_alone() {
    for background in &ALL {
        for size in [(1, 1), (1, 90), (90, 1), (7, 3), (33, 80)] {
            let pixels = background.render(Raster::square(size.0, size.1), 3.0);
            assert_eq!(pixels.len(), size.0 * size.1 * 4);
            assert!(pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        }
        assert!(background.render(Raster::square(0, 40), 3.0).is_empty());
        let mut short = vec![7; 8];
        background.render_into(Raster::square(4, 4), 3.0, &mut short);
        assert_eq!(short, vec![7; 8]);
    }
}

#[test]
fn a_picture_stays_within_its_memory_limit_on_any_display() {
    for background in &ALL {
        for (width, height, scale) in [(1_315.0, 895.0, 2.0), (5_120.0, 2_880.0, 2.0)] {
            let (w, h) = background.raster(width, height, scale).size();
            assert!(w.max(h) <= 2_561, "{} is {w}x{h}", background.id);
        }
        assert_eq!(background.raster(0.0, 0.0, 2.0).size(), (1, 1));
    }
}

#[test]
fn stars_stay_on_the_page() {
    for background in &ALL {
        assert_eq!(background.stars().count(), usize::from(background.stars));
        for star in background.stars() {
            assert!((0.0..1.0).contains(&star.across) && (0.0..1.0).contains(&star.down));
            assert!(star.glow > 0.0 && star.glow < 1.0 && star.size > 0.0);
        }
    }
}

#[test]
fn a_theme_is_suggested_only_when_its_colors_are_clearly_different() {
    let suggests = |id: &str, color: ProfileColor| {
        find(id)
            .and_then(|b| b.suggested_theme(&theme_of(&[color.spec().swatch])))
            .is_some()
    };
    assert!(!suggests("polar-night", ProfileColor::Blue));
    for color in [
        ProfileColor::Red,
        ProfileColor::Orange,
        ProfileColor::Yellow,
        ProfileColor::Green,
        ProfileColor::Neutral,
    ] {
        assert!(suggests("polar-night", color), "{}", color.key());
    }
    assert!(suggests("ember-sky", ProfileColor::Blue));
    assert!(suggests("orchard", ProfileColor::Blue));
    assert!(!suggests("orchard", ProfileColor::Green));
}

#[test]
fn the_nearest_preset_has_the_backgrounds_main_color() {
    let preset = |id: &str| find(id).map(|background| background.nearest_preset());
    assert_eq!(preset("polar-night"), Some(ProfileColor::Blue));
    assert_eq!(preset("orchard"), Some(ProfileColor::Green));
    assert!(
        ALL.iter()
            .all(|background| background.nearest_preset() != ProfileColor::Neutral)
    );
}

#[test]
fn a_matched_theme_is_not_suggested_again_and_keeps_the_rest_of_the_look() {
    let before = theme_of(&[ProfileColor::Red.spec().swatch]);
    let mut separate = before.clone();
    separate.dark = Some(before.look.clone());
    for background in &ALL {
        for current in [&before, &separate] {
            let after = background.matching_theme(current);
            assert_eq!(
                background.suggested_theme(&after),
                None,
                "{}",
                background.id
            );
            assert_eq!(after.look.palette(), background.theme.to_vec());
            assert_eq!(after.dark.is_some(), current.dark.is_some());
            assert_eq!(
                ThemeLook {
                    stops: before.look.stops.clone(),
                    ..after.look
                },
                before.look
            );
            assert_eq!(after.mode, before.mode);
            let saved = ProfileTheme::sanitize(&after.to_value());
            assert_eq!(saved.as_ref(), Some(&after), "{}", background.id);
        }
    }
}

fn blocks(background: &Background, raster: Raster) -> Vec<f32> {
    const BLOCKS: usize = 4;
    let pixels = background.render(raster, 9.0);
    let mut sums = vec![[0.0_f32; 2]; BLOCKS * BLOCKS * 3];
    for (at, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
        let across = (at % raster.width) * BLOCKS / raster.width;
        let down = (at / raster.width) * BLOCKS / raster.height;
        for (channel, value) in pixel[..3].iter().enumerate() {
            let sum = &mut sums[(down * BLOCKS + across) * 3 + channel];
            *sum = [sum[0] + f32::from(*value), sum[1] + 1.0];
        }
    }
    sums.iter().map(|[sum, count]| sum / count).collect()
}

#[test]
fn a_page_shows_the_same_picture_as_square_pixels_would() {
    for background in ALL
        .iter()
        .filter(|background| background.category == Category::Animated)
    {
        let page = background.raster(1_200.0, 800.0, 2.0);
        let square = Raster::square(240, 160);
        for (drawn, whole) in blocks(background, page)
            .iter()
            .zip(blocks(background, square))
        {
            assert!(
                (drawn - whole).abs() < 7.0,
                "{}: {drawn} for {whole}",
                background.id
            );
        }
    }
}
