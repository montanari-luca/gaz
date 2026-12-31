use std::sync::Arc;

use ardia_engine::{BrowserEngine, EngineEvent, EngineProfileId, EngineTabId};
use ardia_state::actions::{Action, NewTab, ProfilePatch};
use ardia_state::model::TabPin;
use ardia_state::tabs::Tab;
use ardia_state::{BrowserState, ProfileId, TabId, WindowId};

use crate::control_scope::ControlScope;
use crate::idle_profiles::profiles_in_use;
use crate::reconcile::canonical_profile_folder;
use crate::tab_lifecycle::tests::World;

const MAIL: &str = "https://mail.example/";
const DOCS: &str = "https://docs.example/";

struct Shared {
    world: World,
    window: WindowId,
    personal: ProfileId,
    work: ProfileId,
}

impl Shared {
    fn new() -> Self {
        let world = World::new(0);
        let state = world.app.store().snapshot();
        let mut shared = Shared {
            window: state.window_order[0].clone(),
            personal: state.profile_order[0].clone(),
            work: state.profile_order[0].clone(),
            world,
        };
        shared.work = shared.create_profile("Work");
        for profile in [&shared.personal, &shared.work] {
            shared.share(profile, true);
        }
        shared.world.pump();
        shared
    }

    fn act(&self, action: Action) -> ardia_state::actions::Outcome {
        self.world.app.dispatch_action(action).expect("an action")
    }

    fn create_profile(&self, name: &str) -> ProfileId {
        let created = self.act(Action::CreateProfile {
            name: name.into(),
            color: None,
            icon: None,
        });
        created.profile.expect("a profile")
    }

    fn share(&self, profile: &ProfileId, on: bool) {
        self.act(Action::UpdateProfile {
            profile: profile.clone(),
            patch: ProfilePatch {
                share_top_apps: Some(on),
                ..Default::default()
            },
        });
    }

    fn snap(&self) -> Arc<BrowserState> {
        self.world.app.store().snapshot()
    }

    fn tab(&self, tab: &TabId) -> Arc<Tab> {
        self.snap().tabs[tab].clone()
    }

    fn open(&self, profile: &ProfileId, url: &str, pin: Option<TabPin>) -> TabId {
        let opened = self.act(Action::NewTab {
            window: self.window.clone(),
            tab: NewTab {
                url: Some(url.into()),
                profile: Some(profile.clone()),
                pin,
                ..NewTab::default()
            },
        });
        self.world.pump();
        opened.tab.expect("a tab")
    }

    fn show(&self, profile: &ProfileId) {
        self.act(Action::SwitchProfile {
            window: self.window.clone(),
            profile: profile.clone(),
        });
        self.world.pump();
    }

    fn activate(&self, tab: &TabId) {
        self.act(Action::ActivateTab { tab: tab.clone() });
        self.world.pump();
    }

    fn tile_in(&self, profile: &ProfileId, url: &str) -> TabId {
        let state = self.snap();
        let mut tiles = state.tabs.values().filter(|tab| {
            tab.profile_id == *profile
                && tab.pin.as_ref().is_some_and(TabPin::is_tile)
                && tab.pinned_url.as_deref() == Some(url)
        });
        tiles.next().expect("a shared tile").id.clone()
    }

    fn page(&self, tab: &TabId) -> Option<EngineTabId> {
        self.world.app.engine_tab(tab)
    }

    fn engine_of(&self, profile: &ProfileId) -> EngineProfileId {
        self.world.app.engine_profile(profile).expect("loaded")
    }

    fn engine_of_page(&self, page: EngineTabId) -> Option<EngineProfileId> {
        self.world.engine.tab_info(page).expect("a page").profile
    }

    fn front(&self) -> Option<EngineProfileId> {
        let window = self.world.app.engine_window(&self.window).expect("window");
        let info = self.world.engine.window_info(window).expect("info");
        info.active_profile
    }

    fn mail_open_in_work(&self) -> (TabId, EngineTabId) {
        self.open(&self.personal, MAIL, Some(TabPin::TILE));
        let page = self
            .page(&self.tile_in(&self.personal, MAIL))
            .expect("page");
        self.show(&self.work);
        self.activate(&self.tile_in(&self.work, MAIL));
        (self.tile_in(&self.work, MAIL), page)
    }
}

#[test]
fn a_shared_tile_shows_its_owners_live_page_in_every_profile() {
    let _scope = ControlScope::isolated();
    let s = Shared::new();
    let ordinary = {
        s.show(&s.work);
        let tab = s.open(&s.work, DOCS, None);
        s.show(&s.personal);
        tab
    };
    let (tile, page) = s.mail_open_in_work();
    let (personal, work) = (s.engine_of(&s.personal), s.engine_of(&s.work));
    assert_ne!(personal, work);
    assert_eq!(s.snap().windows[&s.window].profile_id, s.work);
    assert_eq!(s.page(&tile), Some(page), "the page moved without a reload");
    assert_eq!(s.engine_of_page(page), Some(personal));
    assert_eq!(s.front(), Some(personal), "its profile is in front");
    let told = |tab: &TabId| {
        let row = crate::control_tabs::tab_row(&s.snap(), tab.as_str());
        (row["profile"].clone(), row["pageProfile"].clone())
    };
    let names = |p: &ProfileId| serde_json::Value::from(p.as_str());
    assert_eq!(told(&tile), (names(&s.work), names(&s.personal)));
    assert_eq!(told(&ordinary), (names(&s.work), serde_json::Value::Null));

    s.activate(&ordinary);
    assert_eq!(s.front(), Some(work));
    let own = s.page(&ordinary).expect("its own page");
    assert_eq!(s.engine_of_page(own), Some(work));

    s.show(&s.personal);
    s.activate(&s.tile_in(&s.personal, MAIL));
    let back = s.tile_in(&s.personal, MAIL);
    assert_eq!(s.page(&back), Some(page), "and moved back without a reload");
    assert_eq!(s.front(), Some(personal));
}

#[test]
fn a_shared_tile_opens_first_from_another_profile_with_its_owners_account() {
    let _scope = ControlScope::isolated();
    let s = Shared::new();
    s.open(&s.work, MAIL, Some(TabPin::TILE));
    let tile = s.tile_in(&s.work, MAIL);
    s.act(Action::UnloadTopApp { tab: tile });
    s.world.pump();
    s.show(&s.personal);
    let tile = s.tile_in(&s.personal, MAIL);
    assert_eq!(s.page(&tile), None);
    s.activate(&tile);
    let page = s.page(&tile).expect("the page opened");
    assert_eq!(s.engine_of_page(page), Some(s.engine_of(&s.work)));
    assert_eq!(s.front(), Some(s.engine_of(&s.work)));
    assert_eq!(s.snap().windows[&s.window].profile_id, s.personal);
}

#[test]
fn a_page_opened_by_a_shared_tile_stays_in_the_profile_shown_with_the_tiles_account() {
    let _scope = ControlScope::isolated();
    let s = Shared::new();
    let (tile, page) = s.mail_open_in_work();
    let window = s.world.app.engine_window(&s.window).expect("window");
    let link = s
        .world
        .engine
        .simulate_link_tab(window, page, "background_tab")
        .expect("a link tab");
    s.world.engine.set_page(link, DOCS, false).expect("a page");
    s.world.engine.emit(EngineEvent::UrlChanged {
        tab: link,
        url: DOCS.into(),
    });
    s.world.pump();
    let listed = s.world.app.state_tab(link).expect("the link is listed");
    let tab = s.tab(&listed);
    assert_eq!(tab.profile_id, s.work);
    assert_eq!(tab.page_profile(), &s.personal);
    assert_eq!(tab.opener_id.as_ref(), Some(&tile));
    s.activate(&listed);
    assert_eq!(s.page(&listed), Some(link), "it wasn't opened again");
    assert_eq!(s.engine_of_page(link), Some(s.engine_of(&s.personal)));
}

#[test]
fn a_profile_stays_loaded_while_another_one_shows_its_page() {
    let _scope = ControlScope::isolated();
    let s = Shared::new();
    s.open(&s.work, MAIL, Some(TabPin::TILE));
    let folder = canonical_profile_folder(&s.snap(), &s.work);
    s.show(&s.personal);
    assert!(!profiles_in_use(&s.snap()).contains(&folder));
    let tile = s.tile_in(&s.personal, MAIL);
    s.activate(&tile);
    assert!(profiles_in_use(&s.snap()).contains(&folder));
    let front = s.world.front.clone();
    s.activate(&front);
    assert!(
        profiles_in_use(&s.snap()).contains(&folder),
        "its page is still live behind another tab"
    );
    s.act(Action::UnloadTopApp { tab: tile });
    s.world.pump();
    assert!(!profiles_in_use(&s.snap()).contains(&folder));
}

#[test]
fn a_shared_tile_brings_its_owners_extensions_and_containers_with_it() {
    let _scope = ControlScope::isolated();
    let s = Shared::new();
    let (tile, _) = s.mail_open_in_work();
    let extensions = |s: &Shared| s.world.app.extension_profile(&s.window);
    assert_eq!(extensions(&s), Some((s.personal.clone(), false)));
    let ordinary = s.open(&s.work, DOCS, None);
    s.activate(&ordinary);
    assert_eq!(extensions(&s), Some((s.work.clone(), false)));
    let state = s.snap();
    let container = state.profiles[&s.personal].containers[0].id.clone();
    s.act(Action::MoveTabToContainer {
        tab: tile.clone(),
        container: Some(container.clone()),
    });
    s.world.pump();
    let held = s
        .world
        .app
        .container_data(&s.snap(), &s.personal, &container);
    assert!(held.tabs.contains(&tile));
    let other = s.world.app.container_data(&s.snap(), &s.work, &container);
    assert!(!other.tabs.contains(&tile));
}
