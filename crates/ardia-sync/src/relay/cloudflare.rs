use std::time::{Duration, Instant};

use ardia_state::sync_api::relay_url;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use url::Url;

const API: &str = "https://api.cloudflare.com/client/v4/";
const SCRIPT: &str = include_str!("../../../../apps/relay/src/relay.mjs");
const MODULE: &str = "relay.mjs";
const NAME: &str = "gaz-relay";
const COMPATIBILITY_DATE: &str = "2026-08-01";
const FIRST_MIGRATION: &str = "v1";
const REPLY_LIMIT: usize = 4 * 1024 * 1024;
const ASK_WAIT: Duration = Duration::from_secs(30);
const READY_WAIT: Duration = Duration::from_secs(180);
const READY_PAUSE: Duration = Duration::from_secs(3);
const NEW_NAME_PAUSE: Duration = Duration::from_secs(30);
const NO_SUBDOMAIN: u64 = 10_007;
const NAME_TAKEN: u64 = 10_031;
const PERMISSIONS: &str =
    r#"[{"key":"workers_scripts","type":"edit"},{"key":"account_settings","type":"read"}]"#;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum Problem {
    #[error("Cloudflare can’t be reached. Check your connection and try again.")]
    Unavailable,
    #[error("Cloudflare didn’t accept this token. Create a new one and try again.")]
    Token,
    #[error("This token can’t set up a relay. Create one with the link in Gaz.")]
    Permission,
    #[error("This token can’t open a Cloudflare account.")]
    NoAccount,
    #[error("This token opens several Cloudflare accounts. Create one for a single account.")]
    ManyAccounts,
    #[error("Your relay is set up but isn’t answering yet. Try again in a few minutes.")]
    NotReady,
    #[error("Cloudflare refused the setup: {0}")]
    Refused(String),
}

pub fn token_page() -> String {
    let mut page = Url::parse("https://dash.cloudflare.com/profile/api-tokens")
        .expect("Cloudflare's token page");
    page.query_pairs_mut().extend_pairs([
        ("permissionGroupKeys", PERMISSIONS),
        ("accountId", "*"),
        ("zoneId", "all"),
        ("name", "Gaz relay setup"),
    ]);
    page.into()
}

pub(crate) struct Cloudflare<'a> {
    token: &'a str,
    api: Url,
    account: String,
}

struct Name {
    text: String,
    is_new: bool,
}

pub(crate) struct Published {
    pub(crate) address: String,
    pub(crate) settles_in: Duration,
}

struct Failure {
    status: StatusCode,
    code: Option<u64>,
    message: String,
}

impl From<Failure> for Problem {
    fn from(failure: Failure) -> Self {
        match failure.status {
            StatusCode::UNAUTHORIZED | StatusCode::BAD_REQUEST
                if matches!(failure.code, Some(1000 | 6003 | 6111 | 9106 | 10_001)) =>
            {
                Self::Token
            }
            StatusCode::UNAUTHORIZED => Self::Token,
            StatusCode::FORBIDDEN => Self::Permission,
            status if status.is_server_error() => Self::Unavailable,
            _ => Self::Refused(failure.message),
        }
    }
}

impl<'a> Cloudflare<'a> {
    pub(crate) fn open(token: &'a str) -> Result<Self, Problem> {
        Self::open_at(token, Url::parse(API).expect("Cloudflare's API address"))
    }

    pub(super) fn open_at(token: &'a str, api: Url) -> Result<Self, Problem> {
        if !crate::oauth::is_plain_token(token) {
            return Err(Problem::Token);
        }
        let mut cloudflare = Self {
            token,
            api,
            account: String::new(),
        };
        cloudflare.account = cloudflare.only_account()?;
        Ok(cloudflare)
    }

    pub(crate) fn find(&self) -> Result<Option<String>, Problem> {
        let scripts = self.ask(Method::GET, "workers/scripts", None)?;
        let scripts = scripts
            .as_array()
            .ok_or_else(|| Problem::Refused("the list of Workers can’t be read".into()))?;
        let held = scripts
            .iter()
            .any(|script| script.get("id").and_then(Value::as_str) == Some(NAME));
        if !held {
            return Ok(None);
        }
        self.name().and_then(|name| address(&name.text)).map(Some)
    }

    pub(crate) fn publish(&self, token_hash: &str) -> Result<Published, Problem> {
        let name = self.name()?;
        let address = address(&name.text)?;
        self.upload(token_hash)?;
        let public = json!({"enabled": true, "previews_enabled": false});
        let opened = self.ask(
            Method::POST,
            &format!("workers/scripts/{NAME}/subdomain"),
            Some(as_json(&public)),
        );
        if let Err(failure) = opened {
            let _ = self.remove();
            return Err(failure.into());
        }
        Ok(Published {
            address,
            settles_in: if name.is_new {
                NEW_NAME_PAUSE
            } else {
                Duration::ZERO
            },
        })
    }

    pub(crate) fn remove(&self) -> Result<(), Problem> {
        let script = format!("workers/scripts/{NAME}?force=true");
        self.ask(Method::DELETE, &script, None)?;
        Ok(())
    }

    fn only_account(&self) -> Result<String, Problem> {
        let accounts = self.ask_at("accounts?per_page=50", Method::GET, None)?;
        let ids: Vec<_> = accounts
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|account| account.get("id")?.as_str())
            .filter(|id| id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .collect();
        match ids[..] {
            [] => Err(Problem::NoAccount),
            [id] => Ok(id.to_owned()),
            _ => Err(Problem::ManyAccounts),
        }
    }

    fn name(&self) -> Result<Name, Problem> {
        let held = match self.ask(Method::GET, "workers/subdomain", None) {
            Ok(held) => subdomain(&held).map(str::to_owned),
            Err(failure) if failure.code == Some(NO_SUBDOMAIN) => None,
            Err(failure) => return Err(failure.into()),
        };
        match held {
            Some(text) => Ok(Name {
                text,
                is_new: false,
            }),
            None => self.register(),
        }
    }

    fn register(&self) -> Result<Name, Problem> {
        for _ in 0..3 {
            let id = uuid::Uuid::new_v4().simple().to_string();
            let text = format!("gaz-{}", &id[..10]);
            let wanted = as_json(&json!({ "subdomain": text }));
            match self.ask(Method::PUT, "workers/subdomain", Some(wanted)) {
                Ok(made) => {
                    let text = subdomain(&made).map_or(text, str::to_owned);
                    return Ok(Name { text, is_new: true });
                }
                Err(failure) if failure.code == Some(NAME_TAKEN) => {}
                Err(failure) => return Err(failure.into()),
            }
        }
        Err(Problem::Unavailable)
    }

    fn upload(&self, token_hash: &str) -> Result<(), Problem> {
        let metadata = json!({
            "main_module": MODULE,
            "compatibility_date": COMPATIBILITY_DATE,
            "bindings": [
                {"type": "durable_object_namespace", "name": "RELAY", "class_name": "Relay"},
                {"type": "plain_text", "name": "TOKEN_HASH", "text": token_hash},
            ],
            "migrations": {
                "new_tag": FIRST_MIGRATION,
                "steps": [{"new_sqlite_classes": ["Relay"]}],
            },
        });
        let boundary = format!("gaz-{}", uuid::Uuid::new_v4().simple());
        let body = [
            part(
                &boundary,
                "metadata",
                None,
                "application/json",
                &metadata.to_string(),
            ),
            part(
                &boundary,
                MODULE,
                Some(MODULE),
                "application/javascript+module",
                SCRIPT,
            ),
            format!("--{boundary}--\r\n"),
        ]
        .concat();
        let kind = format!("multipart/form-data; boundary={boundary}");
        let script = format!("workers/scripts/{NAME}");
        self.ask(Method::PUT, &script, Some((kind, body.into_bytes())))?;
        Ok(())
    }

    fn ask(
        &self,
        method: Method,
        path: &str,
        body: Option<(String, Vec<u8>)>,
    ) -> Result<Value, Failure> {
        let path = format!("accounts/{}/{path}", self.account);
        self.ask_at(&path, method, body)
    }

    fn ask_at(
        &self,
        path: &str,
        method: Method,
        body: Option<(String, Vec<u8>)>,
    ) -> Result<Value, Failure> {
        let failed = |status| Failure {
            status,
            code: None,
            message: "the answer can’t be read".to_owned(),
        };
        let url = self
            .api
            .join(path)
            .map_err(|_| failed(StatusCode::BAD_REQUEST))?;
        let (status, reply) = send(method, url, Some(self.token), body, REPLY_LIMIT)
            .map_err(|()| failed(StatusCode::SERVICE_UNAVAILABLE))?;
        let mut reply = serde_json::from_slice::<Value>(&reply).map_err(|_| {
            failed(if status.is_success() {
                StatusCode::BAD_GATEWAY
            } else {
                status
            })
        })?;
        if status.is_success() && reply.get("success") == Some(&Value::Bool(true)) {
            return Ok(reply["result"].take());
        }
        let error = reply.pointer("/errors/0");
        Err(Failure {
            status,
            code: error.and_then(|error| error.get("code")?.as_u64()),
            message: error
                .and_then(|error| error.get("message")?.as_str())
                .unwrap_or("no reason given")
                .chars()
                .filter(|c| !c.is_control())
                .take(200)
                .collect(),
        })
    }
}

fn address(name: &str) -> Result<String, Problem> {
    let address = format!("{NAME}.{name}.workers.dev");
    relay_url(&address)
        .map(|_| address)
        .ok_or_else(|| Problem::Refused("the relay’s address can’t be used".into()))
}

pub(crate) fn wait_until_ready(published: &Published) -> Result<(), Problem> {
    let url = relay_url(&published.address)
        .and_then(|url| Url::parse(&url).ok())
        .ok_or(Problem::NotReady)?;
    let until = Instant::now() + published.settles_in + READY_WAIT;
    std::thread::sleep(published.settles_in);
    while !is_relay(&url) {
        if Instant::now() + READY_PAUSE >= until {
            return Err(Problem::NotReady);
        }
        std::thread::sleep(READY_PAUSE);
    }
    Ok(())
}

fn is_relay(url: &Url) -> bool {
    let Ok((StatusCode::OK, reply)) = send(Method::GET, url.clone(), None, None, 1024) else {
        return false;
    };
    serde_json::from_slice::<Value>(&reply)
        .is_ok_and(|reply| reply.get("relay").and_then(Value::as_str) == Some("gaz"))
}

fn subdomain(answer: &Value) -> Option<&str> {
    answer
        .get("subdomain")?
        .as_str()
        .filter(|name| !name.is_empty())
}

fn as_json(value: &Value) -> (String, Vec<u8>) {
    (
        "application/json".to_owned(),
        value.to_string().into_bytes(),
    )
}

fn part(boundary: &str, name: &str, file: Option<&str>, kind: &str, body: &str) -> String {
    let file = file.map_or_else(String::new, |file| format!("; filename=\"{file}\""));
    format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"{file}\r\nContent-Type: {kind}\r\n\r\n{body}\r\n"
    )
}

pub(super) fn send(
    method: Method,
    url: Url,
    token: Option<&str>,
    body: Option<(String, Vec<u8>)>,
    cap: usize,
) -> Result<(StatusCode, Vec<u8>), ()> {
    let (runtime, client) = crate::http_client::HTTP.as_ref().ok_or(())?;
    let mut request = client.request(method, url).timeout(ASK_WAIT);
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    if let Some((kind, body)) = body {
        request = request.header("content-type", kind).body(body);
    }
    runtime.block_on(async move {
        let mut answer = request.send().await.map_err(drop)?;
        let status = answer.status();
        let mut reply = Vec::new();
        while let Some(chunk) = answer.chunk().await.map_err(drop)? {
            if reply.len() + chunk.len() > cap {
                return Err(());
            }
            reply.extend_from_slice(&chunk);
        }
        Ok((status, reply))
    })
}
