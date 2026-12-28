use std::sync::LazyLock;
use std::time::Duration;

use reqwest::{Client, redirect::Policy};
use tokio::runtime::{Builder, Runtime};

pub(crate) static HTTP: LazyLock<Option<(Runtime, Client)>> = LazyLock::new(|| {
    let runtime = Builder::new_current_thread().enable_all().build().ok()?;
    let client = Client::builder()
        .redirect_policy(Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .build()
        .ok()?;
    Some((runtime, client))
});
