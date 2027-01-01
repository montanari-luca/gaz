use gpui::{
    AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, div, prelude::*,
};

use super::super::OnboardingWindowView;
use super::super::parts;
use super::{Phase, Pick};
use crate::platform_copy::COMPUTER_TITLE;
use crate::primitives::controls::{Notice, NoticeTone, flow_buttons, text_field_box};
use crate::primitives::text_input::multiline_text_field;
use crate::primitives::tokens::{line_height, space, type_size};
use crate::scale::px;
use crate::settings::sync_sheets::relay::{BY_TOKEN, FIRST_STEP, INTRO, SECOND_STEP, WAITING};
use crate::settings::sync_sheets::saved_label;
use crate::sync_api::{SyncAction, SyncAnswer, WORDS, phrase_word_count};
use crate::sync_join::{JoinStep, arrival_list, step_body};

impl OnboardingWindowView {
    fn sync_text(&self, text: impl Into<SharedString>) -> AnyElement {
        div()
            .text_size(px(type_size::small()))
            .line_height(px(line_height::PROSE_SMALL))
            .text_color(self.ink().subtitle)
            .child(crate::i18n::shared(text.into()))
            .into_any_element()
    }

    fn sync_field(&self) -> Option<AnyElement> {
        let input = self.sync_step.input.as_ref()?;
        let invalid = self.sync_step.problem.is_some();
        let p = self.ink().p;
        let field = if matches!(self.sync_step.phase, Phase::Phrase { .. }) {
            multiline_text_field(input, &p, invalid).font_family(crate::look::mono_font())
        } else {
            text_field_box(input, &p, invalid)
                .h(px(super::super::setup_screen::CODE_FIELD_HEIGHT))
                .child(div().flex_1().min_w_0().child(input.clone()))
        };
        Some(
            div()
                .debug_selector(|| "onboarding-sync-field".into())
                .child(field)
                .into_any_element(),
        )
    }

    fn sync_offer(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let ink = self.ink();
        let pick = self.sync_step.pick;
        let cards = [
            (
                Pick::SetUp,
                "onboarding-sync-set-up",
                "Set up sync with Cloudflare",
            ),
            (
                Pick::Connect,
                "onboarding-sync-connect",
                "Connect to a device that already has Gaz",
            ),
        ]
        .map(|(choice, id, title)| {
            let click = self.listen(cx, move |this, _, cx| {
                this.sync_step.pick = Some(choice);
                cx.notify();
            });
            div()
                .debug_selector(move || id.into())
                .child(parts::option_radio(
                    id,
                    crate::i18n::t(title),
                    pick == Some(choice),
                    &ink,
                    click,
                ))
                .into_any_element()
        });
        let hint = match pick {
            None => "Sync is end-to-end encrypted. You can also turn it on later in Settings.",
            Some(Pick::SetUp) => INTRO,
            Some(Pick::Connect) => {
                "Approve this device on the other one, and your things come over."
            }
        };
        vec![
            div()
                .flex()
                .flex_col()
                .gap(px(space::M))
                .children(cards)
                .into_any_element(),
            self.sync_text(hint),
        ]
    }

    fn sync_token_body(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut body = vec![self.sync_text(INTRO)];
        if self.sync_step.by_token {
            let page = self.listen(cx, |this, window, cx| {
                this.ask_sync(SyncAction::OpenRelayTokenPage, window, cx, |_, _, _, _| {})
            });
            body.push(self.sync_text(FIRST_STEP));
            body.push(self.sync_button("onboarding-sync-page", "Open Cloudflare", page));
            body.push(self.sync_text(SECOND_STEP));
            body.extend(self.sync_field());
        } else if self.sync_step.phase == Phase::SetUp {
            let by_token = self.listen(cx, |this, window, cx| this.sync_by_token(window, cx));
            body.push(self.sync_button("onboarding-sync-by-token", BY_TOKEN, by_token));
        }
        body
    }

    fn sync_button(
        &self,
        id: &'static str,
        title: impl Into<SharedString>,
        click: parts::Click,
    ) -> AnyElement {
        div()
            .flex()
            .debug_selector(move || id.into())
            .child(flow_buttons::secondary_button(
                id,
                crate::i18n::shared(title.into()),
                false,
                &self.ink().actions,
                click,
            ))
            .into_any_element()
    }

    fn sync_connect_body(&mut self, step: &JoinStep, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let ink = self.ink();
        let mut body = Vec::new();
        let asks_name =
            matches!(self.sync_step.phase, Phase::Connect { typed: true }) && !step.is_live();
        let (_, detail) = if asks_name {
            JoinStep::Idle.words()
        } else {
            step.words()
        };
        if !detail.is_empty() {
            body.push(self.sync_text(detail));
        }
        if asks_name {
            body.extend(self.sync_field());
        }
        body.extend(step_body(step, &ink.p));
        if self.sync_step.location(cx).is_some() {
            let phrase = self.listen(cx, |this, window, cx| {
                if let Some(location) = this.sync_step.location(cx) {
                    this.sync_step.go(Phase::Phrase {
                        location,
                        busy: false,
                    });
                    this.sync_input("Enter your 24-word recovery phrase", window, cx);
                    cx.notify();
                }
            });
            body.push(self.sync_button("onboarding-sync-phrase", "Use Recovery Phrase…", phrase));
        }
        body
    }

    fn sync_kit_body(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let save = self.listen(cx, |this, window, cx| {
            let action = SyncAction::SaveRecoveryKit { text: false };
            this.ask_sync(action, window, cx, |this, answer, _, _| match answer {
                SyncAnswer::Path(Some(path)) => {
                    this.sync_step.saved = Some(path);
                    this.sync_step.problem = None;
                }
                SyncAnswer::Failed(problem) => this.sync_step.problem = Some(problem),
                _ => {}
            });
        });
        let mut body = vec![
            self.sync_text("Save a copy of your Recovery Kit to another device or to the cloud. You’ll need it if you lose access to this device."),
            self.sync_button("onboarding-sync-kit", "Save Recovery Kit", save),
        ];
        if let Some(path) = &self.sync_step.saved {
            body.push(self.sync_text(format!("Saved to {}.", saved_label(path))));
        }
        body
    }

    fn sync_here_body(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let ink = self.ink();
        let mut body = vec![arrival_list(self.host.as_ref(), &self.sync_status, &ink.p)];
        let addable: Vec<(String, String)> = self
            .sync_status
            .engine
            .remote_profiles
            .iter()
            .filter(|profile| !profile.waiting)
            .map(|profile| (profile.sync_id.clone(), profile.name.clone()))
            .collect();
        if !addable.is_empty() {
            let names: Vec<&str> = addable.iter().map(|(_, name)| name.as_str()).collect();
            body.push(self.sync_text(crate::i18n::tf(
                "Also on your other devices: {names}",
                &[("names", &names.join(", "))],
            )));
            let add = self.listen(cx, move |this, window, cx| {
                for (id, _) in &addable {
                    let action = SyncAction::AddRemoteProfile(id.clone());
                    this.ask_sync(action, window, cx, |_, _, _, _| {});
                }
            });
            body.push(self.sync_button("onboarding-sync-add", "Add All", add));
        }
        body
    }

    pub(crate) fn sync_section(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let step = self.sync_step.join_step(cx);
        let (title, mut body): (SharedString, Vec<AnyElement>) =
            match self.sync_step.phase.clone() {
                Phase::Offer => (
                    crate::i18n::t("Use Gaz on more than one device?").into(),
                    self.sync_offer(cx),
                ),
                Phase::SetUp => (
                    crate::i18n::t("Set Up with Cloudflare").into(),
                    self.sync_token_body(cx),
                ),
                Phase::SettingUp => (
                    crate::i18n::t("Set Up with Cloudflare").into(),
                    vec![
                        Notice::new(
                            "onboarding-sync-working",
                            NoticeTone::Info,
                            WAITING,
                            &self.ink().p,
                        )
                        .into_any_element(),
                    ],
                ),
                Phase::Found(_) => (
                    crate::i18n::t("You Already Have a Relay").into(),
                    vec![self.sync_text(
                        "Another device set it up. Connect this one and approve it there.",
                    )],
                ),
                Phase::On => (
                    crate::i18n::t("Save Your Recovery Kit").into(),
                    self.sync_kit_body(cx),
                ),
                Phase::Connect { typed } => {
                    let (title, _) = if typed && !step.is_live() {
                        JoinStep::Idle.words()
                    } else {
                        step.words()
                    };
                    (
                        crate::i18n::t(title).into(),
                        self.sync_connect_body(&step, cx),
                    )
                }
                Phase::Phrase { .. } => (
                    crate::i18n::t("Connect with Recovery Phrase").into(),
                    self.sync_field().into_iter().collect(),
                ),
                Phase::Here => (
                    crate::i18n::shared(format!("This {COMPUTER_TITLE} Is Syncing").into()),
                    self.sync_here_body(cx),
                ),
            };
        if let Some(problem) = self.sync_step.problem.clone() {
            body.push(
                Notice::new(
                    "onboarding-sync-problem",
                    NoticeTone::Error,
                    problem,
                    &self.ink().p,
                )
                .into_any_element(),
            );
        }
        super::super::screens::section_layout(&title, None, body, &self.ink())
    }

    fn sync_primary(&self, cx: &gpui::App) -> (&'static str, bool) {
        let step = self.sync_step.join_step(cx);
        match &self.sync_step.phase {
            Phase::Offer => ("Continue", self.sync_step.pick.is_some()),
            Phase::SetUp if !self.sync_step.by_token => ("Log In with Cloudflare", true),
            Phase::SetUp => ("Set Up", !self.sync_step.text(cx).is_empty()),
            Phase::SettingUp => ("Setting Up…", false),
            Phase::Found(_) => ("Connect", true),
            Phase::Connect { .. } if step.is_live() => ("Connecting…", false),
            Phase::Connect { typed: false } => ("Try Again", true),
            Phase::Connect { typed: true } => ("Connect", self.sync_step.location(cx).is_some()),
            Phase::Phrase { busy: true, .. } => ("Connecting…", false),
            Phase::Phrase { .. } => (
                "Connect",
                phrase_word_count(&self.sync_step.text(cx)) == WORDS,
            ),
            Phase::On | Phase::Here => ("Continue", true),
        }
    }

    pub(crate) fn sync_actions(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let ink = self.ink();
        let goes_back = !self.sync_step.is_busy() && self.sync_step.phase != Phase::Here;
        let back = goes_back.then(|| self.listen(cx, |this, window, cx| this.back(window, cx)));
        let (title, ready) = self.sync_primary(cx);
        let next = self.listen(cx, |this, window, cx| this.forward(window, cx));
        let mut out = vec![
            flow_buttons::back_button("onboarding-back", &ink.actions, back),
            div()
                .debug_selector(|| "onboarding-next".into())
                .child(flow_buttons::primary_button(
                    "onboarding-next",
                    crate::i18n::t(title),
                    false,
                    !ready,
                    &ink.actions,
                    next,
                ))
                .into_any_element(),
        ];
        if !self.sync_step.is_done() && !self.sync_step.is_busy() {
            let skip = self.listen(cx, |this, window, cx| this.skip(false, window, cx));
            out.push(flow_buttons::secondary_button(
                "onboarding-skip",
                "Skip",
                false,
                &ink.actions,
                skip,
            ));
        }
        out
    }
}
