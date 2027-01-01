const IS_MAC: bool = cfg!(target_os = "macos");

pub(crate) const MONO_FAMILY: &str = mono_family(IS_MAC, cfg!(windows));

pub(crate) const SERIF_FAMILY: &str = serif_family(IS_MAC, cfg!(windows));

const fn serif_family(mac: bool, windows: bool) -> &'static str {
    if mac {
        ".AppleSystemUIFontSerif"
    } else if windows {
        "Georgia"
    } else {
        "Noto Serif"
    }
}

const fn mono_family(mac: bool, windows: bool) -> &'static str {
    if mac {
        "Menlo"
    } else if windows {
        "Consolas"
    } else {
        "monospace"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_os_keeps_its_own_monospace_font() {
        assert_eq!(mono_family(true, false), "Menlo");
        assert_eq!(mono_family(false, true), "Consolas");
        assert_eq!(mono_family(false, false), "monospace");
    }

    #[test]
    fn each_os_keeps_its_own_serif_font() {
        assert_eq!(serif_family(true, false), ".AppleSystemUIFontSerif");
        assert_eq!(serif_family(false, true), "Georgia");
        assert_eq!(serif_family(false, false), "Noto Serif");
    }
}
