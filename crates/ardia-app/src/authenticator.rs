pub mod code_pages;
pub mod desk;
pub mod device_lock;
pub mod files;
mod filling;
mod host;
pub mod marks;
pub mod pictures;
mod setup_links;
mod sharing;
#[cfg(test)]
mod tests;

pub use ardia_authenticator::keeper;
pub(crate) use setup_links::ask_in_gaz;
