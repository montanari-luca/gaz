use std::rc::Rc;

use state::BrowserState;
use theme::Theme;
use theme::new_tab_background::{Background, Tone};

use super::{Look, see_through};
use crate::ntp::background;
use crate::primitives::theme_bridge::{hsla, theme_color};
use crate::primitives::tokens::typography::PanelText;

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
        let own = self.theme.sidebar_ink();
        match self.picture() {
            Some(picture) => {
                let dark = own.dark();
                let grounds = picture.frosted_grounds(Tone::of(dark), self.theme.window_tint);
                own.over_picture(dark, grounds)
            }
            None => own,
        }
    }

    pub(super) fn beside(&mut self, sidebar: Option<Look>) {
        if let Some(mut tinted) = sidebar {
            see_through::share_floating_surfaces(&mut tinted.p, &self.p);
            tinted.p.panel_text = PanelText::resolve(
                &tinted.theme.roles,
                tinted.theme.high_contrast_text,
                self.p.theme_panel,
                hsla(self.treatment.content_fill),
            );
            tinted.paint_over_picture();
            tinted.surface = Some(Rc::new(self.clone()));
            self.ink = Some(Rc::new(tinted));
        }
    }

    pub(super) fn toolbar_over_picture(&self, state: &BrowserState) -> Option<Rc<Look>> {
        let picture = self.picture()?;
        let theme = self
            .theme
            .over_picture(picture.chrome.dark(), picture.grounds());
        let mut look = Look::painted(state, self.key.clone(), theme);
        look.paint_over_picture();
        look.ink = self.ink.clone();
        look.surface = Some(Rc::new(self.clone()));
        Some(Rc::new(look))
    }

    pub fn on_picture(&self) -> &Look {
        self.on_picture.as_deref().unwrap_or(self)
    }

    pub(super) fn strengthen_inks(&mut self) {
        see_through::strengthen_quiet_inks(&mut self.p);
        if self.key.backdrop.shows() {
            let tone = Tone::of(self.dark);
            let quiet = theme_color(self.p.text_secondary);
            self.p.bar_link = hsla(tone.legible_on_frost(theme_color(self.p.bar_link)));
            for fill in [&mut self.p.row_selected, &mut self.p.command_hover] {
                *fill = hsla(tone.calm_on_frost(theme_color(*fill), quiet));
            }
        }
    }

    pub(super) fn paint_over_picture(&mut self) {
        if self.picture().is_some() {
            self.glass = false;
            self.p.glass = false;
        }
    }
}
