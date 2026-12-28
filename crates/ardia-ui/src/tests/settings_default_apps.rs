use ardia_state::settings::Settings;
use gpui::TestAppContext;

use super::support::{send_settings_command, settings_window};
use crate::mock::{HostCall, MockUiHost};
use crate::settings::panes::{Planned, plan};
use crate::settings::rows::{Act, Control, Pane, System, find};

fn first_group(system: &System) -> Vec<&'static str> {
    let plan = plan(&Settings::default(), system, Pane::General);
    let first = plan
        .iter()
        .find(|block| !matches!(block, Planned::Links(_)));
    match first {
        Some(Planned::Group(rows, _)) => rows.iter().map(|row| row.id).collect(),
        other => panic!("General starts with {other:?}"),
    }
}

#[test]
fn default_apps_open_general_without_a_heading_together_or_alone() {
    let system = |browser, pdfs| System {
        default_browser: Some(browser),
        pdf_app: Some(pdfs),
        ..System::default()
    };
    assert_eq!(
        first_group(&system(false, false)),
        ["general.defaultBrowser", "general.pdfFiles"]
    );
    assert_eq!(first_group(&system(true, false)), ["general.pdfFiles"]);
    assert_eq!(
        first_group(&system(false, true)),
        ["general.defaultBrowser"]
    );
}

#[gpui::test]
fn the_pdf_button_asks_for_pdfs_and_nothing_else(cx: &mut TestAppContext) {
    let host = MockUiHost::fresh();
    let handle = settings_window(cx, host.clone());
    cx.run_until_parked();
    let Some(Control::Button(_, Act::Command(command))) =
        find("general.pdfFiles").map(|row| row.control)
    else {
        panic!("the PDF row has a button");
    };
    host.take_calls();
    send_settings_command(cx, handle, command);
    let calls = host.take_calls();
    assert!(
        matches!(calls.as_slice(), [HostCall::MakePdfApp]),
        "{calls:?}"
    );
}
