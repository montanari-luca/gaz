use gpui::{AnyElement, MouseButton, SharedString, div, prelude::*};
use state::tabs::Tab;
use theme::layout::toolbar;

use super::pane::{PaneBadges, PaneControlLook, PaneOverflow, pane_close, pane_grip};
use super::{Bar, DIM_MOTION, LOCK_WIDTH, ToolbarInk, ToolbarPlan};
use crate::msg::Msg;
use crate::primitives::icons::Icon;
use crate::scale::px;
use crate::sidebar::header::window_menu;
use crate::sidebar::motion_clock;
use crate::window::chrome::Chrome;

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
    pub corner: f32,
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
    let (close, add, field_right) = ends(true, edge + room.corner);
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
    let middle = (room.width - row.button).max(0.0) / 2.0;
    let tight = edge.min(middle);
    let tight_end = (edge + room.corner).min(middle);
    let (close, add, field_right) = ends(true, edge + room.corner);
    let holds = |left: f32, right: f32, least: f32| room.width >= left + least + right;
    let toggle = room.toggle && holds(toggle_end + pitch, field_right, least);
    let grip = if toggle { toggle_end } else { tight };
    let field_left = grip + pitch;
    let (_, _, without_close) = ends(false, tight_end);
    let (close, add, field_right) = if holds(field_left, field_right, least) {
        (close, add, field_right)
    } else if holds(field_left, without_close, least) {
        ends(false, tight_end)
    } else if holds(field_left + room.badges, field_right, 0.0) {
        (close, add, field_right)
    } else {
        let mut plain = ends(false, tight_end);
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
                .pl(px(theme::tokens::space::XS))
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
    let activate =
        (!c.is_active(&id)).then(|| Msg::Store(state::Action::ActivateTab { tab: id.clone() }));
    let look = crate::content::pane_drag::PaneButtonLook {
        size: toolbar::row(c.state.settings.compact_toolbar).button,
        radius: theme::tokens::radius::toolbar(),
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

pub(super) fn header_opacity(focused: bool, high_contrast: bool) -> f32 {
    use crate::primitives::tokens::opacity;
    match (focused, high_contrast) {
        (true, _) => 1.0,
        (false, true) => opacity::MUTED,
        (false, false) => opacity::UNFOCUSED_PANE,
    }
}

#[derive(IntoElement)]
pub(super) struct Dimmed {
    pub key: SharedString,
    pub opacity: f32,
    pub body: AnyElement,
}

impl gpui::RenderOnce for Dimmed {
    fn render(self, window: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        let now = motion_clock::now();
        let reduce = cx.reduce_motion();
        let target = self.opacity;
        let state = window.use_keyed_state(self.key, cx, |_, _| {
            (target, target, None::<std::time::Instant>)
        });
        let (opacity, moving) = state.update(cx, |(from, to, start), _| {
            let value_at = |from: f32, to: f32, start: Option<std::time::Instant>| match start {
                Some(at) => {
                    let t =
                        now.saturating_duration_since(at).as_secs_f32() / DIM_MOTION.as_secs_f32();
                    from + (to - from) * crate::primitives::tokens::ease::out_cubic(t)
                }
                None => to,
            };
            if (*to - target).abs() > f32::EPSILON {
                *from = value_at(*from, *to, *start);
                *to = target;
                *start = (!reduce).then_some(now);
            }
            let moving = start.is_some_and(|at| now.saturating_duration_since(at) < DIM_MOTION);
            (value_at(*from, *to, *start), moving)
        });
        if moving {
            window.request_animation_frame();
        }
        div().absolute().inset_0().opacity(opacity).child(self.body)
    }
}

pub(super) fn divides(tab: &Tab, in_split: bool) -> bool {
    !tab.url.is_empty() && !(in_split && crate::pages::is_internal(&tab.url))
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
