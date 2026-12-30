mod adding;
mod codes;
mod parts;

use std::sync::Arc;
use std::time::Duration;

use ardia_state::windows::Popover;
use ardia_state::{TabId, WindowId};
use gpui::{
    AnyElement, App, AppContext, Context, Entity, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, Render, ScrollHandle, Styled, Subscription, Task, Window,
};

use crate::authenticator::{
    AuthenticatorAnswer, AuthenticatorCall, AuthenticatorProblem, AuthenticatorView, Phase,
    Preview, Secret, SheetKind,
};
use crate::host::UiHost;
use crate::host_data::{HostLink, HostTopics};
use crate::look::{Look, Palette};
use crate::msg::{Emit, Msg};
use crate::primitives::text_input::{InputEvent, TextInput, focus_input, text_field_style};
use crate::primitives::tokens::radius;
use crate::scale::px;
use crate::settings::SettingsDestination;
use ardia_theme::tokens::popover_width;

pub const AUTHENTICATOR_POPOVER: &str = "authenticator";
pub const WIDTH: f32 = popover_width::M;
pub const SEARCH_FROM: usize = 6;

pub fn toggle() -> Msg {
    Msg::TogglePopover(Popover::Custom(AUTHENTICATOR_POPOVER.to_owned()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asking {
    Password,
    Device,
    Page,
    Add,
}

#[derive(Clone, Debug, Default, PartialEq)]
enum Page {
    #[default]
    Codes,
    Adding,
    Found(Preview),
}

pub struct AuthenticatorPanel {
    host: Arc<dyn UiHost>,
    window_id: WindowId,
    emit: Emit,
    tab: Option<TabId>,
    here: Vec<String>,
    just_added: Vec<String>,
    password: Entity<TextInput>,
    search: Entity<TextInput>,
    issuer: Entity<TextInput>,
    name: Entity<TextInput>,
    key: Entity<TextInput>,
    for_this_site: bool,
    page: Page,
    asking: Option<Asking>,
    turn: u64,
    problem: Option<AuthenticatorProblem>,
    copied: Option<String>,
    picked: usize,
    open: bool,
    asked_device: bool,
    phase: Phase,
    scroll: ScrollHandle,
    focus: FocusHandle,
    copied_task: Option<Task<()>>,
    tick: Option<Task<()>>,
    _inputs: Vec<Subscription>,
    _host: HostLink,
}

impl AuthenticatorPanel {
    pub fn new(
        host: Arc<dyn UiHost>,
        window_id: WindowId,
        emit: Emit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = |placeholder: &'static str, cx: &mut Context<Self>| {
            cx.new(|cx| TextInput::exact(placeholder, cx).labelled(crate::i18n::t(placeholder)))
        };
        let password = field("Authenticator password", cx);
        password.update(cx, |input, cx| input.set_secure(true, cx));
        let search = field("Search codes", cx);
        let issuer = field("Name, like GitHub", cx);
        let name = field("Username or email", cx);
        let key = field("Setup key", cx);
        let mut inputs = Vec::new();
        for input in [&password, &search, &issuer, &name, &key] {
            inputs.push(cx.subscribe_in(input, window, Self::on_input));
        }
        let host_link = HostLink::new(
            host.host_signal(),
            HostTopics::AUTHENTICATOR,
            window,
            cx,
            |view, _, window, cx| view.follow(window, cx),
        );
        AuthenticatorPanel {
            host,
            window_id,
            emit,
            tab: None,
            here: Vec::new(),
            just_added: Vec::new(),
            password,
            search,
            issuer,
            name,
            key,
            for_this_site: true,
            page: Page::default(),
            asking: None,
            turn: 0,
            problem: None,
            copied: None,
            picked: 0,
            open: false,
            asked_device: false,
            phase: Phase::Loading,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            copied_task: None,
            tick: None,
            _inputs: inputs,
            _host: host_link,
        }
    }

    pub fn keeps_open(&self) -> bool {
        self.asking == Some(Asking::Device)
    }

    pub fn show(&mut self, tab: &TabId, window: &mut Window, cx: &mut Context<Self>) {
        let moved = self.tab.as_ref() != Some(tab);
        if moved {
            self.tab = Some(tab.clone());
            self.page = Page::Codes;
            self.problem = None;
            self.just_added.clear();
            self.look_up_site();
        }
        if self.open {
            return;
        }
        self.open = true;
        self.asked_device = false;
        self.phase = Phase::Loading;
        self.scroll.set_offset(Default::default());
        self.host.authenticator_opened();
        cx.defer_in(window, |view, window, cx| {
            window.focus(&view.focus, cx);
            view.follow(window, cx);
        });
    }

    pub fn hide(&mut self, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        self.open = false;
        self.turn += 1;
        self.asking = None;
        self.problem = None;
        self.copied = None;
        self.copied_task = None;
        self.tick = None;
        self.page = Page::Codes;
        self.picked = 0;
        self.just_added.clear();
        self.clear(cx);
        cx.notify();
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        for input in [
            &self.password,
            &self.search,
            &self.issuer,
            &self.name,
            &self.key,
        ] {
            input.update(cx, |input, cx| input.set_text("", false, cx));
        }
        self.for_this_site = true;
    }

    fn look_up_site(&mut self) {
        let Some(tab) = &self.tab else {
            return;
        };
        self.here = self.host.authenticator_accounts_for(tab);
        for id in &self.just_added {
            if !self.here.contains(id) {
                self.here.push(id.clone());
            }
        }
    }

    fn view(&self) -> Arc<AuthenticatorView> {
        self.host.authenticator().unwrap_or_default()
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        let view = self.view();
        self.look_up_site();
        let changed = std::mem::replace(&mut self.phase, view.phase) != view.phase;
        if changed {
            self.page = Page::Codes;
            self.picked = 0;
            self.clear(cx);
            match view.phase {
                Phase::Locked => {
                    focus_input(&self.password, window, cx);
                    if view.device_opens().is_some() && !self.asked_device {
                        self.unlock_with_device(window, cx);
                    }
                }
                Phase::Open => {
                    self.asked_device = true;
                    self.problem = None;
                    self.focus_codes(&view, window, cx);
                }
                _ => {}
            }
        }
        match view.phase {
            Phase::Open => self.keep_ticking(cx),
            _ => self.tick = None,
        }
        cx.notify();
    }

    fn focus_codes(&self, view: &AuthenticatorView, window: &mut Window, cx: &mut Context<Self>) {
        match view.entries.len() >= SEARCH_FROM {
            true => focus_input(&self.search, window, cx),
            false => window.focus(&self.focus, cx),
        }
    }

    fn keep_ticking(&mut self, cx: &mut Context<Self>) {
        if self.tick.is_some() {
            return;
        }
        self.tick = Some(cx.spawn(async move |view, cx| {
            loop {
                let into = ardia_state::store::now_ms().rem_euclid(1000);
                let left = Duration::from_millis(u64::try_from(1000 - into).unwrap_or(1000));
                cx.background_executor().timer(left).await;
                if view.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        }));
    }

    fn ask(
        &mut self,
        asking: Asking,
        call: AuthenticatorCall,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, AuthenticatorAnswer, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.asking.is_some() {
            return;
        }
        self.turn += 1;
        let turn = self.turn;
        self.asking = Some(asking);
        self.problem = None;
        let reply = self.host.authenticator_call(call);
        cx.spawn_in(window, async move |view, cx| {
            let outcome = reply.await.unwrap_or(Err(AuthenticatorProblem::Stopped));
            let _ = view.update_in(cx, |view, window, cx| {
                if view.turn != turn {
                    return;
                }
                view.asking = None;
                match outcome {
                    Ok(answer) => then(view, answer, window, cx),
                    Err(AuthenticatorProblem::Cancelled) => {}
                    Err(problem) => view.problem = Some(problem),
                }
                view.follow(window, cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn unlock_with_device(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.asked_device = true;
        self.ask(
            Asking::Device,
            AuthenticatorCall::UnlockWithDevice,
            window,
            cx,
            |_, _, _, _| {},
        );
    }

    fn unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let password = Secret::new(self.password.read(cx).text());
        if password.expose().is_empty() {
            return;
        }
        self.ask(
            Asking::Password,
            AuthenticatorCall::Unlock { password },
            window,
            cx,
            |_, _, _, _| {},
        );
    }

    fn copy(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.host.copy_authenticator_code(id) {
            return;
        }
        self.copied = Some(id.to_owned());
        self.copied_task = Some(cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(ardia_theme::motion::COPY_FEEDBACK)
                .await;
            let _ = view.update(cx, |view, cx| {
                view.copied = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn close(&self, window: &mut Window, cx: &mut App) {
        self.emit.send(Msg::CloseOverlays, window, cx);
    }

    fn open_settings(&self, sheet: Option<SheetKind>, window: &mut Window, cx: &mut App) {
        crate::authenticator::sheets::want(sheet, cx);
        self.emit.send(Msg::CloseOverlays, window, cx);
        self.emit.send(
            Msg::SettingsTo(SettingsDestination::authenticator()),
            window,
            cx,
        );
    }

    fn on_input(
        &mut self,
        input: &Entity<TextInput>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.host.authenticator_used();
        match event {
            InputEvent::Changed { .. } => {
                self.problem = None;
                if *input == self.search {
                    self.picked = 0;
                    self.scroll.set_offset(Default::default());
                }
                cx.notify();
            }
            InputEvent::Submit(_) if *input == self.password => self.unlock(window, cx),
            InputEvent::Submit(_) if *input == self.search => self.copy_picked(cx),
            InputEvent::Submit(_) => self.add_by_key(window, cx),
            InputEvent::Cancel if self.page != Page::Codes => self.back_to_codes(window, cx),
            InputEvent::Cancel => {
                let emit = self.emit.clone();
                cx.defer_in(window, move |_, window, cx| {
                    emit.send(Msg::CloseOverlays, window, cx)
                });
            }
            InputEvent::Up if *input == self.search => self.move_pick(-1, cx),
            InputEvent::Down if *input == self.search => self.move_pick(1, cx),
            _ => {}
        }
    }

    fn back_to_codes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.turn += 1;
        self.asking = None;
        self.problem = None;
        self.page = Page::Codes;
        self.clear(cx);
        let view = self.view();
        self.focus_codes(&view, window, cx);
        cx.notify();
    }

    fn body(&self, view: &AuthenticatorView, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        match (view.phase, &self.page) {
            (Phase::Loading, _) => parts::waiting(p),
            (Phase::Missing, _) => self.set_up(p, cx),
            (Phase::Damaged | Phase::TooNew, _) => self.unusable(view.phase, p, cx),
            (Phase::Locked, _) => self.locked(view, p, cx),
            (Phase::Open, Page::Codes) => self.codes(view, p, cx),
            (Phase::Open, Page::Adding) => self.adding(p, cx),
            (Phase::Open, Page::Found(found)) => self.found(found, p, cx),
        }
    }
}

impl Render for AuthenticatorPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.host.store().snapshot();
        let look = Look::new(&state, self.window_id.as_str(), window.appearance());
        let style = text_field_style(&look);
        for input in [
            &self.password,
            &self.search,
            &self.issuer,
            &self.name,
            &self.key,
        ] {
            input.update(cx, |input, cx| input.set_style(style, cx));
        }
        let p = look.p;
        let view = self.view();
        let body = self.body(&view, &p, cx);
        let cancel = cx.listener(|view, _: &crate::keybindings::Dismiss, window, cx| {
            match view.page != Page::Codes {
                true => view.back_to_codes(window, cx),
                false => view.close(window, cx),
            }
        });
        p.popover_panel("authenticator-panel", radius::card())
            .debug_selector(|| "authenticator-panel".into())
            .track_focus(&self.focus)
            .on_action(cancel)
            .w(px(WIDTH))
            .flex()
            .flex_col()
            .text_color(p.text)
            .child(body)
    }
}
