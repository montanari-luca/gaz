use std::path::PathBuf;
use std::sync::Arc;

use futures::channel::oneshot;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, ExternalPaths, FocusHandle,
    Focusable, IntoElement, ParentElement, PathPromptOptions, PromptResponse, Render, SharedString,
    Styled, Subscription, Window, div, prelude::*,
};
use state::ProfileId;
use state::drops::{DropProblem, as_a_file, file_to_send};

use super::{Place, held, left_out, listed, places, recent, takes_files};
use crate::alert::{BUTTON_HEIGHT, window_palette};
use crate::host::UiHost;
use crate::host_data::{HostLink, HostTopics, SyncStatus};
use crate::i18n::{t, text, tf};
use crate::look::{Palette, ui_font};
use crate::primitives::a11y::{Accessible, Role};
use crate::primitives::controls::{ButtonKind, PopUp, PushButton, Select};
use crate::primitives::list::{Row, group};
use crate::primitives::sheets::{Dialog, dialog_title, sheet_message, sheet_note};
use crate::primitives::text_input::{
    InputEvent, InputStyle, TextInput, focus_input, multiline_text_field,
};
use crate::primitives::tokens::typography::TextRole;
use crate::primitives::tokens::{SheetSize, radius, space};
use crate::scale::px;
use crate::sync_api::{SendTo, SyncAction, SyncAnswer};
use crate::window::outside_drop::OutsideDrop as _;

const NOTHING: &str = "Write something first.";
const NOTHING_AT_ALL: &str = "Write something or choose a file first.";
const LONG_TEXT: &str = "Text this long goes as a file, and files need a relay of your own.";
const NEEDS_RELAY: &str =
    "Files need a relay of your own. Set one up in Settings › General › Sync.";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Load {
    #[default]
    Nothing,
    Text(String),
    File(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ended {
    Closed,
    Settings,
    Sent(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Chosen {
    path: PathBuf,
    size: Option<u64>,
}

pub struct SendSheet {
    pub(super) host: Arc<dyn UiHost>,
    pub(super) profile: ProfileId,
    status: SyncStatus,
    text: Entity<TextInput>,
    file: Option<Chosen>,
    to: Option<SendTo>,
    is_sending: bool,
    problem: Option<SharedString>,
    pub(super) copied: Option<String>,
    ended: Option<oneshot::Sender<Ended>>,
    focus: FocusHandle,
    p: Palette,
    _events: Subscription,
    _link: HostLink,
}

impl SendSheet {
    fn new(
        host: Arc<dyn UiHost>,
        profile: ProfileId,
        load: Load,
        ended: oneshot::Sender<Ended>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let p = window_palette(window, cx);
        let text = cx.new(|cx| {
            let mut input = TextInput::new(t("Text or a link"), cx)
                .labelled("Text")
                .multiline();
            input.set_style(InputStyle::palette(&p), cx);
            if let Load::Text(text) = &load {
                input.set_text(text.clone(), false, cx);
            }
            input
        });
        let events = cx.subscribe(&text, |view, _, event: &InputEvent, cx| match event {
            InputEvent::Submit(_) => view.send(cx),
            InputEvent::Cancel => view.close(cx),
            InputEvent::Changed { .. } if view.problem.take().is_some() => cx.notify(),
            _ => {}
        });
        let link = HostLink::new(
            host.host_signal(),
            HostTopics::SYNC,
            window,
            cx,
            |view, _, _, cx| {
                view.status = view.host.sync_status();
                cx.notify();
            },
        );
        let mut sheet = SendSheet {
            status: host.sync_status(),
            host,
            profile,
            text,
            file: None,
            to: None,
            is_sending: false,
            problem: None,
            copied: None,
            ended: Some(ended),
            focus: cx.focus_handle(),
            p,
            _events: events,
            _link: link,
        };
        if let Load::File(file) = load {
            sheet.choose(file, cx);
        }
        sheet
    }

    pub fn text(&self) -> &Entity<TextInput> {
        &self.text
    }

    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    pub fn file(&self) -> Option<&PathBuf> {
        self.file.as_ref().map(|file| &file.path)
    }

    fn places(&self) -> Vec<Place> {
        places(&self.status, &self.profile)
    }

    fn place(&self, places: &[Place]) -> usize {
        let chosen = places
            .iter()
            .position(|place| Some(&place.to) == self.to.as_ref());
        chosen.unwrap_or(0)
    }

    pub fn choose_place(&mut self, index: usize, cx: &mut Context<Self>) {
        self.to = self.places().get(index).map(|place| place.to.clone());
        cx.notify();
    }

    pub fn choose(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.problem = None;
        if !takes_files(&self.status, &self.profile) {
            self.problem = Some(text(NEEDS_RELAY));
            return cx.notify();
        }
        self.file = Some(Chosen {
            path: path.clone(),
            size: None,
        });
        let read = path.clone();
        let looked = cx.background_spawn(async move { file_to_send(&read) });
        cx.spawn(async move |this, cx| {
            let looked = looked.await;
            let _ = this.update(cx, |view, cx| view.looked_at(&path, looked, cx));
        })
        .detach();
        cx.notify();
    }

    fn looked_at(
        &mut self,
        path: &PathBuf,
        looked: Result<u64, DropProblem>,
        cx: &mut Context<Self>,
    ) {
        let Some(file) = self.file.as_mut().filter(|file| &file.path == path) else {
            return;
        };
        match looked {
            Ok(size) => file.size = Some(size),
            Err(problem) => {
                self.file = None;
                self.problem = Some(text(problem.text()));
            }
        }
        cx.notify();
    }

    fn put_file_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.file = None;
        self.problem = None;
        focus_input(&self.text, window, cx);
        cx.notify();
    }

    fn pick_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |view, cx| {
            let Some(path) = crate::file_prompt::chosen_path(paths, "file to send").await else {
                return;
            };
            let _ = view.update_in(cx, |view, window, cx| view.take(path, window, cx));
        })
        .detach();
    }

    fn take(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_sending || held(&self.status, &self.profile).is_some() {
            return;
        }
        self.choose(path, cx);
        if self.file.is_some() {
            window.focus(&self.focus, cx);
        }
    }

    fn asked(&self, to: SendTo, cx: &App) -> Result<SyncAction, SharedString> {
        let profile = self.profile.clone();
        let takes_files = takes_files(&self.status, &self.profile);
        if let Some(file) = &self.file {
            let path = file.path.clone();
            return Ok(SyncAction::SendFile { profile, path, to });
        }
        let written = self.text.read(cx).text();
        if written.trim().is_empty() {
            let missing = if takes_files { NOTHING_AT_ALL } else { NOTHING };
            return Err(text(missing));
        }
        if !takes_files && as_a_file(written).is_some() {
            return Err(text(LONG_TEXT));
        }
        Ok(SyncAction::SendText {
            profile,
            text: written.to_owned(),
            to,
        })
    }

    pub fn send(&mut self, cx: &mut Context<Self>) {
        if self.is_sending {
            return;
        }
        if let Some(held) = held(&self.status, &self.profile) {
            if held.is_settled_in_settings() {
                self.end(Ended::Settings, cx);
            }
            return;
        }
        let places = self.places();
        let Some(place) = places.get(self.place(&places)).cloned() else {
            return;
        };
        let action = match self.asked(place.to, cx) {
            Ok(action) => action,
            Err(problem) => {
                self.problem = Some(problem);
                return cx.notify();
            }
        };
        let is_file = self.file.is_some();
        self.problem = None;
        self.is_sending = true;
        let reply = self.host.sync_action(action);
        cx.spawn(async move |this, cx| {
            let sent = match reply.await {
                Ok(SyncAnswer::Sent(sent)) => sent,
                _ => Err(DropProblem::NotNow),
            };
            let _ = this.update(cx, |view, cx| {
                view.is_sending = false;
                view.status = view.host.sync_status();
                match sent {
                    Ok(()) if is_file => view.file = None,
                    Ok(()) => view.end(Ended::Sent(place.label), cx),
                    Err(problem) => view.problem = Some(text(problem.text())),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.end(Ended::Closed, cx);
    }

    fn end(&mut self, ended: Ended, cx: &mut Context<Self>) {
        if let Some(sender) = self.ended.take() {
            let _ = sender.send(ended);
        }
        cx.emit(PromptResponse(0));
    }

    fn chosen_file(&self, file: &Chosen, cx: &mut Context<Self>) -> AnyElement {
        let name = file.path.file_name().unwrap_or_default();
        let size = file
            .size
            .map_or_else(String::new, crate::report::format_bytes);
        let row = Row::new("send-file", &self.p)
            .title(name.to_string_lossy().into_owned())
            .description(size)
            .child(
                PushButton::new("send-file-remove", "Remove", &self.p)
                    .disabled(self.is_sending)
                    .on_click(cx.listener(|view, _, window, cx| view.put_file_back(window, cx))),
            );
        group(&self.p, [row.into_any_element()]).into_any_element()
    }

    fn file_offer(&self, cx: &mut Context<Self>) -> AnyElement {
        let choose = PushButton::new("send-choose-file", "Choose File…", &self.p)
            .on_click(cx.listener(|view, _, window, cx| view.pick_file(window, cx)));
        div()
            .debug_selector(|| "send-choose-file".into())
            .mt(px(space::M))
            .flex()
            .items_center()
            .gap(px(space::M))
            .child(choose)
            .child(
                TextRole::Supporting
                    .apply(div())
                    .flex_1()
                    .min_w_0()
                    .text_color(self.p.text_secondary)
                    .child(t("or drop one here, up to 100 MB")),
            )
            .into_any_element()
    }

    fn contents(&self, takes_files: bool, cx: &mut Context<Self>) -> AnyElement {
        if let Some(file) = &self.file {
            return self.chosen_file(file, cx);
        }
        let field = multiline_text_field(&self.text, &self.p, false);
        let offer = takes_files.then(|| self.file_offer(cx));
        div()
            .flex()
            .flex_col()
            .child(div().debug_selector(|| "send-text".into()).child(field))
            .children(offer)
            .into_any_element()
    }

    fn picker(&self, places: Vec<Place>, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.place(&places);
        let shown: Vec<SharedString> = places.into_iter().map(|p| p.label.into()).collect();
        let trigger = PopUp::raw(
            "send-place",
            "Send to",
            shown.get(selected).cloned().unwrap_or_default(),
            &self.p,
        );
        let view = cx.entity();
        let select = Select::new(
            trigger,
            shown.into_iter().map(|name| (name, None)).collect(),
            selected,
            move |index, _, cx| view.update(cx, |view, cx| view.choose_place(index, cx)),
        )
        .native_menu(self.host.clone());
        let row = Row::new("send-place-row", &self.p)
            .title("Send to")
            .child(div().debug_selector(|| "send-place".into()).child(select));
        group(&self.p, [row.into_any_element()]).into_any_element()
    }

    fn note(&self, takes_files: bool) -> Option<SharedString> {
        let missing = left_out(&self.status, &self.profile)
            .map(|names| tf("Not available yet on {names}.", &[("names", &names)]));
        let relay = (!takes_files).then(|| t(NEEDS_RELAY).to_owned());
        let notes: Vec<String> = missing.into_iter().chain(relay).collect();
        (!notes.is_empty()).then(|| notes.join(" ").into())
    }
}

impl EventEmitter<PromptResponse> for SendSheet {}

impl Focusable for SendSheet {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self.file {
            Some(_) => self.focus.clone(),
            None => self.text.read(cx).focus_handle(cx),
        }
    }
}

impl Render for SendSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        let glow = p.selection;
        let (width, _) = crate::scale::logical_size(window.viewport_size());
        let available = width * 0.9;
        let held = held(&self.status, &self.profile);
        let takes_files = takes_files(&self.status, &self.profile);
        let close = window.handler_for(&cx.entity(), |view: &mut Self, _, cx| view.close(cx));
        let submit = window.handler_for(&cx.entity(), |view: &mut Self, _, cx| view.send(cx));
        let confirm = match &held {
            Some(held) if held.is_settled_in_settings() => "Open Settings",
            _ if self.is_sending => "Sending…",
            _ => "Send",
        };
        let is_stuck = held.as_ref().is_some_and(|h| !h.is_settled_in_settings());
        let button = |id: &'static str, label: &'static str, is_main: bool| {
            let kind = if is_main {
                ButtonKind::Primary
            } else {
                ButtonKind::Plain
            };
            let press = cx.listener(move |view, _, _, cx| {
                if is_main {
                    view.send(cx);
                } else {
                    view.close(cx);
                }
            });
            div()
                .debug_selector(move || id.into())
                .flex_1()
                .flex()
                .flex_col()
                .child(
                    PushButton::new(id, label, &p)
                        .kind(kind)
                        .height(BUTTON_HEIGHT)
                        .disabled(is_main && (is_stuck || self.is_sending))
                        .on_click(press),
                )
        };
        let buttons = [
            button("send-close", "Close", false),
            button("send-go", confirm, true),
        ];
        let message = match (&self.problem, &held) {
            (Some(problem), _) => Some(
                sheet_message(p.destructive, "send-problem", problem.clone()).into_any_element(),
            ),
            (None, Some(held)) => Some(
                sheet_note(p.text_secondary)
                    .child(held.text())
                    .into_any_element(),
            ),
            (None, None) => self
                .note(takes_files)
                .map(|note| sheet_note(p.text_secondary).child(note).into_any_element()),
        };
        let body = held.is_none().then(|| {
            let places = self.places();
            div()
                .mt(px(space::L))
                .flex()
                .flex_col()
                .gap(px(space::L))
                .child(
                    div()
                        .id("send-contents")
                        .rounded(px(radius::card()))
                        .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(glow))
                        .child(self.contents(takes_files, cx)),
                )
                .child(self.picker(places, cx))
        });
        let items = listed(&self.status, &self.profile);
        let now = crate::sidebar::motion_clock::now_ms();
        let recent = recent::section(&items, now, self.copied.as_deref(), &p, cx);
        let title = text("Send to Device");
        let dialog = Dialog::sheet(("send-to-device", cx.entity_id()), SheetSize::M, &p)
            .max_width(available)
            .when(available < SheetSize::S.width(), |dialog| {
                dialog.pad(space::L)
            })
            .focus(&self.focus)
            .on_dismiss(close)
            .on_submit(submit)
            .child(dialog_title(title.clone(), None, None, &p))
            .children(body)
            .children(message)
            .children(recent)
            .child(
                div()
                    .mt(px(space::XL))
                    .flex()
                    .flex_none()
                    .gap(px(space::M))
                    .children(buttons),
            );
        div()
            .id("send-to-device")
            .occlude()
            .a11y(Role::AlertDialog, title)
            .size_full()
            .font_family(ui_font())
            .on_dropped_files(cx.listener(|view, paths: &ExternalPaths, window, cx| {
                if let Some(path) = paths.paths().first() {
                    view.take(path.clone(), window, cx);
                }
            }))
            .child(dialog)
    }
}

pub fn ask(
    host: Arc<dyn UiHost>,
    profile: ProfileId,
    load: Load,
    window: &mut Window,
    cx: &mut App,
) -> oneshot::Receiver<Ended> {
    let (ended, reply) = oneshot::channel();
    window.defer(cx, move |window, cx| {
        let view = cx.new(|cx| SendSheet::new(host, profile, load, ended, window, cx));
        drop(window.prompt_with_view(view, cx));
    });
    reply
}
