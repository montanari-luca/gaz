use ardia_theme::tokens::space;
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div};

use super::OnboardingWindowView;
use super::parts;
use super::screens::section_layout;
use crate::scale::px;

impl OnboardingWindowView {
    fn offers_pdfs(&self) -> bool {
        self.system().pdfs == Some(false)
    }

    pub(super) fn takes_pdfs(&self) -> bool {
        let extras = &self.flow.extras;
        self.offers_pdfs()
            && extras
                .pdfs
                .unwrap_or_else(|| extras.set_default.unwrap_or(true))
    }

    pub(super) fn default_section(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let ink = self.ink();
        let system = self.system();
        let redo = self.flow.redo;
        let extras = self.flow.extras.clone();
        let set_default = extras.set_default.unwrap_or(true);
        let trial = !redo && extras.trial.unwrap_or(false);
        let dock = extras.dock.unwrap_or(true);
        let login = extras.login.unwrap_or(system.login_enabled);
        let default_on = system.is_default || set_default;
        let toggle_default = self.listen(cx, move |this, _, cx| {
            if default_on {
                this.flow.extras.set_default = Some(false);
                this.flow.extras.trial = Some(!redo);
            } else {
                this.flow.extras.set_default = Some(true);
            }
            cx.notify();
        });
        let mut body = vec![parts::option_check(
            "onboarding-default",
            Some(parts::card_symbol("globe", &ink)),
            if system.is_default {
                "Gaz is your default browser"
            } else {
                "Set Gaz as default browser"
            },
            default_on,
            system.is_default,
            &ink,
            toggle_default,
        )];
        if !default_on && !redo {
            let click = self.listen(cx, move |this, _, cx| {
                this.flow.extras.trial = Some(!trial);
                cx.notify();
            });
            body.push(parts::option_check(
                "onboarding-trial",
                Some(parts::card_symbol("calendar", &ink)),
                "Try Gaz as default for seven days",
                trial,
                false,
                &ink,
                click,
            ));
        }
        if self.offers_pdfs() {
            let pdfs = self.takes_pdfs();
            let click = self.listen(cx, move |this, _, cx| {
                this.flow.extras.pdfs = Some(!pdfs);
                cx.notify();
            });
            body.push(parts::option_check(
                "onboarding-pdfs",
                Some(parts::card_symbol("doc.text", &ink)),
                "Open PDFs in Gaz",
                pdfs,
                false,
                &ink,
                click,
            ));
        }
        if system.dock_available && !system.in_dock {
            let click = self.listen(cx, move |this, _, cx| {
                this.flow.extras.dock = Some(!dock);
                cx.notify();
            });
            body.push(parts::option_check(
                "onboarding-dock",
                Some(parts::card_symbol("dock.rectangle", &ink)),
                "Add Gaz to Dock",
                dock,
                false,
                &ink,
                click,
            ));
        }
        let click = self.listen(cx, move |this, _, cx| {
            this.flow.extras.login = Some(!login);
            cx.notify();
        });
        body.push(parts::option_check(
            "onboarding-login",
            Some(parts::card_symbol("power", &ink)),
            "Open Gaz at login",
            login,
            false,
            &ink,
            click,
        ));
        let body = vec![
            div()
                .flex()
                .flex_col()
                .gap(px(space::M))
                .children(body)
                .into_any_element(),
        ];
        section_layout("Make Gaz your default?", None, body, &ink)
    }
}
