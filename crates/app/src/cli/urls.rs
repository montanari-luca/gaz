fn looks_like_url(arg: &str) -> bool {
    let lower = arg.to_ascii_lowercase();
    [
        "http://", "https://", "file://", "about:", "ardia://", "gaz://",
    ]
    .iter()
    .any(|scheme| lower.starts_with(scheme))
}

pub(super) fn open_url_arg(arg: &str) -> Option<String> {
    if looks_like_url(arg) || state::omnibox::url::is_setup_link(arg) {
        return Some(state::omnibox::url::stored_app_url(arg).into_owned());
    }
    state::omnibox::local_file::file_url_of_path(arg)
}
