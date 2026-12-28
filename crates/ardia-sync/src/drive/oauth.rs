use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use reqwest::{Method, StatusCode};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use url::Url;
use zeroize::Zeroizing;

use super::{Backoff, Entry, METADATA_LIMIT, Problem, endpoint, http, valid_id};
use crate::oauth::is_plain_token;
use crate::oauth::redirect::{Page, Redirect};

const SCOPE: &str = "https://www.googleapis.com/auth/drive.appdata";
const AUTH: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN: &str = "https://oauth2.googleapis.com/token";
const CLIENT_ID: Option<&str> = option_env!("ARDIA_GOOGLE_DRIVE_MAC_CLIENT_ID");
const CLIENT_SECRET: Option<&str> = option_env!("ARDIA_GOOGLE_DRIVE_MAC_CLIENT_SECRET");
const ACCESS_TIMEOUT: Duration = Duration::from_secs(12);
const AUTH_TIMEOUT: Duration = Duration::from_secs(180);
const REDIRECT: Page = Page {
    service: "Google Drive",
    host: "127.0.0.1",
    path: "/ardia-drive",
};

pub(crate) fn configured() -> bool {
    ardia_state::sync_api::google_drive_offered()
}

type Registry = Mutex<BTreeMap<(String, String), Arc<Credentials>>>;
static SESSIONS: LazyLock<Registry> = LazyLock::new(Registry::default);

pub(crate) trait RefreshTokenStore: Send + Sync {
    fn load(&self, service: &str, account: &str) -> Option<Zeroizing<Vec<u8>>>;
    fn save(&self, service: &str, account: &str, value: &[u8]) -> bool;
    fn delete(&self, service: &str, account: &str) -> bool;
}

pub(crate) struct PlatformRefreshTokenStore;

pub(super) fn service_for_directory(directory: &Path) -> String {
    let hash = Sha256::digest(directory.as_os_str().as_encoded_bytes());
    format!("Gaz Sync Google Drive {hash:x}")
}

pub(crate) struct Credentials {
    service: String,
    account: String,
    tokens: Arc<dyn RefreshTokenStore>,
    custom_tokens: bool,
    state: Mutex<State>,
    pub(super) backoff: Mutex<Backoff>,
    pub(super) last_read: Mutex<BTreeMap<String, String>>,
    pub(super) waiting_scopes: Mutex<VecDeque<String>>,
    pub(super) rejected_copies: Mutex<HashMap<Entry, Instant>>,
}

#[derive(Default)]
struct State {
    token: Option<AccessToken>,
    reconnect: bool,
    first_401: bool,
}

struct AccessToken {
    value: Zeroizing<String>,
    until: Instant,
}

impl Credentials {
    pub fn for_directory(directory: &Path, account: &str) -> Arc<Self> {
        let service = service_for_directory(directory);
        let key = (service.clone(), account.to_owned());
        SESSIONS
            .lock()
            .entry(key)
            .or_insert_with(|| {
                Arc::new(Self {
                    service,
                    account: account.to_owned(),
                    tokens: Arc::new(PlatformRefreshTokenStore),
                    custom_tokens: false,
                    state: Mutex::default(),
                    backoff: Mutex::default(),
                    last_read: Mutex::default(),
                    waiting_scopes: Mutex::default(),
                    rejected_copies: Mutex::default(),
                })
            })
            .clone()
    }

    #[cfg(test)]
    pub(super) fn with_store(
        directory: &Path,
        account: &str,
        tokens: Arc<dyn RefreshTokenStore>,
    ) -> Arc<Self> {
        Arc::new(Self {
            service: service_for_directory(directory),
            account: account.to_owned(),
            tokens,
            custom_tokens: true,
            state: Mutex::default(),
            backoff: Mutex::default(),
            last_read: Mutex::default(),
            waiting_scopes: Mutex::default(),
            rejected_copies: Mutex::default(),
        })
    }

    pub fn needs_access(&self) -> bool {
        (!self.custom_tokens && !configured()) || self.state.lock().reconnect
    }

    pub fn authorize(
        directory: &Path,
        expected: Option<&str>,
        open: impl FnOnce(&str),
    ) -> Result<Grant, String> {
        if !configured() {
            return Err("Google Drive sign-in isn’t configured in this build.".into());
        }
        let redirect = Redirect::listen(REDIRECT, 0)?;
        let state = uuid::Uuid::new_v4().simple().to_string();
        let verifier = crate::oauth::pkce_verifier();
        let address = redirect.address();
        let challenge = crate::oauth::pkce_challenge(&verifier);
        let mut consent = Url::parse(AUTH).expect("Google authorization endpoint");
        consent.query_pairs_mut().extend_pairs([
            ("client_id", CLIENT_ID.unwrap_or_default()),
            ("redirect_uri", &address),
            ("response_type", "code"),
            ("scope", SCOPE),
            ("state", &state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("access_type", "offline"),
            ("prompt", "consent select_account"),
        ]);
        open(consent.as_str());
        let code = redirect.receive(&state, AUTH_TIMEOUT)?;
        let at = Instant::now() + ACCESS_TIMEOUT;
        let tokens = exchange(
            at,
            &[
                ("grant_type", "authorization_code"),
                ("code", code.as_str()),
                ("redirect_uri", &address),
                ("code_verifier", &verifier),
            ],
            true,
        )
        .map_err(|problem| problem.to_string())?;
        let account =
            read_account(at, &tokens.access_token).map_err(|problem| problem.to_string())?;
        if expected.is_some_and(|expected| account != expected) {
            return Err("Choose the Google account you originally used for sync.".into());
        }
        let token = tokens.access();
        let refresh = tokens.refresh_token.filter(|refresh| is_plain_token(refresh)).ok_or("Google didn’t return permission to sync in the background. Reconnect Google Drive and try again.")?;
        let session = Self::for_directory(directory, &account);
        Ok(Grant {
            session,
            token,
            refresh: Zeroizing::new(refresh),
            account,
        })
    }

    pub fn token(&self, at: Instant) -> Result<Zeroizing<String>, Problem> {
        #[cfg(test)]
        if super::tests::active() && !self.custom_tokens {
            return self.token_from(
                at,
                || Some(Zeroizing::new(b"refresh-test".to_vec())),
                |_| true,
            );
        }
        if !self.custom_tokens && !configured() {
            return Err(Problem::Access);
        }
        self.token_from(
            at,
            || self.tokens.load(&self.service, &self.account),
            |bytes| self.tokens.save(&self.service, &self.account, bytes),
        )
    }

    fn token_from(
        &self,
        at: Instant,
        load: impl FnOnce() -> Option<Zeroizing<Vec<u8>>>,
        store: impl FnOnce(&[u8]) -> bool,
    ) -> Result<Zeroizing<String>, Problem> {
        let mut state = self.state.lock();
        if state.reconnect {
            return Err(Problem::Access);
        }
        if let Some(token) = state
            .token
            .as_ref()
            .filter(|token| token.until > Instant::now())
        {
            return Ok(token.value.clone());
        }
        let loaded = load()
            .and_then(|bytes| is_plain_token(std::str::from_utf8(&bytes).ok()?).then_some(bytes));
        let outcome = (|| {
            let refresh = loaded
                .as_ref()
                .and_then(|bytes| std::str::from_utf8(bytes).ok())
                .ok_or(Problem::Access)?;
            let tokens = exchange(
                at,
                &[("grant_type", "refresh_token"), ("refresh_token", refresh)],
                false,
            )?;
            let actual = read_account(at, &tokens.access_token)?;
            if self.account != actual {
                return Err(Problem::Access);
            }
            if let Some(rotated) = tokens.refresh_token.as_ref()
                && (!is_plain_token(rotated) || !store(rotated.as_bytes()))
            {
                return Err(Problem::Access);
            }
            Ok(tokens.access())
        })();
        match outcome {
            Ok(token) => {
                let value = token.value.clone();
                state.token = Some(token);
                Ok(value)
            }
            Err(Problem::Access) => {
                Self::lost(&mut state);
                Err(Problem::Access)
            }
            Err(problem) => Err(problem),
        }
    }

    pub fn refused(&self, status: StatusCode, token: &str) {
        let mut state = self.state.lock();
        if state
            .token
            .as_ref()
            .is_none_or(|current| current.value.as_str() != token)
        {
            return;
        }
        state.token = None;
        if status == StatusCode::UNAUTHORIZED && !state.first_401 {
            state.first_401 = true;
        } else {
            Self::lost(&mut state);
        }
    }

    fn lost(state: &mut State) {
        if !state.reconnect {
            ardia_telemetry::counts::count("sync_drive_access_lost");
        }
        state.reconnect = true;
    }

    pub fn forget(&self) -> bool {
        *self.state.lock() = State::default();
        *self.backoff.lock() = Backoff::default();
        self.tokens.delete(&self.service, &self.account)
    }
}

pub(crate) struct Grant {
    session: Arc<Credentials>,
    token: AccessToken,
    refresh: Zeroizing<String>,
    pub account: String,
}

impl Grant {
    pub fn save(self) -> Result<(), String> {
        let mut state = self.session.state.lock();
        if !self.session.tokens.save(
            &self.session.service,
            &self.account,
            self.refresh.as_bytes(),
        ) {
            return Err("Gaz couldn’t save Google Drive access in Keychain.".into());
        }
        *state = State {
            token: Some(self.token),
            ..State::default()
        };
        *self.session.backoff.lock() = Backoff::default();
        Ok(())
    }
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: u64,
    scope: Option<String>,
    token_type: String,
}

impl Tokens {
    fn access(&self) -> AccessToken {
        let seconds = self.expires_in.saturating_sub(30).min(86_400);
        AccessToken {
            value: Zeroizing::new(self.access_token.clone()),
            until: Instant::now() + Duration::from_secs(seconds),
        }
    }
}

fn exchange(at: Instant, fields: &[(&str, &str)], require_scope: bool) -> Result<Tokens, Problem> {
    let mut form = fields.to_vec();
    let clients = (CLIENT_ID, CLIENT_SECRET);
    #[cfg(test)]
    let clients = if super::tests::active() {
        (Some("client-test"), Some("secret-test"))
    } else {
        clients
    };
    form.extend([
        ("client_id", clients.0.ok_or(Problem::Access)?),
        ("client_secret", clients.1.ok_or(Problem::Access)?),
    ]);
    let request = crate::oauth::form(&form);
    let response = http(
        at,
        Method::POST,
        Url::parse(TOKEN).expect("Google token endpoint"),
        &[("content-type", "application/x-www-form-urlencoded")],
        Some(request.into_bytes()),
        METADATA_LIMIT,
        false,
    )?;
    if response.status == StatusCode::UNAUTHORIZED
        || response.status == StatusCode::FORBIDDEN
        || response.status == StatusCode::BAD_REQUEST
            && response
                .json()
                .ok()
                .and_then(|reply| {
                    reply
                        .get("error")
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned)
                })
                .is_some_and(|error| {
                    matches!(
                        error.as_str(),
                        "invalid_grant" | "invalid_client" | "access_denied"
                    )
                })
    {
        return Err(Problem::Access);
    }
    if !response.status.is_success() {
        return Err(Problem::Unavailable);
    }
    let tokens: Tokens = serde_json::from_slice(&response.body).map_err(|_| Problem::Invalid)?;
    if !is_plain_token(&tokens.access_token)
        || !tokens.token_type.eq_ignore_ascii_case("bearer")
        || tokens.scope.as_ref().map_or(require_scope, |scope| {
            !scope.split_whitespace().any(|scope| scope == SCOPE)
        })
    {
        return Err(Problem::Access);
    }
    Ok(tokens)
}

fn read_account(at: Instant, token: &str) -> Result<String, Problem> {
    let bearer = format!("Bearer {token}");
    let response = http(
        at,
        Method::GET,
        endpoint("drive/v3/about", &[("fields", "user(permissionId)")]),
        &[("authorization", &bearer)],
        None,
        METADATA_LIMIT,
        false,
    )?;
    if response.status == StatusCode::FORBIDDEN
        && super::has_reason(
            &response,
            &[
                "storageQuotaExceeded",
                "dailyLimitExceeded",
                "activeItemCreationLimitExceeded",
            ],
        )
    {
        return Err(Problem::Quota);
    }
    if response.status == StatusCode::UNAUTHORIZED
        || response.status == StatusCode::FORBIDDEN && !super::is_rate_limit(&response)
    {
        return Err(Problem::Access);
    }
    if !response.status.is_success() {
        return Err(Problem::Unavailable);
    }
    let value = response.json()?;
    value
        .pointer("/user/permissionId")
        .and_then(serde_json::Value::as_str)
        .filter(|id| valid_id(id))
        .map(str::to_owned)
        .ok_or(Problem::Invalid)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    #[derive(Default)]
    pub(crate) struct MemoryRefreshTokenStore {
        entries: Mutex<BTreeMap<(String, String), Vec<u8>>>,
        fail_save: Mutex<bool>,
        fail_delete: Mutex<bool>,
    }

    impl MemoryRefreshTokenStore {
        pub(crate) fn set_fail_save(&self, fail: bool) {
            *self.fail_save.lock() = fail;
        }

        pub(crate) fn set_fail_delete(&self, fail: bool) {
            *self.fail_delete.lock() = fail;
        }

        pub(crate) fn snapshot(&self, service: &str, account: &str) -> Option<Vec<u8>> {
            self.entries
                .lock()
                .get(&(service.to_owned(), account.to_owned()))
                .cloned()
        }
    }

    impl RefreshTokenStore for MemoryRefreshTokenStore {
        fn load(&self, service: &str, account: &str) -> Option<Zeroizing<Vec<u8>>> {
            self.entries
                .lock()
                .get(&(service.to_owned(), account.to_owned()))
                .cloned()
                .map(Zeroizing::new)
        }

        fn save(&self, service: &str, account: &str, value: &[u8]) -> bool {
            if *self.fail_save.lock() {
                return false;
            }
            self.entries
                .lock()
                .insert((service.to_owned(), account.to_owned()), value.to_vec());
            true
        }

        fn delete(&self, service: &str, account: &str) -> bool {
            if *self.fail_delete.lock() {
                return false;
            }
            self.entries
                .lock()
                .remove(&(service.to_owned(), account.to_owned()));
            true
        }
    }

    #[test]
    fn grant_save_and_forget_route_through_injected_refresh_store() {
        let directory = tempfile::tempdir().unwrap();
        let store = Arc::new(MemoryRefreshTokenStore::default());
        let service = service_for_directory(directory.path());
        assert!(service.starts_with("Gaz Sync Google Drive "));
        let session = Credentials::with_store(directory.path(), "acct-1", store.clone());

        store.set_fail_save(true);
        let failed = Grant {
            session: session.clone(),
            token: AccessToken {
                value: Zeroizing::new("access-1".into()),
                until: Instant::now() + Duration::from_secs(300),
            },
            refresh: Zeroizing::new("refresh-1".into()),
            account: "acct-1".into(),
        };
        assert!(failed.save().is_err());
        assert_eq!(store.snapshot(&service, "acct-1"), None);

        store.set_fail_save(false);
        let grant = Grant {
            session: session.clone(),
            token: AccessToken {
                value: Zeroizing::new("access-1".into()),
                until: Instant::now() + Duration::from_secs(300),
            },
            refresh: Zeroizing::new("refresh-1".into()),
            account: "acct-1".into(),
        };
        grant.save().unwrap();
        assert_eq!(
            store.snapshot(&service, "acct-1").as_deref(),
            Some(b"refresh-1".as_slice())
        );
        assert_eq!(
            session
                .token(Instant::now() + Duration::from_secs(5))
                .unwrap()
                .as_str(),
            "access-1"
        );
        assert!(!session.needs_access());

        store.set_fail_delete(true);
        assert!(!session.forget());
        assert_eq!(
            store.snapshot(&service, "acct-1").as_deref(),
            Some(b"refresh-1".as_slice())
        );

        store.set_fail_delete(false);
        assert!(session.forget());
        assert_eq!(store.snapshot(&service, "acct-1"), None);
    }
}
