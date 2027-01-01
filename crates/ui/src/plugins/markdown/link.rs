pub fn markdown_link(raw: &str) -> Option<String> {
    if raw.encode_utf16().count() > 2048
        || raw
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return None;
    }
    let lower = raw.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("http://")
        .or_else(|| lower.strip_prefix("https://"))?;
    let authority = rest.split(['/', '\\', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') || !authority.is_ascii() {
        return None;
    }
    let host = authority
        .rsplit_once(':')
        .map_or(authority, |(host, port)| {
            if !host.starts_with('[') || host.ends_with(']') {
                if port.parse::<u16>().is_ok_and(|p| p > 0) {
                    host
                } else {
                    ""
                }
            } else {
                authority
            }
        });
    if host.is_empty() {
        return None;
    }
    let mut out = String::new();
    for c in raw.chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            let mut buffer = [0u8; 4];
            for byte in c.encode_utf8(&mut buffer).bytes() {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    Some(out)
}
