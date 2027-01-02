use std::collections::HashMap;
use std::sync::Arc;

use engine::PageHole;
use gpui::{AnyElement, ObjectFit, Window, img, prelude::*};
use state::tabs::Tab;
use state::{TabId, WindowId};

use crate::UiHost;
use crate::scale::px;
use crate::window::chrome::Chrome;

const SMALLEST_PANEL: f64 = 40.0;

crate::window::forget::window_state! {
    static COVERED: HashMap<WindowId, Vec<TabId>>;
}

fn covered_tabs(holes: &[(TabId, PageHole)]) -> Vec<TabId> {
    let mut tabs: Vec<TabId> = Vec::new();
    for (tab, hole) in holes {
        let panel = hole.frame.width >= SMALLEST_PANEL && hole.frame.height >= SMALLEST_PANEL;
        if panel && !tabs.contains(tab) {
            tabs.push(tab.clone());
        }
    }
    tabs
}

fn newly_covered(window: &WindowId, tabs: Vec<TabId>) -> Option<Vec<TabId>> {
    COVERED.with_borrow_mut(|covered| {
        let known = covered.get(window).map_or(&[][..], Vec::as_slice);
        if known == tabs.as_slice() {
            return None;
        }
        let fresh = tabs
            .iter()
            .filter(|tab| !known.contains(tab))
            .cloned()
            .collect();
        if tabs.is_empty() {
            covered.remove(window);
        } else {
            covered.insert(window.clone(), tabs);
        }
        Some(fresh)
    })
}

pub(super) fn note(
    host: &Arc<dyn UiHost>,
    id: &WindowId,
    holes: &[(TabId, PageHole)],
    window: &Window,
) {
    let tabs = if crate::look::paints_see_through_materials() {
        covered_tabs(holes)
    } else {
        Vec::new()
    };
    let Some(fresh) = newly_covered(id, tabs) else {
        return;
    };
    for tab in &fresh {
        host.remember_tab_picture(tab);
    }
    window.on_next_frame(|window, _| window.refresh());
}

pub(crate) fn any(window: &WindowId) -> bool {
    COVERED.with_borrow(|covered| covered.contains_key(window))
}

pub(super) fn picture(c: &Chrome, tab: &Tab, corners: gpui::Corners<f32>) -> Option<AnyElement> {
    let covered = COVERED.with_borrow(|covered| {
        covered
            .get(&c.window.id)
            .is_some_and(|tabs| tabs.contains(&tab.id))
    });
    if !covered || !tab.page.has_page() {
        return None;
    }
    let picture = c.host.tab_picture(&tab.id)?;
    Some(
        img(picture)
            .absolute()
            .inset_0()
            .size_full()
            .rounded_tl(px(corners.top_left))
            .rounded_tr(px(corners.top_right))
            .rounded_br(px(corners.bottom_right))
            .rounded_bl(px(corners.bottom_left))
            .object_fit(ObjectFit::Fill)
            .debug_selector(|| "page-under-panels".into())
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use engine::Rect;

    use super::*;

    fn hole(width: f64, height: f64) -> PageHole {
        PageHole {
            frame: Rect::new(0.0, 0.0, width, height),
            ..PageHole::default()
        }
    }

    #[test]
    fn only_a_panel_that_opens_over_a_page_asks_for_its_picture() {
        let window = WindowId::from("page-under");
        let tab = TabId::from("t");
        let panel = vec![
            (tab.clone(), hole(300.0, 200.0)),
            (tab.clone(), hole(300.0, 60.0)),
        ];
        let sliver = vec![(tab.clone(), hole(900.0, 27.0))];
        assert_eq!(newly_covered(&window, covered_tabs(&sliver)), None);
        assert_eq!(
            newly_covered(&window, covered_tabs(&panel)),
            Some(vec![tab])
        );
        assert!(any(&window));
        assert_eq!(newly_covered(&window, covered_tabs(&panel)), None);
        assert_eq!(newly_covered(&window, covered_tabs(&[])), Some(Vec::new()));
        assert!(!any(&window));
    }
}
