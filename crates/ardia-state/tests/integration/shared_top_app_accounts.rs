use std::sync::Arc;

use crate::common::{World, check_invariants, reloaded};
use ardia_state::actions::{Action, NewTab, ProfilePatch};
use ardia_state::model::{PageKind, TabPin};
use ardia_state::saved_layout::SavedLayout;
use ardia_state::tabs::Tab;
use ardia_state::windows::WindowKind;
use ardia_state::{ContainerId, ProfileId, TabId, WindowId};

const MAIL: &str = "https://mail.example/";
const NEWS: &str = "https://news.example/";

struct Shared {
    w: World,
    window: WindowId,
    personal: ProfileId,
    work: ProfileId,
}

fn share(w: &mut World, profile: &ProfileId, share: bool) {
    w.act(Action::UpdateProfile {
        profile: profile.clone(),
        patch: ProfilePatch {
            share_top_apps: Some(share),
            ..Default::default()
        },
    });
}

impl Shared {
    fn apart() -> Shared {
        let mut w = World::new();
        let window = w.open();
        let personal = w.default_profile();
        let work = w.create_profile("Work");
        for profile in [&personal, &work] {
            share(&mut w, profile, false);
        }
        Shared {
            w,
            window,
            personal,
            work,
        }
    }

    fn new() -> Shared {
        let mut s = Shared::apart();
        s.share_all();
        s
    }

    fn share_all(&mut self) {
        let profiles = Arc::clone(&self.w.state.profile_order);
        for profile in profiles.iter() {
            share(&mut self.w, profile, true);
        }
    }

    fn show(&mut self, profile: &ProfileId) {
        self.w.act(Action::SwitchProfile {
            window: self.window.clone(),
            profile: profile.clone(),
        });
    }

    fn pin(&mut self, profile: &ProfileId, url: &str) -> TabId {
        self.show(profile);
        let tab = self.w.open_tab(&self.window, url);
        self.w.set_pin(&tab, Some(TabPin::TILE));
        tab
    }

    fn tiles_in(&self, window: &WindowId, profile: &ProfileId) -> Vec<Arc<Tab>> {
        let tabs = self.w.state.windows[window].tab_ids.iter();
        tabs.map(|id| Arc::clone(&self.w.state.tabs[id]))
            .filter(|t| t.profile_id == *profile)
            .filter(|t| t.pin.as_ref().is_some_and(TabPin::is_tile))
            .collect()
    }

    fn tiles(&self, profile: &ProfileId) -> Vec<Arc<Tab>> {
        self.tiles_in(&self.window, profile)
    }

    fn tile(&self, profile: &ProfileId, url: &str) -> Arc<Tab> {
        let mut tiles = self.tiles(profile).into_iter();
        tiles
            .find(|t| t.pin_home() == url)
            .unwrap_or_else(|| panic!("{profile} lists {url}"))
    }

    fn parked(&self, profile: &ProfileId) -> Vec<(String, ProfileId)> {
        let park = self.w.state.persisted.parked_pins.get(profile);
        let tabs = park.into_iter().flat_map(|park| &park.tabs);
        tabs.map(|p| (p.snapshot.url.clone(), p.snapshot.page_profile().clone()))
            .collect()
    }

    fn owners(&self, profile: &ProfileId) -> Vec<(String, ProfileId)> {
        let shown = self.tiles(profile);
        let shown = shown
            .iter()
            .map(|t| (t.pin_home().to_owned(), t.page_profile().clone()));
        shown.chain(self.parked(profile)).collect()
    }

    fn open(&mut self, tab: &TabId) {
        self.w.act(Action::ActivateTab { tab: tab.clone() });
    }

    fn live(&self, url: &str) -> Vec<Arc<Tab>> {
        let tabs = self.w.state.tabs.values();
        tabs.filter(|t| t.pin_home() == url && t.page.has_page())
            .cloned()
            .collect()
    }

    fn check(&self) {
        check_invariants(&self.w.state);
    }
}

#[test]
fn a_tile_pinned_in_one_profile_opens_in_another_with_the_same_live_page() {
    let mut s = Shared::new();
    let (personal, work) = (s.personal.clone(), s.work.clone());
    let mail = s.pin(&personal, MAIL);
    s.show(&work);
    let there = s.tile(&work, MAIL);
    assert_eq!(there.page_profile(), &personal);
    assert!(!there.page.has_page());
    s.open(&there.id);
    let live = s.live(MAIL);
    assert_eq!(live.len(), 1, "one page for both profiles");
    assert_eq!(live[0].id, mail, "it is the page Personal had open");
    assert_eq!(live[0].profile_id, work);
    assert_eq!(live[0].page_profile(), &personal);
    let engine = s.w.state.engine_profile(&personal);
    assert_eq!(s.w.state.engine_profile_of(&live[0]), engine);
    assert_ne!(engine, s.w.state.engine_profile(&work));
    assert_eq!(s.w.state.windows[&s.window].profile_id, work);
    let left = s.tile(&personal, MAIL);
    assert_eq!(left.page_profile(), &personal);
    assert_eq!(left.data_profile_id, None);
    assert!(matches!(&left.page.kind, PageKind::Frozen { holder } if *holder == mail));
    s.show(&personal);
    s.open(&s.tile(&personal, MAIL).id);
    let back = s.live(MAIL);
    assert_eq!((back.len(), &back[0].id), (1, &mail));
    assert_eq!(
        (&back[0].profile_id, back[0].page_profile()),
        (&personal, &personal)
    );
    s.check();
}

#[test]
fn starting_to_share_merges_a_site_only_where_the_account_is_the_same() {
    let mut s = Shared::apart();
    let (personal, work) = (s.personal.clone(), s.work.clone());
    let side = s.w.create_profile("Side");
    share(&mut s.w, &side, false);
    s.w.act(Action::ShareProfileData {
        profile: side.clone(),
        with: personal.clone(),
    });
    for profile in [&personal, &work, &side] {
        s.pin(profile, MAIL);
    }
    s.pin(&work, NEWS);
    s.share_all();
    let of = |profile: &ProfileId| {
        let mut owners = s.owners(profile);
        for (_, owner) in &mut owners {
            if *owner == side {
                *owner = personal.clone();
            }
        }
        owners
    };
    let expected = vec![
        (MAIL.to_owned(), personal.clone()),
        (MAIL.to_owned(), work.clone()),
        (NEWS.to_owned(), work.clone()),
    ];
    for profile in [&personal, &work, &side] {
        assert_eq!(of(profile), expected, "{profile}");
    }
    s.check();
}

#[test]
fn a_change_to_a_shared_tile_reaches_every_profile_and_its_account_stays() {
    let mut s = Shared::new();
    let (personal, work) = (s.personal.clone(), s.work.clone());
    s.pin(&personal, MAIL);
    s.pin(&work, NEWS);
    assert_eq!(s.owners(&personal), s.owners(&work));
    let copy = s.tile(&work, MAIL).id.clone();
    s.w.act(Action::RenameTab {
        tab: copy,
        title: Some("Post".into()),
    });
    let renamed = s.tile(&personal, MAIL);
    assert_eq!(renamed.custom_title.as_deref(), Some("Post"));
    assert_eq!(renamed.page_profile(), &personal);
    let news = s.tile(&personal, NEWS).id.clone();
    s.w.set_pin(&news, None);
    assert_eq!(s.owners(&work), [(MAIL.to_owned(), personal.clone())]);
    assert_eq!(s.owners(&personal), s.owners(&work));
    s.check();
}

#[test]
fn a_page_opened_by_a_shared_tile_stays_here_with_the_tiles_account() {
    let mut s = Shared::new();
    let (personal, work) = (s.personal.clone(), s.work.clone());
    s.pin(&personal, MAIL);
    s.show(&work);
    let tile = s.tile(&work, MAIL).id.clone();
    s.open(&tile);
    let tile = s.w.active(&s.window);
    let link =
        s.w.open_child(&s.window, &tile, "https://mail.example/2", false);
    let opened = &s.w.state.tabs[&link];
    assert_eq!(
        (&opened.profile_id, opened.page_profile()),
        (&work, &personal)
    );
    let blank = s.w.act(Action::NewTab {
        window: s.window.clone(),
        tab: NewTab {
            opener: Some(tile),
            ..NewTab::default()
        },
    });
    let blank = &s.w.state.tabs[&blank.tab.unwrap()];
    assert_eq!(blank.page_profile(), &work, "a new tab is Work's own");
    let own = s.w.open_tab(&s.window, NEWS);
    assert_eq!(s.w.state.tabs[&own].page_profile(), &work);
    s.w.close(&[&link]);
    s.w.act(Action::ReopenClosed {
        window: Some(s.window.clone()),
    });
    let again = &s.w.state.tabs[&s.w.active(&s.window)];
    assert_eq!(again.url, "https://mail.example/2");
    assert_eq!(
        (&again.profile_id, again.page_profile()),
        (&work, &personal)
    );
    s.w.act(Action::MoveTabsToProfile {
        tabs: vec![again.id.clone()],
        profile: personal.clone(),
        before: None,
        background: true,
    });
    s.check();
}

#[test]
fn a_profile_that_stops_sharing_keeps_the_tiles_with_its_own_account() {
    let mut s = Shared::new();
    let (personal, work) = (s.personal.clone(), s.work.clone());
    s.pin(&personal, MAIL);
    s.pin(&work, NEWS);
    s.show(&work);
    s.open(&s.tile(&work, MAIL).id);
    share(&mut s.w, &work, false);
    let own = |url: &str, owner: &ProfileId| (url.to_owned(), owner.clone());
    assert_eq!(s.owners(&work), [own(MAIL, &work), own(NEWS, &work)]);
    assert_eq!(
        s.owners(&personal),
        [own(MAIL, &personal), own(NEWS, &work)]
    );
    let shown = &s.w.state.tabs[&s.w.active(&s.window)];
    assert_eq!((shown.pin_home(), shown.page_profile()), (MAIL, &work));
    assert!(shown.page.has_page(), "the page on screen loads again");
    let left = s.tile(&personal, MAIL);
    assert!(!matches!(left.page.kind, PageKind::Frozen { .. }));
    s.check();
}

#[test]
fn deleting_a_profile_leaves_its_tiles_with_the_default_one() {
    for same_data in [false, true] {
        let mut s = Shared::new();
        let (personal, work) = (s.personal.clone(), s.work.clone());
        let side = s.w.create_profile("Side");
        if same_data {
            s.w.act(Action::ShareProfileData {
                profile: side.clone(),
                with: work.clone(),
            });
        }
        share(&mut s.w, &side, true);
        s.pin(&work, MAIL);
        s.show(&personal);
        s.open(&s.tile(&personal, MAIL).id);
        let link = s.w.active(&s.window);
        let link = s.w.open_child(&s.window, &link, NEWS, false);
        s.w.close(&[&link]);
        s.w.act(Action::DeleteProfile {
            profile: work.clone(),
        });
        let heir = if same_data { &side } else { &personal };
        for profile in [&personal, &side] {
            let owners = s.owners(profile);
            assert_eq!(owners, [(MAIL.to_owned(), heir.clone())], "{profile}");
        }
        let closed = s.w.state.closed.tabs.last().unwrap();
        assert_eq!(closed.tab.page_profile(), heir);
        assert_eq!(s.live(MAIL).len(), 1);
        s.check();
    }
}

#[test]
fn accounts_survive_a_restart_and_a_profile_that_went_missing() {
    let mut s = Shared::new();
    let (personal, work) = (s.personal.clone(), s.work.clone());
    s.pin(&personal, MAIL);
    s.pin(&work, NEWS);
    let before = [s.owners(&personal), s.owners(&work)];
    s.w.state = reloaded(&s.w.state, s.w.now);
    assert_eq!([s.owners(&personal), s.owners(&work)], before);
    s.check();
    let mut broken = s.w.state.clone();
    Arc::make_mut(&mut broken.profiles).shift_remove(&work);
    Arc::make_mut(&mut broken.profile_order).retain(|p| *p != work);
    s.w.state = reloaded(&broken, s.w.now);
    let own = |url: &str| (url.to_owned(), personal.clone());
    assert_eq!(s.owners(&personal), [own(MAIL), own(NEWS)]);
}

#[test]
fn a_profile_no_window_shows_keeps_each_tiles_account_aside() {
    let mut s = Shared::new();
    let (personal, work) = (s.personal.clone(), s.work.clone());
    s.pin(&personal, MAIL);
    assert!(s.tiles(&work).is_empty());
    assert_eq!(s.parked(&work), [(MAIL.to_owned(), personal.clone())]);
    s.show(&work);
    assert!(s.parked(&work).is_empty());
    assert_eq!(s.owners(&work), [(MAIL.to_owned(), personal.clone())]);
    s.check();
}

#[test]
fn a_tile_shown_in_two_windows_and_two_profiles_has_one_page() {
    let mut s = Shared::new();
    let (personal, work) = (s.personal.clone(), s.work.clone());
    s.pin(&personal, MAIL);
    let second =
        s.w.act(Action::OpenWindow {
            kind: WindowKind::Main,
            profile: Some(work.clone()),
            url: None,
            frame: None,
        })
        .window
        .unwrap();
    let there = s.tiles_in(&second, &work)[0].id.clone();
    for _ in 0..2 {
        s.open(&there);
        let shown = s.w.state.tabs[&s.w.active(&second)].clone();
        assert!(shown.page.has_page());
        assert_eq!((shown.pin_home(), shown.page_profile()), (MAIL, &personal));
        assert_eq!(s.live(MAIL).len(), 1);
        s.open(&s.tile(&personal, MAIL).id);
        assert_eq!(s.live(MAIL).len(), 1);
        s.check();
    }
}

#[test]
fn a_tile_in_a_container_keeps_it_in_every_profile() {
    let mut s = Shared::new();
    let (personal, work) = (s.personal.clone(), s.work.clone());
    let mail = s.pin(&personal, MAIL);
    let banking: ContainerId = s.w.state.profiles[&personal].containers[2].id.clone();
    s.w.act(Action::MoveTabToContainer {
        tab: mail,
        container: Some(banking.clone()),
    });
    s.show(&work);
    let copy = s.tile(&work, MAIL);
    assert_eq!(copy.container_id.as_ref(), Some(&banking));
    assert_eq!(copy.page_profile(), &personal);
    s.open(&copy.id);
    let live = s.live(MAIL);
    assert_eq!(
        (live.len(), live[0].container_id.as_ref()),
        (1, Some(&banking))
    );
    s.w.act(Action::DeleteContainer {
        profile: personal.clone(),
        container: banking,
    });
    for profile in [&personal, &work] {
        let tile = s.tile(profile, MAIL);
        assert_eq!(
            (tile.container_id.as_ref(), tile.page_profile()),
            (None, &personal)
        );
    }
    s.check();
}

#[test]
fn a_saved_layout_brings_a_tile_back_with_its_account() {
    let mut s = Shared::new();
    let (personal, work) = (s.personal.clone(), s.work.clone());
    let mail = s.pin(&personal, MAIL);
    let banking = s.w.state.profiles[&personal].containers[2].id.clone();
    s.w.act(Action::MoveTabToContainer {
        tab: mail,
        container: Some(banking.clone()),
    });
    s.show(&work);
    let layout = SavedLayout::of(&s.w.state, &s.window, Some(&work)).unwrap();
    let restore = |w: &mut World| {
        w.act(Action::RestoreLayout {
            window: s.window.clone(),
            layout: Box::new(layout.clone()),
            close_others: false,
        })
    };
    restore(&mut s.w);
    let kept = s.tile(&work, MAIL);
    assert_eq!(
        (kept.page_profile(), kept.container_id.as_ref()),
        (&personal, Some(&banking))
    );
    let gone = s.tile(&work, MAIL).id.clone();
    s.w.set_pin(&gone, None);
    restore(&mut s.w);
    let again = s.tile(&work, MAIL);
    assert_eq!(
        (again.page_profile(), again.container_id.as_ref()),
        (&personal, Some(&banking))
    );
    s.check();
    let mut without = World::new();
    let window = without.open();
    without.act(Action::RestoreLayout {
        window,
        layout: Box::new(SavedLayout {
            tabs: layout
                .tabs
                .iter()
                .cloned()
                .map(|mut t| {
                    t.profile = None;
                    t
                })
                .collect(),
            profile: None,
            ..layout.clone()
        }),
        close_others: true,
    });
    check_invariants(&without.state);
}

#[test]
fn a_session_saved_before_profiles_shared_opens_with_every_tile_in_all_of_them() {
    let mut s = Shared::apart();
    let (personal, work) = (s.personal.clone(), s.work.clone());
    s.pin(&personal, MAIL);
    s.pin(&work, MAIL);
    s.pin(&work, NEWS);
    let mut before = s.w.state.clone();
    for profile in Arc::make_mut(&mut before.profiles).values_mut() {
        Arc::make_mut(profile).share_top_apps = true;
    }
    assert!(before.persisted.top_apps_merged.is_empty());
    s.w.state = reloaded(&before, s.w.now);
    let own = |url: &str, owner: &ProfileId| (url.to_owned(), owner.clone());
    for profile in [&personal, &work] {
        let mut owners = s.owners(profile);
        owners.sort();
        let mut all = [own(MAIL, &personal), own(MAIL, &work), own(NEWS, &work)];
        all.sort();
        assert_eq!(owners, all, "{profile}");
    }
    s.check();
}

#[test]
fn a_new_profile_shows_the_shared_tiles_unless_it_was_made_apart() {
    let mut s = Shared::new();
    let personal = s.personal.clone();
    s.pin(&personal, MAIL);
    let side = s.w.create_profile("Side");
    let shared = [(MAIL.to_owned(), personal.clone())];
    assert_eq!(s.owners(&side), shared);
    let apart = s.w.create_profile_apart("Apart");
    assert!(!s.w.state.profiles[&apart].share_top_apps);
    s.pin(&personal, NEWS);
    assert!(s.owners(&apart).is_empty());
    s.show(&apart);
    assert!(s.owners(&apart).is_empty());
    s.check();
}

#[test]
fn a_layout_put_back_where_its_profile_was_not_shown_keeps_one_of_each_tile() {
    let mut s = Shared::new();
    let (personal, work) = (s.personal.clone(), s.work.clone());
    s.pin(&personal, MAIL);
    s.show(&work);
    let layout = SavedLayout::of(&s.w.state, &s.window, Some(&work)).unwrap();
    let opened = s.w.act(Action::OpenWindow {
        kind: WindowKind::Main,
        profile: Some(personal.clone()),
        url: None,
        frame: None,
    });
    let other = opened.window.expect("a window");
    assert!(s.tiles_in(&other, &work).is_empty());
    s.w.act(Action::RestoreLayout {
        window: other.clone(),
        layout: Box::new(layout),
        close_others: false,
    });
    for window in [&s.window, &other] {
        let tiles = s.tiles_in(window, &work);
        let homes: Vec<_> = tiles.iter().map(|t| t.pin_home()).collect();
        assert_eq!(homes, [MAIL], "{window}");
    }
    s.check();
}
