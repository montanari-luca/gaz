use std::time::Duration;

use gpui::{TestAppContext, point, px as raw_px};
use state::settings::SettingsPatch;
use state::shortcuts::Platform;

use super::*;
use crate::sidebar::motion_clock;
use crate::tests::support::{Browser, DrawnPlatform, SteppedClock, settle};

fn windows_browser(cx: &mut TestAppContext) -> Browser {
    let browser = Browser::open(cx);
    browser.new_tab(cx, "https://news.example/story");
    browser.patch(
        cx,
        SettingsPatch::new()
            .set("tabLayout", "sidebar")
            .set("addressBar", "sidebar"),
    );
    settle(&browser, cx);
    browser
}

fn hover(browser: &Browser, cx: &mut TestAppContext, x: f32, y: f32) {
    browser.visual(cx).simulate_mouse_move(
        point(raw_px(x), raw_px(y)),
        None,
        gpui::Modifiers::default(),
    );
    for _ in 0..40 {
        motion_clock::advance(Duration::from_millis(16));
        browser.redraw(cx);
    }
}

#[gpui::test]
fn the_window_buttons_wait_at_the_top_right_until_the_top_border_is_hovered(
    cx: &mut TestAppContext,
) {
    let _clock = SteppedClock::start();
    let _platform = DrawnPlatform::on(cx, Platform::Windows);
    let browser = windows_browser(cx);
    let layout = browser.view(cx, |view| view.layout.expect("a laid out window"));
    assert!(wanted(Platform::Windows, &layout));
    assert!(browser.bounds(cx, "caption-close").is_none());

    hover(&browser, cx, layout.width - 300.0, 3.0);
    let close = browser.drawn(cx, "caption-close");
    assert!(
        (f32::from(close.right()) - layout.width).abs() <= 1.0,
        "{close:?} in {}",
        layout.width
    );
    assert!(f32::from(close.top()) <= 1.0, "{close:?}");
    assert!(
        browser.bounds(cx, "tab-strip").is_none(),
        "the band opens without the tabs of another layout"
    );

    hover(&browser, cx, layout.width - 300.0, 400.0);
    assert!(browser.bounds(cx, "caption-close").is_none());
}

#[gpui::test]
fn the_top_border_grows_over_a_new_tab_picture_without_moving_what_is_on_it(
    cx: &mut TestAppContext,
) {
    let _clock = SteppedClock::start();
    let _platform = DrawnPlatform::on(cx, Platform::Windows);
    let browser = windows_browser(cx);
    browser.keys(cx, "ctrl-t");
    browser.act(
        cx,
        state::Action::UpdateProfile {
            profile: browser.profile(),
            patch: state::ProfilePatch {
                new_tab_background: Some(Some("ember-sky".to_owned())),
                ..state::ProfilePatch::default()
            },
        },
    );
    settle(&browser, cx);
    assert!(browser.view(cx, |view| view.look.picture().is_some()));
    let layout = browser.view(cx, |view| view.layout.expect("a laid out window"));
    let (card, page) = (
        browser.drawn(cx, "content-card"),
        browser.drawn(cx, "new-tab-page"),
    );

    hover(&browser, cx, layout.width - 300.0, 3.0);
    let lowered = browser.drawn(cx, "content-card");
    assert_eq!(f32::from(lowered.top()), HEIGHT);
    let clip = browser.drawn(cx, "title-band");
    assert_eq!(f32::from(clip.bottom()), HEIGHT);
    assert!(lowered.top() > card.top());
    assert_eq!(lowered.bottom(), card.bottom());
    assert_eq!(browser.drawn(cx, "new-tab-page"), page);

    hover(&browser, cx, layout.width - 300.0, 400.0);
    assert_eq!(browser.drawn(cx, "content-card"), card);
}

#[gpui::test]
fn the_top_border_belongs_to_windows_alone(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let _platform = DrawnPlatform::on(cx, Platform::Windows);
    let browser = windows_browser(cx);
    let layout = browser.view(cx, |view| view.layout.expect("a laid out window"));
    for platform in [Platform::Mac, Platform::Linux] {
        assert!(!wanted(platform, &layout));
    }
    let mut full = layout;
    full.window_frame.full_screen = true;
    assert!(!wanted(Platform::Windows, &full));
    let mut held = layout;
    held.caption_corner = Some([10.0, 10.0]);
    assert!(!wanted(Platform::Windows, &held));
}

const PLACE: BandPlace = BandPlace {
    left: 199.0,
    right: 1400.0,
    edge: 9.0,
};

#[test]
fn the_band_opens_from_its_edge_and_holds_as_far_as_it_has_grown() {
    assert!(PLACE.holds(800.0, 0.0, 0.0) && PLACE.holds(1400.0, 8.5, 0.0));
    assert!(!PLACE.holds(800.0, 9.0, 0.0));
    assert!(!PLACE.holds(100.0, 2.0, 0.0));
    assert!(PLACE.holds(1390.0, HEIGHT - 1.0, 1.0));
    assert!(!PLACE.holds(800.0, HEIGHT, 1.0));
    assert!(PLACE.just_above(800.0, -OVERSHOOT) && !PLACE.just_above(800.0, 0.0));
    assert!(!PLACE.just_above(100.0, -5.0));
}

fn slides(band: &mut Band, from: Instant, ms: std::ops::RangeInclusive<u64>) -> Vec<f32> {
    ms.map(|ms| {
        let now = from + Duration::from_millis(ms);
        band.tick(false, now);
        band.value(now)
    })
    .collect()
}

#[test]
fn the_band_waits_then_eases_in_and_out_alike_both_ways() {
    let start = motion_clock::now();
    let mut band = Band::default();
    assert!(band.point(true, start));
    let opening = slides(&mut band, start, 0..=400);
    assert!(opening[..=200].iter().all(|slide| *slide == 0.0));
    assert!((opening[275] - 0.5).abs() < 0.01, "{}", opening[275]);
    assert!(
        opening[215] < 0.1 && opening[335] > 0.9,
        "slow at both ends"
    );
    assert!(opening.windows(2).all(|pair| pair[0] <= pair[1]));
    assert!(opening[350..].iter().all(|slide| *slide == 1.0));
    let left = start + Duration::from_millis(400);
    assert!(!band.running(left));
    assert!(band.point(false, left));
    let closing = slides(&mut band, left, 0..=400);
    for (opened, closed) in opening.iter().zip(&closing) {
        assert!((opened - (1.0 - closed)).abs() < 0.001);
    }
}

#[test]
fn a_pointer_passing_over_the_edge_opens_nothing() {
    let start = motion_clock::now();
    let mut band = Band::default();
    band.point(true, start);
    slides(&mut band, start, 0..=150);
    band.point(false, start + Duration::from_millis(150));
    assert!(
        slides(&mut band, start, 150..=900)
            .iter()
            .all(|slide| *slide == 0.0)
    );
    assert!(!band.running(start + Duration::from_millis(900)));
}

#[test]
fn a_pointer_just_above_the_window_keeps_the_band_open() {
    let start = motion_clock::now();
    let mut band = Band::default();
    band.point(true, start);
    slides(&mut band, start, 0..=400);
    let at = |ms| start + Duration::from_millis(ms);
    assert!(band.exit(at(400)) && !band.exit(at(405)));
    assert!(!band.tick(true, at(2000)));
    assert_eq!(band.value(at(2000)), 1.0);
    assert!(band.running(at(2000)), "it keeps watching the pointer");
    assert!(band.tick(false, at(2016)));
    assert_eq!(band.value(at(2200)), 0.0);
    assert!(!band.running(at(2200)));
}

#[gpui::test]
fn a_live_page_keeps_its_place_and_is_cut_along_the_cards_new_edge(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let _platform = DrawnPlatform::on(cx, Platform::Windows);
    let browser = Browser::open_with(cx, |host| {
        host.enable_page_slots();
        host.round_page_slots();
    });
    browser.new_tab(cx, "https://news.example/story");
    browser.patch(
        cx,
        SettingsPatch::new()
            .set("tabLayout", "sidebar")
            .set("addressBar", "sidebar"),
    );
    settle(&browser, cx);
    let layout = browser.view(cx, |view| view.layout.expect("a laid out window"));
    let page = browser.host.measured_page_slots().remove(0).1;
    let cut_at = |x: f64, y: f64| {
        browser.host.measured_page_holes().iter().any(|hole| {
            let cut = hole.frame;
            x >= cut.x && y >= cut.y && x < cut.x + cut.width && y < cut.y + cut.height
        })
    };
    let middle = page.x + page.width / 2.0;
    let scale = page.y / f64::from(layout.page().y);
    let edge = f64::from(HEIGHT) * scale;
    assert!(!cut_at(middle, page.y));

    hover(&browser, cx, layout.width - 300.0, 3.0);
    assert_eq!(
        browser.host.measured_page_slots().remove(0).1,
        page,
        "the page itself never moves"
    );
    assert!(cut_at(middle, page.y) && cut_at(middle, edge - 1.0));
    assert!(!cut_at(middle, edge), "the page shows right below the band");
    assert!(cut_at(page.x, edge) && cut_at(page.x + page.width - 1.0, edge));

    hover(&browser, cx, layout.width - 300.0, 400.0);
    assert!(!cut_at(middle, page.y));
}
