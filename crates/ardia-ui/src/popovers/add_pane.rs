use std::collections::HashMap;
use std::sync::Arc;

use ardia_state::splits::{SplitSide, SplitView};
use ardia_state::windows::{Popover, WindowKind};
use ardia_state::{Action, TabId};
use ardia_theme::layout::{panel, toolbar};
use gpui::{
    AnyElement, Hsla, IntoElement, MouseButton, ParentElement, SharedString, Styled, div,
    prelude::*,
};

use crate::content::split_empty::{SUGGESTED_TABS, split_suggestions};
use crate::host::{CompanionPage, HostCommand};
use crate::msg::Msg;
use crate::pages::reader::has_origin;
use crate::popovers::panel::surface;
use crate::primitives::controls::{IconButton, MenuRow, section_label, separator, tooltip};
use crate::primitives::favicon::render_favicon;
use crate::primitives::icons::Icon;
use crate::primitives::suggestion::ROW_ICON_BOX;
use crate::primitives::tokens::{Curve, Tween, duration};
use crate::scale::px;
use crate::sidebar::header::{DOWNLOADS_SIZE, footer_downloads_inset};
use crate::sidebar::motion_clock;
use crate::window::chrome::Chrome;
use crate::window::hover_hold::ToolbarPopoverTrigger;
use crate::window::layout::Rect;

pub const ADD_PANE_POPOVER: &str = "addPane";
pub const WIDTH: f32 = 252.0;
const TRIGGER: &str = "add-pane";
const TOOLBAR_EDGE: f32 = 6.0;
const NARROWEST_BAR: f32 = 300.0;
const PLUS: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\" fill=\"none\" stroke=\"#000\" stroke-width=\"1.35\" stroke-linecap=\"round\"><path d=\"M8 3v10M3 8h10\"/></svg>";

crate::window::forget::window_state! {
    static TURNS: HashMap<String, Tween>;
}

pub fn popover() -> Popover {
    Popover::Custom(ADD_PANE_POPOVER.to_owned())
}

pub fn is_add_pane(popover: &Popover) -> bool {
    matches!(popover, Popover::Custom(name) if name == ADD_PANE_POPOVER)
}

fn offered(c: &Chrome) -> bool {
    c.window.kind != WindowKind::LittleArdia && c.active.is_some()
}

fn footer_share() -> f32 {
    footer_downloads_inset() + DOWNLOADS_SIZE + panel::ICON_GAP
}

pub fn in_footer(c: &Chrome) -> bool {
    offered(c)
        && c.layout.sidebar_shows_address()
        && !crate::sidebar::header::minimal_parts_hidden(c)
        && crate::sidebar::footer::keeps_its_cells_beside(c, footer_share())
}

pub fn footer_room(c: &Chrome) -> f32 {
    if in_footer(c) { footer_share() } else { 0.0 }
}

fn corner(c: &Chrome) -> f32 {
    crate::window::caption_buttons::toolbar_corner_room(
        c.layout,
        crate::window::caption_buttons::platform(),
        c.layout.card.w,
    )
}

pub fn in_toolbar(c: &Chrome) -> bool {
    offered(c)
        && !in_footer(c)
        && c.layout.card.w - corner(c) >= NARROWEST_BAR
        && c.active.is_some_and(|tab| has_room(c, &tab.id))
}

pub fn toolbar_room(c: &Chrome, right: f32) -> f32 {
    if right >= c.layout.card.w - 0.5 && in_toolbar(c) {
        let row = toolbar::themed_row(c.state.settings.compact_toolbar);
        row.button + row.item_gap
    } else {
        0.0
    }
}

fn turned(window_id: &str, open: bool, window: &gpui::Window) -> f32 {
    let now = motion_clock::now();
    let target = if open { 1.0 } else { 0.0 };
    TURNS.with(|turns| {
        let mut turns = turns.borrow_mut();
        let tween = turns
            .entry(window_id.to_owned())
            .or_insert_with(|| Tween::at(target));
        let time = if open {
            duration::base()
        } else {
            duration::fast()
        };
        tween.retarget(target, time, Curve::Enter, now);
        if tween.running(now) {
            window.request_animation_frame();
        }
        tween.value(now)
    })
}

#[cfg(test)]
pub(crate) fn turn_now(window_id: &str) -> f32 {
    TURNS.with(|turns| {
        turns
            .borrow()
            .get(window_id)
            .map_or(0.0, |tween| tween.value(motion_clock::now()))
    })
}

#[derive(IntoElement)]
struct TurningPlus {
    window: String,
    open: bool,
    color: Hsla,
}

impl gpui::RenderOnce for TurningPlus {
    fn render(self, window: &mut gpui::Window, _: &mut gpui::App) -> impl IntoElement {
        let turn = turned(&self.window, self.open, window);
        gpui::svg()
            .data(PLUS.as_bytes())
            .flex_none()
            .size(px(toolbar::GLYPH))
            .text_color(self.color)
            .with_transformation(gpui::Transformation::rotate(gpui::turns(turn / 8.0)))
    }
}

struct ButtonLook {
    side: f32,
    corner: f32,
    ink: Hsla,
    fills: (Hsla, Hsla),
}

fn button(c: &Chrome, owner: &TabId, look: ButtonLook) -> AnyElement {
    let open = c.window.chrome.popover.as_ref().is_some_and(is_add_pane);
    let anchor = ToolbarPopoverTrigger::new(c, owner, TRIGGER);
    let measured = anchor.clone();
    let tab = owner.clone();
    let emit = c.emit.clone();
    let face = IconButton::toolbar_surface_on(
        div(),
        TRIGGER,
        crate::i18n::t("Add to Split View"),
        look.side,
        look.corner,
        open,
        look.fills,
    )
    .debug_selector(|| TRIGGER.into())
    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
    .on_click(move |event, window, cx| {
        emit.send(
            Msg::ToggleToolbarPopover {
                tab: tab.clone(),
                popover: popover(),
                anchor: anchor.anchor(event.position()),
            },
            window,
            cx,
        );
    })
    .when(!open, |this| {
        this.tooltip(tooltip("Add to Split View".into(), c.p))
    })
    .child(TurningPlus {
        window: c.window.id.as_str().to_owned(),
        open,
        color: look.ink,
    });
    div()
        .flex_none()
        .on_children_prepainted(move |children, window, _| {
            if let Some(bounds) = children.first() {
                measured.measure(*bounds, window);
            }
        })
        .child(face)
        .into_any_element()
}

pub fn toolbar_button(c: &Chrome) -> Option<AnyElement> {
    let owner = &c.active.filter(|_| in_toolbar(c))?.id;
    let row = toolbar::themed_row(c.state.settings.compact_toolbar);
    let ink = crate::content::toolbar::corner_ink(c);
    Some(
        div()
            .absolute()
            .right(px(corner(c) + TOOLBAR_EDGE))
            .top(px(row.center - row.button / 2.0))
            .child(button(
                c,
                owner,
                ButtonLook {
                    side: row.button,
                    corner: row.button_radius,
                    ink: ink.icon,
                    fills: (ink.hover, ink.pressed),
                },
            ))
            .into_any_element(),
    )
}

pub fn pane_button(
    c: &Chrome,
    row: &toolbar::ToolbarRow,
    ink: &crate::content::toolbar::ToolbarInk,
) -> Option<AnyElement> {
    let owner = &c.active.filter(|_| in_toolbar(c))?.id;
    Some(button(
        c,
        owner,
        ButtonLook {
            side: row.button,
            corner: row.button_radius,
            ink: ink.icon,
            fills: (ink.hover, ink.pressed),
        },
    ))
}

pub fn footer_button(c: &Chrome) -> Option<AnyElement> {
    let owner = &c.active.filter(|_| in_footer(c))?.id;
    Some(
        div()
            .absolute()
            .right(px(footer_downloads_inset()))
            .bottom(px(footer_downloads_inset()))
            .child(button(
                c,
                owner,
                ButtonLook {
                    side: DOWNLOADS_SIZE,
                    corner: ardia_theme::tokens::radius::toolbar(),
                    ink: c.p.icon,
                    fills: (c.p.toolbar_hover, c.p.toolbar_pressed),
                },
            ))
            .into_any_element(),
    )
}

pub struct Placed {
    pub element: AnyElement,
    pub corner: (f32, f32),
    pub from_right: bool,
    pub upward: bool,
}

pub fn placed(c: &Chrome, owner: &TabId, anchor: Option<Rect>) -> Placed {
    let (width, height) = (c.layout.width, c.layout.height);
    let margin = panel::POPOVER_MARGIN;
    let anchor = anchor.unwrap_or_else(|| Rect::new(width - margin, margin, 0.0, 0.0));
    let upward = c.layout.sidebar_shows_address();
    let from_right = !upward || anchor.x + anchor.w / 2.0 > width / 2.0;
    let wanted = if from_right {
        anchor.right() - WIDTH
    } else {
        anchor.right() - anchor.w
    };
    let left = wanted.clamp(margin, (width - WIDTH - margin).max(margin));
    let place = div().absolute().left(px(left));
    let (place, edge) = if upward {
        let bottom = (height - anchor.y + margin).max(margin);
        (place.bottom(px(bottom)), height - bottom)
    } else {
        let top = anchor.bottom() + margin;
        (place.top(px(top)), top)
    };
    Placed {
        element: place.child(menu(c, owner)).into_any_element(),
        corner: (left + if from_right { WIDTH } else { 0.0 }, edge),
        from_right,
        upward,
    }
}

fn last_pane(c: &Chrome, owner: &TabId) -> TabId {
    c.state
        .split_of(owner.as_str())
        .and_then(|split| split.tab_ids().last().cloned())
        .unwrap_or_else(|| owner.clone())
}

pub fn has_room(c: &Chrome, owner: &TabId) -> bool {
    let split = c.state.split_of(owner.as_str());
    let last = last_pane(c, owner);
    SplitView::can_insert(split.map(|split| &**split), last.as_str(), SplitSide::Right)
}

fn page_to_read(c: &Chrome, owner: &TabId) -> Option<TabId> {
    let readable = |tab: &TabId| {
        c.state
            .tab(tab.as_str())
            .is_some_and(|tab| has_origin(&tab.url))
    };
    if readable(owner) {
        return Some(owner.clone());
    }
    let split = c.state.split_of(owner.as_str())?;
    split.tab_ids().iter().find(|tab| readable(tab)).cloned()
}

#[derive(Clone)]
enum Pick {
    Webpage,
    Companion(CompanionPage),
    Tab(TabId),
}

fn picked(
    c: &Chrome,
    owner: &TabId,
    pick: Pick,
) -> impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static {
    let (emit, host) = (c.emit.clone(), Arc::clone(c.host));
    let (window_id, owner, last) = (c.window.id.clone(), owner.clone(), last_pane(c, owner));
    move |_, window, cx| {
        ardia_telemetry::counts::count("add_pane_picks");
        let mut actions = vec![Action::SetPopover {
            window: window_id.clone(),
            popover: None,
        }];
        if last != owner && !matches!(pick, Pick::Tab(_)) {
            actions.push(Action::ActivateTab { tab: last.clone() });
        }
        match &pick {
            Pick::Webpage => actions.push(Action::OpenSplitPane {
                window: window_id.clone(),
                side: SplitSide::Right,
                url: None,
            }),
            Pick::Tab(tab) => actions.push(Action::DropIntoSplit {
                tab: tab.clone(),
                anchor: last.clone(),
                side: SplitSide::Right,
            }),
            Pick::Companion(_) => {}
        }
        for action in actions {
            emit.send(Msg::Store(action), window, cx);
        }
        if let Pick::Companion(page) = &pick {
            host.send(HostCommand::OpenCompanion(window_id.clone(), page.clone()));
        }
    }
}

fn menu(c: &Chrome, owner: &TabId) -> AnyElement {
    let p = c.p;
    let room = has_room(c, owner);
    let row = |id: &'static str, title: &'static str, glyph: Icon, pick: Pick| {
        MenuRow::new(id, title, p)
            .icon(glyph)
            .disabled(!room)
            .on_click(picked(c, owner, pick))
    };
    let tabs: Vec<AnyElement> = split_suggestions(c.state, owner)
        .into_iter()
        .take(SUGGESTED_TABS)
        .filter_map(|id| c.state.tab(id.as_str()))
        .map(|tab| {
            MenuRow::raw(
                SharedString::from(format!("add-pane-tab:{}", tab.id)),
                tab.display_title(),
                p,
            )
            .icon_element(render_favicon(&c.favicon(tab), ROW_ICON_BOX, p))
            .disabled(!room)
            .on_click(picked(c, owner, Pick::Tab(tab.id.clone())))
            .into_any_element()
        })
        .collect();
    surface("add-pane-menu", WIDTH, p)
        .debug_selector(|| "add-pane-menu".into())
        .py(px(panel::ROW_INSET))
        .child(row(
            "add-pane-webpage",
            "Webpage",
            Icon::Globe,
            Pick::Webpage,
        ))
        .when(c.window.kind != WindowKind::Incognito, |this| {
            let page = page_to_read(c, owner);
            this.child(
                MenuRow::new("add-pane-reader", "Reader", p)
                    .icon(Icon::Reader)
                    .disabled(!room || page.is_none())
                    .on_click(picked(
                        c,
                        owner,
                        Pick::Companion(CompanionPage::Reader(
                            page.unwrap_or_else(|| owner.clone()),
                        )),
                    )),
            )
            .child(row(
                "add-pane-chat",
                "Chat",
                Icon::BubbleLeft,
                Pick::Companion(CompanionPage::Chat),
            ))
            .child(row(
                "add-pane-note",
                "Note",
                Icon::Pencil,
                Pick::Companion(CompanionPage::Note),
            ))
        })
        .when(!room, |this| {
            this.child(separator(p))
                .child(section_label("Close a pane to add another", p))
        })
        .when(room && !tabs.is_empty(), |this| {
            this.child(separator(p))
                .child(section_label("Open Tabs", p))
                .children(tabs)
        })
        .into_any_element()
}
