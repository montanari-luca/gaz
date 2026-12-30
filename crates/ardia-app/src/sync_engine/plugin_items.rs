use std::path::Path;
use std::sync::{Arc, OnceLock};

use ardia_sync::adapters::items::shelf::Items;

use crate::coordinator::AppCoordinator;
use crate::plugins::v3::host::storage::STORAGE_FOLDER;

pub type Shared = Arc<OnceLock<Arc<Items>>>;

pub fn in_folder(shared: &Shared, data_dir: &Path) -> Arc<Items> {
    let items = shared.get_or_init(|| {
        Arc::new(Items::new(
            &data_dir.join(STORAGE_FOLDER),
            &super::device_name(),
        ))
    });
    Arc::clone(items)
}

pub fn of(coordinator: &AppCoordinator) -> Option<Arc<Items>> {
    let data_dir = coordinator.config.data_dir.as_deref()?;
    Some(in_folder(&coordinator.plugin_items, data_dir))
}

pub fn edited(coordinator: &AppCoordinator) {
    if let Some(engine) = super::ui_bridge::running(coordinator) {
        engine.note_item_edit();
    }
}
