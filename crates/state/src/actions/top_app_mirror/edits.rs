use super::*;

pub(super) struct Edit {
    pub from: Option<usize>,
    pub before: Vec<Item>,
    pub after: Vec<Item>,
}

fn lists(items: &[Item], key: &str) -> bool {
    items.iter().any(|item| item.tab.pin_key() == key)
}

impl Edit {
    pub(super) fn of(member: usize, before: Vec<Item>, after: Vec<Item>) -> Option<Self> {
        (tiles_sig(&before) != tiles_sig(&after)).then_some(Self {
            from: Some(member),
            before,
            after,
        })
    }

    pub(super) fn drops(&self, item: &Item) -> bool {
        let key = item.tab.pin_key();
        lists(&self.before, key) && !lists(&self.after, key)
    }

    fn drops_one(&self) -> bool {
        self.before.iter().any(|item| self.drops(item))
    }

    pub(super) fn join(mut edits: Vec<Self>) -> Option<Self> {
        let first = edits.iter().position(Self::drops_one).unwrap_or(0);
        if edits.len() < 2 {
            return edits.pop();
        }
        edits[..=first].rotate_right(1);
        let mut before: Vec<Item> = Vec::new();
        for item in edits.iter().flat_map(|edit| &edit.before) {
            if !lists(&before, item.tab.pin_key()) {
                before.push(item.clone());
            }
        }
        let none = HashSet::new();
        let after = edits.iter().rev().fold(before.clone(), |tiles, edit| {
            let (was, now) = (&edit.before, &edit.after);
            with_tile_changes(&tiles, was, now, &none, TileReentry::KeepDetails)
        });
        Some(Self {
            from: None,
            before,
            after,
        })
    }
}
