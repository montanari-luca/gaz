use crate::color::{Hsl, RgbaColor};
use crate::profile_theme::ProfileLook;

pub const SQUIRCLE_PATH: &str = "M 395.4 0 L 628.6 0 C 695.1 0 769.5 0 821.3 10.6 C 916.4 28.3 995.7 107.6 1013.4 202.7 C 1024 254.5 1024 328.9 1024 395.4 L 1024 628.6 C 1024 695.1 1024 769.5 1013.4 821.3 C 995.7 916.4 916.4 995.7 821.3 1013.4 C 769.5 1024 695.1 1024 628.6 1024 L 395.4 1024 C 328.9 1024 254.5 1024 202.7 1013.4 C 107.6 995.7 28.3 916.4 10.6 821.3 C 0 769.5 0 695.1 0 628.6 L 0 395.4 C 0 328.9 0 254.5 10.6 202.7 C 28.3 107.6 107.6 28.3 202.7 10.6 C 254.5 0 328.9 0 395.4 0 Z";

pub const LOGO_PNG: &[u8] = include_bytes!("../assets/logo.png");
pub const LOGO_SHARE: f32 = 0.72;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WinterIconThemeKey {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub dark: bool,
}

impl WinterIconThemeKey {
    pub fn from_rgba(color: RgbaColor, dark: bool) -> Self {
        let [r, g, b, _] = color.to_u8();
        Self { r, g, b, dark }
    }

    pub fn accent(self) -> RgbaColor {
        RgbaColor::rgb8(self.r, self.g, self.b)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WinterIconPalette {
    pub dark: bool,
    pub neutral: bool,
    pub plate: [String; 3],
    pub plate_hi: String,
    pub plate_lo: String,
}

fn wrap_hue(hue: f32) -> f32 {
    hue.rem_euclid(1.0)
}

fn hsl_hex(hue: f32, saturation: f32, lightness: f32) -> String {
    RgbaColor::from_hsl(
        Hsl {
            h: wrap_hue(hue),
            s: saturation.clamp(0.0, 1.0),
            l: lightness.clamp(0.0, 1.0),
        },
        1.0,
    )
    .to_hex_rgb()
}

pub fn theme_seed(look: &ProfileLook<'_>, dark: bool) -> Option<(RgbaColor, bool)> {
    if let Some(theme) = look.theme {
        return Some((theme.resolved(dark).accent(), dark));
    }
    if look.color.spec().is_neutral() {
        return None;
    }
    Some((look.color.spec().swatch, dark))
}

impl WinterIconPalette {
    pub fn from_theme(accent: RgbaColor, dark: bool) -> Self {
        let hsl = accent.to_hsl();
        let neutral = hsl.s < 0.06;
        let hue = hsl.h;
        let sat = if neutral {
            0.0
        } else {
            hsl.s.clamp(0.22, 0.55)
        };
        if dark {
            let plate = (sat * 0.80).min(0.42);
            Self {
                dark: true,
                neutral,
                plate: [
                    hsl_hex(hue, plate, 0.14),
                    hsl_hex(hue, plate, 0.10),
                    hsl_hex(hue, plate, 0.06),
                ],
                plate_hi: hsl_hex(hue, plate * 0.65, 0.30),
                plate_lo: hsl_hex(hue, plate, 0.04),
            }
        } else {
            let plate = (sat * 0.72).min(0.36);
            Self {
                dark: false,
                neutral,
                plate: [
                    hsl_hex(hue, plate, 0.96),
                    hsl_hex(hue, plate, 0.90),
                    hsl_hex(hue, plate, 0.82),
                ],
                plate_hi: hsl_hex(hue, plate * 0.55, 0.98),
                plate_lo: hsl_hex(hue, plate, 0.48),
            }
        }
    }

    pub fn render_svg(&self) -> String {
        self.render_svg_with_size(1024)
    }

    pub fn render_svg_with_size(&self, size: u32) -> String {
        self.render_tile(size, true)
    }

    pub fn render_full_bleed_svg(&self, size: u32) -> String {
        self.render_tile(size, false)
    }

    fn render_tile(&self, size: u32, squircle: bool) -> String {
        let [p0, p1, p2] = &self.plate;
        let plate_hi = &self.plate_hi;
        let plate_lo = &self.plate_lo;

        let (
            glow_top,
            glow_mid,
            glow_bot,
            rim_top,
            rim_hi,
            rim_mid,
            rim_lo,
            rim_bot,
            bevel_top,
            bevel_bot,
        ) = if self.dark {
            (0.22, 0.04, 0.30, 0.52, 0.24, 0.20, 0.18, 0.42, 0.24, 0.20)
        } else {
            (0.34, 0.06, 0.16, 0.95, 0.52, 0.22, 0.45, 0.85, 0.46, 0.38)
        };

        let (group_open, rim_body) = if squircle {
            (
                r##"<g clip-path="url(#tile-clip)">"##,
                format!(
                    concat!(
                        r##"<path d="{squircle}" stroke="url(#tile-inner-bevel)" stroke-width="22" filter="url(#rim-glow)"/>"##,
                        r##"<path d="{squircle}" stroke="url(#tile-rim-top)" stroke-width="8"/>"##,
                    ),
                    squircle = SQUIRCLE_PATH,
                ),
            )
        } else {
            ("<g>", String::new())
        };

        format!(
            concat!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="{size}" height="{size}" fill="none">"##,
                r##"<defs>"##,
                r##"<clipPath id="tile-clip"><path d="{squircle}"/></clipPath>"##,
                r##"<linearGradient id="plate-bg" x1="512" y1="0" x2="512" y2="1024" gradientUnits="userSpaceOnUse">"##,
                r##"<stop offset="0%" stop-color="{p0}"/>"##,
                r##"<stop offset="52%" stop-color="{p1}"/>"##,
                r##"<stop offset="100%" stop-color="{p2}"/>"##,
                r##"</linearGradient>"##,
                r##"<radialGradient id="plate-glow" cx="50%" cy="6%" r="72%">"##,
                r##"<stop offset="0%" stop-color="{plate_hi}" stop-opacity="{glow_top}"/>"##,
                r##"<stop offset="55%" stop-color="{plate_hi}" stop-opacity="{glow_mid}"/>"##,
                r##"<stop offset="100%" stop-color="{plate_lo}" stop-opacity="{glow_bot}"/>"##,
                r##"</radialGradient>"##,
                r##"<linearGradient id="tile-rim-top" x1="220" y1="0" x2="800" y2="1024" gradientUnits="userSpaceOnUse">"##,
                r##"<stop offset="0%" stop-color="#FFFFFF" stop-opacity="{rim_top}"/>"##,
                r##"<stop offset="22%" stop-color="#FFFFFF" stop-opacity="{rim_hi}"/>"##,
                r##"<stop offset="52%" stop-color="{plate_lo}" stop-opacity="{rim_mid}"/>"##,
                r##"<stop offset="82%" stop-color="#FFFFFF" stop-opacity="{rim_lo}"/>"##,
                r##"<stop offset="100%" stop-color="#FFFFFF" stop-opacity="{rim_bot}"/>"##,
                r##"</linearGradient>"##,
                r##"<linearGradient id="tile-inner-bevel" x1="512" y1="0" x2="512" y2="1024" gradientUnits="userSpaceOnUse">"##,
                r##"<stop offset="0%" stop-color="#FFFFFF" stop-opacity="{bevel_top}"/>"##,
                r##"<stop offset="14%" stop-color="#FFFFFF" stop-opacity="0"/>"##,
                r##"<stop offset="86%" stop-color="{plate_lo}" stop-opacity="0"/>"##,
                r##"<stop offset="100%" stop-color="#FFFFFF" stop-opacity="{bevel_bot}"/>"##,
                r##"</linearGradient>"##,
                r##"<filter id="rim-glow" x="-6%" y="-6%" width="112%" height="112%"><feGaussianBlur stdDeviation="4"/></filter>"##,
                r##"</defs>"##,
                r##"{group_open}"##,
                r##"<rect width="1024" height="1024" fill="url(#plate-bg)"/><rect width="1024" height="1024" fill="url(#plate-glow)"/>"##,
                r##"{rim_body}"##,
                r##"</g>"##,
                r##"</svg>"##,
            ),
            size = size,
            squircle = SQUIRCLE_PATH,
            p0 = p0,
            p1 = p1,
            p2 = p2,
            plate_hi = plate_hi,
            plate_lo = plate_lo,
            glow_top = glow_top,
            glow_mid = glow_mid,
            glow_bot = glow_bot,
            rim_top = rim_top,
            rim_hi = rim_hi,
            rim_mid = rim_mid,
            rim_lo = rim_lo,
            rim_bot = rim_bot,
            bevel_top = bevel_top,
            bevel_bot = bevel_bot,
            group_open = group_open,
            rim_body = rim_body,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ProfileColor, ProfileTheme};

    #[test]
    fn chromatic_and_neutral_themes_produce_distinct_palettes_and_valid_svg() {
        let green = WinterIconPalette::from_theme(ProfileColor::Green.spec().swatch, false);
        let plum = WinterIconPalette::from_theme(ProfileColor::Plum.spec().swatch, false);
        let neutral = WinterIconPalette::from_theme(ProfileColor::Neutral.spec().swatch, false);
        let dark = WinterIconPalette::from_theme(ProfileColor::Green.spec().swatch, true);

        assert!(!green.neutral);
        assert!(!plum.neutral);
        assert!(neutral.neutral);
        assert_ne!(green.plate, plum.plate);

        let light_plate = RgbaColor::parse(&green.plate[1]).unwrap().luminance();
        let dark_plate = RgbaColor::parse(&dark.plate[1]).unwrap().luminance();
        assert!(dark_plate < light_plate);

        let svg = green.render_svg();
        assert!(svg.starts_with("<svg "));
        assert!(svg.ends_with("</svg>"));
        assert!(svg.contains(SQUIRCLE_PATH));
        assert!(!green.render_full_bleed_svg(64).contains("url(#tile-clip)"));
    }

    #[test]
    fn the_logo_is_a_png() {
        assert!(LOGO_PNG.starts_with(b"\x89PNG"));
    }

    #[test]
    fn profile_look_seed_respects_neutral_preset_and_custom_themes() {
        let neutral_look = ProfileLook {
            color: ProfileColor::Neutral,
            theme: None,
        };
        assert_eq!(theme_seed(&neutral_look, false), None);

        let green_look = ProfileLook {
            color: ProfileColor::Green,
            theme: None,
        };
        assert_eq!(
            theme_seed(&green_look, false),
            Some((ProfileColor::Green.spec().swatch, false))
        );

        let custom = ProfileTheme::starting(ProfileColor::Orange.spec().swatch);
        let custom_look = ProfileLook {
            color: ProfileColor::Neutral,
            theme: Some(&custom),
        };
        assert_eq!(
            theme_seed(&custom_look, true),
            Some((custom.resolved(true).accent(), true))
        );
    }
}
