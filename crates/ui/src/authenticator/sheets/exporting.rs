use std::path::Path;
use std::sync::Arc;

use gpui::{
    AnyElement, Context, Image, InteractiveElement, IntoElement, ParentElement, Styled, div, img,
};

use super::parts::{body_text, gap_above};
use super::{AuthenticatorSheets, ExportTo, Sheet};
use crate::look::Palette;
use crate::primitives::a11y::{Accessible, Role};
use crate::primitives::controls::{ButtonKind, Notice, NoticeTone, PushButton};
use crate::primitives::icons::{Icon, icon};
use crate::primitives::list::{ListRow, ListRowDensity};
use crate::primitives::sheets::dialog_actions;
use crate::primitives::tokens::typography::TextRole;
use crate::primitives::tokens::{SheetSize, icon_size, radius, space};
use crate::scale::px;

const PICTURE: f32 = 280.;

impl ExportTo {
    fn title(self) -> &'static str {
        match self {
            ExportTo::Backup => "Gaz backup",
            ExportTo::Google => "Google Authenticator",
            ExportTo::Apple => "Apple Passwords",
            ExportTo::Links => "Another app",
        }
    }

    fn detail(self) -> &'static str {
        match self {
            ExportTo::Backup => "An encrypted file, best for keeping a copy",
            ExportTo::Google => "QR codes to scan with your phone",
            ExportTo::Apple => "A readable file for the Passwords app",
            ExportTo::Links => "A readable file with one setup link per account",
        }
    }
}

impl AuthenticatorSheets {
    fn export_to(&mut self, to: ExportTo, cx: &mut Context<Self>) {
        self.host.authenticator_used();
        self.problem = None;
        self.sheet = Some(Sheet::Export(to));
        cx.notify();
    }

    pub(super) fn export_sheet(
        &self,
        to: ExportTo,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let choices = ExportTo::ALL.map(|choice| {
            let picked = choice == to;
            ListRow::new(choice.title(), p)
                .density(ListRowDensity::Option)
                .selected(picked)
                .label(crate::i18n::t(choice.title()))
                .on_click(cx.listener(move |view, _, _, cx| view.export_to(choice, cx)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            TextRole::Body
                                .apply(div())
                                .text_color(p.text)
                                .child(crate::i18n::t(choice.title())),
                        )
                        .child(body_text(choice.detail(), p)),
                )
                .children(picked.then(|| icon(Icon::Check, icon_size::L, p.text)))
        });
        let warning = to.file().filter(|kind| kind.is_readable()).map(|_| {
            gap_above(Notice::new(
                "authenticator-readable",
                NoticeTone::Warning,
                "This file isn’t encrypted. Anyone who opens it can make your codes, so delete it as soon as you’ve imported it.",
                p,
            ))
        });
        let action = match to {
            ExportTo::Google => "Show QR Codes",
            _ => "Export…",
        };
        let buttons = [
            self.cancel("Cancel", p, cx),
            self.go(action, ButtonKind::Primary, p, cx),
        ];
        self.dialog("Export Codes", "", SheetSize::M, p, cx)
            .child(gap_above(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::XXS))
                    .children(choices),
            ))
            .children(warning)
            .child(self.typed_fields(p))
            .child(dialog_actions(None, None, buttons, p))
            .into_any_element()
    }

    pub(super) fn saved_sheet(
        &self,
        path: &Path,
        readable: bool,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let words = match readable {
            true => {
                "Delete this file as soon as you’ve imported it. Anyone who opens it can make your codes."
            }
            false => "Keep its password somewhere safe. Without it, the backup can’t be opened.",
        };
        let buttons = [self.go("Done", ButtonKind::Primary, p, cx)];
        self.dialog(
            crate::i18n::tf("Saved “{file}”", &[("file", &name)]),
            words,
            SheetSize::S,
            p,
            cx,
        )
        .child(dialog_actions(None, None, buttons, p))
        .into_any_element()
    }

    fn turn_picture(&mut self, step: i32, cx: &mut Context<Self>) {
        self.host.authenticator_used();
        if let Some(Sheet::Pictures { pictures, at, .. }) = &mut self.sheet {
            let last = pictures.len().saturating_sub(1);
            *at = match step < 0 {
                true => at.saturating_sub(1),
                false => (*at + 1).min(last),
            };
            cx.notify();
        }
    }

    pub(super) fn pictures_sheet(
        &self,
        pictures: &[Arc<Image>],
        skipped: &[(String, &'static str)],
        at: usize,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let last = pictures.len().saturating_sub(1);
        let of = crate::i18n::tf(
            "QR code {number} of {count}",
            &[
                ("number", &(at + 1).to_string()),
                ("count", &pictures.len().to_string()),
            ],
        );
        let picture = pictures.get(at).map(|picture| {
            div()
                .id("authenticator-picture")
                .debug_selector(|| "authenticator-picture".into())
                .a11y(Role::Image, of.clone())
                .rounded(px(radius::card()))
                .overflow_hidden()
                .child(img(picture.clone()).size(px(PICTURE)))
        });
        let left_out = (!skipped.is_empty()).then(|| {
            let lines = skipped
                .iter()
                .map(|(title, why)| format!("{title}: {}", crate::i18n::t(why)))
                .collect::<Vec<_>>()
                .join("\n");
            gap_above(Notice::new(
                "authenticator-pictures-skipped",
                NoticeTone::Warning,
                format!(
                    "{}\n{lines}",
                    crate::i18n::t("Google Authenticator can’t hold these")
                ),
                p,
            ))
        });
        let previous = (at > 0).then(|| {
            PushButton::new("authenticator-picture-back", "Previous", p)
                .selector("authenticator-picture-back")
                .on_click(cx.listener(|view, _, _, cx| view.turn_picture(-1, cx)))
                .into_any_element()
        });
        let next = match at < last {
            true => PushButton::new("authenticator-picture-next", "Next", p)
                .selector("authenticator-picture-next")
                .kind(ButtonKind::Primary)
                .on_click(cx.listener(|view, _, _, cx| view.turn_picture(1, cx))),
            false => PushButton::new("authenticator-picture-done", "Done", p)
                .selector("authenticator-picture-done")
                .kind(ButtonKind::Primary)
                .on_click(cx.listener(|view, _, _, cx| view.close(cx))),
        };
        self.dialog(
            "Scan with Google Authenticator",
            "In the app, choose Transfer accounts, then Import accounts, and scan each code.",
            SheetSize::M,
            p,
            cx,
        )
        .child(gap_above(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(space::M))
                .children(picture)
                .child(body_text(of, p)),
        ))
        .children(left_out)
        .child(dialog_actions(previous, None, [next.into_any_element()], p))
        .into_any_element()
    }
}
