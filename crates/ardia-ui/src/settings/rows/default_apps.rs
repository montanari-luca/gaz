use super::{Act, Control, Pane, Row, When, row};

pub(super) const PDFS: Row = row(
    "general.pdfFiles",
    Pane::General,
    "Default browser",
    "PDF files",
    Control::Button("Open PDFs in Gaz", Act::Command("settings:makePdfApp")),
)
.says("Open PDFs from other apps in Gaz.")
.keys("default pdf app pdf viewer pdf reader documents open pdf set as default")
.when(When::NotPdfApp, "");
