use std::sync::Weak;
use std::time::Duration;

use gpui::{
    AnyElement, Context, Entity, Image, ParentElement, SharedString, Styled, Window, div,
    prelude::*,
};

use super::{PhraseChange, SyncSheet, SyncUi, arrival, ask, button, cmd, command, open, refresh};
use super::{keyed_row, row, sheet_title};
use crate::primitives::controls::{ButtonKind, Notice, NoticeTone, spinner, text_field};
use crate::primitives::sheets::{Dialog, dialog_actions};
use crate::primitives::text_input::{InputEvent, TextInput, focus_input, text_field_style};
use crate::primitives::tokens::typography::TextRole;
use crate::primitives::tokens::{SheetSize, space, type_size};
use crate::scale::px;
use crate::settings::SettingsWindowView;
use crate::sync_api::{
    FolderInfo, JoinRequest, SyncAction, SyncAnswer, relay_address, relay_called,
};
use crate::sync_join::{Join, JoinStep, POLL, number, short_name, step_body};

const GUEST_LIST: f32 = 200.;
pub const INVITE_LIFE: Duration = Duration::from_secs(5 * 60);
const NOT_CONFIRMED: &str =
    "The device wasn’t approved. Check that device authentication is available, then try again.";
const SPINNER: f32 = 14.;

#[derive(Default)]
pub struct JoinUi {
    pub name: Option<Entity<TextInput>>,
    pub attempt: Option<Entity<Join>>,
    pub guests: Guests,
    name_watch: Option<gpui::Subscription>,
    attempt_watch: Option<gpui::Subscription>,
    looking: Option<gpui::Task<()>>,
}

#[derive(Default)]
pub struct Guests {
    pub requests: Vec<JoinRequest>,
    pub answering: Option<String>,
    pub problem: Option<String>,
}

impl JoinUi {
    pub(super) fn keep_looking(&mut self, looking: gpui::Task<()>) {
        self.looking = Some(looking);
    }
}

pub(super) fn own_relay(view: &SettingsWindowView) -> Option<&str> {
    let folder = view.sync_status.folder.as_deref()?;
    relay_address(folder).map(|_| folder)
}

pub(super) fn set_style(
    ui: &SyncUi,
    style: &crate::primitives::text_input::InputStyle,
    cx: &mut Context<SettingsWindowView>,
) {
    if let Some(input) = &ui.join.name {
        input.update(cx, |input, cx| input.set_style(*style, cx));
    }
}

pub(super) fn left(view: &mut SettingsWindowView, cx: &mut Context<SettingsWindowView>) {
    let ui = &mut view.sync.join;
    ui.looking = None;
    ui.guests = Guests::default();
    ui.attempt_watch = None;
    if let Some(attempt) = ui.attempt.take() {
        attempt.update(cx, |attempt, _| attempt.leave());
    }
}

pub(super) fn hide_later(code: Weak<Image>, cx: &mut Context<SettingsWindowView>) {
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(INVITE_LIFE).await;
        let _ = this.update(cx, |view, cx| {
            if let Some(SyncSheet::Connect { qr, .. }) = view.sync.sheet.as_mut()
                && qr
                    .as_ref()
                    .is_some_and(|qr| std::ptr::eq(std::sync::Arc::as_ptr(qr), code.as_ptr()))
            {
                *qr = None;
                cx.notify();
            }
        });
    })
    .detach();
}

pub(super) fn watch_requests(view: &mut SettingsWindowView, cx: &mut Context<SettingsWindowView>) {
    if own_relay(view).is_none() {
        return;
    }
    let looking = cx.spawn(async move |this, cx| {
        loop {
            let Ok(reply) = this.update(cx, |view, _| {
                view.host.sync_action(SyncAction::JoinRequests)
            }) else {
                break;
            };
            let answer = reply.await;
            let heard = this.update(cx, |view, cx| {
                let guests = &mut view.sync.join.guests;
                match answer {
                    Ok(SyncAnswer::Requests(requests)) => {
                        guests.requests = requests;
                        guests.problem = None;
                    }
                    Ok(SyncAnswer::Failed(problem)) => guests.problem = Some(problem),
                    _ => return,
                }
                cx.notify();
            });
            if heard.is_err() {
                break;
            }
            cx.background_executor().timer(POLL).await;
        }
    });
    view.sync.join.keep_looking(looking);
}

fn answer_guest(
    view: &mut SettingsWindowView,
    id: &str,
    approve: bool,
    cx: &mut Context<SettingsWindowView>,
) {
    let guests = &mut view.sync.join.guests;
    let can_answer = guests.requests.iter().any(|request| {
        request.id == id && !request.is_approved && (request.code.is_some() || !approve)
    });
    if guests.answering.is_some() || !can_answer {
        return;
    }
    guests.answering = Some(id.to_owned());
    guests.problem = None;
    let generation = view.sync.sheet_generation;
    let id = id.to_owned();
    let action = SyncAction::AnswerJoin {
        id: id.clone(),
        approve,
    };
    ask(view, action, cx, move |view, answer, _| {
        if view.sync.sheet_generation != generation {
            return;
        }
        let guests = &mut view.sync.join.guests;
        guests.answering = None;
        match answer {
            SyncAnswer::Failed(problem) => guests.problem = Some(problem),
            SyncAnswer::Flag(false) => guests.problem = Some(NOT_CONFIRMED.to_owned()),
            _ if approve => {
                let request = guests.requests.iter_mut().find(|request| request.id == id);
                if let Some(request) = request {
                    request.is_approved = true;
                }
            }
            _ => guests.requests.retain(|request| request.id != id),
        }
    });
}

fn name_input(
    view: &mut SettingsWindowView,
    window: &mut Window,
    cx: &mut Context<SettingsWindowView>,
) -> Entity<TextInput> {
    if let Some(input) = view.sync.join.name.clone() {
        return input;
    }
    let style = text_field_style(&view.look);
    let input = cx.new(|cx| TextInput::exact("Relay name", cx));
    input.update(cx, |input, cx| input.set_style(style, cx));
    view.sync.join.name_watch = Some(cx.subscribe_in(
        &input,
        window,
        |view, _, event: &InputEvent, window, cx| match event {
            InputEvent::Changed { .. } => {
                if let Some(attempt) = view.sync.join.attempt.clone() {
                    attempt.update(cx, |attempt, _| attempt.leave());
                }
                cx.notify();
            }
            InputEvent::Submit(_) => ask_typed(view, cx),
            InputEvent::Cancel => view.dismiss_top(window, cx),
            _ => {}
        },
    ));
    view.sync.join.name = Some(input.clone());
    input
}

fn typed_location(view: &SettingsWindowView, cx: &gpui::App) -> Option<String> {
    relay_called(view.sync.join.name.as_ref()?.read(cx).text())
}

fn begin(
    view: &mut SettingsWindowView,
    typed: bool,
    window: &mut Window,
    cx: &mut Context<SettingsWindowView>,
) -> Entity<Join> {
    open(view, SyncSheet::Join { typed }, window, cx);
    let host = view.host.clone();
    let attempt = cx.new(|cx| Join::new(host, cx));
    view.sync.join.attempt_watch = Some(cx.observe(&attempt, |view, attempt, cx| {
        if *attempt.read(cx).step() == JoinStep::Joined {
            arrival::show(view, cx);
            view.sync.seen = None;
            refresh(view, cx);
        }
        cx.notify();
    }));
    view.sync.join.attempt = Some(attempt.clone());
    attempt
}

pub(super) fn ask_at(
    view: &mut SettingsWindowView,
    location: String,
    window: &mut Window,
    cx: &mut Context<SettingsWindowView>,
) {
    let attempt = begin(view, false, window, cx);
    attempt.update(cx, |attempt, cx| attempt.ask(location, cx));
}

fn ask_typed(view: &mut SettingsWindowView, cx: &mut Context<SettingsWindowView>) {
    if let (Some(location), Some(attempt)) =
        (typed_location(view, cx), view.sync.join.attempt.clone())
        && !attempt.read(cx).step().is_live()
    {
        attempt.update(cx, |attempt, cx| attempt.ask(location, cx));
    }
}

fn enter_phrase(
    view: &mut SettingsWindowView,
    window: &mut Window,
    cx: &mut Context<SettingsWindowView>,
) {
    let Some(location) = location_of(view, cx) else {
        return;
    };
    let sheet = SyncSheet::Phrase {
        folder: Some(FolderInfo {
            path: location,
            exists: true,
            writable: true,
            has_sync_data: true,
            ..FolderInfo::default()
        }),
        change: PhraseChange::None,
        busy: false,
        error: None,
    };
    open(view, sheet, window, cx);
}

fn location_of(view: &SettingsWindowView, cx: &gpui::App) -> Option<String> {
    let attempt = view.sync.join.attempt.as_ref()?.read(cx);
    match view.sync.sheet {
        Some(SyncSheet::Join { typed: true }) if !attempt.step().is_live() => {
            typed_location(view, cx)
        }
        _ => attempt.location().map(str::to_owned),
    }
}

pub(super) fn run(
    view: &mut SettingsWindowView,
    command: &str,
    window: &mut Window,
    cx: &mut Context<SettingsWindowView>,
) -> bool {
    match command {
        "join" => {
            begin(view, true, window, cx);
            let input = name_input(view, window, cx);
            input.update(cx, |input, cx| input.set_text("", false, cx));
            cx.defer_in(window, move |_, window, cx| focus_input(&input, window, cx));
        }
        "joinGo" => ask_typed(view, cx),
        "joinAgain" => {
            if let Some(attempt) = view.sync.join.attempt.clone() {
                let location = attempt.read(cx).location().map(str::to_owned);
                if let Some(location) = location {
                    attempt.update(cx, |attempt, cx| attempt.ask(location, cx));
                }
            }
        }
        "joinPhrase" => enter_phrase(view, window, cx),
        other => {
            if let Some(id) = other.strip_prefix("approve:") {
                answer_guest(view, id, true, cx);
            } else if let Some(id) = other.strip_prefix("decline:") {
                answer_guest(view, id, false, cx);
            } else {
                return false;
            }
        }
    }
    true
}

pub(super) fn offer_row(view: &SettingsWindowView) -> AnyElement {
    row(
        &view.look.p,
        None,
        Some("Already using Gaz on another device?".into()),
        Some("Connect to the relay it syncs through, then approve this device there.".into()),
        vec![button(
            view,
            "sync-join",
            "Connect…",
            ButtonKind::Plain,
            view.sync.turning_on,
            cmd("join"),
        )],
    )
}

fn guest_row(view: &SettingsWindowView, request: &JoinRequest) -> AnyElement {
    let p = view.look.p;
    let id = &request.id;
    let name = if request.name.trim().is_empty() {
        crate::i18n::t("Another device").to_owned()
    } else {
        request.name.clone()
    };
    let detail = match (&request.code, request.is_approved) {
        (_, true) => "Approved. It connects in a moment.",
        (Some(_), false) => "Approve it only if it shows this number.",
        (None, false) => "Wants to connect. Its number appears in a moment.",
    };
    let is_busy = view.sync.join.guests.answering.is_some();
    let mut trailing = Vec::new();
    match &request.code {
        Some(code) if !request.is_approved => {
            let choice = |kind, title, style, disabled| {
                button(
                    view,
                    format!("sync-{kind}:{id}"),
                    title,
                    style,
                    disabled,
                    cmd(&format!("{kind}:{id}")),
                )
            };
            trailing.push(
                div()
                    .debug_selector(|| "sync-guest-code".into())
                    .child(number(code, type_size::large(), &p))
                    .into_any_element(),
            );
            trailing.push(choice("decline", "Decline", ButtonKind::Plain, is_busy));
            trailing.push(choice("approve", "Approve", ButtonKind::Primary, is_busy));
        }
        _ => trailing.push(spinner(SPINNER, p.text_secondary).into_any_element()),
    }
    keyed_row(
        format!("sync-guest:{id}").into(),
        &p,
        None,
        Some(name),
        Some(detail.to_owned()),
        trailing,
    )
}

pub(super) fn host_part(view: &SettingsWindowView) -> Option<AnyElement> {
    let p = view.look.p;
    let name = short_name(own_relay(view)?)?.to_owned();
    let guests = &view.sync.join.guests;
    let mut rows = vec![keyed_row(
        "sync-relay-name".into(),
        &p,
        None,
        Some("Relay name".into()),
        None,
        vec![
            TextRole::BodyEmphasis
                .apply(div())
                .debug_selector(|| "sync-relay-name".into())
                .text_color(p.text)
                .child(SharedString::from(name))
                .into_any_element(),
        ],
    )];
    if guests.requests.is_empty() {
        rows.push(keyed_row(
            "sync-guests-none".into(),
            &p,
            None,
            None,
            Some("Waiting for your other device…".into()),
            vec![spinner(SPINNER, p.text_secondary).into_any_element()],
        ));
    }
    rows.extend(guests.requests.iter().map(|guest| guest_row(view, guest)));
    let problem = guests
        .problem
        .clone()
        .map(|problem| Notice::new("sync-guest-problem", NoticeTone::Error, problem, &p));
    Some(
        div()
            .debug_selector(|| "sync-guests".into())
            .mt(px(space::XL))
            .child(
                div()
                    .id("sync-guest-list")
                    .max_h(px(GUEST_LIST))
                    .overflow_y_scroll()
                    .child(crate::primitives::list::group(&p, rows)),
            )
            .children(problem.map(|notice| div().mt(px(space::M)).child(notice)))
            .into_any_element(),
    )
}

pub(super) fn join_sheet(view: &SettingsWindowView, typed: bool, cx: &gpui::App) -> AnyElement {
    let p = view.look.p;
    let attempt = view.sync.join.attempt.as_ref();
    let step = attempt.map_or(JoinStep::Idle, |attempt| attempt.read(cx).step().clone());
    let asks_name = typed && !step.is_live();
    let (title, detail) = if asks_name {
        JoinStep::Idle.words()
    } else {
        step.words()
    };
    let field = view
        .sync
        .join
        .name
        .as_ref()
        .filter(|_| asks_name)
        .map(|input| {
            div()
                .debug_selector(|| "sync-join-name".into())
                .mt(px(space::L))
                .child(text_field(input, &p, matches!(step, JoinStep::Over(_))))
        });
    let mut buttons = vec![button(
        view,
        "sync-join-cancel",
        "Cancel",
        ButtonKind::Plain,
        false,
        cmd("close"),
    )];
    if asks_name {
        buttons.push(button(
            view,
            "sync-join-go",
            "Connect",
            ButtonKind::Primary,
            typed_location(view, cx).is_none(),
            cmd("joinGo"),
        ));
    } else if !step.is_live() {
        buttons.push(button(
            view,
            "sync-join-again",
            "Try Again",
            ButtonKind::Primary,
            false,
            cmd("joinAgain"),
        ));
    }
    let phrase = button(
        view,
        "sync-join-phrase",
        "Use Recovery Phrase…",
        ButtonKind::Plain,
        location_of(view, cx).is_none(),
        cmd("joinPhrase"),
    );
    Dialog::sheet("sync-join-sheet", SheetSize::M, &p)
        .on_dismiss(view.emit.dismiss(command("close")))
        .child(sheet_title(
            title,
            (!detail.is_empty()).then(|| detail.into()),
            None,
            &p,
        ))
        .children(field)
        .children(step_body(&step, &p).map(|body| div().mt(px(space::L)).child(body)))
        .child(dialog_actions(Some(phrase), None, buttons, &p))
        .into_any_element()
}
