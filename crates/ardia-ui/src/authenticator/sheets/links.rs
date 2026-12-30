use gpui::{Context, Window};

use super::{AuthenticatorSheets, Sheet};
use crate::authenticator::{AuthenticatorCall, Phase, Secret};

impl AuthenticatorSheets {
    pub(super) fn open_link(&mut self, link: Secret, window: &mut Window, cx: &mut Context<Self>) {
        self.host.authenticator_opened();
        self.link = Some(match self.link.take() {
            Some(waiting) => Secret::new(format!("{}\n{}", waiting.expose(), link.expose())),
            None => link,
        });
        if !self.is_opening() {
            self.go_on_with_link(window, cx);
        }
    }

    pub fn is_opening(&self) -> bool {
        matches!(
            self.sheet,
            Some(
                Sheet::Unlock { .. }
                    | Sheet::Create
                    | Sheet::RecoveryKey { .. }
                    | Sheet::DeviceOffer
                    | Sheet::Recover
                    | Sheet::StartOver { .. }
            )
        )
    }

    pub(super) fn go_on_with_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.view().phase {
            Phase::Open => self.read_link(window, cx),
            Phase::Locked => self.show(Sheet::Unlock { then: None }, window, cx),
            Phase::Missing => self.show(Sheet::Create, window, cx),
            Phase::Loading => {}
            Phase::Damaged | Phase::TooNew => self.link = None,
        }
    }

    pub(super) fn read_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(link) = self.link.take() else {
            return;
        };
        self.turn += 1;
        self.busy = false;
        self.ask_or(
            AuthenticatorCall::ReadText(link),
            window,
            cx,
            Self::take_in,
            |view, window, cx| view.show(Sheet::Paste, window, cx),
        );
    }
}
