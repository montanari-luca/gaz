#![deny(unsafe_code)]
#![warn(clippy::pedantic)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

pub mod drops;
pub mod history;
pub mod local_files;
pub mod logins;
pub mod place;
pub mod schedule;
pub mod tabs;
