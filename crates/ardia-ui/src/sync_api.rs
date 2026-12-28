pub use ardia_state::sync_api::*;
use ardia_state::{ProfileId, TabId};
use gpui::Image;
use std::sync::Arc;

#[derive(Clone)]
pub struct PhraseText(pub String);

impl std::fmt::Debug for PhraseText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PhraseText(..)")
    }
}

#[derive(Clone, Debug)]
pub enum SyncAction {
    TurnOn {
        folder: String,
        data_shown: bool,
    },
    EnterPhrase {
        folder: String,
        phrase: PhraseText,
    },
    Stop {
        delete_data: bool,
    },
    SyncNow,
    ChooseFolder,
    ChooseGoogleDrive {
        cleanup: bool,
    },
    SetUpRelay {
        token: Option<PhraseText>,
        start_over: bool,
    },
    OpenRelayTokenPage,
    ForgetRelayLogin,
    JoinRequests,
    AnswerJoin {
        id: String,
        approve: bool,
    },
    AskToJoin {
        location: String,
    },
    JoinProgress,
    StopJoining,
    FolderInfo(Option<String>),
    AddRemoteProfile(String),
    RemoveRemoteProfile(String),
    RemoveDevice(String),
    RecoveryWords,
    RecoveryQrCode,
    RecoveryKitPreview {
        width: f32,
    },
    SaveRecoveryKit {
        text: bool,
    },
    CopyRecoveryKit,
    ShareRecoveryKit,
    CopyRecoveryPhrase,
    RevealFolder(String),
    OpenCloudSettings,
    SendTab {
        tab: TabId,
        to: SendTo,
    },
    OpenLater {
        profile: ProfileId,
        key: Option<String>,
        page: ardia_state::schedule::PageToOpen,
    },
    CancelOpenLater {
        profile: ProfileId,
        key: String,
    },
    SendText {
        profile: ProfileId,
        text: String,
        to: SendTo,
    },
    SendFile {
        profile: ProfileId,
        path: std::path::PathBuf,
        to: SendTo,
    },
    ForgetDrop {
        profile: ProfileId,
        id: Option<String>,
    },
    OpenRemoteTab {
        window: ardia_state::WindowId,
        profile: ProfileId,
        device: String,
        url: String,
    },
    CloseRemoteTab {
        profile: ProfileId,
        device: String,
        url: String,
    },
    BringTabs {
        window: ardia_state::WindowId,
        profile: ProfileId,
        device: String,
    },
    AskPlace {
        profile: ProfileId,
        device: String,
        url: String,
    },
    AddSharedFolder {
        window: ardia_state::WindowId,
    },
    ShareFolder {
        window: ardia_state::WindowId,
        group: ardia_state::GroupId,
    },
    RevealSharedFolder {
        group: ardia_state::GroupId,
    },
    StopSyncingFolder {
        group: ardia_state::GroupId,
    },
    RecreateFolder,
}

#[derive(Clone, Debug)]
pub enum SyncAnswer {
    Done,
    Failed(String),
    Phrase(Result<(), PhraseProblem>),
    Path(Option<String>),
    Words(Option<Vec<String>>),
    Image(Option<Arc<Image>>),
    Folder(Option<FolderInfo>),
    Flag(bool),
    Sent(Result<(), ardia_state::drops::DropProblem>),
    Recreated(FolderRecreateResult),
    RelayFound(String),
    Requests(Vec<JoinRequest>),
    Joining(Joining),
}

pub type SyncReply = futures::channel::oneshot::Receiver<SyncAnswer>;

pub fn answered(answer: SyncAnswer) -> SyncReply {
    let (sender, reply) = futures::channel::oneshot::channel();
    let _ = sender.send(answer);
    reply
}
