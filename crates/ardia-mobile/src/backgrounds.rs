use ardia_browsing_core::new_tab_background::{
    chosen_background, theme_for_background, with_background,
};
use ardia_theme::RgbaColor;
use ardia_theme::new_tab_background::{ALL, Background, Category, Tone, VEIL, find};

const MOST_POINTS: f32 = 8_192.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum BackgroundKind {
    Animated,
    Still,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PixelOrder {
    Bgra,
    Rgba,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct BackgroundStar {
    pub across: f32,
    pub down: f32,
    pub size: f32,
    pub glow: f32,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct NewTabBackground {
    pub id: String,
    pub name: String,
    pub kind: BackgroundKind,
    pub dark: bool,
    pub theme: Vec<String>,
    pub stars: Vec<BackgroundStar>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct BackgroundFrame {
    pub width: f32,
    pub height: f32,
    pub scale: f32,
    pub seconds: f64,
    pub longest_side: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct BackgroundGlaze {
    pub dark: bool,
    pub panel: String,
    pub ground: Vec<String>,
    pub shade_below: f32,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct BackgroundPixels {
    pub width: u32,
    pub height: u32,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct BackgroundSurfaces {
    pub panel: BackgroundPixels,
    pub ground: BackgroundPixels,
    pub shade: BackgroundPixels,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct BackgroundScene {
    pub picture: BackgroundPixels,
    pub surfaces: Option<BackgroundSurfaces>,
}

impl From<&Background> for NewTabBackground {
    fn from(background: &Background) -> Self {
        Self {
            id: background.id.to_owned(),
            name: background.name.to_owned(),
            kind: match background.category {
                Category::Animated => BackgroundKind::Animated,
                Category::Still => BackgroundKind::Still,
            },
            dark: background.chrome.dark(),
            theme: background
                .theme
                .iter()
                .map(|color| color.to_hex_rgb())
                .collect(),
            stars: background
                .stars()
                .map(|star| BackgroundStar {
                    across: star.across,
                    down: star.down,
                    size: star.size,
                    glow: star.glow,
                })
                .collect(),
        }
    }
}

fn pixels(
    (width, height): (usize, usize),
    mut bytes: Vec<u8>,
    order: PixelOrder,
) -> BackgroundPixels {
    for pixel in bytes.as_chunks_mut::<4>().0 {
        let [blue, green, red, alpha] = *pixel;
        let covered = |channel: u8| {
            u8::try_from((u16::from(channel) * u16::from(alpha) + 127) / 255).unwrap_or(u8::MAX)
        };
        let [blue, green, red] = [blue, green, red].map(covered);
        *pixel = match order {
            PixelOrder::Bgra => [blue, green, red, alpha],
            PixelOrder::Rgba => [red, green, blue, alpha],
        };
    }
    BackgroundPixels {
        width: u32::try_from(width).unwrap_or_default(),
        height: u32::try_from(height).unwrap_or_default(),
        bytes,
    }
}

fn surfaces(
    background: &Background,
    frame: &BackgroundFrame,
    glaze: &BackgroundGlaze,
    order: PixelOrder,
) -> Option<BackgroundSurfaces> {
    let panel = RgbaColor::parse_hex_rgb(&glaze.panel)?;
    let top = RgbaColor::parse_hex_rgb(glaze.ground.first()?)?;
    let bottom = RgbaColor::parse_hex_rgb(glaze.ground.last()?)?;
    let tone = Tone::of(glaze.dark);
    let veil = background.veil(frame.width / frame.height, frame.seconds);
    let shade = veil
        .cover(background.chrome)
        .shade(glaze.shade_below, [frame.width, frame.height]);
    Some(BackgroundSurfaces {
        panel: pixels(VEIL, veil.frost(tone, panel), order),
        ground: pixels(VEIL, veil.ground(tone, [top, bottom]), order),
        shade: pixels(VEIL, shade, order),
    })
}

fn fits(frame: &BackgroundFrame) -> bool {
    let side = |points: f32| (1.0..=MOST_POINTS).contains(&points);
    side(frame.width)
        && side(frame.height)
        && (0.5..=8.0).contains(&frame.scale)
        && frame.seconds.is_finite()
}

#[uniffi::export]
#[must_use]
pub fn new_tab_backgrounds() -> Vec<NewTabBackground> {
    ALL.iter().map(NewTabBackground::from).collect()
}

#[uniffi::export]
#[must_use]
pub fn background_scene(
    id: String,
    frame: BackgroundFrame,
    glaze: Option<BackgroundGlaze>,
    order: PixelOrder,
) -> Option<BackgroundScene> {
    let background = find(&id).filter(|_| fits(&frame))?;
    let whole = background.raster(frame.width, frame.height, frame.scale);
    let raster = frame
        .longest_side
        .and_then(|side| usize::try_from(side).ok())
        .map_or(whole, |side| whole.within(side));
    Some(BackgroundScene {
        picture: pixels(
            raster.size(),
            background.render(raster, frame.seconds),
            order,
        ),
        surfaces: glaze.and_then(|glaze| surfaces(background, &frame, &glaze, order)),
    })
}

#[uniffi::export]
#[must_use]
pub fn background_for_space(choices: Option<String>, space: Option<String>) -> Option<String> {
    chosen_background(choices.as_deref()?, space.as_deref())
        .map(|background| background.id.to_owned())
}

#[uniffi::export]
#[must_use]
pub fn with_background_for_space(
    choices: Option<String>,
    space: Option<String>,
    background: Option<String>,
) -> Option<String> {
    with_background(
        choices.as_deref().unwrap_or("{}"),
        space.as_deref(),
        background.as_deref(),
    )
}

#[uniffi::export]
#[must_use]
pub fn background_theme(id: String, theme: Option<String>, swatch: String) -> Option<String> {
    let swatch = RgbaColor::parse_hex_rgb(&swatch)?;
    theme_for_background(find(&id)?, theme.as_deref(), swatch)
        .map(|theme| theme.to_value().to_string())
}

#[uniffi::export]
#[must_use]
pub fn background_preset(id: String, shown: Vec<String>) -> Option<String> {
    let background = find(&id)?;
    let shown: Vec<RgbaColor> = shown
        .iter()
        .filter_map(|hex| RgbaColor::parse_hex_rgb(hex))
        .collect();
    (!shown.is_empty() && background.clashes_with(&shown))
        .then(|| background.nearest_preset().key().to_owned())
}

#[cfg(test)]
#[path = "backgrounds_tests.rs"]
mod tests;
