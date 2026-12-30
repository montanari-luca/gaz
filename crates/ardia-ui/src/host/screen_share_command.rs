use ardia_state::TabId;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreenShareCommand {
    AnswerRequest {
        tab: TabId,
        request: String,
        source: Option<String>,
        audio: bool,
    },
    ShareTabWith {
        tab: TabId,
        request: String,
        shared: TabId,
        audio: bool,
    },
    RequestRecording,
    StopSharing {
        capturer: TabId,
        share: crate::media::share::TabShare,
    },
    ShareInstead {
        capturer: TabId,
        share: crate::media::share::TabShare,
        tab: TabId,
    },
    DismissBar {
        capturer: TabId,
        share: crate::media::share::TabShare,
        tab: TabId,
    },
}
