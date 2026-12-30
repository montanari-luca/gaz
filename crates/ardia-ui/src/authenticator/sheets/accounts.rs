use gpui::{AnyElement, Context, IntoElement, ParentElement};

use super::AuthenticatorSheets;
use crate::look::Palette;
use crate::primitives::controls::{ButtonKind, PushButton};
use crate::primitives::sheets::dialog_actions;
use crate::primitives::tokens::SheetSize;

impl AuthenticatorSheets {
    pub(super) fn add_sheet(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        self.form(
            "Add Account",
            "Type the setup key from the site’s two-factor page. It’s often under “Can’t scan the code?”.",
            "Add",
            ButtonKind::Primary,
            p,
            cx,
        )
    }

    pub(super) fn edit_sheet(&self, id: &str, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let id = id.to_owned();
        let remove = PushButton::new("authenticator-remove", "Remove…", p)
            .selector("authenticator-remove")
            .kind(ButtonKind::Destructive)
            .disabled(self.busy)
            .on_click(cx.listener(move |view, _, window, cx| view.remove(id.clone(), window, cx)));
        let buttons = [
            self.cancel("Cancel", p, cx),
            self.go("Save", ButtonKind::Primary, p, cx),
        ];
        self.dialog(
            "Edit Account",
            "Gaz offers this code on the websites you list here.",
            SheetSize::S,
            p,
            cx,
        )
        .child(self.typed_fields(p))
        .child(dialog_actions(
            Some(remove.into_any_element()),
            None,
            buttons,
            p,
        ))
        .into_any_element()
    }
}
