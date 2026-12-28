pub use crate::platform::browser_settings::{
    ASKS_ABOUT_PDFS_AFTER_THE_BROWSER, app_version, is_default_browser, is_pdf_app,
    make_default_browser, make_pdf_app,
};
use crate::system_probe::LoginItem;

pub fn settings_can_change_system() -> bool {
    false
}

pub fn login_item_supported() -> bool {
    false
}

pub fn login_item() -> LoginItem {
    LoginItem::NotRegistered
}

pub fn set_open_at_login(_on: bool) -> bool {
    false
}
