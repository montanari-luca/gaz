use std::time::Duration;

use reqwest::Method;
use serde_json::Value;
use url::Url;
use zeroize::Zeroizing;

use super::cloudflare::send;
use crate::oauth::redirect::{Page, Redirect};
use crate::oauth::{form, is_plain_token, pkce_challenge, pkce_verifier};

const CLIENT_ID: Option<&str> = option_env!("GAZ_CLOUDFLARE_CLIENT_ID");
const AUTH: &str = "https://dash.cloudflare.com/oauth2/auth";
const TOKEN: &str = "https://dash.cloudflare.com/oauth2/token";
const REVOKE: &str = "https://dash.cloudflare.com/oauth2/revoke";
const SCOPES: &str = "account.read workers-platform.write";
const PORT: u16 = 47_615;
const REPLY_LIMIT: usize = 64 * 1024;
const SIGN_IN_WAIT: Duration = Duration::from_secs(300);
const REDIRECT: Page = Page {
    service: "Cloudflare",
    host: "localhost",
    path: "/cloudflare",
};

pub(crate) fn offered() -> bool {
    CLIENT_ID.is_some_and(|id| !id.is_empty())
}

pub(crate) fn sign_in(open: impl FnOnce(&str)) -> Result<Zeroizing<String>, String> {
    let client = CLIENT_ID.unwrap_or_default();
    let redirect = Redirect::listen(REDIRECT, PORT)?;
    let address = redirect.address();
    let state = uuid::Uuid::new_v4().simple().to_string();
    let verifier = pkce_verifier();
    open(&consent(
        client,
        &address,
        &state,
        &pkce_challenge(&verifier),
    ));
    let code = redirect.receive(&state, SIGN_IN_WAIT)?;
    let fields = [
        ("grant_type", "authorization_code"),
        ("client_id", client),
        ("code", code.as_str()),
        ("redirect_uri", &address),
        ("code_verifier", &verifier),
    ];
    let failed = || "Cloudflare didn’t finish the sign-in. Try again.".to_owned();
    let reply = post(TOKEN, &fields).ok_or_else(failed)?;
    granted(&reply).ok_or_else(failed)
}

pub(crate) fn sign_out(token: &str) {
    let client = CLIENT_ID.unwrap_or_default();
    if post(REVOKE, &[("token", token), ("client_id", client)]).is_none() {
        log::warn!("[sync] Cloudflare didn't confirm the end of the relay sign-in");
    }
}

fn consent(client: &str, address: &str, state: &str, challenge: &str) -> String {
    let mut consent = Url::parse(AUTH).expect("Cloudflare's sign-in page");
    consent.query_pairs_mut().extend_pairs([
        ("client_id", client),
        ("redirect_uri", address),
        ("response_type", "code"),
        ("scope", SCOPES),
        ("state", state),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
    ]);
    consent.into()
}

fn granted(reply: &[u8]) -> Option<Zeroizing<String>> {
    let reply = serde_json::from_slice::<Value>(reply).ok()?;
    let is_bearer = reply
        .get("token_type")
        .and_then(Value::as_str)
        .is_some_and(|kind| kind.eq_ignore_ascii_case("bearer"));
    let token = reply.get("access_token")?.as_str()?;
    (is_bearer && is_plain_token(token)).then(|| Zeroizing::new(token.to_owned()))
}

fn post(url: &str, fields: &[(&str, &str)]) -> Option<Zeroizing<Vec<u8>>> {
    let body = (
        "application/x-www-form-urlencoded".to_owned(),
        form(fields).into_bytes(),
    );
    let url = Url::parse(url).ok()?;
    let (status, reply) = send(Method::POST, url, None, Some(body), REPLY_LIMIT).ok()?;
    let reply = Zeroizing::new(reply);
    status.is_success().then_some(reply)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sign_in_page_asks_for_no_more_than_the_setup_needs() {
        let page = Url::parse(&consent("id", "http://localhost:1/cloudflare", "s", "c")).unwrap();
        assert_eq!(page.host_str(), Some("dash.cloudflare.com"));
        let query: std::collections::BTreeMap<_, _> = page.query_pairs().into_owned().collect();
        assert_eq!(query["scope"], "account.read workers-platform.write");
        assert_eq!(query["redirect_uri"], "http://localhost:1/cloudflare");
        assert_eq!(query["code_challenge_method"], "S256");
    }

    #[test]
    fn only_a_plain_bearer_token_counts_as_a_grant() {
        assert_eq!(
            granted(br#"{"access_token":"abc","token_type":"Bearer"}"#).as_deref(),
            Some(&"abc".to_owned())
        );
        for reply in [
            &b"{}"[..],
            b"not json",
            br#"{"access_token":"abc"}"#,
            br#"{"access_token":"","token_type":"bearer"}"#,
            br#"{"access_token":"a b","token_type":"bearer"}"#,
            br#"{"access_token":"a\nb","token_type":"bearer"}"#,
            br#"{"access_token":"abc","token_type":"mac"}"#,
        ] {
            assert!(
                granted(reply).is_none(),
                "{}",
                String::from_utf8_lossy(reply)
            );
        }
    }
}
