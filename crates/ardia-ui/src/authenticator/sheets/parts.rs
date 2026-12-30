use gpui::{AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, div};

use super::fields::Field;
use super::{AuthenticatorSheets, Sheet};
use crate::authenticator::problem_text;
use crate::look::Palette;
use crate::primitives::controls::{ButtonKind, PushButton, text_field};
use crate::primitives::sheets::{Dialog, dialog_actions, dialog_title, sheet_label, sheet_message};
use crate::primitives::text_input::multiline_text_field;
use crate::primitives::tokens::typography::TextRole;
use crate::primitives::tokens::{SheetSize, space};
use crate::scale::px;

pub fn body_text(words: impl Into<SharedString>, p: &Palette) -> gpui::Div {
    TextRole::Supporting
        .apply(div())
        .text_color(p.text_secondary)
        .child(crate::i18n::shared(words.into()))
}

pub fn gap_above(content: impl IntoElement) -> gpui::Div {
    div().mt(px(space::XL)).child(content)
}

impl AuthenticatorSheets {
    pub(super) fn dialog(
        &self,
        title: impl Into<SharedString>,
        subtitle: impl Into<SharedString>,
        size: SheetSize,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> Dialog {
        let view = cx.entity().downgrade();
        let submit = view.clone();
        let subtitle: SharedString = subtitle.into();
        Dialog::sheet("authenticator-sheet", size, p)
            .selector("authenticator-sheet")
            .backdrop_closes(!matches!(self.sheet, Some(Sheet::RecoveryKey { .. })))
            .on_dismiss(move |_, cx| {
                let _ = view.update(cx, |view, cx| view.dismiss(cx));
            })
            .on_submit(move |window, cx| {
                let _ = submit.update(cx, |view, cx| view.submit(window, cx));
            })
            .child(dialog_title(
                title,
                (!subtitle.is_empty()).then_some(subtitle),
                None,
                p,
            ))
    }

    pub(super) fn typed_fields(&self, p: &Palette) -> gpui::Div {
        let sheet = self.sheet.as_ref();
        let wrong = self.problem.is_some();
        let fields = sheet.map(Sheet::fields).unwrap_or_default();
        div()
            .flex()
            .flex_col()
            .children(fields.iter().map(|field| {
                let input = self.fields.get(*field);
                div()
                    .child(sheet_label(p).child(crate::i18n::t(self.label_of(*field))))
                    .child(match field {
                        Field::Paste => multiline_text_field(input, p, wrong),
                        _ => text_field(input, p, wrong && self.blames(*field)),
                    })
            }))
            .children(self.problem_line(p))
    }

    fn label_of(&self, field: Field) -> &'static str {
        match (self.sheet.as_ref(), field) {
            (Some(Sheet::Create), Field::Password) => "Password",
            (Some(Sheet::Create), Field::Again) => "Password again",
            (Some(Sheet::ChangePassword), Field::Current) => "Current password",
            (Some(Sheet::Export(_)), Field::Password) => "Backup password",
            (Some(Sheet::Export(_)), Field::Again) => "Backup password again",
            _ => field.label(),
        }
    }

    fn blames(&self, field: Field) -> bool {
        use crate::authenticator::AuthenticatorProblem as Problem;
        match self.problem {
            Some(Problem::WrongPassword | Problem::TooManyTries { .. }) => {
                matches!(field, Field::Current | Field::Backup)
            }
            Some(Problem::WrongRecoveryKey) => field == Field::RecoveryKey,
            Some(Problem::WeakPassword | Problem::PasswordsDiffer) => {
                matches!(field, Field::Password | Field::Again)
            }
            Some(Problem::BadKey) => field == Field::Key,
            Some(Problem::BadSite) => field == Field::Site,
            _ => false,
        }
    }

    pub(super) fn problem_line(&self, p: &Palette) -> Option<AnyElement> {
        let words = problem_text(self.problem.as_ref()?);
        (!words.is_empty()).then(|| {
            sheet_message(p.destructive, "authenticator-problem", words).into_any_element()
        })
    }

    pub(super) fn cancel(
        &self,
        label: &'static str,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        PushButton::new("authenticator-cancel", label, p)
            .selector("authenticator-cancel")
            .on_click(cx.listener(|view, _, _, cx| view.close(cx)))
            .into_any_element()
    }

    pub(super) fn go(
        &self,
        label: impl Into<SharedString>,
        kind: ButtonKind,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ready = self
            .sheet
            .as_ref()
            .is_some_and(|sheet| self.ready_to_submit(sheet, cx));
        PushButton::new("authenticator-go", label, p)
            .selector("authenticator-go")
            .kind(kind)
            .loading(self.busy)
            .disabled(!ready)
            .on_click(cx.listener(|view, _, window, cx| view.submit(window, cx)))
            .into_any_element()
    }

    pub(super) fn form(
        &self,
        title: &'static str,
        subtitle: &'static str,
        action: &'static str,
        kind: ButtonKind,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let buttons = [self.cancel("Cancel", p, cx), self.go(action, kind, p, cx)];
        self.dialog(title, subtitle, SheetSize::S, p, cx)
            .child(self.typed_fields(p))
            .child(dialog_actions(None, None, buttons, p))
            .into_any_element()
    }
}
