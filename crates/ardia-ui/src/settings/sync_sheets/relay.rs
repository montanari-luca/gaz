use gpui::{
    AnyElement, Context, Entity, ParentElement, SharedString, Styled, Window, div, prelude::*,
};

use super::{SyncSheet, SyncUi, ask, button, cmd, command, open, refresh, row, sheet_title};
use crate::host::Confirmation;
use crate::primitives::controls::{ButtonKind, Notice, NoticeTone, text_field};
use crate::primitives::sheets::{Dialog, dialog_actions};
use crate::primitives::text_input::{InputEvent, TextInput, focus_input, text_field_style};
use crate::primitives::tokens::typography::TextRole;
use crate::primitives::tokens::{SheetSize, space};
use crate::scale::px;
use crate::settings::SettingsWindowView;
use crate::sync_api::{PhraseText, SyncAction, SyncAnswer, relay_sign_in_offered};

pub const SET_UP: &str = "Set Up with Cloudflare…";
pub const MOVE: &str = "Move to Cloudflare…";
pub const BY_TOKEN: &str = "Use a Token Instead…";
pub const WAITING: &str =
    "Setting up your relay. The first time can take a few minutes, so keep Gaz open.";
pub const INTRO: &str = "Gaz adds a small relay to your own free Cloudflare account, and your devices sync through it. Everything is encrypted before it leaves this device.";
const MOVE_INTRO: &str = "Gaz adds a small relay to your own free Cloudflare account and moves sync there, encrypted as before. Your other computers follow on their own once they have this version of Gaz.";
pub const FIRST_STEP: &str = "1. Open Cloudflare. The page is already filled in: choose Continue to summary, then Create Token.";
pub const SECOND_STEP: &str =
    "2. Copy the token and paste it here. Gaz uses it once and doesn’t keep it.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelayStep {
    Ask,
    Working,
    Found(String),
}

#[derive(Default)]
pub struct RelayUi {
    pub token: Option<Entity<TextInput>>,
    by_token: bool,
    watch: Option<gpui::Subscription>,
}

fn intro(moving: bool) -> &'static str {
    if moving { MOVE_INTRO } else { INTRO }
}

fn start_over_question() -> Confirmation {
    Confirmation {
        title: "Start Over with a New Relay?".to_owned(),
        message: "This deletes the sync data on your relay, and devices that use it stop syncing. What’s on each device stays.".to_owned(),
        confirm: "Start Over".to_owned(),
        destructive: true,
    }
}

pub(super) fn set_style(
    ui: &SyncUi,
    style: &crate::primitives::text_input::InputStyle,
    cx: &mut Context<SettingsWindowView>,
) {
    if let Some(input) = &ui.relay.token {
        input.update(cx, |input, cx| input.set_style(*style, cx));
    }
}

fn token_input(
    view: &mut SettingsWindowView,
    window: &mut Window,
    cx: &mut Context<SettingsWindowView>,
) -> Entity<TextInput> {
    if let Some(input) = view.sync.relay.token.clone() {
        return input;
    }
    let style = text_field_style(&view.look);
    let input = cx.new(|cx| TextInput::exact("Cloudflare token", cx));
    input.update(cx, |input, cx| {
        input.set_style(style, cx);
        input.set_secure(true, cx);
    });
    view.sync.relay.watch = Some(cx.subscribe_in(
        &input,
        window,
        |view, _, event: &InputEvent, window, cx| match event {
            InputEvent::Changed { .. } => {
                if let Some(SyncSheet::Relay { error, .. }) = view.sync.sheet.as_mut() {
                    *error = None;
                }
                cx.notify();
            }
            InputEvent::Submit(_) => set_up(view, false, cx),
            InputEvent::Cancel => view.dismiss_top(window, cx),
            _ => {}
        },
    ));
    view.sync.relay.token = Some(input.clone());
    input
}

fn clear_token(view: &mut SettingsWindowView, cx: &mut Context<SettingsWindowView>) {
    if let Some(input) = view.sync.relay.token.clone() {
        input.update(cx, |input, cx| input.set_text("", false, cx));
    }
}

fn ask_for_token(
    view: &mut SettingsWindowView,
    window: &mut Window,
    cx: &mut Context<SettingsWindowView>,
) {
    let Some(SyncSheet::Relay {
        step: RelayStep::Ask,
        error,
    }) = view.sync.sheet.as_mut()
    else {
        return;
    };
    *error = None;
    view.sync.relay.by_token = true;
    let input = token_input(view, window, cx);
    clear_token(view, cx);
    cx.defer_in(window, move |_, window, cx| focus_input(&input, window, cx));
    cx.notify();
}

pub(super) fn run(
    view: &mut SettingsWindowView,
    command: &str,
    window: &mut Window,
    cx: &mut Context<SettingsWindowView>,
) -> bool {
    match command {
        "relay" => {
            let sheet = SyncSheet::Relay {
                step: RelayStep::Ask,
                error: None,
            };
            open(view, sheet, window, cx);
            view.sync.relay.by_token = false;
            if !relay_sign_in_offered() {
                ask_for_token(view, window, cx);
            }
        }
        "relayByToken" => ask_for_token(view, window, cx),
        "relayPage" => ask(view, SyncAction::OpenRelayTokenPage, cx, |_, _, _| {}),
        "relayGo" => set_up(view, false, cx),
        "relayStartOver" => start_over(view, window, cx),
        "relayJoin" => join(view, window, cx),
        _ => return false,
    }
    true
}

pub(super) fn closed(view: &mut SettingsWindowView, cx: &mut Context<SettingsWindowView>) {
    if matches!(view.sync.sheet, Some(SyncSheet::Relay { .. })) {
        clear_token(view, cx);
        ask(view, SyncAction::ForgetRelayLogin, cx, |_, _, _| {});
    }
}

fn token_of(view: &SettingsWindowView, cx: &gpui::App) -> Option<String> {
    let input = view.sync.relay.token.as_ref()?;
    let text = input.read(cx).text().trim().to_owned();
    (!text.is_empty()).then_some(text)
}

fn set_up(view: &mut SettingsWindowView, start_over: bool, cx: &mut Context<SettingsWindowView>) {
    let by_token = view.sync.relay.by_token;
    let token = token_of(view, cx).filter(|_| by_token);
    if token.is_none() && by_token {
        return;
    }
    let Some(SyncSheet::Relay { step, error }) = view.sync.sheet.as_mut() else {
        return;
    };
    if *step == RelayStep::Working {
        return;
    }
    *step = RelayStep::Working;
    *error = None;
    let generation = view.sync.sheet_generation;
    let moving = view.sync_status.enabled;
    let action = SyncAction::SetUpRelay {
        token: token.map(PhraseText),
        start_over,
    };
    ask(view, action, cx, move |view, answer, cx| {
        let is_shown = view.sync.sheet_generation == generation
            && matches!(view.sync.sheet, Some(SyncSheet::Relay { .. }));
        view.sync.seen = None;
        match answer {
            SyncAnswer::RelayFound(location) if is_shown => {
                view.sync.sheet = Some(SyncSheet::Relay {
                    step: RelayStep::Found(location),
                    error: None,
                });
            }
            SyncAnswer::RelayFound(_) => {
                ask(view, SyncAction::ForgetRelayLogin, cx, |_, _, _| {});
            }
            SyncAnswer::Failed(problem) if is_shown => {
                view.sync.sheet = Some(SyncSheet::Relay {
                    step: RelayStep::Ask,
                    error: Some(problem),
                });
            }
            SyncAnswer::Failed(problem) => view.sync.failure = Some(problem),
            _ => {
                clear_token(view, cx);
                if moving {
                    view.sync.sheet = view.sync.sheet.take().filter(|_| !is_shown);
                } else {
                    super::show_recovery_kit(view, cx);
                }
                refresh(view, cx);
            }
        }
    });
    cx.notify();
}

fn start_over(
    view: &mut SettingsWindowView,
    window: &mut Window,
    cx: &mut Context<SettingsWindowView>,
) {
    let answer = view
        .host
        .confirm_attached(window, cx, start_over_question());
    cx.spawn(async move |this, cx| {
        if answer.await.unwrap_or(false) {
            let _ = this.update(cx, |view, cx| set_up(view, true, cx));
        }
    })
    .detach();
}

fn join(view: &mut SettingsWindowView, window: &mut Window, cx: &mut Context<SettingsWindowView>) {
    let Some(SyncSheet::Relay {
        step: RelayStep::Found(location),
        ..
    }) = view.sync.sheet.clone()
    else {
        return;
    };
    closed(view, cx);
    super::join::ask_at(view, location, window, cx);
}

pub(super) fn offer_row(view: &SettingsWindowView) -> AnyElement {
    row(
        &view.look.p,
        None,
        Some("Sync without a shared folder".into()),
        Some("Your devices connect through your own free Cloudflare account. Changes arrive in about a second.".into()),
        vec![button(
            view,
            "sync-relay",
            SET_UP,
            ButtonKind::Plain,
            view.sync.turning_on,
            cmd("relay"),
        )],
    )
}

pub(super) fn move_button(view: &SettingsWindowView, disabled: bool) -> AnyElement {
    button(
        view,
        "sync-relay-move",
        MOVE,
        ButtonKind::Plain,
        disabled,
        cmd("relay"),
    )
}

fn step_line(view: &SettingsWindowView, text: &'static str) -> gpui::Div {
    TextRole::Supporting
        .apply(div())
        .mt(px(space::L))
        .text_color(view.look.p.text)
        .child(SharedString::from(text))
}

fn token_steps(view: &SettingsWindowView, invalid: bool) -> gpui::Div {
    div()
        .debug_selector(|| "sync-relay-steps".into())
        .child(step_line(view, FIRST_STEP))
        .child(div().mt(px(space::M)).flex().child(button(
            view,
            "sync-relay-page",
            "Open Cloudflare",
            ButtonKind::Plain,
            false,
            cmd("relayPage"),
        )))
        .child(step_line(view, SECOND_STEP))
        .children(view.sync.relay.token.as_ref().map(|input| {
            div()
                .debug_selector(|| "sync-relay-token".into())
                .mt(px(space::M))
                .child(text_field(input, &view.look.p, invalid))
        }))
}

pub(super) fn relay_sheet(
    view: &SettingsWindowView,
    step: RelayStep,
    error: Option<String>,
    cx: &gpui::App,
) -> AnyElement {
    let p = view.look.p;
    let moving = view.sync_status.enabled;
    let sheet = Dialog::sheet("sync-relay-sheet", SheetSize::M, &p)
        .on_dismiss(view.emit.dismiss(command("close")));
    let cancel = button(
        view,
        "sync-relay-cancel",
        "Cancel",
        ButtonKind::Plain,
        false,
        cmd("close"),
    );
    if matches!(step, RelayStep::Found(_)) {
        let start_over = button(
            view,
            "sync-relay-start-over",
            "Start Over…",
            ButtonKind::Plain,
            false,
            cmd("relayStartOver"),
        );
        let detail = if moving {
            "It holds a different sync. Start over to replace it, or cancel and keep syncing the way you do now."
        } else {
            "Another device set it up. Connect and approve this one there, or start over with a new, empty relay."
        };
        let connect = (!moving).then(|| {
            button(
                view,
                "sync-relay-join",
                "Connect…",
                ButtonKind::Primary,
                false,
                cmd("relayJoin"),
            )
        });
        return sheet
            .child(sheet_title(
                "You Already Have a Relay",
                Some(detail.into()),
                None,
                &p,
            ))
            .child(dialog_actions(
                Some(start_over),
                None,
                std::iter::once(cancel).chain(connect),
                &p,
            ))
            .into_any_element();
    }
    let working = step == RelayStep::Working;
    let signs_in = !view.sync.relay.by_token;
    let title = if moving {
        "Move Sync to Cloudflare"
    } else {
        "Set Up with Cloudflare"
    };
    let go = match (working, signs_in, moving) {
        (true, ..) => "Setting Up…",
        (_, true, _) => "Log In with Cloudflare",
        (.., true) => "Move",
        _ => "Set Up",
    };
    let ready = signs_in || token_of(view, cx).is_some();
    let notice = match (error.clone(), working) {
        (Some(problem), _) => Some(Notice::new(
            "sync-relay-error",
            NoticeTone::Error,
            problem,
            &p,
        )),
        (None, true) => Some(Notice::new(
            "sync-relay-working",
            NoticeTone::Info,
            WAITING,
            &p,
        )),
        _ => None,
    };
    sheet
        .child(sheet_title(title, Some(intro(moving).into()), None, &p))
        .children((!signs_in).then(|| token_steps(view, error.is_some())))
        .children(notice.map(|notice| div().mt(px(space::L)).child(notice)))
        .child(dialog_actions(
            signs_in.then(|| {
                button(
                    view,
                    "sync-relay-by-token",
                    BY_TOKEN,
                    ButtonKind::Plain,
                    working,
                    cmd("relayByToken"),
                )
            }),
            None,
            [
                cancel,
                button(
                    view,
                    "sync-relay-go",
                    go,
                    ButtonKind::Primary,
                    working || !ready,
                    cmd("relayGo"),
                ),
            ],
            &p,
        ))
        .into_any_element()
}
