use std::process::ExitCode;

pub(super) fn run() -> ExitCode {
    eprintln!("ardia-hotpatch: hot patching drives the macOS Gaz.app; run it on a Mac");
    ExitCode::FAILURE
}
