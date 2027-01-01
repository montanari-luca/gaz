use crate::primitives::icons::Icon;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pane {
    General,
    Profiles,
    Tabs,
    Appearance,
    Automations,
    Authenticator,
    Plugins,
    Shortcuts,
    Advanced,
}

pub(in crate::settings) const SECTION_ALIASES: [(&str, Pane); 22] = [
    ("people", Pane::Profiles),
    ("manageprofile", Pane::Profiles),
    ("syncsetup", Pane::General),
    ("sync", Pane::General),
    ("privacy", Pane::General),
    ("addresses", Pane::Profiles),
    ("payments", Pane::Profiles),
    ("cards", Pane::Profiles),
    ("autofill", Pane::Profiles),
    ("passwords", Pane::Profiles),
    ("extensions", Pane::Profiles),
    ("sites", Pane::Profiles),
    ("sitesettings", Pane::Profiles),
    ("search", Pane::General),
    ("searchengines", Pane::General),
    ("airtraffic", Pane::Automations),
    ("livefolders", Pane::Automations),
    ("calendar", Pane::Automations),
    ("engines", Pane::Advanced),
    ("codes", Pane::Authenticator),
    ("twofactor", Pane::Authenticator),
    ("2fa", Pane::Authenticator),
];

impl Pane {
    pub fn from_section(section: &str) -> Option<Pane> {
        let section = section.to_lowercase();
        SECTION_ALIASES
            .iter()
            .find(|(alias, _)| *alias == section)
            .map(|(_, pane)| *pane)
            .or_else(|| {
                Pane::ALL
                    .into_iter()
                    .find(|pane| pane.title().eq_ignore_ascii_case(&section))
            })
    }

    pub const ALL: [Pane; 9] = [
        Pane::General,
        Pane::Profiles,
        Pane::Tabs,
        Pane::Appearance,
        Pane::Automations,
        Pane::Authenticator,
        Pane::Plugins,
        Pane::Shortcuts,
        Pane::Advanced,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            Pane::General => "General",
            Pane::Profiles => "Profiles",
            Pane::Tabs => "Tabs",
            Pane::Appearance => "Appearance",
            Pane::Automations => "Automations",
            Pane::Authenticator => "Authenticator",
            Pane::Plugins => "Plugins",
            Pane::Shortcuts => "Shortcuts",
            Pane::Advanced => "Advanced",
        }
    }

    pub fn label(self) -> &'static str {
        crate::i18n::t(self.title())
    }

    pub(in crate::settings) const fn tile_svg(self) -> &'static [u8] {
        match self {
            Pane::General => include_bytes!("../../../assets/settings/general.svg"),
            Pane::Profiles => include_bytes!("../../../assets/settings/profiles.svg"),
            Pane::Tabs => include_bytes!("../../../assets/settings/tabs.svg"),
            Pane::Appearance => include_bytes!("../../../assets/settings/appearance.svg"),
            Pane::Automations => include_bytes!("../../../assets/settings/automations.svg"),
            Pane::Authenticator => include_bytes!("../../../assets/settings/authenticator.svg"),
            Pane::Plugins => include_bytes!("../../../assets/settings/plugins.svg"),
            Pane::Shortcuts => include_bytes!("../../../assets/settings/shortcuts.svg"),
            Pane::Advanced => include_bytes!("../../../assets/settings/advanced.svg"),
        }
    }

    pub const fn icon(self) -> Icon {
        match self {
            Pane::General => Icon::Gear,
            Pane::Profiles => Icon::PersonPair,
            Pane::Tabs => Icon::Tabs,
            Pane::Appearance => Icon::HalfCircle,
            Pane::Automations => Icon::Wand,
            Pane::Authenticator => Icon::LockShield,
            Pane::Plugins => Icon::Puzzle,
            Pane::Shortcuts => Icon::Keyboard,
            Pane::Advanced => Icon::Sliders,
        }
    }

    pub fn index(self) -> usize {
        Pane::ALL.iter().position(|p| *p == self).unwrap_or(0)
    }
}
