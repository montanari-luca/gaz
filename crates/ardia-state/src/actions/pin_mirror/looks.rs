use super::*;

pub(in crate::actions) fn tile_sig(t: &Tab) -> String {
    let container = t.container_id.as_ref().filter(|_| is_tile(t));
    let owner = t.data_profile_id.as_ref().filter(|_| is_tile(t));
    if container.is_none() && owner.is_none() {
        return look_sig(t);
    }
    format!("{}\u{1}{container:?}\u{1}{owner:?}", look_sig(t))
}

pub(in crate::actions) fn look_sig(t: &Tab) -> String {
    let folder = t.pin.as_ref().and_then(TabPin::folder);
    format!(
        "{}\u{1}{}\u{1}{}\u{1}{}\u{1}{}\u{1}{}\u{1}{}\u{1}{}\u{1}{}\u{1}{}",
        t.pin_key(),
        t.pinned_url.as_deref().unwrap_or(""),
        t.custom_title.as_deref().unwrap_or(""),
        t.custom_icon.as_deref().unwrap_or(""),
        t.tile_letters.as_deref().unwrap_or(""),
        reopen_sig(t),
        if t.pin == Some(TabPin::Row) { "r" } else { "" },
        folder.map(|f| f.id.as_str()).unwrap_or(""),
        folder.map(|f| f.name.as_str()).unwrap_or(""),
        folder
            .and_then(|f| f.renamed_at)
            .map(|r| r.to_string())
            .unwrap_or_default(),
    )
}

fn reopen_sig(t: &Tab) -> &'static str {
    match t.reopen_at_pinned_url {
        Some(true) => "true",
        Some(false) => "false",
        None => "",
    }
}

pub(super) fn member_sig(t: &Tab) -> String {
    format!(
        "{}\u{1}{}\u{1}{}\u{1}{}\u{1}{}\u{1}{}",
        t.pin_key(),
        t.pinned_url.as_deref().unwrap_or(""),
        t.custom_title.as_deref().unwrap_or(""),
        t.custom_icon.as_deref().unwrap_or(""),
        t.tile_letters.as_deref().unwrap_or(""),
        reopen_sig(t),
    )
}
