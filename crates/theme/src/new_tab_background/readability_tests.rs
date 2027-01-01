use super::*;
use crate::{RgbaColor, Theme};

const MOMENTS: [f64; 4] = [0.0, 24.0, 61.0, 333.0];
const WINDOWS: [[f32; 2]; 3] = [[1280.0, 800.0], [620.0, 760.0], [2560.0, 1200.0]];
const TOOLBAR: f32 = 84.0;
const COLUMNS: usize = 160;

fn moments(background: &Background) -> &'static [f64] {
    match background.category {
        Category::Animated => &MOMENTS,
        Category::Still => &MOMENTS[1..2],
    }
}

fn colors(pixels: &[u8]) -> Vec<RgbaColor> {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|[b, g, r, a]| RgbaColor::rgb8(*r, *g, *b).with_alpha(f32::from(*a) / 255.0))
        .collect()
}

fn alpha_at(shade: &[RgbaColor], across: f32, down: f32) -> f32 {
    let (width, height) = VEIL;
    let (x, y) = (across * width as f32 - 0.5, down * height as f32 - 0.5);
    let cell = |x: f32, y: f32| {
        let column = (x.max(0.0) as usize).min(width - 1);
        shade[(y.max(0.0) as usize).min(height - 1) * width + column].a
    };
    let (left, top) = (x.floor(), y.floor());
    let mix = |a: f32, b: f32, share: f32| a + (b - a) * share;
    mix(
        mix(cell(left, top), cell(left + 1.0, top), x - left),
        mix(cell(left, top + 1.0), cell(left + 1.0, top + 1.0), x - left),
        y - top,
    )
}

fn grounds_under_the_toolbar(
    background: &Background,
    seconds: f64,
    window: [f32; 2],
) -> Vec<RgbaColor> {
    let aspect = window[0] / window[1];
    let raster = Raster {
        width: COLUMNS,
        height: (COLUMNS as f32 / aspect) as usize,
        aspect,
    };
    let picture = colors(&background.render(raster, seconds));
    let tone = background.chrome;
    let cover = background.veil(aspect, seconds).cover(tone);
    let shade = colors(&cover.shade(TOOLBAR, window));
    picture
        .iter()
        .enumerate()
        .filter_map(|(at, color)| {
            let across = ((at % raster.width) as f32 + 0.5) / raster.width as f32;
            let down = ((at / raster.width) as f32 + 0.5) / raster.height as f32;
            (down * window[1] <= TOOLBAR).then(|| {
                shade[0]
                    .with_alpha(alpha_at(&shade, across, down))
                    .over(*color)
            })
        })
        .collect()
}

#[test]
fn the_toolbar_stays_readable_over_every_background() {
    for background in &ALL {
        let dark = background.chrome.dark();
        let themes = [true, false].map(|dark| {
            Theme::preset(
                crate::ThemeFamily::Preset(crate::tokens::ProfileColor::Plum),
                dark,
            )
        });
        for theme in themes.map(|theme| theme.over_picture(dark, background.grounds())) {
            assert_eq!(theme.dark(), dark);
            let inks = [
                ("tab", theme.roles.text_tab, 4.5),
                ("text", theme.roles.text_primary, 4.5),
                ("quiet text", theme.roles.text_secondary, 4.5),
                ("icon", theme.roles.icon, 3.0),
            ];
            for seconds in moments(background) {
                for window in WINDOWS {
                    for ground in grounds_under_the_toolbar(background, *seconds, window) {
                        for (name, ink, least) in inks {
                            let contrast = ink.over(ground).contrast_ratio(ground);
                            assert!(
                                contrast >= least,
                                "{name} on {} at {seconds}s in {window:?}: {contrast:.2} on {ground:?}",
                                background.id
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_picture_is_left_alone_below_the_toolbar() {
    for background in &ALL {
        let cover = background.veil(1.6, 24.0).cover(background.chrome);
        let rows = |top: f32| -> Vec<f32> {
            colors(&cover.shade(top, [1280.0, 800.0]))
                .as_chunks::<{ VEIL.0 }>()
                .0
                .iter()
                .map(|row| row.iter().map(|cell| cell.a).fold(0.0, f32::max))
                .collect()
        };
        assert!(rows(0.0).iter().all(|row| *row == 0.0), "{}", background.id);
        let below = &rows(TOOLBAR)[VEIL.1 / 2..];
        assert!(below.iter().all(|row| *row < 0.02), "{}", background.id);
    }
}

#[test]
fn the_frosted_panel_keeps_the_colors_behind_it() {
    for background in &ALL {
        for (tone, tint) in [(Tone::Dark, 0x2D_2D2D), (Tone::Light, 0xFF_FFFF)] {
            let veil = background.veil(1.6, 24.0);
            let frost = colors(&veil.frost(tone, RgbaColor::hex(tint)));
            assert!(frost.iter().all(|cell| cell.a == 1.0));
            let chroma = |cell: &RgbaColor| {
                let channels = [cell.r, cell.g, cell.b];
                channels.into_iter().fold(0.0, f32::max) - channels.into_iter().fold(1.0, f32::min)
            };
            let strongest = frost.iter().map(chroma).fold(0.0, f32::max);
            assert!(strongest > 0.1, "{} {tone:?}: {strongest}", background.id);
        }
    }
}
