use ardia_update_core::PUBLIC_KEY_BYTES;

pub const SYSTEMS: &[&str] = &["windows"];

pub const DOWNLOADS: &str =
    "https://github.com/montanari-luca/MintFlow-Releases/releases/download/";

pub const WINDOWS: &str =
    "https://raw.githubusercontent.com/montanari-luca/MintFlow-Releases/main/gaz/";

pub const PUBLIC_KEY: [u8; PUBLIC_KEY_BYTES] = [
    0x50, 0xfd, 0x49, 0x39, 0xe3, 0xc4, 0xa4, 0x83, 0xa6, 0xcd, 0x89, 0xef, 0xf2, 0x8e, 0x9f, 0x7e,
    0x86, 0x95, 0xef, 0x61, 0x3a, 0xde, 0x83, 0x8a, 0x26, 0x06, 0x06, 0x46, 0xd8, 0x3c, 0xb6, 0xf8,
];

pub fn served() -> bool {
    SYSTEMS.contains(&std::env::consts::OS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;

    #[test]
    fn every_system_checks_updates_with_the_key_the_mac_uses() {
        let settings = include_str!("../../../../scripts/gaz/updates.plist");
        let key = base64::engine::general_purpose::STANDARD.encode(PUBLIC_KEY);
        assert!(settings.contains(&format!(
            "<key>SUPublicEDKey</key>\n\t<string>{key}</string>"
        )));
    }

    #[test]
    fn updates_come_only_from_gaz() {
        for address in [DOWNLOADS, WINDOWS] {
            assert!(ardia_update_core::is_valid_windows_published_under(address));
            assert!(address.contains("/montanari-luca/MintFlow-Releases/"));
        }
    }
}
