use std::sync::Arc;

use ardia_state::TabId;
use futures::channel::oneshot;

use crate::authenticator::offer::CodeOffer;
use crate::authenticator::{
    AuthenticatorCall, AuthenticatorReply, AuthenticatorView, Secret, ShownCode,
};

pub trait AuthenticatorHost {
    fn authenticator(&self) -> Option<Arc<AuthenticatorView>> {
        None
    }

    fn authenticator_opened(&self) {}

    fn authenticator_used(&self) {}

    fn take_setup_link(&self) -> Option<Secret> {
        None
    }

    fn lock_authenticator(&self) {}

    fn authenticator_code(&self, id: &str) -> Option<ShownCode> {
        let _ = id;
        None
    }

    fn copy_authenticator_code(&self, id: &str) -> bool {
        let _ = id;
        false
    }

    fn copy_authenticator_secret(&self, secret: Secret) {
        let _ = secret;
    }

    fn authenticator_accounts_for(&self, tab: &TabId) -> Vec<String> {
        let _ = tab;
        Vec::new()
    }

    fn code_offer(&self, tab: &TabId) -> Option<CodeOffer> {
        let _ = tab;
        None
    }

    fn put_code_offer_aside(&self, tab: &TabId) {
        let _ = tab;
    }

    fn authenticator_call(&self, call: AuthenticatorCall) -> AuthenticatorReply {
        let _ = call;
        oneshot::channel().1
    }
}
