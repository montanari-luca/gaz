use super::{Control, Custom, Pane, Row, When, row};

const NEEDS_SYNC: &str = "Turn on Sync to use this";

pub(super) const DEVICES: Row = row(
    "general.syncDevices",
    Pane::General,
    "Sync",
    "Devices",
    Control::Custom(Custom::SyncSectionPart),
)
.says("Computers syncing with this one.")
.keys("devices computers macs remove device")
.when(When::SyncOn, NEEDS_SYNC);

pub(super) const CONTINUE_FROM_DEVICES: Row = row(
    "general.continueFromDevices",
    Pane::General,
    "Sync",
    "Continue from your other devices",
    Control::Toggle("continueFromDevices"),
)
.says("Offers the page you just used on another device, and tells your devices when you last used this one.")
.keys("continue where you left off handoff pick up another device last used new tab command bar")
.when(When::SyncOn, NEEDS_SYNC);
