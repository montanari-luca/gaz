use gpui::{Context, Window};

use super::fields::Field;
use super::{AuthenticatorSheets, ExportTo, Sheet, SheetKind};
use crate::authenticator::{
    AuthenticatorAnswer as Answer, AuthenticatorCall as Call, AuthenticatorProblem as Problem,
    DeviceUnlockState, NewAccount, Preview, SHORTEST_PASSWORD, Secret,
};
use crate::host::Confirmation;

fn new_password(password: &Secret, again: &Secret) -> Result<(), Problem> {
    if password.expose().chars().count() < SHORTEST_PASSWORD {
        return Err(Problem::WeakPassword);
    }
    match password == again {
        true => Ok(()),
        false => Err(Problem::PasswordsDiffer),
    }
}

fn sites_in(text: &str) -> Vec<String> {
    text.split([',', ' ', '\n'])
        .map(str::trim)
        .filter(|site| !site.is_empty())
        .map(str::to_owned)
        .collect()
}

impl AuthenticatorSheets {
    pub(super) fn ready_to_submit(&self, sheet: &Sheet, cx: &gpui::App) -> bool {
        let filled = |field: Field| !self.fields.text(field, cx).is_empty();
        match sheet {
            Sheet::Add => filled(Field::Key),
            Sheet::Edit(_) => filled(Field::Issuer) || filled(Field::Name),
            Sheet::Preview { chosen, .. } => chosen.iter().any(|on| *on),
            Sheet::RecoveryKey { kept, .. } => *kept,
            Sheet::StartOver { understood } => *understood,
            sheet => sheet.fields().iter().all(|field| filled(*field)),
        }
    }

    fn typed_password(&mut self, cx: &mut Context<Self>) -> Option<Secret> {
        let password = self.fields.secret(Field::Password, cx);
        let again = self.fields.secret(Field::Again, cx);
        match new_password(&password, &again) {
            Ok(()) => Some(password),
            Err(problem) => {
                self.problem = Some(problem);
                cx.notify();
                None
            }
        }
    }

    pub(super) fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = self.sheet.clone() else {
            return;
        };
        if self.busy || !self.ready_to_submit(&sheet, cx) {
            return;
        }
        match sheet {
            Sheet::Unlock { then } => {
                let password = self.fields.secret(Field::Current, cx);
                self.ask(
                    Call::Unlock { password },
                    window,
                    cx,
                    move |view, _, window, cx| view.after_unlock(then, window, cx),
                );
            }
            Sheet::Create => {
                if let Some(password) = self.typed_password(cx) {
                    self.ask(
                        Call::Create { password },
                        window,
                        cx,
                        |view, answer, window, cx| view.show_key(answer, true, window, cx),
                    );
                }
            }
            Sheet::RecoveryKey { first: true, .. } => self.after_key(window, cx),
            Sheet::RecoveryKey { .. } | Sheet::Added { .. } | Sheet::Saved { .. } => self.close(cx),
            Sheet::DeviceOffer => self.turn_device_on(window, cx),
            Sheet::Recover => {
                let key = self.fields.secret(Field::RecoveryKey, cx);
                if let Some(password) = self.typed_password(cx) {
                    self.ask(
                        Call::Recover { key, password },
                        window,
                        cx,
                        |view, _, window, cx| view.after_unlock(None, window, cx),
                    );
                }
            }
            Sheet::Add => self.add(window, cx),
            Sheet::Edit(id) => {
                let call = Call::Edit {
                    id,
                    issuer: self.fields.text(Field::Issuer, cx),
                    name: self.fields.text(Field::Name, cx),
                    sites: sites_in(&self.fields.text(Field::Site, cx)),
                };
                self.ask(call, window, cx, |view, _, _, cx| view.close(cx));
            }
            Sheet::Import => self.choose_file(window, cx),
            Sheet::Paste => {
                let text = self.fields.secret(Field::Paste, cx);
                self.ask(Call::ReadText(text), window, cx, Self::take_in);
            }
            Sheet::BackupPassword => {
                let password = self.fields.secret(Field::Backup, cx);
                self.ask(Call::OpenBackup { password }, window, cx, Self::take_in);
            }
            Sheet::Preview { chosen, trash, .. } => {
                let chosen = chosen
                    .iter()
                    .enumerate()
                    .filter_map(|(at, on)| on.then_some(at))
                    .collect();
                self.ask(
                    Call::Import {
                        chosen,
                        trash_file: trash,
                    },
                    window,
                    cx,
                    Self::note_added,
                );
            }
            Sheet::Export(to) => self.export(to, window, cx),
            Sheet::ChangePassword => {
                let current = self.fields.secret(Field::Current, cx);
                if let Some(password) = self.typed_password(cx) {
                    self.ask(
                        Call::ChangePassword { current, password },
                        window,
                        cx,
                        |view, _, _, cx| view.close(cx),
                    );
                }
            }
            Sheet::NewRecoveryKey => {
                let password = self.fields.secret(Field::Current, cx);
                self.ask(
                    Call::NewRecoveryKey { password },
                    window,
                    cx,
                    |view, answer, window, cx| view.show_key(answer, false, window, cx),
                );
            }
            Sheet::Combine => {
                let password = self.fields.secret(Field::OtherDevice, cx);
                self.ask(Call::Combine { password }, window, cx, Self::note_added);
            }
            Sheet::Erase => {
                let password = self.fields.secret(Field::Current, cx);
                self.ask(Call::Erase { password }, window, cx, |view, _, _, cx| {
                    view.close(cx)
                });
            }
            Sheet::StartOver { .. } => {
                self.ask(Call::StartOver, window, cx, |view, _, window, cx| {
                    view.show(Sheet::Create, window, cx)
                });
            }
            Sheet::Ready | Sheet::Pictures { .. } | Sheet::Trouble => {}
        }
    }

    pub(super) fn after_unlock(
        &mut self,
        then: Option<SheetKind>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match then {
            _ if self.link.is_some() => self.read_link(window, cx),
            Some(kind) => self.show(Sheet::of(kind), window, cx),
            None => self.close(cx),
        }
    }

    pub(super) fn unlock_with_device(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Sheet::Unlock { then }) = self.sheet else {
            return;
        };
        self.ask(
            Call::UnlockWithDevice,
            window,
            cx,
            move |view, _, window, cx| view.after_unlock(then, window, cx),
        );
    }

    fn show_key(
        &mut self,
        answer: Answer,
        first: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Answer::RecoveryKey(key) = answer {
            let sheet = Sheet::RecoveryKey {
                key,
                kept: false,
                first,
            };
            self.show(sheet, window, cx);
        }
    }

    fn after_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let offered = self
            .view()
            .device
            .is_some_and(|device| device.state == DeviceUnlockState::Off);
        match offered {
            true => self.show(Sheet::DeviceOffer, window, cx),
            false => self.set_up(window, cx),
        }
    }

    pub(super) fn set_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.link.is_some() {
            true => self.read_link(window, cx),
            false => self.show(Sheet::Ready, window, cx),
        }
    }

    pub(super) fn turn_device_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask(Call::UseDevice(true), window, cx, |view, _, window, cx| {
            view.set_up(window, cx)
        });
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let account = NewAccount {
            issuer: self.fields.text(Field::Issuer, cx),
            name: self.fields.text(Field::Name, cx),
            key: self.fields.secret(Field::Key, cx),
            site: self.fields.text(Field::Site, cx),
        };
        self.ask(
            Call::Add(account),
            window,
            cx,
            |view, answer, window, cx| match answer {
                Answer::Added { already: 0, .. } => view.close(cx),
                answer => view.note_added(answer, window, cx),
            },
        );
    }

    pub(super) fn choose_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask(Call::ReadFile, window, cx, Self::take_in);
    }

    pub(super) fn take_in(&mut self, answer: Answer, window: &mut Window, cx: &mut Context<Self>) {
        match answer {
            Answer::BackupLocked => self.show(Sheet::BackupPassword, window, cx),
            Answer::Preview(preview) => self.show(previewed(preview), window, cx),
            _ => {}
        }
    }

    fn note_added(&mut self, answer: Answer, window: &mut Window, cx: &mut Context<Self>) {
        if let Answer::Added {
            ids,
            already,
            file_left,
        } = answer
        {
            let sheet = Sheet::Added {
                added: ids.len(),
                already,
                file_left,
            };
            self.show(sheet, window, cx);
        }
    }

    fn export(&mut self, to: ExportTo, window: &mut Window, cx: &mut Context<Self>) {
        let password = self.fields.secret(Field::Current, cx);
        let backup_password = match to {
            ExportTo::Backup => match self.typed_password(cx) {
                Some(password) => password,
                None => return,
            },
            _ => Secret::default(),
        };
        let call = match to.file() {
            Some(kind) => Call::Export {
                kind,
                password,
                backup_password,
            },
            None => Call::Pictures { password },
        };
        let readable = to != ExportTo::Backup;
        self.ask(call, window, cx, move |view, answer, window, cx| {
            let sheet = match answer {
                Answer::Saved(path) => Sheet::Saved { path, readable },
                Answer::Pictures { pictures, skipped } => Sheet::Pictures {
                    pictures,
                    skipped,
                    at: 0,
                },
                _ => return,
            };
            view.show(sheet, window, cx);
        });
    }

    pub(super) fn remove(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.view();
        let Some(entry) = view.entry(&id) else {
            return;
        };
        let question = Confirmation {
            title: crate::i18n::tf("Remove “{account}”?", &[("account", &entry.title)]),
            message: crate::i18n::t("Turn off two-factor sign-in on the site first, or you could be locked out of that account. This can’t be undone.").to_owned(),
            confirm: crate::i18n::t("Remove").to_owned(),
            destructive: true,
        };
        self.ask_after(question, Call::Remove(id), window, cx);
    }

    pub fn leave_other_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let question = Confirmation {
            title: crate::i18n::t("Leave the other codes out of Gaz Sync?").to_owned(),
            message: crate::i18n::t("Gaz deletes them from your sync folder. A device that still has them keeps them, and you can combine them there.").to_owned(),
            confirm: crate::i18n::t("Leave Out").to_owned(),
            destructive: true,
        };
        self.ask_after(question, Call::LeaveOtherOut, window, cx);
    }

    fn ask_after(
        &self,
        question: Confirmation,
        call: Call,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let answer = self.host.confirm_attached(window, cx, question);
        cx.spawn_in(window, async move |view, cx| {
            if !answer.await.unwrap_or(false) {
                return;
            }
            let _ = view.update_in(cx, |view, window, cx| {
                view.ask(call, window, cx, |view, _, _, cx| view.close(cx));
            });
        })
        .detach();
    }
}

pub(super) fn previewed(preview: Preview) -> Sheet {
    Sheet::Preview {
        chosen: preview.found.iter().map(|found| !found.already).collect(),
        trash: preview.readable_file.is_some(),
        preview,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_password_is_long_enough_and_typed_twice() {
        let of = |a: &str, b: &str| new_password(&Secret::new(a), &Secret::new(b));
        assert_eq!(of("short", "short"), Err(Problem::WeakPassword));
        assert_eq!(of("ñññññññ", "ñññññññ"), Err(Problem::WeakPassword));
        assert_eq!(
            of("long enough", "long enoug"),
            Err(Problem::PasswordsDiffer)
        );
        assert_eq!(of("long enough", "long enough"), Ok(()));
    }

    #[test]
    fn websites_are_split_however_they_are_typed() {
        assert_eq!(
            sites_in(" github.com,gist.github.com  vercel.com,,"),
            ["github.com", "gist.github.com", "vercel.com"]
        );
        assert!(sites_in(" , ").is_empty());
    }
}
