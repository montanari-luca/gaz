use engine::{PageHole, Rect};
use gpui::{Bounds, Corners, Pixels};

fn covered_inset(radius: f64, row: u32) -> f64 {
    let up = radius - f64::from(row);
    (radius - (radius * radius - up * up).max(0.0).sqrt()).ceil()
}

fn steps(radius: f64) -> Vec<(u32, u32, f64)> {
    let mut steps: Vec<(u32, u32, f64)> = Vec::new();
    for row in 0..radius.ceil() as u32 {
        let inset = covered_inset(radius, row);
        if inset < 1.0 {
            break;
        }
        match steps.last_mut() {
            Some((_, rows, last)) if *last == inset => *rows += 1,
            _ => steps.push((row, 1, inset)),
        }
    }
    steps
}

pub(super) fn cuts(page: Rect, corners: Corners<Pixels>, scale: f32) -> Vec<PageHole> {
    let most = page.width.min(page.height) / 2.0;
    let device = |corner: Pixels| {
        let radius = f64::from(f32::from(corner) * scale);
        if radius.is_finite() {
            radius.clamp(0.0, most.max(0.0))
        } else {
            0.0
        }
    };
    let right = page.x + page.width;
    let bottom = page.y + page.height;
    [
        (corners.top_left, true, true),
        (corners.top_right, false, true),
        (corners.bottom_right, false, false),
        (corners.bottom_left, true, false),
    ]
    .into_iter()
    .flat_map(|(corner, at_left, at_top)| {
        steps(device(corner))
            .into_iter()
            .map(move |(row, rows, inset)| {
                let (row, rows) = (f64::from(row), f64::from(rows));
                let x = if at_left { page.x } else { right - inset };
                let y = if at_top {
                    page.y + row
                } else {
                    bottom - row - rows
                };
                PageHole::new(Rect::new(x, y, inset, rows), 0.0)
            })
    })
    .collect()
}

pub(super) fn lowered_cuts(
    page: Rect,
    drop: Pixels,
    corners: Corners<Pixels>,
    scale: f32,
) -> Vec<PageHole> {
    let drop = f64::from((f32::from(drop) * scale).round());
    if drop <= 0.0 || drop >= page.height {
        return cuts(page, corners, scale);
    }
    let lowered = Rect::new(page.x, page.y + drop, page.width, page.height - drop);
    let band = PageHole::new(Rect::new(page.x, page.y, page.width, drop), 0.0);
    std::iter::once(band)
        .chain(cuts(lowered, corners, scale))
        .collect()
}

pub(super) fn under_the_band(
    visible: Bounds<Pixels>,
    page: Bounds<Pixels>,
    drop: Pixels,
) -> Bounds<Pixels> {
    let hidden = (visible.top() - page.top()).min(drop).max(gpui::px(0.0));
    Bounds {
        origin: gpui::point(visible.origin.x, visible.origin.y - hidden),
        size: gpui::size(visible.size.width, visible.size.height + hidden),
    }
}

pub fn docked_corners(
    shape: Corners<Pixels>,
    rect: engine::Rect,
    container: [f32; 2],
) -> Corners<Pixels> {
    let zero = gpui::px(0.0);
    let width = f64::from(container[0].max(0.0).trunc());
    let height = f64::from(container[1].max(0.0).trunc());
    let left = rect.x <= 0.5;
    let top = rect.y <= 0.5;
    let right = rect.x + rect.width >= width - 0.5;
    let bottom = rect.y + rect.height >= height - 0.5;
    Corners {
        top_left: if left && top { shape.top_left } else { zero },
        top_right: if right && top { shape.top_right } else { zero },
        bottom_right: if right && bottom {
            shape.bottom_right
        } else {
            zero
        },
        bottom_left: if left && bottom {
            shape.bottom_left
        } else {
            zero
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;

    fn shown(cuts: &[PageHole], page: Rect, x: f64, y: f64) -> bool {
        x >= page.x
            && y >= page.y
            && x < page.x + page.width
            && y < page.y + page.height
            && !cuts.iter().any(|cut| {
                let cut = cut.frame;
                x >= cut.x && y >= cut.y && x < cut.x + cut.width && y < cut.y + cut.height
            })
    }

    #[test]
    fn a_page_keeps_exactly_the_pixels_its_rounded_card_fills() {
        let page = Rect::new(199.0, 9.0, 120.0, 90.0);
        for (radius, scale) in [(11.0, 1.0), (11.0, 1.25), (11.0, 1.5), (20.0, 2.0)] {
            let cuts = cuts(page, Corners::all(px(radius)), scale);
            let r = f64::from(radius * scale);
            for row in 0..90 {
                for column in 0..120 {
                    let (left, top) = (f64::from(column), f64::from(row));
                    let inside = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)]
                        .into_iter()
                        .all(|(dx, dy)| {
                            let (x, y) = (left + dx, top + dy);
                            let out_x = (r - x).max(x - (120.0 - r)).max(0.0);
                            let out_y = (r - y).max(y - (90.0 - r)).max(0.0);
                            out_x.hypot(out_y) <= r + 1e-6
                        });
                    assert_eq!(
                        shown(&cuts, page, page.x + left, page.y + top),
                        inside,
                        "radius {radius} at {scale}: {column},{row}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_corner_that_meets_a_toolbar_stays_square() {
        let page = Rect::new(0.0, 40.0, 200.0, 100.0);
        let corners = Corners {
            top_left: px(0.0),
            top_right: px(0.0),
            bottom_right: px(12.0),
            bottom_left: px(12.0),
        };
        let cuts = cuts(page, corners, 1.0);
        assert!(shown(&cuts, page, 0.0, 40.0) && shown(&cuts, page, 199.0, 40.0));
        assert!(!shown(&cuts, page, 0.0, 139.0) && !shown(&cuts, page, 199.0, 139.0));
    }

    #[test]
    fn a_square_or_impossible_corner_cuts_nothing() {
        let page = Rect::new(0.0, 0.0, 50.0, 50.0);
        for radius in [0.0, -4.0, f32::NAN, f32::INFINITY] {
            assert!(cuts(page, Corners::all(px(radius)), 1.0).is_empty());
        }
    }
}
