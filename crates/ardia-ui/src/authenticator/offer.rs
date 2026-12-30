use crate::authenticator::Entry;
use crate::site::model::SelectionRect;

pub const MOST_OFFERED: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferedAccount {
    pub entry: Entry,
    pub sure: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OfferedCodes {
    Locked,
    Accounts(Vec<OfferedAccount>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct CodeOffer {
    pub rect: SelectionRect,
    pub site: String,
    pub remembers: bool,
    pub codes: OfferedCodes,
}

impl CodeOffer {
    pub fn only_sure(&self) -> Option<&str> {
        match &self.codes {
            OfferedCodes::Accounts(accounts) => match accounts.as_slice() {
                [only] if only.sure => Some(&only.entry.id),
                _ => None,
            },
            OfferedCodes::Locked => None,
        }
    }

    pub fn shown(&self) -> &[OfferedAccount] {
        match &self.codes {
            OfferedCodes::Accounts(accounts) => &accounts[..accounts.len().min(MOST_OFFERED)],
            OfferedCodes::Locked => &[],
        }
    }

    pub fn has_more(&self) -> bool {
        matches!(&self.codes, OfferedCodes::Accounts(all) if all.len() > MOST_OFFERED)
    }

    pub fn is_first_time(&self) -> bool {
        self.shown().iter().any(|account| !account.sure)
    }
}

pub fn offer_place(
    rect: SelectionRect,
    zoom: f32,
    area: (f32, f32),
    size: (f32, f32),
    gap: f32,
) -> Option<(f32, f32)> {
    let (left, top) = (rect.x * zoom, rect.y * zoom);
    let (right, bottom) = (left + rect.width * zoom, top + rect.height * zoom);
    if bottom < 0.0 || top > area.1 || right < 0.0 || left > area.0 {
        return None;
    }
    let below = bottom + gap;
    let above = top - gap - size.1;
    let y = match below + size.1 + gap <= area.1 || above < gap {
        true => below.min(area.1 - size.1 - gap).max(gap),
        false => above,
    };
    let x = left.min(area.0 - size.0 - gap).max(gap);
    Some((x, y))
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: (f32, f32) = (800.0, 600.0);
    const SIZE: (f32, f32) = (300.0, 60.0);

    fn at(x: f32, y: f32) -> SelectionRect {
        SelectionRect {
            x,
            y,
            width: 200.0,
            height: 40.0,
        }
    }

    #[test]
    fn it_sits_under_the_box_and_above_it_only_when_there_is_no_room_below() {
        assert_eq!(
            offer_place(at(100.0, 100.0), 1.0, AREA, SIZE, 6.0),
            Some((100.0, 146.0))
        );
        assert_eq!(
            offer_place(at(100.0, 540.0), 1.0, AREA, SIZE, 6.0),
            Some((100.0, 474.0))
        );
        assert_eq!(
            offer_place(at(100.0, 100.0), 2.0, AREA, SIZE, 6.0),
            Some((200.0, 286.0))
        );
    }

    #[test]
    fn it_never_leaves_the_page_and_goes_away_with_a_box_that_scrolled_out() {
        for x in -190..990 {
            for y in -30..590 {
                let Some((left, top)) =
                    offer_place(at(x as f32 * 0.8, y as f32), 1.0, AREA, SIZE, 6.0)
                else {
                    continue;
                };
                assert!(left >= 6.0 && left + SIZE.0 <= AREA.0 - 6.0, "{x} {y}");
                assert!(top >= 6.0 && top + SIZE.1 <= AREA.1 - 6.0, "{x} {y}");
            }
        }
        for gone in [
            at(100.0, -41.0),
            at(100.0, 601.0),
            at(-201.0, 100.0),
            at(801.0, 100.0),
        ] {
            assert_eq!(offer_place(gone, 1.0, AREA, SIZE, 6.0), None);
        }
    }
}
