use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div,
};

use super::parts::{body_text, gap_above};
use super::{AuthenticatorSheets, Sheet};
use crate::authenticator::Preview;
use crate::look::Palette;
use crate::primitives::controls::{ButtonKind, Checkbox, Notice, NoticeTone, PushButton};
use crate::primitives::list::group;
use crate::primitives::sheets::dialog_actions;
use crate::primitives::tokens::typography::TextRole;
use crate::primitives::tokens::{SheetSize, space};
use crate::scale::px;

const FOUND_HEIGHT: f32 = 240.;

const GUIDES: &[(&str, &str)] = &[
    (
        "Google Authenticator",
        "Choose Transfer accounts, then Export accounts, and take a screenshot of each QR code. Choose the screenshots one at a time.",
    ),
    (
        "Apple Passwords",
        "Choose File › Export All Passwords to File. Gaz reads only the codes and ignores your passwords.",
    ),
    (
        "Aegis, 2FAS, Bitwarden or Ente",
        "Export without a password, then choose the file.",
    ),
    (
        "Gaz backup",
        "Choose the file and type its backup password.",
    ),
];

fn counted(count: usize, one: &'static str, many: &'static str) -> String {
    match count {
        1 => crate::i18n::t(one).to_owned(),
        _ => crate::i18n::tf(many, &[("count", &count.to_string())]),
    }
}

impl AuthenticatorSheets {
    pub(super) fn import_sheet(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let paste = PushButton::new("authenticator-paste", "Paste Setup Links…", p)
            .selector("authenticator-paste")
            .kind(ButtonKind::Link)
            .on_click(cx.listener(|view, _, window, cx| view.show(Sheet::Paste, window, cx)));
        let buttons = [
            self.cancel("Cancel", p, cx),
            self.go("Choose File…", ButtonKind::Primary, p, cx),
        ];
        let guides = GUIDES.iter().map(|(title, how)| {
            div()
                .px(px(space::L))
                .py(px(space::ML))
                .flex()
                .flex_col()
                .gap(px(space::XXS))
                .child(
                    TextRole::BodyEmphasis
                        .apply(div())
                        .text_color(p.text)
                        .child(crate::i18n::t(title)),
                )
                .child(body_text(*how, p))
                .into_any_element()
        });
        self.dialog("Import Codes", "", SheetSize::L, p, cx)
            .child(gap_above(group(p, guides)))
            .child(gap_above(body_text(
                "Authy and Microsoft Authenticator can’t export codes. Set those accounts up again on each site.",
                p,
            )))
            .children(self.problem_line(p))
            .child(dialog_actions(
                Some(paste.into_any_element()),
                None,
                buttons,
                p,
            ))
            .into_any_element()
    }

    pub(super) fn paste_sheet(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        self.form(
            "Paste Setup Links",
            "Paste links that start with otpauth, one on each line.",
            "Continue",
            ButtonKind::Primary,
            p,
            cx,
        )
    }

    pub(super) fn backup_password_sheet(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        self.form(
            "Open Backup",
            "Type the password you chose when you made this backup.",
            "Open",
            ButtonKind::Primary,
            p,
            cx,
        )
    }

    fn choose(&mut self, at: usize, on: bool, cx: &mut Context<Self>) {
        self.host.authenticator_used();
        if let Some(Sheet::Preview { chosen, .. }) = &mut self.sheet
            && let Some(slot) = chosen.get_mut(at)
        {
            *slot = on;
            cx.notify();
        }
    }

    pub(super) fn preview_sheet(
        &self,
        preview: &Preview,
        chosen: &[bool],
        trash: bool,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = cx.entity().downgrade();
        let rows = preview.found.iter().enumerate().map(|(at, found)| {
            let view = view.clone();
            let label = match found.name.is_empty() || found.name == found.title {
                true => found.title.clone(),
                false => format!("{} · {}", found.title, found.name),
            };
            let check = Checkbox::raw(
                SharedString::from(format!("authenticator-found:{at}")),
                chosen.get(at).copied().unwrap_or(false),
                label,
                p,
            )
            .disabled(found.already)
            .on_toggle(move |on, _, cx| {
                let _ = view.update(cx, |view, cx| view.choose(at, on, cx));
            });
            div()
                .px(px(space::L))
                .py(px(space::M))
                .flex()
                .items_center()
                .gap(px(space::M))
                .child(div().flex_1().min_w_0().child(check))
                .children(
                    found
                        .already
                        .then(|| body_text("Already in Gaz", p).flex_none()),
                )
                .into_any_element()
        });
        let list = div()
            .id("authenticator-found")
            .debug_selector(|| "authenticator-found".into())
            .max_h(px(FOUND_HEIGHT))
            .overflow_y_scroll()
            .child(group(p, rows));
        let skipped = (!preview.skipped.is_empty()).then(|| {
            let lines = preview
                .skipped
                .iter()
                .map(|(title, why)| format!("{title}: {}", crate::i18n::t(why)))
                .collect::<Vec<_>>()
                .join("\n");
            let title = counted(
                preview.skipped.len(),
                "Gaz can’t import 1 entry",
                "Gaz can’t import {count} entries",
            );
            gap_above(Notice::new(
                "authenticator-skipped",
                NoticeTone::Warning,
                format!("{title}\n{lines}"),
                p,
            ))
        });
        let missing = (preview.parts_missing > 0).then(|| {
            let next = PushButton::new("authenticator-next-part", "Choose Next QR Code…", p)
                .selector("authenticator-next-part")
                .disabled(self.busy)
                .on_click(cx.listener(|view, _, window, cx| view.choose_file(window, cx)));
            gap_above(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::M))
                    .child(div().flex_1().min_w_0().child(body_text(
                        counted(
                            preview.parts_missing,
                            "This export has 1 more QR code.",
                            "This export has {count} more QR codes.",
                        ),
                        p,
                    )))
                    .child(next),
            )
        });
        let trashing = preview.readable_file.as_ref().map(|name| {
            let view = view.clone();
            gap_above(
                Checkbox::raw(
                    "authenticator-trash-file",
                    trash,
                    crate::i18n::tf("Move “{file}” to the Trash afterward", &[("file", name)]),
                    p,
                )
                .on_toggle(move |on, _, cx| {
                    let _ = view.update(cx, |view, cx| {
                        if let Some(Sheet::Preview { trash, .. }) = &mut view.sheet {
                            *trash = on;
                            cx.notify();
                        }
                    });
                })
                .with_detail(body_text(
                    "Anyone who opens this file can make your codes.",
                    p,
                )),
            )
        });
        let count = chosen.iter().filter(|on| **on).count();
        let action = counted(count, "Import 1 Code", "Import {count} Codes");
        let buttons = [
            self.cancel("Cancel", p, cx),
            self.go(action, ButtonKind::Primary, p, cx),
        ];
        self.dialog(
            crate::i18n::tf(
                "Import from {source}",
                &[("source", crate::i18n::t(preview.source))],
            ),
            "",
            SheetSize::M,
            p,
            cx,
        )
        .child(gap_above(list))
        .children(missing)
        .children(skipped)
        .children(trashing)
        .children(self.problem_line(p))
        .child(dialog_actions(None, None, buttons, p))
        .into_any_element()
    }

    pub(super) fn added_sheet(
        &self,
        added: usize,
        already: usize,
        file_left: bool,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut words = Vec::new();
        if already > 0 {
            words.push(counted(
                already,
                "1 was already in Gaz.",
                "{count} were already in Gaz.",
            ));
        }
        if added > 0 {
            words.push(
                crate::i18n::t(
                    "Try signing in with a code from Gaz before you delete the old app.",
                )
                .to_owned(),
            );
        }
        let left = file_left.then(|| {
            gap_above(Notice::new(
                "authenticator-file-left",
                NoticeTone::Warning,
                "Gaz couldn’t move the file to the Trash. Delete it yourself, because anyone who opens it can make your codes.",
                p,
            ))
        });
        let buttons = [self.go("Done", ButtonKind::Primary, p, cx)];
        self.dialog(
            counted(added, "1 Code Added", "{count} Codes Added"),
            words.join(" "),
            SheetSize::S,
            p,
            cx,
        )
        .children(left)
        .child(dialog_actions(None, None, buttons, p))
        .into_any_element()
    }
}
