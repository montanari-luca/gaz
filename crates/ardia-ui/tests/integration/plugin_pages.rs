use crate::common::Opened;
use ardia_state::model::Orientation;
use ardia_state::settings::SettingsPatch;
use ardia_state::{Action, TabId, windows::WindowKind};
use ardia_ui::chrome_slots::{self, Composition, Contribution, SlotHandle, SlotId};
use ardia_ui::settings::{SettingsWindowView, rows::Pane};
use ardia_ui::{InternalPage, open_settings_window};
use gpui::{Bounds, Pixels, TestAppContext, VisualTestContext, div, prelude::*, px};

fn replace(cx: &mut TestAppContext, slot: SlotId, key: &str) -> SlotHandle {
    cx.update(|cx| {
        chrome_slots::register(
            Contribution::new(
                "plugin:reading",
                slot,
                Composition::Replace,
                move |context, _| {
                    let id = format!(
                        "{}:{}",
                        context.slot.as_str(),
                        context.key.unwrap_or_default()
                    );
                    div()
                        .w_full()
                        .h(px(60.))
                        .debug_selector(move || id)
                        .into_any_element()
                },
            )
            .for_key(key.to_owned()),
            cx,
        )
    })
}

#[test]
fn plugin_page_addresses_round_trip_and_cannot_alias_builtins() {
    let url = "ardia://plugin/reading/progress";
    let page = InternalPage::of(url).unwrap();
    assert_eq!(page.url(), url);
    assert_eq!(
        page,
        InternalPage::Plugin {
            key: Some("reading/progress".into())
        }
    );
    for url in [
        "ardia://plugin",
        "ardia://plugin/reading/../history",
        "ardia://plugin/reading/progress#hash",
        "ardia://plugin/reading/progress?x=1",
        "ardia://plugin/reading%2fprogress",
    ] {
        assert_eq!(
            InternalPage::of(url),
            Some(InternalPage::Plugin { key: None })
        );
    }
}

#[gpui::test]
fn page_routes_track_their_owner_view_and_restore_after_muting(cx: &mut TestAppContext) {
    let opened = Opened::launch(
        cx,
        WindowKind::Main,
        "ardia://plugin/reading/progress",
        |_| {},
    );
    let check = |cx: &mut TestAppContext| {
        opened.settle(cx);
        assert!(opened.bounds(cx, "page.root:reading/other").is_none());
        opened.bounds(cx, "page.root:reading/progress").is_some()
    };
    let _other = replace(cx, SlotId::PageRoot, "reading/other");
    assert!(!check(cx));
    let handle = replace(cx, SlotId::PageRoot, "reading/progress");
    assert!(check(cx));
    cx.update(|cx| chrome_slots::set_muted(SlotId::PageRoot, true, cx));
    assert!(!check(cx));
    cx.update(|cx| chrome_slots::set_muted(SlotId::PageRoot, false, cx));
    assert!(check(cx));
    cx.update(|cx| handle.dispose(cx));
    assert!(!check(cx));
}

#[gpui::test]
fn a_plugin_page_has_one_header_in_its_split_pane_and_above_it_alone(cx: &mut TestAppContext) {
    let page = "ardia://plugin/reading/progress";
    let header = "page.header:reading/progress";
    for address in ["toolbar", "sidebar"] {
        let opened = Opened::launch(cx, WindowKind::Main, page, |_| {});
        opened.act(
            cx,
            Action::UpdateSettings {
                patch: SettingsPatch::new().set("addressBar", address),
                from_sync: false,
            },
        );
        let _page = replace(cx, SlotId::PageRoot, "reading/progress");
        let _header = replace(cx, SlotId::PageHeader, "reading/progress");
        opened.settle(cx);
        let (row, body) = (
            opened.bounds(cx, "page-header-row").expect("its own row"),
            opened
                .bounds(cx, "page.root:reading/progress")
                .expect("the page"),
        );
        assert!(opened.bounds(cx, header).is_some(), "{address}");
        assert_eq!(row.bottom(), body.top(), "{address}");

        let first = opened.active();
        let second = opened.new_tab(cx, "https://example.org/");
        opened.act(
            cx,
            Action::SplitTabs {
                tabs: vec![first.clone(), second.clone()],
                orientation: Orientation::Horizontal,
            },
        );
        opened.settle(cx);
        let drawn = |cx: &mut TestAppContext, prefix: &str, tab: &TabId| {
            opened.bounds(cx, &format!("{prefix}:{tab}"))
        };
        assert!(opened.bounds(cx, "page-header-row").is_none(), "{address}");
        assert!(
            drawn(cx, "pane-page-header", &second).is_none(),
            "{address}"
        );
        let shared = drawn(cx, "pane-page-header", &first).expect("the pane's header");
        let content = opened.bounds(cx, header).expect("drawn once");
        assert_eq!(content.left(), shared.left(), "{address}");
        let grip = drawn(cx, "toolbar-pane-split", &first).expect("a grip");
        let close = drawn(cx, "toolbar-pane-close", &first).expect("a close button");
        assert!(grip.right() <= shared.left(), "{address}");
        assert!(shared.right() <= close.left(), "{address}");
    }
}

#[gpui::test]
fn native_managers_accept_keyed_page_views(cx: &mut TestAppContext) {
    let opened = Opened::launch(cx, WindowKind::Main, "ardia://newtab", |_| {});
    for (slot, url) in [
        (SlotId::HistoryRoot, "ardia://history?q=rust"),
        (SlotId::BookmarksRoot, "ardia://bookmarks"),
        (SlotId::DownloadsRoot, "ardia://downloads"),
    ] {
        let id = opened.new_tab(cx, url);
        opened.act(cx, Action::ActivateTab { tab: id.clone() });
        let handle = replace(cx, slot, id.as_str());
        opened.settle(cx);
        let name = format!("{}:{id}", slot.as_str());
        assert!(opened.bounds(cx, &name).is_some(), "{name}");
        cx.update(|cx| handle.dispose(cx));
        opened.settle(cx);
        assert!(opened.bounds(cx, &name).is_none());
    }
}

#[gpui::test]
fn settings_extensions_keep_navigation_and_plugin_management_native(cx: &mut TestAppContext) {
    let opened = Opened::launch(cx, WindowKind::Main, "https://example.org/", |_| {});
    let handle = cx
        .update(|cx| open_settings_window(opened.host.clone(), cx))
        .unwrap()
        .downcast::<SettingsWindowView>()
        .unwrap();
    let pane = |cx: &mut TestAppContext, pane| {
        handle
            .update(cx, |view, _, cx| view.select(pane, cx))
            .unwrap();
        cx.run_until_parked();
        let visual = VisualTestContext::from_window(handle.into(), cx);
        visual.run_until_parked();
        visual
    };
    let _section = replace(cx, SlotId::SettingsSection, "appearance");
    let mut visual = pane(cx, Pane::Appearance);
    assert!(visual.debug_bounds("settings.section:appearance").is_some());
    let _body = replace(cx, SlotId::SettingsRoot, "tabs");
    let mut visual = pane(cx, Pane::Tabs);
    assert!(visual.debug_bounds("settings.root:tabs").is_some());
    let _plugins = replace(cx, SlotId::SettingsRoot, "plugins");
    let _extra = replace(cx, SlotId::SettingsSection, "plugins");
    let mut visual = pane(cx, Pane::Plugins);
    assert!(visual.debug_bounds("settings.root:plugins").is_none());
    assert!(visual.debug_bounds("settings.section:plugins").is_none());
    assert!(visual.debug_bounds("settings-card").is_some());
}

#[gpui::test]
fn a_plugin_pages_backdrop_fills_its_pane_header_included(cx: &mut TestAppContext) {
    let opened = Opened::launch(
        cx,
        WindowKind::Main,
        "ardia://plugin/reading/progress",
        |_| {},
    );
    let _page = replace(cx, SlotId::PageRoot, "reading/progress");
    let _header = replace(cx, SlotId::PageHeader, "reading/progress");
    let _backdrop = replace(cx, SlotId::PageBackdrop, "reading/progress");
    let backdrop = "page.backdrop:reading/progress";
    opened.settle(cx);
    let alone = opened.bounds(cx, backdrop).expect("behind the page");
    let row = opened.bounds(cx, "page-header-row").expect("its own row");
    let body = opened
        .bounds(cx, "page.root:reading/progress")
        .expect("the page");
    let corner = |bounds: Bounds<Pixels>| (bounds.origin, bounds.size.width);
    assert_eq!(corner(alone), corner(row));
    assert_eq!(row.bottom(), body.top());

    let first = opened.active();
    let second = opened.new_tab(cx, "https://example.org/");
    opened.act(
        cx,
        Action::SplitTabs {
            tabs: vec![first.clone(), second.clone()],
            orientation: Orientation::Horizontal,
        },
    );
    opened.settle(cx);
    let pane = opened
        .bounds(cx, &format!("pane-card:{first}"))
        .expect("the pane");
    let shared = opened.bounds(cx, backdrop).expect("behind the pane");
    assert_eq!(corner(shared), corner(pane));
}
