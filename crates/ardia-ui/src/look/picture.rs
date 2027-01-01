use ardia_state::BrowserState;
use ardia_state::settings::Settings;
use ardia_theme::Theme;
use ardia_theme::new_tab_background::Background;
use ardia_theme::profile_theme::Glow;

use super::Look;
use crate::ntp::background;

const GLOW_RADIUS_OVER_PICTURE: f32 = 6.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Backdrop {
    #[default]
    Plain,
    Panes,
    Window(&'static Background),
}

impl Backdrop {
    pub(super) fn of(state: &BrowserState, window: &str) -> Backdrop {
        match background::spread(state, window) {
            Some(picture) => Backdrop::Window(picture),
            None if background::shows_through(state, window) => Backdrop::Panes,
            None => Backdrop::Plain,
        }
    }

    pub(super) fn shows(self) -> bool {
        self != Backdrop::Plain
    }
}

impl Look {
    pub fn picture(&self) -> Option<&'static Background> {
        match self.key.backdrop {
            Backdrop::Window(picture) => Some(picture),
            Backdrop::Plain | Backdrop::Panes => None,
        }
    }

    pub(super) fn sidebar_theme(&self) -> Theme {
        match self.picture() {
            Some(picture) => self
                .theme
                .over_picture(picture.chrome.dark(), picture.grounds()),
            None => self.theme.sidebar_ink(),
        }
    }

    pub(super) fn paint_over_picture(&mut self) {
        if self.picture().is_some() {
            self.glass = false;
            self.p.glass = false;
        }
    }

    pub fn selected_tab_glow(&self, settings: &Settings) -> Glow {
        let mut glow = self
            .theme
            .selected_tab_glow(settings.selected_tab_glow.glow());
        if self.picture().is_some() {
            glow.radius = glow.radius.min(GLOW_RADIUS_OVER_PICTURE);
        }
        glow
    }
}
