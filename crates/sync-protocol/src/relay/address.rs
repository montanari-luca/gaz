const RELAY_PREFIX: &str = "ardia-relay:";

#[must_use]
pub fn relay_address(location: &str) -> Option<&str> {
    let address = location.strip_prefix(RELAY_PREFIX)?;
    relay_url(address).map(|_| address)
}

#[must_use]
pub fn relay_location(address: &str) -> String {
    format!("{RELAY_PREFIX}{address}")
}

#[must_use]
pub fn relay_url(address: &str) -> Option<String> {
    if let Some(port) = address.strip_prefix("127.0.0.1:") {
        return port
            .parse::<u16>()
            .is_ok_and(|parsed| parsed > 0 && parsed.to_string() == port)
            .then(|| format!("http://{address}"));
    }
    let is_label = |label: &str| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    };
    let labels: Vec<_> = address.split('.').collect();
    (address.len() <= 253
        && labels.len() >= 2
        && labels.iter().copied().all(is_label)
        && labels
            .last()
            .is_some_and(|last| last.bytes().any(|byte| byte.is_ascii_lowercase())))
    .then(|| format!("https://{address}"))
}

const RELAY_NAME: &str = "gaz-relay.";
const RELAY_DOMAIN: &str = ".workers.dev";

#[must_use]
pub fn relay_name(address: &str) -> &str {
    address
        .strip_prefix(RELAY_NAME)
        .and_then(|rest| rest.strip_suffix(RELAY_DOMAIN))
        .filter(|name| !name.contains('.'))
        .unwrap_or(address)
}

#[must_use]
pub fn relay_called(typed: &str) -> Option<String> {
    let typed = typed.trim().to_lowercase();
    let name = typed.strip_prefix("https://").unwrap_or(&typed);
    let name = name.trim_end_matches('/');
    let address = if name.contains('.') {
        name.to_owned()
    } else {
        format!("{RELAY_NAME}{name}{RELAY_DOMAIN}")
    };
    relay_url(&address).map(|_| relay_location(&address))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_relay_can_be_named_the_short_way() {
        let location = relay_location("gaz-relay.someone.workers.dev");
        for typed in [
            "someone",
            " Someone ",
            "gaz-relay.someone.workers.dev",
            "https://gaz-relay.someone.workers.dev/",
        ] {
            assert_eq!(relay_called(typed).as_ref(), Some(&location), "{typed}");
        }
        assert_eq!(relay_name("gaz-relay.someone.workers.dev"), "someone");
        for whole in ["relay.example.com", "gaz-relay.a.b.workers.dev"] {
            assert_eq!(relay_name(whole), whole);
            assert_eq!(relay_called(relay_name(whole)), Some(relay_location(whole)));
        }
        for odd in [
            "",
            " ",
            "some one",
            "-a",
            "http://a.dev",
            "a.dev/path",
            "a.dev:81",
        ] {
            assert_eq!(relay_called(odd), None, "{odd}");
        }
    }
}
