#![deny(unsafe_code)]
#![warn(clippy::pedantic)]
#![allow(clippy::missing_errors_doc)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

pub mod commands;
pub mod drops;
pub mod history;
pub mod items;
pub mod local_files;
pub mod logins;
pub mod pick_up;
pub mod place;
pub mod relay;
pub mod schedule;
pub mod spaces;
pub mod tabs;
