use std::cell::Cell;
use std::sync::Arc;
use std::time::Duration;

use ardia_state::windows::WindowKind;
use ardia_state::{Action, ProfileId, ProfilePatch};
use ardia_theme::ProfileTheme;
use ardia_theme::new_tab_background::find;
use gpui::{
    Bounds, DevicePixels, DynamicTextureId, DynamicTexturePlatform, Size, TestAppContext,
    WindowVisibility,
};

use super::ambient_frames::step;
use super::support::{Browser, SteppedClock};

thread_local! {
    static MADE: Cell<usize> = const { Cell::new(0) };
    static REFILLED: Cell<usize> = const { Cell::new(0) };
    static GONE: Cell<usize> = const { Cell::new(0) };
}

struct CountedTextures;

impl DynamicTexturePlatform for CountedTextures {
    fn create_texture(
        &self,
        _: DynamicTextureId,
        _: Size<DevicePixels>,
        _: &[u8],
    ) -> anyhow::Result<()> {
        MADE.set(MADE.get() + 1);
        Ok(())
    }

    fn update_texture(
        &self,
        _: DynamicTextureId,
        _: Bounds<DevicePixels>,
        _: &[u8],
    ) -> anyhow::Result<()> {
        REFILLED.set(REFILLED.get() + 1);
        Ok(())
    }

    fn remove_texture(&self, _: DynamicTextureId) {
        GONE.set(GONE.get() + 1);
    }
}

const TICK: Duration = Duration::from_millis(33);
const TICKS: usize = 20;

fn choose(browser: &Browser, cx: &mut TestAppContext, background: Option<&str>) {
    let action = Action::UpdateProfile {
        profile: browser.profile(),
        patch: ProfilePatch {
            new_tab_background: Some(background.map(str::to_owned)),
            ..ProfilePatch::default()
        },
    };
    browser.act(cx, action);
}

fn set_theme(browser: &Browser, cx: &mut TestAppContext, theme: Option<ProfileTheme>) {
    let action = Action::UpdateProfile {
        profile: browser.profile(),
        patch: ProfilePatch {
            theme: Some(theme.map(Arc::new)),
            ..ProfilePatch::default()
        },
    };
    browser.act(cx, action);
}

fn theme(browser: &Browser) -> Option<ProfileTheme> {
    browser.state().profiles[&browser.profile()]
        .theme
        .as_deref()
        .cloned()
}

fn chosen(browser: &Browser, profile: &ProfileId) -> Option<String> {
    browser.state().profiles[profile].new_tab_background.clone()
}

fn on_a_new_tab(cx: &mut TestAppContext) -> Browser {
    gpui::set_dynamic_texture_platform(Arc::new(CountedTextures));
    let browser = Browser::open(cx);
    browser.keys(cx, "cmd-t");
    browser.redraw(cx);
    browser
}

fn refills(browser: &Browser, cx: &mut TestAppContext) -> usize {
    for _ in 0..3 {
        step(browser, cx, TICK);
    }
    let before = REFILLED.get();
    for _ in 0..TICKS {
        step(browser, cx, TICK);
    }
    REFILLED.get() - before
}

#[gpui::test]
fn the_page_stays_plain_until_someone_picks_a_background(cx: &mut TestAppContext) {
    let browser = on_a_new_tab(cx);
    assert!(browser.bounds(cx, "new-tab-page").is_some());
    assert!(browser.bounds(cx, "new-tab-background").is_none());
    choose(&browser, cx, Some("from-a-newer-build"));
    assert!(browser.bounds(cx, "new-tab-background").is_none());
    choose(&browser, cx, Some("polar-night"));
    assert_eq!(
        browser.bounds(cx, "new-tab-background"),
        browser.bounds(cx, "new-tab-page"),
        "the background fills the whole page"
    );
}

#[gpui::test]
fn a_tile_sets_the_background_of_this_profile_only(cx: &mut TestAppContext) {
    let browser = on_a_new_tab(cx);
    let other = browser.create_profile_apart(cx, "Work");
    browser.click(cx, "ntp-customize");
    browser.click(cx, "personalize-background:polar-night");
    assert_eq!(
        chosen(&browser, &browser.profile()).as_deref(),
        Some("polar-night")
    );
    assert_eq!(chosen(&browser, &other), None);
    assert!(
        browser.bounds(cx, "personalize-panel").is_some(),
        "the panel stays open to try another"
    );
    browser.click(cx, "personalize-background-kind:1");
    browser.click(cx, "personalize-background:iris");
    assert_eq!(
        chosen(&browser, &browser.profile()).as_deref(),
        Some("iris")
    );
    browser.click(cx, "personalize-background:none");
    assert_eq!(chosen(&browser, &browser.profile()), None);
    assert!(browser.bounds(cx, "new-tab-background").is_none());
}

#[gpui::test]
fn a_clashing_theme_changes_only_on_a_click_and_undo_brings_it_back(cx: &mut TestAppContext) {
    let browser = on_a_new_tab(cx);
    let orange = find("desert-dusk").expect("a background");
    let base = crate::theme_editor::preset_starting_theme(orange.theme[2]);
    let mut edited = base;
    edited.look.grain = 0.4;
    edited.look.angle = Some(35.0);
    for before in [None, Some(edited)] {
        set_theme(&browser, cx, before.clone());
        choose(&browser, cx, None);
        browser.click(cx, "ntp-customize");
        let tile = browser.bounds(cx, "personalize-background:northern-lights");
        browser.click(cx, "personalize-background:northern-lights");
        assert!(browser.bounds(cx, "personalize-suggestion").is_some());
        assert_eq!(
            browser.bounds(cx, "personalize-background:northern-lights"),
            tile,
            "the suggestion never moves the tiles under the pointer"
        );
        assert_eq!(theme(&browser), before, "picking leaves the theme alone");
        browser.click(cx, "personalize-match-theme");
        let matched = theme(&browser).expect("a theme");
        assert_eq!(
            matched.look.palette(),
            find("northern-lights")
                .expect("a background")
                .theme
                .to_vec()
        );
        assert!(browser.bounds(cx, "personalize-match-theme").is_none());
        browser.click(cx, "personalize-undo-theme");
        assert_eq!(theme(&browser), before, "undo restores the exact theme");
        assert!(browser.bounds(cx, "personalize-suggestion").is_none());
        browser.click(cx, "ntp-customize");
        assert!(browser.bounds(cx, "personalize-panel").is_none());
    }
}

#[gpui::test]
fn matching_twice_still_undoes_to_the_first_theme(cx: &mut TestAppContext) {
    let browser = on_a_new_tab(cx);
    browser.click(cx, "ntp-customize");
    browser.click(cx, "personalize-background:northern-lights");
    browser.click(cx, "personalize-match-theme");
    browser.click(cx, "personalize-background:ember-sky");
    browser.click(cx, "personalize-match-theme");
    browser.click(cx, "personalize-undo-theme");
    assert_eq!(theme(&browser), None);
}

#[gpui::test]
fn undo_goes_once_the_theme_is_edited_by_hand(cx: &mut TestAppContext) {
    let browser = on_a_new_tab(cx);
    browser.click(cx, "ntp-customize");
    browser.click(cx, "personalize-background:northern-lights");
    browser.click(cx, "personalize-match-theme");
    let mut edited = theme(&browser).expect("a theme");
    edited.look.intensity = 0.2;
    set_theme(&browser, cx, Some(edited));
    assert!(browser.bounds(cx, "personalize-suggestion").is_none());
}

#[gpui::test]
fn keeping_the_theme_or_a_matching_one_asks_nothing(cx: &mut TestAppContext) {
    let browser = on_a_new_tab(cx);
    browser.click(cx, "ntp-customize");
    browser.click(cx, "personalize-background:northern-lights");
    browser.click(cx, "personalize-keep-theme");
    assert_eq!(theme(&browser), None);
    assert!(browser.bounds(cx, "personalize-suggestion").is_none());
    let polar = find("polar-night").expect("a background");
    let blue = crate::theme_editor::preset_starting_theme(polar.theme[0]);
    set_theme(&browser, cx, Some(blue));
    browser.click(cx, "personalize-background:polar-night");
    assert!(
        browser.bounds(cx, "personalize-suggestion").is_none(),
        "a blue theme already fits"
    );
}

#[gpui::test]
fn incognito_new_tabs_stay_plain(cx: &mut TestAppContext) {
    let browser = Browser::open_kind(cx, WindowKind::Incognito, |_| {});
    browser.keys(cx, "cmd-t");
    let profile = browser.state().windows[&browser.window].profile_id.clone();
    browser.act(
        cx,
        Action::UpdateProfile {
            profile,
            patch: ProfilePatch {
                new_tab_background: Some(Some("polar-night".into())),
                ..ProfilePatch::default()
            },
        },
    );
    assert!(browser.bounds(cx, "new-tab-page").is_some());
    assert!(browser.bounds(cx, "new-tab-background").is_none());
}

#[gpui::test]
fn a_moving_background_redraws_only_itself_and_rests_when_nobody_is_looking(
    cx: &mut TestAppContext,
) {
    let _clock = SteppedClock::start();
    let browser = on_a_new_tab(cx);
    choose(&browser, cx, Some("polar-night"));
    let intro = Duration::from_secs_f32(crate::ntp::power_up::PAGE_SECONDS) * 2;
    for _ in 0..intro.as_millis() / TICK.as_millis() {
        step(&browser, cx, TICK);
    }
    let roots = browser.view(cx, |view| view.root_renders());
    let moved = refills(&browser, cx);
    assert!(moved >= TICKS - 2, "{moved} of {TICKS} ticks moved it");
    assert_eq!(
        browser.view(cx, |view| view.root_renders()),
        roots,
        "the browser around it isn't drawn again"
    );

    browser.visual(cx).deactivate_window();
    cx.run_until_parked();
    assert_eq!(refills(&browser, cx), 0, "another app is in front");
    super::support::activate(cx, browser.handle.into());
    browser.redraw(cx);
    assert!(refills(&browser, cx) >= TICKS - 2, "it goes on afterwards");

    cx.update(|cx| cx.set_reduce_motion(true));
    browser.redraw(cx);
    assert_eq!(refills(&browser, cx), 0, "Reduce Motion is on");
    cx.update(|cx| cx.set_reduce_motion(false));
    browser.redraw(cx);
    assert!(refills(&browser, cx) >= TICKS - 2);

    browser
        .visual(cx)
        .simulate_visibility_change(WindowVisibility::Hidden);
    cx.run_until_parked();
    assert_eq!(refills(&browser, cx), 0, "the window is covered");
}

#[gpui::test]
fn a_still_background_is_drawn_once_and_textures_are_given_back(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = on_a_new_tab(cx);
    let (made, gone) = (MADE.get(), GONE.get());
    choose(&browser, cx, Some("iris"));
    for _ in 0..30 {
        step(&browser, cx, TICK);
    }
    assert_eq!(
        MADE.get() - made,
        2,
        "a quick soft picture, then the sharp one"
    );
    assert_eq!(refills(&browser, cx), 0);
    choose(&browser, cx, Some("polar-night"));
    for _ in 0..10 {
        step(&browser, cx, TICK);
    }
    choose(&browser, cx, None);
    for _ in 0..10 {
        step(&browser, cx, TICK);
    }
    assert_eq!(
        (MADE.get() - made) - (GONE.get() - gone),
        1,
        "only the last still picture is kept for the next New Tab page"
    );
}
