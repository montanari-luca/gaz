use gpui::{Context, Entity, Subscription, Window, prelude::*};
use serde_json::Map;

use super::OnboardingWindowView;
use super::flow::{QuestionId, Step, SyncOffer};
use crate::host_data::SyncStatus;
use crate::platform_copy::SECRET_STORE;
use crate::primitives::text_input::{InputEvent, InputStyle, TextInput, focus_input};
use crate::sync_api::{
    PhraseText, SyncAction, SyncAnswer, SyncState, WORDS, phrase_problem_text, phrase_word_count,
    relay_called, relay_sign_in_offered,
};
use crate::sync_join::{Join, JoinStep};

mod view;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    SetUp,
    Connect,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Offer,
    SetUp,
    SettingUp,
    Found(String),
    On,
    Connect {
        typed: bool,
    },
    Phrase {
        location: String,
        busy: bool,
    },
    Here,
}

#[derive(Default)]
pub struct SyncStep {
    pub pick: Option<Pick>,
    pub phase: Phase,
    pub problem: Option<String>,
    pub saved: Option<String>,
    pub input: Option<Entity<TextInput>>,
    pub by_token: bool,
    pub join: Option<Entity<Join>>,
    input_watch: Option<Subscription>,
    join_watch: Option<Subscription>,
}

impl SyncStep {
    pub fn is_settled(&self) -> bool {
        matches!(self.phase, Phase::Offer | Phase::On | Phase::Here)
    }

    pub fn is_busy(&self) -> bool {
        matches!(
            self.phase,
            Phase::SettingUp | Phase::Phrase { busy: true, .. }
        )
    }

    pub fn is_done(&self) -> bool {
        matches!(self.phase, Phase::On | Phase::Here)
    }

    fn text(&self, cx: &gpui::App) -> String {
        self.input
            .as_ref()
            .map(|input| input.read(cx).text().trim().to_owned())
            .unwrap_or_default()
    }

    fn join_step(&self, cx: &gpui::App) -> JoinStep {
        self.join
            .as_ref()
            .map_or(JoinStep::Idle, |join| join.read(cx).step().clone())
    }

    fn location(&self, cx: &gpui::App) -> Option<String> {
        let typed = matches!(self.phase, Phase::Connect { typed: true });
        if typed && !self.join_step(cx).is_live() {
            return relay_called(&self.text(cx));
        }
        self.join.as_ref()?.read(cx).location().map(str::to_owned)
    }

    fn go(&mut self, phase: Phase) {
        self.phase = phase;
        self.problem = None;
        self.by_token = false;
        self.input = None;
        self.input_watch = None;
        self.join = None;
        self.join_watch = None;
    }
}

fn offered(status: &SyncStatus) -> bool {
    status.loaded && !status.enabled && status.engine.state != SyncState::Unavailable
}

impl OnboardingWindowView {
    pub(crate) fn sync_offer_now(&self) -> SyncOffer {
        if self.sync_step.phase == Phase::Here {
            SyncOffer::Joined
        } else if !self.flow.redo
            && (self.flow.step == Step::Sync
                || self.sync_step.phase != Phase::Offer
                || offered(&self.sync_status))
        {
            SyncOffer::Offered
        } else {
            SyncOffer::Hidden
        }
    }

    pub(crate) fn follow_sync(&mut self, cx: &mut Context<Self>) {
        self.sync_status = self.host.sync_status();
        if !self.sync_status.enabled || self.sync_step.phase != Phase::Offer || self.flow.redo {
            return;
        }
        if self.sync_status.joining {
            self.arrive(cx);
            return;
        }
        self.flow.prefill_preset = false;
        if self.flow.step == Step::Sync {
            self.flow.go_to(Step::Layout, 0);
        }
    }

    fn ask_sync(
        &mut self,
        action: SyncAction,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, SyncAnswer, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let reply = self.host.sync_action(action);
        cx.spawn_in(window, async move |this, cx| {
            let answer = reply
                .await
                .unwrap_or_else(|_| SyncAnswer::Failed("the browser didn't answer".to_owned()));
            let _ = this.update_in(cx, |this, window, cx| {
                then(this, answer, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn sync_input(
        &mut self,
        placeholder: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ink = self.ink();
        let secure = self.sync_step.phase == Phase::SetUp;
        let multiline = matches!(self.sync_step.phase, Phase::Phrase { .. });
        let input = cx.new(|cx| {
            let input = TextInput::exact(placeholder, cx);
            let mut input = if multiline { input.multiline() } else { input };
            input.set_label(placeholder);
            input.set_style(
                InputStyle {
                    text: ink.title,
                    placeholder: ink.steps,
                    caret: ink.title,
                    selection: ink.p.selection,
                    ..InputStyle::default()
                },
                cx,
            );
            input.set_secure(secure, cx);
            input
        });
        self.sync_step.input_watch = Some(cx.subscribe_in(
            &input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Changed { .. } => {
                    this.sync_step.problem = None;
                    if let Some(join) = this.sync_step.join.clone() {
                        join.update(cx, |join, _| join.leave());
                    }
                    cx.notify();
                }
                InputEvent::Submit(_) => this.sync_forward(window, cx),
                _ => {}
            },
        ));
        focus_input(&input, window, cx);
        self.sync_step.input = Some(input);
    }

    fn sync_connect(
        &mut self,
        location: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let typed = location.is_none();
        self.sync_step.go(Phase::Connect { typed });
        let host = self.host.clone();
        let join = cx.new(|cx| Join::new(host, cx));
        self.sync_step.join_watch = Some(cx.observe_in(&join, window, |this, join, window, cx| {
            if *join.read(cx).step() == JoinStep::Joined {
                this.sync_joined(window, cx);
            }
            cx.notify();
        }));
        self.sync_step.join = Some(join.clone());
        match location {
            Some(location) => join.update(cx, |join, cx| join.ask(location, cx)),
            None => self.sync_input("Relay name", window, cx),
        }
    }

    fn sync_joined(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_status = self.host.sync_status();
        window.focus(&self.focus_handle_of(), cx);
        self.arrive(cx);
    }

    fn arrive(&mut self, cx: &mut Context<Self>) {
        self.sync_step.go(Phase::Here);
        self.flow.prefill_preset = false;
        let flow_cx = self.context();
        self.flow.settle(&flow_cx);
        self.sync_counting = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(crate::sync_join::POLL).await;
                let is_shown = this.update(cx, |this, cx| {
                    cx.notify();
                    this.flow.step == Step::Sync
                });
                if !matches!(is_shown, Ok(true)) {
                    break;
                }
            }
        }));
        cx.notify();
    }

    fn sync_by_token(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sync_step.phase != Phase::SetUp {
            return;
        }
        self.sync_step.by_token = true;
        self.sync_step.problem = None;
        self.sync_input("Cloudflare token", window, cx);
        cx.notify();
    }

    fn set_up_relay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let token = self.sync_step.text(cx);
        let by_token = self.sync_step.by_token;
        if token.is_empty() && by_token {
            return;
        }
        self.sync_step.phase = Phase::SettingUp;
        self.sync_step.problem = None;
        let action = SyncAction::SetUpRelay {
            token: by_token.then_some(PhraseText(token)),
            start_over: false,
        };
        self.ask_sync(action, window, cx, |this, answer, window, cx| {
            if this.sync_step.phase != Phase::SettingUp {
                return;
            }
            match answer {
                SyncAnswer::RelayFound(location) => this.sync_step.go(Phase::Found(location)),
                SyncAnswer::Failed(problem) => {
                    this.sync_step.phase = Phase::SetUp;
                    this.sync_step.problem = Some(problem);
                }
                _ => {
                    this.sync_step.go(Phase::On);
                    window.focus(&this.focus_handle_of(), cx);
                }
            }
        });
    }

    fn submit_sync_phrase(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.sync_step.text(cx);
        let Phase::Phrase { location, busy } = &mut self.sync_step.phase else {
            return;
        };
        if *busy || phrase_word_count(&text) != WORDS {
            return;
        }
        *busy = true;
        let action = SyncAction::EnterPhrase {
            folder: location.clone(),
            phrase: PhraseText(text),
        };
        self.sync_step.problem = None;
        self.ask_sync(action, window, cx, |this, answer, window, cx| {
            let problem = match answer {
                SyncAnswer::Phrase(Err(problem)) => {
                    Some(phrase_problem_text(&problem, SECRET_STORE))
                }
                SyncAnswer::Failed(problem) => Some(problem),
                _ => None,
            };
            match problem {
                None => this.sync_joined(window, cx),
                Some(problem) => {
                    if let Phase::Phrase { busy, .. } = &mut this.sync_step.phase {
                        *busy = false;
                        this.sync_step.problem = Some(problem);
                    }
                }
            }
        });
    }

    pub(crate) fn sync_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.sync_step.phase.clone() {
            Phase::Offer => match self.sync_step.pick {
                Some(Pick::SetUp) => {
                    self.sync_step.go(Phase::SetUp);
                    if !relay_sign_in_offered() {
                        self.sync_by_token(window, cx);
                    }
                }
                Some(Pick::Connect) => self.sync_connect(None, window, cx),
                None => {}
            },
            Phase::SetUp => self.set_up_relay(window, cx),
            Phase::SettingUp => {}
            Phase::Found(location) => {
                self.forget_relay_login();
                self.sync_connect(Some(location), window, cx);
            }
            Phase::Connect { .. } => {
                let location = self.sync_step.location(cx);
                if let (Some(location), Some(join)) = (location, self.sync_step.join.clone())
                    && !join.read(cx).step().is_live()
                {
                    join.update(cx, |join, cx| join.ask(location, cx));
                }
            }
            Phase::Phrase { .. } => self.submit_sync_phrase(window, cx),
            Phase::On | Phase::Here => {
                let picked = if self.sync_step.phase == Phase::On {
                    "Sync through your own Cloudflare account"
                } else {
                    "Synced with your other devices"
                };
                let picked = vec![picked.to_owned()];
                self.confirm(QuestionId::Sync, Map::new(), picked, window, cx);
                return;
            }
        }
        cx.notify();
    }

    fn forget_relay_login(&self) {
        drop(self.host.sync_action(SyncAction::ForgetRelayLogin));
    }

    pub(crate) fn sync_key_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sync_step.is_done() {
            self.sync_forward(window, cx);
        } else if !self.sync_step.is_busy() {
            self.skip(false, window, cx);
        }
    }

    pub(crate) fn sync_back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.sync_step.is_busy() {
            return true;
        }
        match self.sync_step.phase {
            Phase::Offer | Phase::On => return false,
            Phase::SettingUp | Phase::Here => return true,
            Phase::SetUp | Phase::Found(_) => self.forget_relay_login(),
            Phase::Connect { .. } | Phase::Phrase { .. } => {}
        }
        self.sync_step.go(Phase::Offer);
        window.focus(&self.focus_handle_of(), cx);
        cx.notify();
        true
    }

    pub(crate) fn leave_sync_step(&mut self) {
        match self.sync_step.phase {
            Phase::SettingUp | Phase::On | Phase::Here => return,
            Phase::SetUp | Phase::Found(_) => self.forget_relay_login(),
            Phase::Offer | Phase::Connect { .. } | Phase::Phrase { .. } => {}
        }
        self.sync_step = SyncStep::default();
    }
}
