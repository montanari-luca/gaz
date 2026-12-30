use std::collections::VecDeque;
use std::sync::Arc;

use ardia_state::TabId;
use futures::channel::oneshot;

use super::MockUiHost;
use crate::authenticator::offer::CodeOffer;
use crate::authenticator::{
    AuthenticatorAnswer, AuthenticatorCall, AuthenticatorHost, AuthenticatorProblem,
    AuthenticatorReply, AuthenticatorView, Phase, Secret, ShownCode,
};
use crate::host_data::HostTopics;

type Outcome = Result<AuthenticatorAnswer, AuthenticatorProblem>;

#[derive(Default)]
pub struct MockAuthenticator {
    view: Option<Arc<AuthenticatorView>>,
    here: Vec<String>,
    answers: VecDeque<Outcome>,
    waiting: Option<Vec<oneshot::Sender<Outcome>>>,
    calls: Vec<AuthenticatorCall>,
    copied: Vec<String>,
    secrets: Vec<Secret>,
    offer: Option<(TabId, CodeOffer)>,
    aside: Vec<TabId>,
    link: Option<Secret>,
}

impl MockUiHost {
    pub fn set_authenticator(&self, view: AuthenticatorView) {
        self.recorded.lock().authenticator.view = Some(Arc::new(view));
        self.signal.emit(HostTopics::AUTHENTICATOR);
    }

    pub fn set_authenticator_here(&self, ids: &[&str]) {
        self.recorded.lock().authenticator.here = ids.iter().map(|id| (*id).to_owned()).collect();
    }

    pub fn set_code_offer(&self, offer: Option<(TabId, CodeOffer)>) {
        self.recorded.lock().authenticator.offer = offer;
        self.signal.emit(HostTopics::SITE);
    }

    pub fn code_offers_put_aside(&self) -> Vec<TabId> {
        self.recorded.lock().authenticator.aside.clone()
    }

    pub(super) fn shown_code_offer(&self, tab: &TabId) -> Option<CodeOffer> {
        let recorded = self.recorded.lock();
        let (owner, offer) = recorded.authenticator.offer.as_ref()?;
        (owner == tab).then(|| offer.clone())
    }

    pub(super) fn note_code_offer_aside(&self, tab: &TabId) {
        self.recorded.lock().authenticator.aside.push(tab.clone());
        self.set_code_offer(None);
    }

    pub fn set_setup_link(&self, link: &str) {
        self.recorded.lock().authenticator.link = Some(Secret::new(link));
    }

    pub fn queue_authenticator(&self, outcome: Outcome) {
        self.recorded
            .lock()
            .authenticator
            .answers
            .push_back(outcome);
    }

    pub fn hold_authenticator_answers(&self) {
        self.recorded.lock().authenticator.waiting = Some(Vec::new());
    }

    pub fn release_authenticator_answers(&self, outcome: Outcome) {
        let waiting = self.recorded.lock().authenticator.waiting.take();
        for sender in waiting.unwrap_or_default() {
            let _ = sender.send(outcome.clone());
        }
    }

    pub fn authenticator_calls(&self) -> Vec<AuthenticatorCall> {
        self.recorded.lock().authenticator.calls.clone()
    }

    pub fn authenticator_copies(&self) -> Vec<String> {
        self.recorded.lock().authenticator.copied.clone()
    }

    pub fn authenticator_secrets_copied(&self) -> Vec<Secret> {
        self.recorded.lock().authenticator.secrets.clone()
    }

    pub(super) fn shown_authenticator(&self) -> Option<Arc<AuthenticatorView>> {
        self.recorded.lock().authenticator.view.clone()
    }

    pub(super) fn authenticator_here(&self) -> Vec<String> {
        self.recorded.lock().authenticator.here.clone()
    }

    pub(super) fn set_authenticator_phase(&self, phase: Phase) {
        let shown = self.shown_authenticator();
        if let Some(view) = shown.filter(|view| view.phase != phase) {
            self.set_authenticator(AuthenticatorView {
                phase,
                ..view.as_ref().clone()
            });
        }
    }

    pub(super) fn shown_authenticator_code(&self, id: &str) -> Option<ShownCode> {
        let view = self.shown_authenticator()?;
        (view.phase == Phase::Open && view.entry(id).is_some()).then(|| ShownCode {
            text: Secret::new("123456"),
            remaining: 20,
            period: 30,
        })
    }

    pub(super) fn note_authenticator_copy(&self, id: &str) -> bool {
        let shown = self.shown_authenticator_code(id).is_some();
        if shown {
            let mut recorded = self.recorded.lock();
            recorded.authenticator.copied.push(id.to_owned());
        }
        shown
    }

    pub(super) fn note_authenticator_secret(&self, secret: Secret) {
        self.recorded.lock().authenticator.secrets.push(secret);
    }

    pub(super) fn answer_authenticator(&self, call: AuthenticatorCall) -> AuthenticatorReply {
        let (sender, reply) = oneshot::channel();
        let opens = matches!(
            call,
            AuthenticatorCall::Unlock { .. } | AuthenticatorCall::UnlockWithDevice
        );
        let outcome = {
            let mut recorded = self.recorded.lock();
            let desk = &mut recorded.authenticator;
            desk.calls.push(call);
            if let Some(waiting) = &mut desk.waiting {
                waiting.push(sender);
                return reply;
            }
            desk.answers
                .pop_front()
                .unwrap_or(Ok(AuthenticatorAnswer::Done))
        };
        if opens && outcome.is_ok() {
            self.set_authenticator_phase(Phase::Open);
        }
        let _ = sender.send(outcome);
        reply
    }
}

impl AuthenticatorHost for MockUiHost {
    fn authenticator(&self) -> Option<Arc<AuthenticatorView>> {
        self.shown_authenticator()
    }

    fn take_setup_link(&self) -> Option<Secret> {
        self.recorded.lock().authenticator.link.take()
    }

    fn lock_authenticator(&self) {
        self.set_authenticator_phase(Phase::Locked);
    }

    fn authenticator_code(&self, id: &str) -> Option<ShownCode> {
        self.shown_authenticator_code(id)
    }

    fn copy_authenticator_code(&self, id: &str) -> bool {
        self.note_authenticator_copy(id)
    }

    fn copy_authenticator_secret(&self, secret: Secret) {
        self.note_authenticator_secret(secret);
    }

    fn authenticator_accounts_for(&self, _tab: &TabId) -> Vec<String> {
        self.authenticator_here()
    }

    fn code_offer(&self, tab: &TabId) -> Option<CodeOffer> {
        self.shown_code_offer(tab)
    }

    fn put_code_offer_aside(&self, tab: &TabId) {
        self.note_code_offer_aside(tab);
    }

    fn authenticator_call(&self, call: AuthenticatorCall) -> AuthenticatorReply {
        self.answer_authenticator(call)
    }
}
