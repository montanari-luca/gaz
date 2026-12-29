use gpui::Window;

use super::SettingsWindowView;
use crate::sidebar::motion_clock;

impl SettingsWindowView {
    pub(super) fn aim_backdrop(&mut self, window: &Window) {
        let active = crate::window::looks_active(window);
        let now = motion_clock::now();
        if !self.look.shows_glass_window() {
            self.backdrop.aim_gradients(Default::default());
            self.backdrop
                .aim(sidebar_material(self.look.backdrop(active)), false, now);
            return;
        }
        let viewport = window.viewport_size();
        let size = [f32::from(viewport.width), f32::from(viewport.height)];
        self.backdrop
            .aim_gradients(self.look.backdrop_gradients(size));
        self.backdrop.aim(
            self.look
                .backdrop_in(active, size, size.map(|side| side / 2.0)),
            false,
            now,
        );
    }
}

fn sidebar_material(spec: gpui::BackdropLayerSpec) -> gpui::BackdropLayerSpec {
    let clear: gpui::Rgba = gpui::transparent_black().into();
    gpui::BackdropLayerSpec {
        top: clear,
        mid: clear,
        bottom: clear,
        base_tint: clear,
        grain_intensity: 0.0,
        see_through: false,
        ..spec
    }
}
