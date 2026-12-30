use std::sync::Arc;

use gpui::{AnyElement, Image, ParentElement, SharedString, Styled, div, prelude::*};

use super::{RecoveryFeedback, button, cmd, command, join, numbered, sheet_title};
use crate::platform::PlatformProfile;
use crate::platform_copy;
use crate::primitives::controls::{ButtonKind, Notice, NoticeTone};
use crate::primitives::sheets::{Dialog, dialog_actions};
use crate::primitives::tokens::typography::TextRole;
use crate::primitives::tokens::{SheetSize, line_height, radius, space, type_size};
use crate::scale::px;
use crate::settings::SettingsWindowView;

const SYNC_CODE_SIZE: f32 = 176.;
const SYNC_CODE_QUIET: f32 = 16.;

pub(super) fn connect_sheet(
    view: &SettingsWindowView,
    qr: Option<Arc<Image>>,
    words: Option<Vec<String>>,
    feedback: Option<RecoveryFeedback>,
) -> AnyElement {
    let p = view.look.p;
    let frame = SYNC_CODE_SIZE + SYNC_CODE_QUIET * 2.;
    let shown = qr.is_some();
    let on_relay = join::own_relay(view).is_some();
    let code = div()
        .debug_selector(|| "sync-code".into())
        .flex_none()
        .size(px(frame))
        .rounded(px(radius::control()))
        .border_1()
        .border_color(p.group_border)
        .bg(if shown {
            crate::primitives::theme_bridge::hsla(ardia_theme::RgbaColor::WHITE)
        } else {
            p.group_fill
        })
        .flex()
        .items_center()
        .justify_center()
        .child(match qr {
            Some(image) => gpui::img(image).size(px(SYNC_CODE_SIZE)).into_any_element(),
            None => button(
                view,
                "sync-show-code",
                "Show Code",
                ButtonKind::Plain,
                false,
                cmd("showCode"),
            ),
        });
    let notice = feedback.map(|feedback| {
        let notice = match feedback {
            RecoveryFeedback::CodeHidden => Notice::new(
                "sync-connect-verification",
                NoticeTone::Info,
                "The code wasn’t shown. Check that device authentication is available, then try Show Code again.",
                &p,
            ),
            RecoveryFeedback::WordsHidden => Notice::new(
                "sync-connect-verification",
                NoticeTone::Info,
                "The words weren’t shown. Check that device authentication is available, then try Show Words again.",
                &p,
            ),
            RecoveryFeedback::Failed => Notice::new(
                "sync-connect-failed",
                NoticeTone::Error,
                "Couldn’t load your recovery information. Check that Sync is on and try again.",
                &p,
            ),
            RecoveryFeedback::Problem(problem) => {
                Notice::new("sync-connect-failed", NoticeTone::Error, problem, &p)
            }
        };
        div().mt(px(space::M)).child(notice)
    });
    let shows_code = !on_relay || words.is_none();
    let (beside, below) = if shows_code {
        (notice, None)
    } else {
        (None, notice)
    };
    let note = div()
        .flex_1()
        .min_w_0()
        .text_size(px(type_size::small()))
        .line_height(px(line_height::body()))
        .text_color(p.text_secondary)
        .child(if on_relay {
            platform_copy::SYNC_INVITE_NOTE
        } else {
            platform_copy::SYNC_QR_NOTE
        })
        .children(beside);
    let grid = words.as_ref().map(|words| {
        div()
            .debug_selector(|| "sync-words".into())
            .mt(px(space::XL))
            .p(px(space::ML))
            .rounded(px(radius::control()))
            .bg(p.group_fill)
            .flex()
            .flex_wrap()
            .children(words.iter().enumerate().map(|(i, word)| {
                TextRole::Supporting
                    .apply(div())
                    .w(gpui::relative(0.25))
                    .py(px(space::XS))
                    .font_family(crate::look::mono_font())
                    .flex()
                    .child(
                        div()
                            .text_color(p.text_tertiary)
                            .child(SharedString::from(numbered(i))),
                    )
                    .child(
                        div()
                            .text_color(p.text)
                            .child(SharedString::from(word.clone())),
                    )
            }))
    });
    Dialog::sheet("sync-connect-sheet", SheetSize::L, &p)
        .on_dismiss(view.emit.dismiss(command("close")))
        .child(sheet_title(
            "Connect Another Device",
            Some(if on_relay {
                platform_copy::SYNC_CONNECT_RELAY.into()
            } else {
                platform_copy::current_sync_connect_subtitle().into()
            }),
            None,
            &p,
        ))
        .children(join::host_part(view))
        .children(shows_code.then(|| {
            div()
                .mt(px(space::XL))
                .flex()
                .items_center()
                .gap(px(space::XL))
                .child(code)
                .child(note)
        }))
        .children(grid)
        .children(below)
        .child(dialog_actions(
            Some(
                div()
                    .flex()
                    .gap(px(space::M))
                    .child(button(
                        view,
                        "sync-toggle-words",
                        if words.is_some() {
                            "Hide Words"
                        } else {
                            "Show Words"
                        },
                        ButtonKind::Plain,
                        false,
                        cmd("toggleWords"),
                    ))
                    .child(button(
                        view,
                        "sync-copy-words",
                        "Copy Words",
                        ButtonKind::Plain,
                        !PlatformProfile::current()
                            .capabilities
                            .copies_recovery_words(),
                        cmd("copyWords"),
                    ))
                    .into_any_element(),
            ),
            None,
            [button(
                view,
                "sync-connect-done",
                "Done",
                ButtonKind::Primary,
                false,
                cmd("close"),
            )],
            &p,
        ))
        .into_any_element()
}
