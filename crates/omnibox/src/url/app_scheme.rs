use super::*;

pub const SHOWN_APP_SCHEME: &str = "gaz";

pub fn is_app_scheme(scheme: &str) -> bool {
    scheme.eq_ignore_ascii_case(APP_SCHEME) || scheme.eq_ignore_ascii_case(SHOWN_APP_SCHEME)
}

pub fn stored_app_url(url: &str) -> Cow<'_, str> {
    match strip_prefix_ci(url, SHOWN_APP_SCHEME).filter(|rest| rest.starts_with("://")) {
        Some(rest) => Cow::Owned(format!("{APP_SCHEME}{rest}")),
        None => Cow::Borrowed(url),
    }
}

pub(super) fn split_own(url: &str) -> Option<(&str, String, &str)> {
    split_app(url, APP_SCHEME).or_else(|| split_app(url, SHOWN_APP_SCHEME))
}

pub fn app_url_key(url: &str) -> Option<String> {
    app_url_in(APP_SCHEME, url)
}

pub(super) fn app_url_in(scheme: &str, url: &str) -> Option<String> {
    let (view_source, host, tail) = split_webui(url)?;
    let tail = if tail == "/" || tail.starts_with("/?") || tail.starts_with("/#") {
        tail.strip_prefix('/')?
    } else {
        tail
    };
    Some(format!("{view_source}{scheme}://{host}{tail}"))
}
