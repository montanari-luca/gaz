use std::cell::RefCell;
use std::sync::Arc;

use gpui::{
    BackdropAppearance, BackdropLayerSpec, Bounds, Corners, PaintVisualEffect, PathBuilder, Pixels,
    RenderImage, Rgba, VisualEffectBlending, VisualEffectLayers, Window, WindowId, fill, point, px,
};

use crate::window::backdrop::drop_next_frame;
use crate::window::backdrop_fallback::{
    FallbackBackdrop, GrainKey, centered_grain_tiles, grain_image, image_bounds, tile_corners_of,
};

const RASTER_SIDE: f32 = 128.0;
const IMAGES_PER_WINDOW: usize = 24;
const WINDOWS: usize = 12;

#[derive(PartialEq)]
enum Source {
    Colors(Box<FallbackBackdrop>),
    Grain(GrainKey),
}

struct Kept {
    window: WindowId,
    source: Source,
    image: Arc<RenderImage>,
}

thread_local! {
    static KEPT: RefCell<Vec<Kept>> = const { RefCell::new(Vec::new()) };
}

fn image_of(source: Source, window: &mut Window) -> Arc<RenderImage> {
    let id = window.window_handle().window_id();
    let (image, stale) = KEPT.with_borrow_mut(|kept| keep(kept, id, source));
    if let Some(stale) = stale {
        drop_next_frame([stale], window);
    }
    image
}

fn keep(
    kept: &mut Vec<Kept>,
    window: WindowId,
    source: Source,
) -> (Arc<RenderImage>, Option<Arc<RenderImage>>) {
    let known = kept
        .iter()
        .position(|known| known.window == window && known.source == source);
    if let Some(index) = known {
        let known = kept.remove(index);
        let image = Arc::clone(&known.image);
        kept.push(known);
        return (image, None);
    }
    let image = match &source {
        Source::Colors(colors) => colors.image([RASTER_SIDE; 2]),
        Source::Grain(key) => grain_image(*key),
    };
    kept.push(Kept {
        window,
        source,
        image: Arc::clone(&image),
    });
    let mut windows: Vec<WindowId> = Vec::new();
    for known in kept.iter().rev() {
        if !windows.contains(&known.window) {
            windows.push(known.window);
        }
    }
    windows.truncate(WINDOWS);
    kept.retain(|known| windows.contains(&known.window));
    let own = kept.iter().filter(|known| known.window == window).count();
    let stale = (own > IMAGES_PER_WINDOW)
        .then(|| kept.iter().position(|known| known.window == window))
        .flatten()
        .map(|oldest| kept.remove(oldest).image);
    (image, stale)
}

pub(crate) const PANEL_BLUR: f32 = 30.0;
pub(crate) const DARK_TINT_OVER_BLUR: f32 = 0.56;
pub(crate) const LIGHT_TINT_OVER_BLUR: f32 = 0.5;
const DARKEST_UNDER_LIGHT: f32 = 0.6;
const LIGHTEST_UNDER_DARK: f32 = 0.5;

fn legible(blur: gpui::Background, appearance: BackdropAppearance) -> gpui::Background {
    if appearance == BackdropAppearance::Light {
        blur.blur_luma_at_least(DARKEST_UNDER_LIGHT)
    } else {
        blur.blur_luma_at_most(LIGHTEST_UNDER_DARK)
    }
}

fn clear_for_blur(colors: &mut FallbackBackdrop) {
    let most = if colors.spec.appearance == BackdropAppearance::Light {
        LIGHT_TINT_OVER_BLUR
    } else {
        DARK_TINT_OVER_BLUR
    };
    let tint = &mut colors.spec.base_tint;
    tint.a = tint.a.min(most);
}

fn colors_of(effect: &PaintVisualEffect, layers: &VisualEffectLayers) -> FallbackBackdrop {
    let clear = Rgba::default();
    let grain = layers.grain;
    FallbackBackdrop {
        spec: BackdropLayerSpec {
            top: clear,
            mid: clear,
            bottom: clear,
            base_tint: layers.tint.unwrap_or(clear),
            grain_intensity: grain.map_or(0.0, |grain| grain.intensity),
            grain_texture: grain.map(|grain| grain.texture).unwrap_or_default(),
            appearance: effect.appearance,
            see_through: true,
            ..BackdropLayerSpec::default()
        },
        gradients: layers.gradients,
        active: true,
    }
}

pub fn paint(effect: &PaintVisualEffect, window: &mut Window) {
    let Some(layers) = effect.layers.as_deref() else {
        return;
    };
    let mut colors = colors_of(effect, layers);
    let blurred = effect.blending == VisualEffectBlending::WithinWindow
        && effect.triangle.is_none()
        && window.paint_panel_blur(effect.bounds, effect.corner_radii, px(PANEL_BLUR), |blur| {
            legible(blur, effect.appearance)
        });
    if blurred {
        clear_for_blur(&mut colors);
    }
    match effect.triangle {
        Some(corners) => paint_triangle(effect.bounds, corners, &colors, window),
        None => {
            paint_colors(effect.bounds, effect.corner_radii, &colors, window);
            paint_grain(effect.bounds, effect.corner_radii, &colors, window);
        }
    }
}

fn paint_colors(
    bounds: Bounds<Pixels>,
    corners: Corners<Pixels>,
    colors: &FallbackBackdrop,
    window: &mut Window,
) {
    if colors.gradients.is_empty() {
        window.paint_quad(fill(bounds, colors.spec.base_tint).corner_radii(corners));
        return;
    }
    let ungrained = FallbackBackdrop {
        spec: BackdropLayerSpec {
            grain_intensity: 0.0,
            ..colors.spec
        },
        ..*colors
    };
    let image = image_of(Source::Colors(Box::new(ungrained)), window);
    let painted = image_bounds(bounds, FallbackBackdrop::raster_size([RASTER_SIDE; 2]));
    if let Err(error) = window.paint_image(bounds, painted, corners, image, 0, false) {
        log::warn!("a panel's colors could not paint: {error:#}");
    }
}

fn paint_grain(
    bounds: Bounds<Pixels>,
    corners: Corners<Pixels>,
    colors: &FallbackBackdrop,
    window: &mut Window,
) {
    let Some(key) = colors.grain_key(window.scale_factor()) else {
        return;
    };
    let image = image_of(Source::Grain(key), window);
    window.with_opacity(Some(colors.grain_opacity()), false, |window| {
        for tile in centered_grain_tiles(bounds, key.texture.points()) {
            let corners = tile_corners_of(bounds, tile, corners);
            if let Err(error) =
                window.paint_image(bounds, tile, corners, Arc::clone(&image), 0, false)
            {
                log::warn!("a panel's grain could not paint: {error:#}");
                return;
            }
        }
    });
}

fn paint_triangle(
    bounds: Bounds<Pixels>,
    corners: [[f32; 2]; 3],
    colors: &FallbackBackdrop,
    window: &mut Window,
) {
    let [first, second, third] = corners.map(|[x, y]| {
        point(
            bounds.origin.x + bounds.size.width * x,
            bounds.origin.y + bounds.size.height * y,
        )
    });
    let mut path = PathBuilder::fill();
    path.move_to(first);
    path.line_to(second);
    path.line_to(third);
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, colors.color_at([0.5; 2], [1.0; 2]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{BackdropGradient, BackdropGradients, rgba};

    fn window(index: u64) -> WindowId {
        WindowId::from(index)
    }

    fn tinted(shade: usize) -> Source {
        Source::Colors(Box::new(FallbackBackdrop {
            spec: BackdropLayerSpec {
                base_tint: Rgba {
                    r: shade as f32 / 256.0,
                    ..Rgba::default()
                },
                ..BackdropLayerSpec::default()
            },
            gradients: BackdropGradients::default(),
            active: true,
        }))
    }

    #[test]
    fn a_window_keeps_its_latest_images_and_frees_the_one_it_used_longest_ago() {
        let mut kept = Vec::new();
        let (first, _) = keep(&mut kept, window(1), tinted(0));
        for shade in 1..IMAGES_PER_WINDOW {
            assert!(keep(&mut kept, window(1), tinted(shade)).1.is_none());
        }
        let (again, stale) = keep(&mut kept, window(1), tinted(0));
        assert!(Arc::ptr_eq(&first, &again) && stale.is_none());
        let (_, stale) = keep(&mut kept, window(1), tinted(IMAGES_PER_WINDOW));
        assert!(stale.is_some_and(|stale| !Arc::ptr_eq(&stale, &first)));
        assert_eq!(kept.len(), IMAGES_PER_WINDOW);
        assert!(kept.iter().all(|known| known.source != tinted(1)));
    }

    #[test]
    fn only_the_windows_used_last_keep_images() {
        let mut kept = Vec::new();
        for index in 0..WINDOWS as u64 * 3 {
            assert!(keep(&mut kept, window(index), tinted(0)).1.is_none());
            assert!(kept.len() <= WINDOWS);
        }
        assert_eq!(kept.first().unwrap().window, window(WINDOWS as u64 * 2));
    }

    #[test]
    fn colors_stay_see_through_and_stack_like_the_native_layers() {
        let layers = VisualEffectLayers {
            tint: Some(rgba(0x00000080)),
            gradients: BackdropGradients {
                base: Some(BackdropGradient::even(
                    &[rgba(0xff0000ff), rgba(0xff0000ff)],
                    [0.5, 1.0],
                    [0.5, 0.0],
                )),
                overlay: None,
                opacity: 0.5,
            },
            grain: None,
            display_p3: false,
        };
        let effect = PaintVisualEffect {
            appearance: BackdropAppearance::Dark,
            ..PaintVisualEffect::default()
        };
        let shown = colors_of(&effect, &layers).color_at([0.5; 2], [1.0; 2]);
        assert!((shown.a - 0.75).abs() < 0.01, "{shown:?}");
        assert!((shown.r - 0.5 / 0.75).abs() < 0.01, "{shown:?}");
        let tint = VisualEffectLayers {
            gradients: BackdropGradients::default(),
            ..layers
        };
        let shown = colors_of(&effect, &tint).color_at([0.5; 2], [1.0; 2]);
        assert!((shown.a - 0.5).abs() < 0.01, "{shown:?}");
    }
}
