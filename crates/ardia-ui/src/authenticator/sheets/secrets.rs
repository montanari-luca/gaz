use gpui::{AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Styled, div};

use super::parts::gap_above;
use super::{AuthenticatorSheets, Sheet, SheetKind};
use crate::authenticator::{AuthenticatorCall, Secret};
use crate::look::Palette;
use crate::primitives::controls::{ButtonKind, Checkbox, Notice, NoticeTone, PushButton};
use crate::primitives::list::group_well;
use crate::primitives::sheets::dialog_actions;
use crate::primitives::tokens::typography::TextRole;
use crate::primitives::tokens::{SheetSize, space};
use crate::scale::px;

impl AuthenticatorSheets {
    fn is_synced(&self) -> bool {
        let sync = self.host.sync_status();
        sync.enabled && sync.data_types.get("authenticator") == Some(&true)
    }

    pub(super) fn unlock_sheet(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let device = self.view().device_opens().map(|name| {
            PushButton::new(
                "authenticator-device",
                crate::i18n::tf("Use {name}", &[("name", name)]),
                p,
            )
            .selector("authenticator-device")
            .disabled(self.busy)
            .on_click(cx.listener(|view, _, window, cx| view.unlock_with_device(window, cx)))
            .into_any_element()
        });
        let forgot = PushButton::new("authenticator-forgot", "Forgot password?", p)
            .selector("authenticator-forgot")
            .kind(ButtonKind::Link)
            .on_click(cx.listener(|view, _, window, cx| view.show(Sheet::Recover, window, cx)));
        let buttons = device
            .into_iter()
            .chain([
                self.cancel("Cancel", p, cx),
                self.go("Unlock", ButtonKind::Primary, p, cx),
            ])
            .collect::<Vec<_>>();
        self.dialog("Unlock Authenticator", "", SheetSize::S, p, cx)
            .child(self.typed_fields(p))
            .child(dialog_actions(
                Some(forgot.into_any_element()),
                None,
                buttons,
                p,
            ))
            .into_any_element()
    }

    pub(super) fn create_sheet(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        self.form(
            "Set Up Authenticator",
            "Choose a password for your two-factor codes. Gaz encrypts them with it, and nobody else can open them, not even Gaz.",
            "Continue",
            ButtonKind::Primary,
            p,
            cx,
        )
    }

    pub(super) fn recover_sheet(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let start_over = PushButton::new("authenticator-start-over", "No recovery key?", p)
            .selector("authenticator-start-over")
            .kind(ButtonKind::Link)
            .on_click(cx.listener(|view, _, window, cx| {
                view.show(Sheet::of(SheetKind::StartOver), window, cx)
            }));
        let buttons = [
            self.cancel("Cancel", p, cx),
            self.go("Set Password", ButtonKind::Primary, p, cx),
        ];
        self.dialog(
            "Set a New Password",
            "Type the recovery key you saved when you set up the authenticator.",
            SheetSize::S,
            p,
            cx,
        )
        .child(self.typed_fields(p))
        .child(dialog_actions(
            Some(start_over.into_any_element()),
            None,
            buttons,
            p,
        ))
        .into_any_element()
    }

    pub(super) fn change_password_sheet(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        self.form(
            "Change Password",
            "Your recovery key stays the same.",
            "Change",
            ButtonKind::Primary,
            p,
            cx,
        )
    }

    pub(super) fn new_recovery_key_sheet(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        self.form(
            "New Recovery Key",
            "Your old recovery key stops working.",
            "Make New Key",
            ButtonKind::Primary,
            p,
            cx,
        )
    }

    pub(super) fn combine_sheet(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let its_password_stays = self
            .view()
            .other
            .is_some_and(|other| other.its_password_stays);
        self.form(
            "Combine Codes",
            match its_password_stays {
                true => {
                    "Afterward, that password and its recovery key open the codes on all your devices. The ones you use here stop working."
                }
                false => {
                    "Afterward, the password and recovery key you use here open the codes on all your devices."
                }
            },
            "Combine",
            ButtonKind::Primary,
            p,
            cx,
        )
    }

    pub(super) fn erase_sheet(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        self.form(
            "Delete All Codes?",
            match self.is_synced() {
                true => {
                    "This deletes every code, the password and the recovery key from this computer and stops syncing codes here. Your other devices keep theirs. It can’t be undone."
                }
                false => {
                    "This deletes every code, the password and the recovery key from this computer. Sites will still ask for codes, so move them to another app first. It can’t be undone."
                }
            },
            "Delete Everything",
            ButtonKind::Destructive,
            p,
            cx,
        )
    }

    pub(super) fn start_over_sheet(
        &self,
        understood: bool,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = cx.entity().downgrade();
        let check = Checkbox::new(
            "authenticator-understood",
            understood,
            "I understand my saved codes are gone for good",
            p,
        )
        .on_toggle(move |on, _, cx| {
            let _ = view.update(cx, |view, cx| {
                view.sheet = Some(Sheet::StartOver { understood: on });
                cx.notify();
            });
        });
        let buttons = [
            self.cancel("Cancel", p, cx),
            self.go("Delete and Start Over", ButtonKind::Destructive, p, cx),
        ];
        self.dialog(
            "Start Over?",
            match self.is_synced() {
                true => {
                    "Without the password or the recovery key, nobody can open your codes. You can delete them from this computer and set up a new authenticator. Codes stop syncing here, and your other devices keep theirs."
                }
                false => {
                    "Without the password or the recovery key, nobody can open your codes. You can delete them and set up a new authenticator."
                }
            },
            SheetSize::S,
            p,
            cx,
        )
        .child(gap_above(check))
        .children(self.problem_line(p))
        .child(dialog_actions(None, None, buttons, p))
        .into_any_element()
    }

    pub(super) fn recovery_key_sheet(
        &self,
        key: &Secret,
        kept: bool,
        first: bool,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let copied = key.clone();
        let copy = PushButton::new("authenticator-copy-key", "Copy", p)
            .selector("authenticator-copy-key")
            .on_click(cx.listener(move |view, _, _, _| {
                view.host.copy_authenticator_secret(copied.clone())
            }));
        let saved = key.clone();
        let save = PushButton::new("authenticator-save-key", "Save…", p)
            .selector("authenticator-save-key")
            .disabled(self.busy)
            .on_click(cx.listener(move |view, _, window, cx| {
                let call = AuthenticatorCall::SaveRecoveryKey(saved.clone());
                view.ask(call, window, cx, |_, _, _, _| {});
            }));
        let view = cx.entity().downgrade();
        let check = Checkbox::new("authenticator-kept", kept, "I saved it somewhere safe", p)
            .on_toggle(move |on, _, cx| {
                let _ = view.update(cx, |view, cx| {
                    if let Some(Sheet::RecoveryKey { kept, .. }) = &mut view.sheet {
                        *kept = on;
                    }
                    cx.notify();
                });
            });
        let action = match first {
            true => "Continue",
            false => "Done",
        };
        let buttons = [self.go(action, ButtonKind::Primary, p, cx)];
        self.dialog(
            "Save Your Recovery Key",
            "If you forget your password, this key is the only way back to your codes. Gaz can’t show it again.",
            SheetSize::M,
            p,
            cx,
        )
        .child(gap_above(
            group_well(p)
                .debug_selector(|| "authenticator-recovery-key".into())
                .p(px(space::L))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    TextRole::BodyStrong
                        .apply(div())
                        .font_family(crate::look::mono_font())
                        .text_center()
                        .text_color(p.text)
                        .child(key.expose().to_owned()),
                ),
        ))
        .child(div().mt(px(space::M)).flex().gap(px(space::M)).child(copy).child(save))
        .child(gap_above(div().flex().child(
            div()
                .debug_selector(|| "authenticator-kept".into())
                .child(check),
        )))
        .children(self.problem_line(p))
        .child(dialog_actions(None, None, buttons, p))
        .into_any_element()
    }

    pub(super) fn trouble_sheet(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let buttons = [self.cancel("OK", p, cx)];
        self.dialog("Gaz Couldn’t Change That", "", SheetSize::S, p, cx)
            .children(self.problem_line(p))
            .child(dialog_actions(None, None, buttons, p))
            .into_any_element()
    }

    pub(super) fn device_sheet(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let name = self.view().device.map_or("", |device| device.name);
        let later = PushButton::new("authenticator-later", "Not Now", p)
            .selector("authenticator-later")
            .on_click(cx.listener(|view, _, window, cx| view.show(Sheet::Ready, window, cx)));
        let buttons = [
            later.into_any_element(),
            self.go("Turn On", ButtonKind::Primary, p, cx),
        ];
        self.dialog(
            crate::i18n::tf("Unlock with {name}?", &[("name", name)]),
            crate::i18n::tf(
                "Use {name} instead of typing your password. Your password still works.",
                &[("name", name)],
            ),
            SheetSize::S,
            p,
            cx,
        )
        .children(self.problem_line(p))
        .child(dialog_actions(None, None, buttons, p))
        .into_any_element()
    }

    pub(super) fn ready_sheet(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let add = PushButton::new("authenticator-ready-add", "Add by Key…", p)
            .selector("authenticator-ready-add")
            .on_click(cx.listener(|view, _, window, cx| view.show(Sheet::Add, window, cx)));
        let import = PushButton::new("authenticator-ready-import", "Import…", p)
            .selector("authenticator-ready-import")
            .kind(ButtonKind::Primary)
            .on_click(cx.listener(|view, _, window, cx| view.show(Sheet::Import, window, cx)));
        let done = PushButton::new("authenticator-ready-done", "Done", p)
            .selector("authenticator-ready-done")
            .on_click(cx.listener(|view, _, _, cx| view.close(cx)));
        self.dialog(
            "Your Authenticator Is Ready",
            "Bring your codes from another app, or add an account with the key its site gives you.",
            SheetSize::S,
            p,
            cx,
        )
        .child(gap_above(Notice::new(
            "authenticator-ready-where",
            NoticeTone::Info,
            "When a site shows a QR code, open the site panel, choose Authenticator, then Add.",
            p,
        )))
        .child(dialog_actions(
            None,
            None,
            [
                done.into_any_element(),
                add.into_any_element(),
                import.into_any_element(),
            ],
            p,
        ))
        .into_any_element()
    }
}
