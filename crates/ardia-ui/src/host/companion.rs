use ardia_state::TabId;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompanionPage {
    Note,
    Chat,
    Reader(TabId),
    Fill(TabId, Filling),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filling {
    LatestNote,
    Chat,
    Summary,
}
