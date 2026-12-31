use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, Img, InspectorElementId,
    LayoutId, Pixels, Point, Size, TextLayout, Window, div, point, prelude::*, px,
};
use unicode_segmentation::UnicodeSegmentation;

use super::markdown_select::{Piece, Place, TextSelection};
use crate::primitives::tokens::space;

const UNSIZED_HEIGHT: f32 = 320.0;

pub(super) type Seen = Rc<RefCell<Vec<(usize, TextLayout)>>>;

pub(super) struct Traced {
    pub text: AnyElement,
    pub layout: TextLayout,
    pub piece: usize,
    pub seen: Seen,
}

impl Element for Traced {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.text.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.text.prepaint(window, cx);
        self.seen
            .borrow_mut()
            .push((self.piece, self.layout.clone()));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.text.paint(window, cx);
    }
}

fn nearest_edge(layout: &TextLayout, text: &str, at: Point<Pixels>) -> usize {
    let (Ok(mut index) | Err(mut index)) = layout.index_for_position(at);
    index = index.min(text.len());
    while !text.is_char_boundary(index) {
        index -= 1;
    }
    let Some(next) = text[index..].graphemes(true).next().map(str::len) else {
        return index;
    };
    match (
        layout.position_for_index(index),
        layout.position_for_index(index + next),
    ) {
        (Some(from), Some(to)) if from.y == to.y && at.x - from.x > to.x - at.x => index + next,
        _ => index,
    }
}

pub(super) fn place_at(seen: &Seen, pieces: &[Piece], at: Point<Pixels>) -> Option<Place> {
    let seen = seen.borrow();
    let last = seen.len().checked_sub(1)?;
    let index = seen
        .partition_point(|(_, layout)| layout.bounds().bottom() < at.y)
        .min(last);
    let (piece, layout) = &seen[index];
    let text = pieces.get(*piece)?.text.as_ref();
    Some(Place {
        piece: *piece,
        at: nearest_edge(layout, text, at),
    })
}

pub(super) fn link_at(seen: &Seen, pieces: &[Piece], at: Point<Pixels>) -> Option<String> {
    seen.borrow().iter().find_map(|(piece, layout)| {
        let index = layout.index_for_position(at).ok()?;
        let links = &pieces.get(*piece)?.links;
        let (_, url) = links.iter().find(|(range, _)| range.contains(&index))?;
        Some(url.clone())
    })
}

pub(super) fn outline(
    seen: &Seen,
    pieces: &[Piece],
    selection: &TextSelection,
) -> Option<Bounds<Pixels>> {
    let mut whole: Option<Bounds<Pixels>> = None;
    for (piece, layout) in seen.borrow().iter() {
        let len = pieces.get(*piece).map_or(0, |found| found.text.len());
        let Some(range) = selection.within(*piece, len) else {
            continue;
        };
        let (Some(from), Some(to)) = (
            layout.position_for_index(range.start),
            layout.position_for_index(range.end),
        ) else {
            continue;
        };
        let (left, right) = if from.y == to.y {
            (from.x, to.x)
        } else {
            (layout.bounds().left(), layout.bounds().right())
        };
        let lines = Bounds::from_corners(
            point(left, from.y),
            point(right, to.y + layout.line_height()),
        );
        whole = Some(whole.map_or(lines, |found| found.union(&lines)));
    }
    whole
}

pub(super) fn framed(shown: Img, size: Option<(u32, u32)>) -> AnyElement {
    match size {
        Some((width, height)) => div()
            .w_full()
            .max_w(px(width as f32))
            .aspect_ratio(width as f32 / height as f32)
            .child(shown.size_full())
            .into_any_element(),
        None => shown.h(px(UNSIZED_HEIGHT)).max_w_full().into_any_element(),
    }
}

pub(super) fn bar_origin(
    chosen: Bounds<Pixels>,
    bar: Size<Pixels>,
    column: Bounds<Pixels>,
    visible: Bounds<Pixels>,
) -> Option<Point<Pixels>> {
    if chosen.bottom() <= visible.top() || chosen.top() >= visible.bottom() {
        return None;
    }
    let gap = px(space::S);
    let above = chosen.top() - gap - bar.height;
    let below = chosen.bottom() + gap;
    let y = if above >= visible.top() {
        above
    } else if below + bar.height <= visible.bottom() {
        below
    } else {
        visible.top() + gap
    };
    let left = column.left().max(visible.left());
    let right = column.right().min(visible.right()) - bar.width;
    let x = (chosen.center().x - bar.width / 2.0).min(right).max(left);
    Some(point(x, y))
}

#[cfg(test)]
mod tests {
    use gpui::size;

    use super::*;

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    #[test]
    fn the_bar_stays_in_view_next_to_the_chosen_text() {
        let bar = size(px(100.0), px(30.0));
        let column = rect(20.0, -500.0, 300.0, 2000.0);
        let visible = rect(0.0, 50.0, 340.0, 400.0);
        let at = |chosen| bar_origin(chosen, bar, column, visible);
        let gap = space::S;
        assert_eq!(
            at(rect(120.0, 200.0, 60.0, 20.0)),
            Some(point(px(100.0), px(200.0 - gap - 30.0))),
            "above the text"
        );
        assert_eq!(
            at(rect(120.0, 60.0, 60.0, 20.0)),
            Some(point(px(100.0), px(80.0 + gap))),
            "below it at the top of the view"
        );
        assert_eq!(
            at(rect(20.0, -400.0, 300.0, 1500.0)),
            Some(point(px(120.0), px(50.0 + gap))),
            "inside when the text fills the view"
        );
        assert_eq!(
            at(rect(20.0, 200.0, 4.0, 20.0)).map(|p| p.x),
            Some(px(20.0))
        );
        assert_eq!(
            at(rect(316.0, 200.0, 4.0, 20.0)).map(|p| p.x),
            Some(px(220.0))
        );
        assert_eq!(at(rect(20.0, -40.0, 50.0, 20.0)), None, "scrolled away");
        assert_eq!(at(rect(20.0, 451.0, 50.0, 20.0)), None);
    }

    #[gpui::test]
    fn a_picture_takes_the_height_of_its_own_shape(cx: &mut gpui::TestAppContext) {
        let visual = cx.add_empty_window();
        let raster = std::sync::Arc::new(gpui::RenderImage::new([image::Frame::new(
            image::RgbaImage::new(1200, 600),
        )]));
        let mut drawn = |wide: f32, named: Option<(u32, u32)>| {
            let shown = gpui::img(raster.clone()).object_fit(gpui::ObjectFit::Contain);
            let room = size(px(wide), px(2000.0));
            visual.draw(point(px(0.0), px(0.0)), room, move |_, _| {
                div().w(px(wide)).flex().flex_col().child(
                    div()
                        .debug_selector(|| "picture".to_owned())
                        .w_full()
                        .flex()
                        .justify_center()
                        .child(framed(shown, named)),
                )
            });
            let found = visual.debug_bounds("picture").expect("the picture");
            f32::from(found.size.height)
        };
        assert_eq!(drawn(568.0, Some((1200, 600))), 284.0);
        assert_eq!(
            drawn(568.0, Some((300, 150))),
            150.0,
            "never larger than it is"
        );
        assert_eq!(drawn(568.0, None), 284.0);
        assert_eq!(drawn(900.0, None), UNSIZED_HEIGHT);
    }
}
