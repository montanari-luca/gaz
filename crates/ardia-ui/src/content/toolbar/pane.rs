use ardia_state::BrowserState;
use ardia_state::tabs::{SecurityState, Tab};
use ardia_state::windows::Popover;
use ardia_theme::layout::toolbar;
use gpui::{AnyElement, MouseButton, SharedString, div, prelude::*};

use super::{
    Bar, FIELD_TEXT_LEFT, FieldButtons, LOCK_GAP, LOCK_LEFT, LOCK_WIDTH, ToolbarInk, ToolbarPlan,
    capture_icon, capture_tooltip, insecure, pane_owns_incognito,
};
use crate::content::toolbar_menus::PaneMenu;
use crate::host_data::MediaCapture;
use crate::msg::{MenuTarget, Msg};
use crate::primitives::a11y::Accessible;
use crate::primitives::controls::IconButton;
use crate::primitives::icons::{Icon, icon};
use crate::scale::px;
use crate::sidebar::header::window_menu;
use crate::window::chrome::Chrome;
use crate::window::layout::{ChromeLayout, Rect};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PaneBadges {
    incognito: bool,
    warning: bool,
}

impl PaneBadges {
    pub fn new(tab: &Tab, incognito: bool) -> Self {
        Self {
            incognito,
            warning: insecure(tab),
        }
    }

    pub fn width(self) -> f32 {
        (usize::from(self.incognito) + usize::from(self.warning)) as f32 * LOCK_WIDTH
    }

    fn fits(self, width: f32) -> bool {
        width >= toolbar::COMPACT.button + self.width()
    }

    pub(super) fn field_min(self, row: &toolbar::ToolbarRow) -> f32 {
        let leading = if self.incognito || self.warning {
            LOCK_LEFT + self.width() + LOCK_GAP
        } else {
            FIELD_TEXT_LEFT
        };
        leading + row.field_button + ardia_theme::tokens::space::XS
    }

    pub fn bar_height(self, state: &BrowserState, layout: &ChromeLayout, rect: Rect) -> f32 {
        let height = toolbar::row(state.settings.compact_toolbar).height;
        if has_lower_row(layout, rect.y) && self.fits(rect.w) && rect.h >= height {
            height
        } else {
            0.0
        }
    }

    pub(crate) fn elements(
        self,
        c: &Chrome,
        tab: &Tab,
        ink: ToolbarInk,
        height: f32,
        left: f32,
        button_radius: f32,
    ) -> impl Iterator<Item = AnyElement> {
        let badge = |id: &'static str, margin: f32, title: &'static str| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .flex_none()
                .ml(px(margin))
                .w(px(LOCK_WIDTH.min(height)))
                .h(px(height))
                .flex()
                .items_center()
                .justify_center()
                .tooltip(crate::primitives::controls::tooltip(title.into(), c.p))
        };
        let incognito = self.incognito.then(|| {
            badge("url-incognito", left, "Incognito")
                .a11y(crate::primitives::a11y::Role::Group, "Incognito")
                .child(icon(
                    Icon::Incognito,
                    height.min(crate::primitives::tokens::icon_size::L),
                    ink.secondary,
                ))
                .into_any_element()
        });
        let warning = self.warning.then(|| {
            let title = "Connection is not secure";
            let color = if tab.live.security == SecurityState::Dangerous {
                c.p.destructive
            } else {
                ink.secondary
            };
            div()
                .flex_none()
                .ml(px(if self.incognito { 0. } else { left }))
                .child(super::toolbar_popover_button(
                    c,
                    &tab.id,
                    Popover::SiteControls,
                    "url-lock",
                    IconButton::new("url-lock", Icon::LockWarning, c.p)
                        .selector("url-lock")
                        .square(LOCK_WIDTH.min(height), button_radius)
                        .glyph(height.min(crate::primitives::tokens::icon_size::L))
                        .color(color)
                        .fills(ink.hover, ink.pressed)
                        .tooltip(title, c.p),
                ))
                .into_any_element()
        });
        incognito.into_iter().chain(warning)
    }
}

pub fn toolbar_width(
    c: &Chrome,
    left: f32,
    width: f32,
    upper: bool,
    badges: Option<PaneBadges>,
) -> f32 {
    let available = if upper {
        let room = crate::window::caption_buttons::toolbar_corner_room(
            c.layout,
            crate::window::caption_buttons::platform(),
            c.layout.card.w,
        );
        let leading = (c.layout.toolbar_lights_inset() - left).max(0.0);
        let room = match badges {
            Some(_) => room,
            None => room + crate::popovers::add_pane::toolbar_room(c, left + width),
        };
        (width.min(c.layout.card.w - room - left) - leading).max(0.0)
    } else {
        width
    };
    match badges {
        Some(badges) if !badges.fits(available) => 0.0,
        Some(_) => available.floor(),
        None => available,
    }
}

impl FieldButtons {
    pub(super) fn count(self) -> usize {
        [
            self.page,
            self.split,
            self.site_controls,
            self.reader,
            self.translate,
            self.zoom,
            self.popups,
            self.open_in_app,
        ]
        .into_iter()
        .filter(|visible| *visible)
        .count()
    }

    pub(super) fn hidden_by(self, shown: Self, site_overflow: bool) -> Self {
        Self {
            site_controls: site_overflow || self.site_controls && !shown.site_controls,
            popups: self.popups && !shown.popups,
            page: self.page && !shown.page,
            split: self.split && !shown.split,
            reader: self.reader && !shown.reader,
            translate: self.translate && !shown.translate,
            zoom: self.zoom && !shown.zoom,
            open_in_app: self.open_in_app && !shown.open_in_app,
            lock: false,
        }
    }
}

impl ToolbarPlan {
    pub(super) fn reserve_field(
        &mut self,
        row: &toolbar::ToolbarRow,
        minimum: f32,
        controls: usize,
    ) {
        if self.navigation_left.is_some()
            || (self.items.actions == 0 && !self.items.overflow)
            || self.field_width >= minimum + controls as f32 * row.field_button
        {
            return;
        }
        self.fold_navigation(row, minimum, self.field_left + self.field_width);
    }

    pub(super) fn slide_toggle(&mut self, row: &toolbar::ToolbarRow, drift: f32) {
        let shift = drift.min(row.button_pitch());
        self.field_left -= shift;
        self.field_width += shift;
        self.toggle_end = (self.toggle_end - drift).max(0.0);
    }

    pub(super) fn fold_navigation(&mut self, row: &toolbar::ToolbarRow, minimum: f32, end: f32) {
        let left = if end - self.toggle_end >= minimum + row.button + self.leading_extra {
            self.toggle_end
        } else {
            0.0
        };
        self.navigation_left = Some(left);
        self.field_left = left + row.button + self.leading_extra;
        self.field_width = end - self.field_left;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PaneOverflow {
    pub folded: Option<MediaCapture>,
    pub buttons: Option<FieldButtons>,
    pub tools: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct SplitRow {
    pub toggle: bool,
    pub grip: f32,
    pub field_left: f32,
    pub field_right: f32,
    pub folded: bool,
    pub add: Option<f32>,
    pub close: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SplitRoom {
    pub width: f32,
    pub toggle: bool,
    pub drift: f32,
    pub add: bool,
    pub navigates: bool,
    pub leading: f32,
    pub minimum: f32,
    pub badges: f32,
}

pub(super) fn split_row(row: &toolbar::ToolbarRow, room: SplitRoom) -> SplitRow {
    let pitch = row.button_pitch();
    let edge = row.edge();
    let least = room.leading + room.minimum;
    let ends = |close: bool, edge: f32| {
        let mut right = edge;
        let close = close.then_some(right);
        if close.is_some() {
            right += pitch;
        }
        let add = room.add.then_some(right);
        if add.is_some() {
            right += pitch;
        }
        (close, add, right)
    };
    let slide = if room.toggle {
        room.drift.min(pitch)
    } else {
        0.0
    };
    let (close, add, field_right) = ends(true, edge);
    let grip = edge + if room.toggle { pitch - slide } else { 0.0 };
    let field_left = grip + if room.navigates { 4.0 * pitch } else { pitch };
    if room.width >= field_left + least + row.field_button + field_right {
        return SplitRow {
            toggle: room.toggle,
            grip,
            field_left,
            field_right,
            folded: false,
            add,
            close,
        };
    }
    let toggle_end = (toolbar::ICON_CENTERS[0] + row.button / 2.0 - room.drift).max(0.0);
    let tight = edge.min((room.width - row.button).max(0.0) / 2.0);
    let (close, add, field_right) = ends(true, edge);
    let holds = |left: f32, right: f32, least: f32| room.width >= left + least + right;
    let toggle = room.toggle && holds(toggle_end + pitch, field_right, least);
    let grip = if toggle { toggle_end } else { tight };
    let field_left = grip + pitch;
    let (_, _, without_close) = ends(false, tight);
    let (close, add, field_right) = if holds(field_left, field_right, least) {
        (close, add, field_right)
    } else if holds(field_left, without_close, least) {
        ends(false, tight)
    } else if holds(field_left + room.badges, field_right, 0.0) {
        (close, add, field_right)
    } else {
        let mut plain = ends(false, tight);
        plain.1 = plain
            .1
            .filter(|_| holds(field_left + room.badges, plain.2, 0.0));
        plain
    };
    SplitRow {
        toggle,
        grip,
        field_left,
        field_right,
        folded: true,
        add,
        close,
    }
}

pub(super) fn header_grip(
    bar: &Bar,
    tab: &Tab,
    split: &SplitRow,
    width: f32,
    overflow: PaneOverflow,
    badges: PaneBadges,
) -> AnyElement {
    let row = bar.row;
    let square = row.button.min((width - badges.width()).max(0.0));
    let look = header_look(bar, square, overflow, badges);
    div()
        .id("toolbar-pane-grip")
        .on_mouse_down(MouseButton::Right, window_menu::control_press)
        .absolute()
        .left(px(split
            .grip
            .min((width - badges.width() - square).max(0.0))))
        .top(px(row.center - square / 2.0))
        .flex()
        .items_center()
        .child(pane_grip(bar.c, tab, &look))
        .children(look.badges.elements(
            bar.c,
            tab,
            look.ink,
            square.min(LOCK_WIDTH),
            0.0,
            look.radius,
        ))
        .into_any_element()
}

pub(super) fn header_ends(bar: &Bar, tab: &Tab, split: &SplitRow) -> Vec<AnyElement> {
    let row = bar.row;
    let look = header_look(
        bar,
        row.button,
        PaneOverflow::default(),
        PaneBadges::default(),
    );
    let placed = |right: f32, button: AnyElement| {
        div()
            .on_mouse_down(MouseButton::Right, window_menu::control_press)
            .absolute()
            .right(px(right))
            .top(px(row.center - row.button / 2.0))
            .child(button)
            .into_any_element()
    };
    let add = split.add.and_then(|right| {
        crate::popovers::add_pane::pane_button(bar.c, row, &bar.ink)
            .map(|button| placed(right, button))
    });
    let close = split
        .close
        .map(|right| placed(right, pane_close(bar.c, tab, &look)));
    add.into_iter().chain(close).collect()
}

fn header_look(
    bar: &Bar,
    square: f32,
    overflow: PaneOverflow,
    badges: PaneBadges,
) -> PaneControlLook {
    PaneControlLook {
        ink: bar.ink,
        square,
        radius: bar.row.button_radius,
        ids: ["toolbar-pane-split", "toolbar-pane-close"],
        source: crate::content::pane_drag::PaneDragSource::Toolbar,
        overflow,
        badges,
    }
}

pub(super) fn site_name(
    bar: &Bar,
    tab: &Tab,
    plan: &ToolbarPlan,
    incognito: f32,
) -> (AnyElement, PaneOverflow) {
    use crate::content::developer_bar::{FIELD_GLYPH, developer_mode_shown, tools_buttons};
    let c = bar.c;
    let row = bar.row;
    let badges = PaneBadges::new(tab, incognito > 0.0);
    let developer = developer_mode_shown(c.state, &tab.url);
    let tools = developer && plan.field_width >= badges.field_min(row) + 3.0 * row.field_button;
    let ink = ToolbarInk {
        text: bar.ink.secondary,
        ..bar.ink
    };
    let id = tab.id.clone();
    let name = div()
        .id("pane-site-name")
        .debug_selector(move || format!("pane-site-name:{id}"))
        .absolute()
        .left(px(plan.field_left))
        .top(px(toolbar::url_field_top(row)))
        .w(px(plan.field_width.max(0.0)))
        .h(px(row.field))
        .flex()
        .items_center()
        .overflow_hidden()
        .children(badges.elements(c, tab, bar.ink, row.field, 0.0, row.field_button_radius))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .pl(px(ardia_theme::tokens::space::XS))
                .child(super::field_text(c, &ink, tab, false)),
        )
        .when(tools, |this| {
            this.child(
                div()
                    .flex_none()
                    .flex()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .children(tools_buttons(
                        c,
                        tab,
                        bar.ink,
                        row.field_button,
                        row.field_button_radius,
                        FIELD_GLYPH,
                    )),
            )
        })
        .into_any_element();
    let overflow = PaneOverflow {
        tools: developer && !tools,
        ..Default::default()
    };
    (name, overflow)
}

fn starts_drag(
    c: &Chrome,
    tab: &Tab,
    ink: ToolbarInk,
) -> impl Fn(&gpui::MouseDownEvent, &mut gpui::Window, &mut gpui::App) + 'static {
    let id = tab.id.clone();
    let emit = c.emit.clone();
    let activate = (!c.is_active(&id))
        .then(|| Msg::Store(ardia_state::Action::ActivateTab { tab: id.clone() }));
    let look = crate::content::pane_drag::PaneButtonLook {
        size: toolbar::row(c.state.settings.compact_toolbar).button,
        radius: ardia_theme::tokens::radius::toolbar(),
        glyph: Icon::Grip,
        glyph_size: toolbar::GLYPH,
        fill: ink.pressed,
        ink: ink.icon,
    };
    move |event, window, cx| {
        if let Some(activate) = activate.clone() {
            emit.send(activate, window, cx);
        }
        crate::content::pane_drag::press_from(
            crate::content::pane_drag::PaneDragSource::Toolbar,
            id.clone(),
            look.clone(),
            event,
            window,
            cx,
        );
    }
}

pub(super) fn drags_pane(
    header: gpui::Div,
    c: &Chrome,
    tab: &Tab,
    ink: ToolbarInk,
    lights_end: f32,
) -> gpui::Div {
    let start = starts_drag(c, tab, ink);
    header.on_mouse_down(MouseButton::Left, move |event, window, cx| {
        use crate::sidebar::header::{
            EMPTY_BAR, TitlebarGesture, move_window_natively, note_titlebar_press,
        };
        match note_titlebar_press(EMPTY_BAR, event, window) {
            TitlebarGesture::Zoom => window.titlebar_double_click(),
            TitlebarGesture::Rest => {}
            TitlebarGesture::Drag if crate::scale::points(event.position.x) < lights_end => {
                move_window_natively(window)
            }
            TitlebarGesture::Drag => start(event, window, cx),
        }
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaneControlLook {
    pub ink: ToolbarInk,
    pub square: f32,
    pub radius: f32,
    pub ids: [&'static str; 2],
    pub source: crate::content::pane_drag::PaneDragSource,
    pub overflow: PaneOverflow,
    pub badges: PaneBadges,
}

fn toolbar_menu(c: &Chrome, tab: &Tab, folded: bool, overflow: PaneOverflow) -> MenuTarget {
    MenuTarget::PaneToolbar(PaneMenu {
        tab: tab.id.clone(),
        window: c.window.id.clone(),
        split: c.state.split_of(tab.id.as_str()).map(|s| s.id.clone()),
        active: c.is_active(&tab.id),
        anchor: Default::default(),
        history: folded
            .then(|| crate::content::nav_buttons::history_of(c.state, tab, c.host.as_ref())),
        loading: (folded && super::reload_enabled(tab)).then_some(tab.live.loading),
        buttons: FieldButtons {
            site_controls: !tab.shows_new_tab(),
            ..overflow.buttons.unwrap_or_else(|| FieldButtons {
                popups: !crate::site::render::site_page_of(c, tab).popups.is_empty(),
                ..Default::default()
            })
        },
        tools: overflow.tools,
    })
}

pub(super) fn navigation_button(
    bar: &Bar,
    tab: &Tab,
    left: f32,
    overflow: PaneOverflow,
) -> AnyElement {
    let row = bar.row;
    let menu = toolbar_menu(bar.c, tab, true, overflow);
    let emit = bar.c.emit.clone();
    let anchor =
        crate::window::hover_hold::ToolbarPopoverTrigger::new(bar.c, &tab.id, "toolbar-navigation");
    let measured = anchor.clone();
    div()
        .absolute()
        .left(px(left))
        .top(px(row.center - row.button / 2.0))
        .on_mouse_down(MouseButton::Right, window_menu::control_press)
        .on_children_prepainted(move |children, window, _| {
            if let Some(bounds) = children.first() {
                measured.measure(*bounds, window);
            }
        })
        .child(
            IconButton::new("toolbar-navigation", Icon::Ellipsis, bar.c.p)
                .selector("toolbar-navigation")
                .square(row.button, row.button_radius)
                .glyph(toolbar::GLYPH)
                .color(bar.ink.icon)
                .fills(bar.ink.hover, bar.ink.pressed)
                .tooltip("Navigation", bar.c.p)
                .on_click(move |event, window, cx| {
                    let mut menu = menu.clone();
                    if let MenuTarget::PaneToolbar(pane) = &mut menu {
                        pane.anchor = anchor.anchor(event.position());
                    }
                    emit.send(Msg::Menu(Some((menu, event.position()))), window, cx)
                }),
        )
        .into_any_element()
}

pub fn pane_grip(c: &Chrome, tab: &Tab, look: &PaneControlLook) -> AnyElement {
    let ink = look.ink;
    let [split_id, _] = look.ids;
    let source = look.source;
    let rest = match source {
        crate::content::pane_drag::PaneDragSource::Toolbar => Icon::Grip,
        crate::content::pane_drag::PaneDragSource::Handle => Icon::Ellipsis,
    };
    let folded = look.overflow.folded.is_some();
    let (glyph, title, color): (_, SharedString, _) = match look.overflow.folded {
        Some(capture) if capture.any() => (
            capture_icon(capture.camera, capture.screen),
            format!(
                "Pane Actions ({})",
                capture_tooltip(capture.camera, capture.microphone, capture.screen)
            )
            .into(),
            c.p.destructive,
        ),
        Some(_) => (rest, "Pane Actions".into(), ink.icon),
        None => (rest, "Split View".into(), ink.icon),
    };
    let glyph_size = toolbar::GLYPH.min(look.square);
    let split_emit = c.emit.clone();
    let menu = if folded
        || look.overflow.buttons.unwrap_or_default() != FieldButtons::default()
        || look.overflow.tools
    {
        toolbar_menu(c, tab, folded, look.overflow)
    } else {
        MenuTarget::SplitPane(tab.id.clone())
    };
    let stale =
        c.ui.menu
            .as_ref()
            .is_some_and(|(open, _)| match (open, &menu) {
                (MenuTarget::PaneToolbar(open), MenuTarget::PaneToolbar(current)) => {
                    open.tab == tab.id && !open.same_items(current)
                }
                (MenuTarget::PaneToolbar(open), _) => open.tab == tab.id,
                (MenuTarget::SplitPane(id), _) => id == &tab.id && open != &menu,
                _ => false,
            });
    let split_selector = tab.id.clone();
    let (hover, pressed) = (ink.hover, ink.pressed);
    let button = crate::primitives::controls::IconButton::toolbar_surface_on(
        div().when(stale, |button| {
            let emit = c.emit.clone();
            button.on_children_prepainted(move |_, window, cx| {
                emit.defer(Msg::Menu(None), window, cx);
            })
        }),
        split_id,
        title.clone(),
        look.square,
        look.radius,
        false,
        (hover, pressed),
    );
    let anchor = crate::window::hover_hold::ToolbarPopoverTrigger::new(c, &tab.id, split_id);
    let measured = anchor.clone();
    let split = button
        .debug_selector(move || format!("{split_id}:{split_selector}"))
        .tooltip(crate::primitives::controls::tooltip(title, c.p))
        .on_mouse_down(MouseButton::Left, {
            let drag_look = crate::content::pane_drag::PaneButtonLook {
                size: look.square,
                radius: look.radius,
                glyph,
                glyph_size,
                fill: ink.pressed,
                ink: color,
            };
            let tab = tab.id.clone();
            move |event, window, cx| {
                cx.stop_propagation();
                crate::content::pane_drag::press_from(
                    source,
                    tab.clone(),
                    drag_look.clone(),
                    event,
                    window,
                    cx,
                )
            }
        })
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            if !crate::content::pane_drag::click_allowed(window, cx) {
                return;
            }
            source.note_use();
            let mut menu = menu.clone();
            if let MenuTarget::PaneToolbar(pane) = &mut menu {
                pane.anchor = anchor.anchor(event.position());
            }
            split_emit.send(Msg::Menu(Some((menu, event.position()))), window, cx)
        })
        .child(icon(glyph, glyph_size, color))
        .into_any_element();
    div()
        .flex_none()
        .on_children_prepainted(move |children, window, _| {
            if let Some(bounds) = children.first() {
                measured.measure(*bounds, window);
            }
        })
        .child(split)
        .into_any_element()
}

pub fn pane_close(c: &Chrome, tab: &Tab, look: &PaneControlLook) -> AnyElement {
    let ink = look.ink;
    let [_, close_id] = look.ids;
    let selector = tab.id.clone();
    div()
        .flex_none()
        .debug_selector(move || format!("{close_id}:{selector}"))
        .child(
            IconButton::new(close_id, Icon::XMark, c.p)
                .square(look.square, look.radius)
                .glyph(toolbar::GLYPH.min(look.square))
                .weight(crate::icon_picker::symbols::SymbolWeight::Medium)
                .color(ink.icon)
                .fills(ink.hover, ink.pressed)
                .tooltip("Close Pane", c.p)
                .on_click(c.emit.click(Msg::CloseTab(tab.id.clone()))),
        )
        .into_any_element()
}

pub(super) fn page_controls(
    bar: &Bar,
    tab: &Tab,
    split: &SplitRow,
    width: f32,
    header: AnyElement,
) -> AnyElement {
    let start = starts_drag(bar.c, tab, bar.ink);
    let id = tab.id.clone();
    div()
        .id("pane-page-header")
        .map(window_menu::guard)
        .debug_selector(move || format!("pane-page-header:{id}"))
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            start(event, window, cx);
            cx.stop_propagation();
        })
        .absolute()
        .left(px(split.field_left))
        .top_0()
        .w(px((width - split.field_left - split.field_right).max(0.0)))
        .h(px(bar.row.height))
        .overflow_hidden()
        .child(header)
        .into_any_element()
}

pub fn bar_fits(c: &Chrome, tab: &Tab, rect: Rect) -> bool {
    let upper = rect.y <= 0.5;
    let badges = PaneBadges::new(
        tab,
        pane_owns_incognito(c, Some(tab), upper && rect.x <= 0.5),
    );
    if upper {
        toolbar_width(c, rect.x, rect.w, true, Some(badges)) > 0.0
    } else {
        badges.bar_height(c.state, c.layout, rect) > 0.0
    }
}

pub fn pane_has_bar(c: &Chrome, tab: &Tab) -> bool {
    use crate::chrome_slots::{SlotId, replaced};
    if c.layout.toolbar_row <= 0.0 || c.layout.custom_bar || replaced(SlotId::ToolbarRoot) {
        return false;
    }
    let Some(split) = c.state.split_of(tab.id.as_str()) else {
        return false;
    };
    crate::content::split_view::visible_pane_rects(c, split, c.layout.page())
        .into_iter()
        .find(|(id, _)| *id == tab.id)
        .is_some_and(|(_, rect)| bar_fits(c, tab, rect))
}

pub fn has_lower_row(layout: &ChromeLayout, pane_y: f32) -> bool {
    pane_y > 0.5 && layout.toolbar_row > 0.0
}

pub fn lower_pane_bar(c: &Chrome, tab: &Tab, rect: Rect) -> f32 {
    PaneBadges::new(tab, pane_owns_incognito(c, Some(tab), false))
        .bar_height(c.state, c.layout, rect)
}

pub fn empty_pane_height(
    state: &BrowserState,
    layout: &ChromeLayout,
    rect: Rect,
    tab: Option<&Tab>,
) -> f32 {
    let badges = tab
        .map(|tab| PaneBadges::new(tab, false))
        .unwrap_or_default();
    rect.h - badges.bar_height(state, layout, rect)
}
