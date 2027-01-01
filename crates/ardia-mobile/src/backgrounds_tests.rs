use super::*;
use ardia_theme::tokens::ProfileColor;

const SCREENS: [[f32; 2]; 5] = [
    [402.0, 874.0],
    [874.0, 402.0],
    [360.0, 800.0],
    [1_032.0, 1_376.0],
    [1_376.0, 1_032.0],
];
const MOMENTS: [f64; 3] = [24.0, 61.0, 333.0];
const SMALL: u32 = 16;
const STATUS_BAR: f32 = 62.0;
const TEXT: f32 = 4.5;

fn frame([width, height]: [f32; 2], seconds: f64) -> BackgroundFrame {
    BackgroundFrame {
        width,
        height,
        scale: 1.0,
        seconds,
        longest_side: Some(160),
    }
}

fn moments(background: &NewTabBackground) -> &'static [f64] {
    match background.kind {
        BackgroundKind::Animated => &MOMENTS,
        BackgroundKind::Still => &MOMENTS[..1],
    }
}

fn glaze(dark: bool, tint: &str) -> BackgroundGlaze {
    BackgroundGlaze {
        dark,
        panel: tint.to_owned(),
        ground: vec![tint.to_owned(), tint.to_owned()],
        shade_below: STATUS_BAR,
    }
}

fn colors(pixels: &BackgroundPixels) -> Vec<RgbaColor> {
    pixels
        .bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|[r, g, b, a]| RgbaColor::rgb8(*r, *g, *b).with_alpha(f32::from(*a) / 255.0))
        .collect()
}

fn whole(count: usize) -> f32 {
    f32::from(u16::try_from(count).unwrap())
}

fn tints() -> Vec<String> {
    ProfileColor::ALL
        .iter()
        .map(|color| color.spec().swatch.to_hex_rgb())
        .chain(["#FFFFFF", "#000000", "#1C1C1E", "#FFF000"].map(str::to_owned))
        .collect()
}

fn inks(dark: bool) -> [(&'static str, RgbaColor); 3] {
    if dark {
        [
            ("text", RgbaColor::WHITE),
            (
                "iPhone supporting text",
                RgbaColor::rgb8(235, 235, 245).with_alpha(0.8),
            ),
            ("Android supporting text", RgbaColor::WHITE.with_alpha(0.66)),
        ]
    } else {
        [
            ("text", RgbaColor::BLACK),
            (
                "iPhone supporting text",
                RgbaColor::rgb8(60, 60, 67).with_alpha(0.88),
            ),
            ("Android supporting text", RgbaColor::BLACK.with_alpha(0.66)),
        ]
    }
}

#[test]
fn text_reads_on_the_search_bar_and_the_bars_over_every_background() {
    for background in new_tab_backgrounds() {
        for dark in [false, true] {
            for tint in tints() {
                for seconds in moments(&background) {
                    let scene = background_scene(
                        background.id.clone(),
                        BackgroundFrame {
                            longest_side: Some(SMALL),
                            ..frame(SCREENS[0], *seconds)
                        },
                        Some(glaze(dark, &tint)),
                        PixelOrder::Rgba,
                    )
                    .unwrap();
                    let surfaces = scene.surfaces.unwrap();
                    for (place, pixels) in
                        [("search bar", &surfaces.panel), ("bars", &surfaces.ground)]
                    {
                        for ground in colors(pixels) {
                            for (name, ink) in inks(dark) {
                                let contrast = ink.over(ground).contrast_ratio(ground);
                                assert!(
                                    contrast >= TEXT,
                                    "{name} on the {place} over {} (dark: {dark}, {tint}): {contrast:.2}",
                                    background.id
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_clock_reads_over_every_background() {
    for background in new_tab_backgrounds() {
        let ink = if background.dark {
            RgbaColor::WHITE
        } else {
            RgbaColor::BLACK
        };
        for screen in SCREENS {
            for seconds in moments(&background) {
                let scene = background_scene(
                    background.id.clone(),
                    frame(screen, *seconds),
                    Some(glaze(background.dark, "#808080")),
                    PixelOrder::Rgba,
                )
                .unwrap();
                let shade = scene.surfaces.unwrap().shade;
                let shades = colors(&shade);
                let picture = &scene.picture;
                for (at, color) in colors(picture).into_iter().enumerate() {
                    let (x, y) = (at % picture.width as usize, at / picture.width as usize);
                    let down = (whole(y) + 0.5) / whole(picture.height as usize);
                    if down * screen[1] > STATUS_BAR {
                        break;
                    }
                    let column = x * shade.width as usize / picture.width as usize;
                    let row = (2 * y + 1) * shade.height as usize / (2 * picture.height as usize);
                    let cover = shades[row * shade.width as usize + column].a;
                    let ground = ink_shade(background.dark).with_alpha(cover).over(color);
                    let contrast = ink.contrast_ratio(ground);
                    assert!(
                        contrast >= TEXT,
                        "{} at {seconds}s on {screen:?}: {contrast:.2}",
                        background.id
                    );
                }
            }
        }
    }
}

fn ink_shade(dark: bool) -> RgbaColor {
    if dark {
        RgbaColor::BLACK
    } else {
        RgbaColor::WHITE
    }
}

#[test]
fn the_bars_keep_the_theme_and_let_the_pictures_colors_through() {
    let mean = |pixels: &BackgroundPixels| {
        let all = colors(pixels);
        let count = whole(all.len());
        all.iter().fold([0.0; 3], |sum, color| {
            [
                sum[0] + color.r / count,
                sum[1] + color.g / count,
                sum[2] + color.b / count,
            ]
        })
    };
    let apart = |a: [f32; 3], b: [f32; 3]| {
        a.iter()
            .zip(b)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max)
    };
    let ground = |id: &str, dark: bool, tint: &str| {
        let scene = background_scene(
            id.to_owned(),
            frame(SCREENS[0], 24.0),
            Some(glaze(dark, tint)),
            PixelOrder::Rgba,
        )
        .unwrap();
        (mean(&scene.surfaces.unwrap().ground), mean(&scene.picture))
    };
    for background in new_tab_backgrounds() {
        for (dark, one, two) in [(true, "#3A2030", "#20303A"), (false, "#F0D8E4", "#D8E8F0")] {
            let (first, picture) = ground(&background.id, dark, one);
            let (second, _) = ground(&background.id, dark, two);
            assert!(apart(first, second) > 0.01, "{}", background.id);
            assert!(apart(first, picture) > 0.03, "{}", background.id);
        }
    }
    assert!(
        apart(
            ground("ember-sky", true, "#3A2030").0,
            ground("polar-night", true, "#3A2030").0
        ) > 0.05
    );
}

#[test]
fn both_phones_get_the_same_picture_in_their_own_byte_order() {
    for background in new_tab_backgrounds() {
        let scene = |order| {
            background_scene(
                background.id.clone(),
                frame(SCREENS[0], 24.0),
                Some(glaze(true, "#4691C3")),
                order,
            )
            .unwrap()
        };
        let (apple, android) = (scene(PixelOrder::Bgra), scene(PixelOrder::Rgba));
        let swapped = |mut pixels: BackgroundPixels| {
            for pixel in pixels.bytes.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
            pixels
        };
        assert_eq!(swapped(apple.picture), android.picture);
        let shade = android.surfaces.unwrap().shade;
        assert!(
            shade
                .bytes
                .as_chunks::<4>()
                .0
                .iter()
                .all(|[r, g, b, a]| r <= a && g <= a && b <= a)
        );
    }
}

#[test]
fn a_moving_picture_stays_small_on_every_screen() {
    for background in new_tab_backgrounds() {
        for screen in SCREENS {
            let mut asked = frame(screen, 24.0);
            asked.scale = 3.0;
            asked.longest_side = None;
            let scene =
                background_scene(background.id.clone(), asked, None, PixelOrder::Bgra).unwrap();
            let picture = scene.picture;
            assert_eq!(
                picture.bytes.len(),
                (picture.width * picture.height * 4) as usize
            );
            if background.kind == BackgroundKind::Animated {
                assert!(picture.bytes.len() < 400_000, "{}", background.id);
            }
        }
    }
}

#[test]
fn a_picture_that_makes_no_sense_is_refused() {
    let ask = |id: &str, frame: BackgroundFrame| {
        background_scene(id.to_owned(), frame, None, PixelOrder::Bgra)
    };
    assert!(ask("no-such-background", frame(SCREENS[0], 24.0)).is_none());
    for screen in [
        [0.0, 874.0],
        [402.0, f32::NAN],
        [f32::INFINITY, 874.0],
        [402.0, 90_000.0],
    ] {
        assert!(ask("opal", frame(screen, 24.0)).is_none(), "{screen:?}");
    }
    assert!(ask("opal", frame(SCREENS[0], f64::NAN)).is_none());
    let mut wrong = glaze(true, "#4691C3");
    wrong.ground.clear();
    let scene = background_scene(
        "opal".into(),
        frame(SCREENS[0], 24.0),
        Some(wrong),
        PixelOrder::Bgra,
    );
    assert_eq!(scene.unwrap().surfaces, None);
}

#[test]
fn a_built_in_color_is_offered_only_for_a_clear_clash() {
    let offered = |id: &str, shown: &[&str]| {
        background_preset(
            id.into(),
            shown.iter().map(|hex| (*hex).to_owned()).collect(),
        )
    };
    assert_eq!(
        offered("polar-night", &["#C1575C"]).as_deref(),
        Some("blue")
    );
    assert_eq!(offered("polar-night", &["#4691C3"]), None);
    assert_eq!(offered("polar-night", &[]), None);
    assert_eq!(offered("no-such-background", &["#C1575C"]), None);
}
