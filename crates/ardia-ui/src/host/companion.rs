use ardia_state::TabId;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompanionPage {
    Note,
    Chat,
    Reader(TabId),
}
