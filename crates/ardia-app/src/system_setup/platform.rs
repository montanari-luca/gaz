#[path = "background.rs"]
pub mod background;
use crate::platform::setup_driver as driver;

pub use driver::{PlatformSystem, desktop};
pub(crate) use driver::{is_pdf_app, set_default_from_settings, set_pdf_app_from_settings};

pub(crate) enum DefaultRequest<F = fn(&dyn Fn() -> bool) -> bool> {
    Failed,
    Started(Option<F>),
}
