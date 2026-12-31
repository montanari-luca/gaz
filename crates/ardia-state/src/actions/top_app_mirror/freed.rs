use super::*;

pub(super) fn keys(
    prev: &BrowserState,
    member: &Member,
    was: Option<&Section>,
    blocked: &HashSet<String>,
) -> HashSet<String> {
    let shown = was.into_iter().flat_map(|section| &section.items);
    let shown = shown.filter(|item| !is_top_app_item(item));
    let shown = shown.map(|item| item.tab.pin_key().to_owned());
    let aside = prev.persisted.parked_pins.get(&member.profile);
    let aside = aside.filter(|_| member.window.is_none());
    let aside = aside.into_iter().flat_map(|park| &park.tabs);
    let aside = aside.filter(|pin| !is_parked_tile(pin));
    let held = shown.chain(aside.map(|pin| pin.id.clone()));
    held.filter(|key| !blocked.contains(key)).collect()
}

pub(super) fn filled(tiles: Vec<Item>, freed: &HashSet<String>, lists: &[Vec<Item>]) -> Vec<Item> {
    lists.iter().fold(tiles, |tiles, list| {
        let is_new = |item: &&Item| {
            let key = item.tab.pin_key();
            freed.contains(key) && !tiles.iter().any(|tile| tile.tab.pin_key() == key)
        };
        let known: Vec<Item> = list.iter().filter(|i| !is_new(i)).cloned().collect();
        if known.len() == list.len() {
            return tiles;
        }
        let none = HashSet::new();
        with_tile_changes(&tiles, &known, list, &none, TileReentry::KeepDetails)
    })
}
