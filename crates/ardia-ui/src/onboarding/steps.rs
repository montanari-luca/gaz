#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    Intro,
    Source,
    Sync,
    Layout,
    Tabs,
    Look,
    SearchPrivacy,
    Pins,
    Home,
    Plugins,
    Outro,
}

impl Step {
    pub const ALL: [Step; 11] = [
        Step::Intro,
        Step::Source,
        Step::Sync,
        Step::Layout,
        Step::Tabs,
        Step::Look,
        Step::SearchPrivacy,
        Step::Pins,
        Step::Home,
        Step::Plugins,
        Step::Outro,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Step::Intro => "intro",
            Step::Source => "source",
            Step::Sync => "sync",
            Step::Layout => "layout",
            Step::Tabs => "tabs",
            Step::Look => "look",
            Step::SearchPrivacy => "searchPrivacy",
            Step::Pins => "pins",
            Step::Home => "home",
            Step::Plugins => "plugins",
            Step::Outro => "outro",
        }
    }

    pub fn from_key(key: &str) -> Option<Step> {
        Step::ALL.into_iter().find(|step| step.key() == key)
    }
    pub fn is_hidden(self, plugins_offered: bool, sync: SyncOffer) -> bool {
        match self {
            Step::Intro => true,
            Step::Plugins => !plugins_offered,
            Step::Sync => sync == SyncOffer::Hidden,
            Step::Layout | Step::Tabs | Step::Look | Step::SearchPrivacy | Step::Pins => {
                sync == SyncOffer::Joined
            }
            Step::Source | Step::Home | Step::Outro => false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SyncOffer {
    #[default]
    Hidden,
    Offered,
    Joined,
}
