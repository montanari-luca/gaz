use std::cell::Cell;
use std::rc::Rc;

use ardia_shell::{ImageKind, ImageLoader, WidgetContext, WidgetEmitter};
use ardia_state::platform::Platform;
use ardia_theme::tokens::{concentric, radius};
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Context, Entity, FocusHandle, FontWeight, Hsla,
    MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, SharedString, Window, div, prelude::*, px,
    relative, size,
};
use serde_json::json;

use super::markdown::MAX_QUOTES;
use super::markdown_place::{Seen, Traced, bar_origin, framed, link_at, outline, place_at};
use super::markdown_select::{Piece, SpanLook, TextSelection, pieces_of};
use super::{MAX_MARKDOWN_BYTES, clip, color, finite, styled};
use crate::plugins::markdown::{Block, Picture, parse_article, parse_markdown};
use crate::primitives::text_editing::{
    FieldAccess, FieldEditState, focused_field_owner, publish_focused_field, withdraw_focused_field,
};
use crate::primitives::text_input::{Copy, READING_CONTEXT, SelectAll};
use crate::primitives::tokens::{space, type_size};

const MAX_SELECTED_BYTES: usize = 64 * 1024;
const LINE_HEIGHT: f32 = 1.6;
const HEADING_SCALE: [f32; 3] = [1.5, 1.3, 1.12];
const SMALL_SCALE: f32 = 0.82;

type BarSpot = Rc<Cell<Option<Bounds<Pixels>>>>;

struct Reading {
    source: String,
    pictures: bool,
    blocks: Rc<Vec<Block>>,
    pieces: Rc<Vec<Piece>>,
    selection: TextSelection,
    focus: FocusHandle,
    owner: u64,
    said: String,
    published: Option<TextSelection>,
}

impl Reading {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            source: String::new(),
            pictures: false,
            blocks: Rc::default(),
            pieces: Rc::default(),
            selection: TextSelection::default(),
            focus: cx.focus_handle(),
            owner: cx.entity_id().as_u64(),
            said: String::new(),
            published: None,
        }
    }

    fn take(&mut self, source: &str, pictures: bool) {
        if self.source == source && self.pictures == pictures {
            return;
        }
        let grew = self.pictures == pictures && source.starts_with(&self.source);
        self.blocks = Rc::new(if pictures {
            parse_article(source)
        } else {
            parse_markdown(source)
        });
        let pieces = pieces_of(&self.blocks);
        let kept = grew
            && self.selection.range().is_some_and(|range| {
                pieces.get(..=range.end.piece) == self.pieces.get(..=range.end.piece)
            });
        if !kept {
            self.selection.clear();
        }
        self.pieces = Rc::new(pieces);
        self.source = source.to_owned();
        self.pictures = pictures;
        self.published = None;
    }

    fn publish(&mut self, window: &Window) {
        if !self.focus.is_focused(window) {
            if self.published.take().is_some() {
                withdraw_focused_field(self.owner);
            }
            return;
        }
        if self.published.as_ref() == Some(&self.selection)
            && focused_field_owner() == Some(self.owner)
        {
            return;
        }
        let selected_text = self.selection.text(&self.pieces);
        publish_focused_field(Some(FieldEditState {
            owner: self.owner,
            window: window.window_handle().window_id().as_u64(),
            has_selection: !selected_text.is_empty(),
            has_text: !self.pieces.is_empty(),
            access: FieldAccess::Read,
            selected_text,
            ..FieldEditState::default()
        }));
        self.published = Some(self.selection.clone());
    }

    fn copy(&self, cx: &mut Context<Self>) {
        let text = self.selection.text(&self.pieces);
        if !text.is_empty() {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        }
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        withdraw_focused_field(self.owner);
    }
}

fn change(
    state: &Entity<Reading>,
    emitter: &WidgetEmitter,
    cx: &mut App,
    make: impl FnOnce(&mut Reading) -> bool,
) {
    state.update(cx, |reading, cx| {
        if make(reading) {
            cx.notify();
        }
    });
    tell(state, emitter, cx);
}

fn tell(state: &Entity<Reading>, emitter: &WidgetEmitter, cx: &mut App) {
    let news = state.update(cx, |reading, _| {
        if reading.selection.dragging() {
            return None;
        }
        let text = reading.selection.text(&reading.pieces);
        (text != reading.said).then(|| {
            reading.said.clone_from(&text);
            text
        })
    });
    if let Some(text) = news {
        emitter.emit("select", &json!(clip(&text, MAX_SELECTED_BYTES)));
    }
}

struct Ink {
    text: Hsla,
    muted: Hsla,
    code: Hsla,
    link: Hsla,
    selected: Hsla,
    size: f32,
}

struct Flow<'a> {
    id: String,
    ink: Ink,
    pieces: &'a [Piece],
    selection: &'a TextSelection,
    seen: Seen,
    next: usize,
    loader: Option<&'a ImageLoader>,
    links: bool,
}

impl Flow<'_> {
    fn look(&self, look: SpanLook) -> gpui::HighlightStyle {
        gpui::HighlightStyle {
            font_weight: look.bold.then_some(FontWeight::SEMIBOLD),
            font_style: look.italic.then_some(gpui::FontStyle::Italic),
            background_color: look.code.then_some(self.ink.code),
            ..Default::default()
        }
    }

    fn text(&mut self) -> AnyElement {
        let index = self.next;
        self.next += 1;
        let Some(piece) = self.pieces.get(index) else {
            return div().into_any_element();
        };
        let looks = piece
            .looks
            .iter()
            .map(|(range, look)| (range.clone(), self.look(*look)));
        let links = piece.links.iter().map(|(range, _)| {
            let look = gpui::HighlightStyle {
                color: Some(self.ink.link),
                ..Default::default()
            };
            (range.clone(), look)
        });
        let chosen = self.selection.within(index, piece.text.len()).map(|range| {
            let look = gpui::HighlightStyle {
                background_color: Some(self.ink.selected),
                ..Default::default()
            };
            (range, look)
        });
        let styled = gpui::StyledText::new(piece.text.clone()).with_highlights(
            gpui::combine_highlights(gpui::combine_highlights(looks, links), chosen),
        );
        let layout = styled.layout().clone();
        let text = if self.links && !piece.links.is_empty() {
            let ranges = piece.links.iter().map(|(range, _)| range.clone()).collect();
            let id = SharedString::from(format!("{}.{index}", self.id));
            gpui::InteractiveText::new(id, styled)
                .on_click(ranges, |_, _, _| {})
                .into_any_element()
        } else {
            styled.into_any_element()
        };
        Traced {
            text,
            layout,
            piece: index,
            seen: Rc::clone(&self.seen),
        }
        .into_any_element()
    }

    fn picture(&self, picture: &Picture) -> AnyElement {
        let Some(source) = self
            .loader
            .and_then(|load| load(ImageKind::Uri(gpui::SharedUri::from(picture.url.clone()))))
        else {
            return div().into_any_element();
        };
        let (alt, muted, small) = (
            SharedString::from(picture.alt.clone()),
            self.ink.muted,
            px(self.ink.size * SMALL_SCALE),
        );
        let shown = gpui::img(source)
            .rounded(px(radius::card()))
            .object_fit(gpui::ObjectFit::Contain)
            .with_fallback(move || {
                div()
                    .text_size(small)
                    .text_color(muted)
                    .child(alt.clone())
                    .into_any_element()
            });
        div()
            .debug_selector(|| "shell-markdown-picture".to_owned())
            .w_full()
            .flex()
            .justify_center()
            .child(framed(shown, picture.size))
            .into_any_element()
    }

    fn block(&mut self, block: &Block, depth: usize) -> AnyElement {
        let size = self.ink.size;
        match block {
            Block::Heading { level, .. } => {
                let scale = HEADING_SCALE[usize::from(level.clamp(&1, &3) - 1)];
                div()
                    .pt(px(size * 0.5))
                    .text_size(px(size * scale))
                    .line_height(relative(1.25))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.text())
                    .into_any_element()
            }
            Block::Paragraph(_) => div().w_full().child(self.text()).into_any_element(),
            Block::Code { .. } => div()
                .w_full()
                .min_w_0()
                .p(px(space::L))
                .rounded(px(concentric(radius::card(), 2.0)))
                .bg(self.ink.code)
                .text_size(px(size * SMALL_SCALE))
                .font_family(crate::look::mono_font())
                .child(self.text())
                .into_any_element(),
            Block::List { items, .. } => div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(size * 0.3))
                .children(items.iter().map(|item| {
                    div()
                        .flex()
                        .gap(px(space::M))
                        .pl(px(size * item.depth as f32))
                        .child(
                            div()
                                .flex_none()
                                .text_color(self.ink.muted)
                                .child(SharedString::from(item.marker.clone())),
                        )
                        .child(div().flex_1().min_w_0().child(self.text()))
                }))
                .into_any_element(),
            Block::Quote(inner) if depth < MAX_QUOTES => div()
                .w_full()
                .pl(px(size * 0.9))
                .border_l_2()
                .border_color(self.ink.muted)
                .flex()
                .flex_col()
                .gap(px(size * 0.7))
                .children(
                    inner
                        .iter()
                        .map(|block| self.block(block, depth + 1))
                        .collect::<Vec<_>>(),
                )
                .into_any_element(),
            Block::Quote(_) => div().into_any_element(),
            Block::Rule => div()
                .w_full()
                .h(px(1.0))
                .bg(self.ink.code)
                .into_any_element(),
            Block::Picture(picture) => self.picture(picture),
        }
    }
}

fn serif() -> SharedString {
    match crate::platform::PlatformProfile::current().platform {
        Platform::Mac => ".AppleSystemUIFontSerif".into(),
        Platform::Windows => "Georgia".into(),
        Platform::Linux => "Noto Serif".into(),
    }
}

pub(super) fn render(mut cx: WidgetContext<'_>, window: &mut Window, app: &mut App) -> AnyElement {
    let source = clip(cx.prop_str("source").unwrap_or(""), MAX_MARKDOWN_BYTES);
    let pictures = cx.prop_bool("images") == Some(true);
    let state = window.use_keyed_state(cx.id.clone(), app, |_, cx| Reading::new(cx));
    state.update(app, |reading, _| {
        reading.take(source, pictures);
        reading.publish(window);
    });
    tell(&state, &cx.emitter, app);
    let (blocks, pieces, selection, focus) = {
        let reading = state.read(app);
        (
            Rc::clone(&reading.blocks),
            Rc::clone(&reading.pieces),
            reading.selection.clone(),
            reading.focus.clone(),
        )
    };
    let size = finite(cx.prop_f64("size"), 9.0, 48.0, type_size::body());
    let seen = Seen::default();
    let mut flow = Flow {
        id: format!("{:?}", cx.id),
        ink: Ink {
            text: color(&cx, "foreground"),
            muted: color(&cx, "muted"),
            code: color(&cx, "surface-hover"),
            link: color(&cx, "accent"),
            selected: cx
                .palette
                .get("selection")
                .unwrap_or_else(|| color(&cx, "surface-hover")),
            size,
        },
        pieces: &pieces,
        selection: &selection,
        seen: Rc::clone(&seen),
        next: 0,
        loader: cx.image_loader,
        links: cx.emitter.listens("link"),
    };
    let body: Vec<AnyElement> = blocks.iter().map(|block| flow.block(block, 0)).collect();
    let text = flow.ink.text;
    let bar = std::mem::take(&mut cx.children);
    let bar =
        (!bar.is_empty() && !selection.dragging() && selection.range().is_some()).then(|| {
            div()
                .debug_selector(|| "shell-markdown-bar".to_owned())
                .occlude()
                .font_family(crate::look::ui_font())
                .children(bar)
                .into_any_element()
        });
    let mut column = styled(
        div()
            .debug_selector(|| "shell-markdown".to_owned())
            .relative()
            .flex()
            .flex_col()
            .gap(px(size * 0.85))
            .text_size(px(size))
            .line_height(relative(LINE_HEIGHT))
            .text_color(text),
        cx.style,
    );
    if cx.prop_str("font") == Some("serif") {
        column = column.font_family(serif());
    }
    let pressed = (state.clone(), cx.emitter.clone(), Rc::clone(&seen));
    let left = (state.clone(), cx.emitter.clone());
    let spot = BarSpot::default();
    let on_bar = Rc::clone(&spot);
    let everything = (state.clone(), cx.emitter.clone());
    let copied = state.clone();
    let target = format!("reading:{:?}", cx.id);
    column
        .id(cx.id.clone())
        .track_focus(&focus)
        .key_context(READING_CONTEXT)
        .cursor_text()
        .on_action(move |_: &Copy, _, cx| copied.update(cx, |reading, cx| reading.copy(cx)))
        .on_action(move |_: &SelectAll, _, cx| {
            change(&everything.0, &everything.1, cx, |reading| {
                let pieces = Rc::clone(&reading.pieces);
                reading.selection.all(&pieces);
                true
            });
        })
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            let (state, emitter, seen) = &pressed;
            window.focus(&focus, cx);
            let clicks = crate::click_chain::down(&target, event, window);
            change(state, emitter, cx, |reading| {
                let pieces = Rc::clone(&reading.pieces);
                let Some(at) = place_at(seen, &pieces, event.position) else {
                    return false;
                };
                let extend = event.modifiers.shift;
                reading.selection.press(&pieces, at, clicks, extend);
                true
            });
        })
        .on_mouse_down_out(move |event, _, cx| {
            let bar = on_bar
                .get()
                .is_some_and(|bar| bar.contains(&event.position));
            if event.button == MouseButton::Left && !bar {
                change(&left.0, &left.1, cx, |reading| {
                    let had = reading.selection.range().is_some();
                    reading.selection.clear();
                    had
                });
            }
        })
        .children(body)
        .child(over(
            (state, cx.emitter),
            seen,
            pieces,
            selection,
            bar,
            spot,
        ))
        .into_any_element()
}

fn over(
    (state, emitter): (Entity<Reading>, WidgetEmitter),
    seen: Seen,
    pieces: Rc<Vec<Piece>>,
    selection: TextSelection,
    bar: Option<AnyElement>,
    spot: BarSpot,
) -> impl IntoElement {
    let laid = Rc::clone(&seen);
    gpui::canvas(
        move |bounds, window, cx| {
            let mut bar = bar?;
            let chosen = outline(&laid, &pieces, &selection)?;
            let room = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
            let needs = bar.layout_as_root(room, window, cx);
            let visible = window.content_mask().bounds;
            let origin = bar_origin(chosen, needs, bounds, visible)?;
            bar.prepaint_at(origin, window, cx);
            spot.set(Some(Bounds::new(origin, needs)));
            Some(bar)
        },
        move |_, bar: Option<AnyElement>, window, cx| {
            if let Some(mut bar) = bar {
                bar.paint(window, cx);
            }
            follow_drag(state, emitter, seen, window);
        },
    )
    .absolute()
    .inset_0()
}

fn follow_drag(state: Entity<Reading>, emitter: WidgetEmitter, seen: Seen, window: &mut Window) {
    let moved = state.clone();
    let done = emitter.clone();
    let dragged = Rc::clone(&seen);
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase != gpui::DispatchPhase::Capture || !moved.read(cx).selection.dragging() {
            return;
        }
        change(&moved, &done, cx, |reading| {
            if event.pressed_button != Some(MouseButton::Left) {
                return reading.selection.release();
            }
            let pieces = Rc::clone(&reading.pieces);
            place_at(&dragged, &pieces, event.position)
                .is_some_and(|at| reading.selection.drag(&pieces, at))
        });
    });
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        if phase == gpui::DispatchPhase::Capture
            && event.button == MouseButton::Left
            && state.read(cx).selection.dragging()
        {
            let reading = state.read(cx);
            let pressed = reading.selection.range().is_none();
            let link = pressed
                .then(|| link_at(&seen, &reading.pieces, event.position))
                .flatten();
            change(&state, &emitter, cx, |reading| reading.selection.release());
            if let Some(url) = link {
                emitter.emit("link", &json!(url));
            }
        }
    });
}
