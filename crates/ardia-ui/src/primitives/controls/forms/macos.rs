use gpui::{AnyElement, App, BackdropAppearance, IntoElement, Window};
use gpui_macos::{GlassSwitch, SwitchState};

use super::{Toggle, ToggleLook};
use crate::look::Palette;

fn glass_switch(look: ToggleLook) -> GlassSwitch {
    match look {
        ToggleLook::Form => GlassSwitch::Small,
        ToggleLook::NativeForm | ToggleLook::Panel => GlassSwitch::Mini,
    }
}

pub(super) fn dimensions(look: ToggleLook, glass: bool) -> (f32, f32) {
    if glass {
        return glass_switch(look).dimensions();
    }
    let metrics = look.metrics();
    (metrics.width, metrics.height)
}

fn switch_backing(look: ToggleLook, p: &Palette) -> gpui::Hsla {
    let (off, _, _) = look.colors(p);
    p.panel.blend(off)
}

pub(super) fn native_switch(
    toggle: &Toggle,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    if !toggle.p.glass {
        return None;
    }
    let handler = toggle.on_toggle.clone()?;
    let spec = SwitchState {
        id: toggle.id.clone(),
        backing: switch_backing(toggle.look, &toggle.p).into(),
        label: toggle.label.clone().map(crate::i18n::shared),
        on: toggle.on,
        enabled: !toggle.disabled,
        asks_first: toggle.asks_first,
        appearance: if toggle.p.dark {
            BackdropAppearance::Dark
        } else {
            BackdropAppearance::Light
        },
    };
    glass_switch(toggle.look)
        .element(spec, handler, window, cx)
        .map(IntoElement::into_any_element)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_switch_that_is_off_stands_out_from_the_card_under_it() {
        for appearance in [gpui::WindowAppearance::Dark, gpui::WindowAppearance::Light] {
            let state = ardia_state::BrowserState::default();
            let p = crate::look::Look::new(&state, "missing", appearance).p;
            for look in [ToggleLook::Form, ToggleLook::NativeForm, ToggleLook::Panel] {
                let backing = switch_backing(look, &p);
                assert_eq!(backing.a, 1., "{look:?}: the page never shows in the track");
                let apart = (backing.l - p.panel.l).abs();
                assert!(apart >= 0.05, "{look:?} {appearance:?}: {apart}");
            }
        }
    }
}
