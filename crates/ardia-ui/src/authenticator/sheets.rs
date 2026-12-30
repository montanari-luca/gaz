mod accounts;
mod exporting;
mod fields;
mod flow;
mod importing;
mod links;
mod parts;
mod secrets;

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Context, Global, Image, InteractiveElement, IntoElement, ParentElement,
    Render, Styled, Window, deferred, div,
};

use crate::authenticator::{
    AuthenticatorAnswer, AuthenticatorCall, AuthenticatorProblem, AuthenticatorView, ExportKind,
    Phase, Preview, Secret,
};
use crate::host::UiHost;
use crate::host_data::{HostLink, HostTopics};
use crate::look::{Look, Palette};
use crate::primitives::text_input::{focus_input, text_field_style};

use fields::{Field, Fields};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetKind {
    Unlock,
    Create,
    Recover,
    Add,
    Import,
    Export,
    ChangePassword,
    NewRecoveryKey,
    Combine,
    Erase,
    StartOver,
}

impl SheetKind {
    pub const ALL: [SheetKind; 11] = [
        SheetKind::Unlock,
        SheetKind::Create,
        SheetKind::Recover,
        SheetKind::Add,
        SheetKind::Import,
        SheetKind::Export,
        SheetKind::ChangePassword,
        SheetKind::NewRecoveryKey,
        SheetKind::Combine,
        SheetKind::Erase,
        SheetKind::StartOver,
    ];

    pub fn name(self) -> &'static str {
        match self {
            SheetKind::Unlock => "unlock",
            SheetKind::Create => "create",
            SheetKind::Recover => "recover",
            SheetKind::Add => "add",
            SheetKind::Import => "import",
            SheetKind::Export => "export",
            SheetKind::ChangePassword => "changePassword",
            SheetKind::NewRecoveryKey => "newRecoveryKey",
            SheetKind::Combine => "combine",
            SheetKind::Erase => "erase",
            SheetKind::StartOver => "startOver",
        }
    }

    pub fn named(name: &str) -> Option<SheetKind> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

#[derive(Default)]
pub struct WantedSheet(pub Option<SheetKind>);

impl Global for WantedSheet {}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExportTo {
    #[default]
    Backup,
    Google,
    Apple,
    Links,
}

impl ExportTo {
    pub const ALL: [ExportTo; 4] = [
        ExportTo::Backup,
        ExportTo::Google,
        ExportTo::Apple,
        ExportTo::Links,
    ];

    pub fn file(self) -> Option<ExportKind> {
        match self {
            ExportTo::Backup => Some(ExportKind::Backup),
            ExportTo::Google => None,
            ExportTo::Apple => Some(ExportKind::ApplePasswords),
            ExportTo::Links => Some(ExportKind::SetupLinks),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Sheet {
    Unlock {
        then: Option<SheetKind>,
    },
    Create,
    RecoveryKey {
        key: Secret,
        kept: bool,
        first: bool,
    },
    DeviceOffer,
    Ready,
    Recover,
    Add,
    Edit(String),
    Import,
    Paste,
    BackupPassword,
    Preview {
        preview: Preview,
        chosen: Vec<bool>,
        trash: bool,
    },
    Added {
        added: usize,
        already: usize,
        file_left: bool,
    },
    Export(ExportTo),
    Saved {
        path: PathBuf,
        readable: bool,
    },
    Pictures {
        pictures: Vec<Arc<Image>>,
        skipped: Vec<(String, &'static str)>,
        at: usize,
    },
    ChangePassword,
    NewRecoveryKey,
    Combine,
    Erase,
    StartOver {
        understood: bool,
    },
    Trouble,
}

impl Sheet {
    fn of(kind: SheetKind) -> Sheet {
        match kind {
            SheetKind::Unlock => Sheet::Unlock { then: None },
            SheetKind::Create => Sheet::Create,
            SheetKind::Recover => Sheet::Recover,
            SheetKind::Add => Sheet::Add,
            SheetKind::Import => Sheet::Import,
            SheetKind::Export => Sheet::Export(ExportTo::default()),
            SheetKind::ChangePassword => Sheet::ChangePassword,
            SheetKind::NewRecoveryKey => Sheet::NewRecoveryKey,
            SheetKind::Combine => Sheet::Combine,
            SheetKind::Erase => Sheet::Erase,
            SheetKind::StartOver => Sheet::StartOver { understood: false },
        }
    }

    fn unlock_first(&self) -> Option<Sheet> {
        let then = match self {
            Sheet::Add => Some(SheetKind::Add),
            Sheet::Import | Sheet::Paste | Sheet::BackupPassword | Sheet::Preview { .. } => {
                Some(SheetKind::Import)
            }
            Sheet::Export(_) | Sheet::Pictures { .. } => Some(SheetKind::Export),
            Sheet::Combine => Some(SheetKind::Combine),
            Sheet::Edit(_) | Sheet::DeviceOffer | Sheet::Ready => None,
            _ => return None,
        };
        Some(Sheet::Unlock { then })
    }

    fn fields(&self) -> &'static [Field] {
        match self {
            Sheet::Unlock { .. } | Sheet::NewRecoveryKey | Sheet::Erase => &[Field::Current],
            Sheet::Combine => &[Field::OtherDevice],
            Sheet::Create => &[Field::Password, Field::Again],
            Sheet::Recover => &[Field::RecoveryKey, Field::Password, Field::Again],
            Sheet::Add => &[Field::Issuer, Field::Name, Field::Key, Field::Site],
            Sheet::Edit(_) => &[Field::Issuer, Field::Name, Field::Site],
            Sheet::Paste => &[Field::Paste],
            Sheet::BackupPassword => &[Field::Backup],
            Sheet::Export(ExportTo::Backup) => &[Field::Current, Field::Password, Field::Again],
            Sheet::Export(_) => &[Field::Current],
            Sheet::ChangePassword => &[Field::Current, Field::Password, Field::Again],
            _ => &[],
        }
    }
}

pub struct AuthenticatorSheets {
    host: Arc<dyn UiHost>,
    window_key: String,
    fields: Fields,
    sheet: Option<Sheet>,
    busy: bool,
    turn: u64,
    problem: Option<AuthenticatorProblem>,
    link: Option<Secret>,
    _host: HostLink,
}

impl AuthenticatorSheets {
    pub fn new(
        host: Arc<dyn UiHost>,
        window_key: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let host_link = HostLink::new(
            host.host_signal(),
            HostTopics::AUTHENTICATOR,
            window,
            cx,
            |view, _, window, cx| view.follow(window, cx),
        );
        AuthenticatorSheets {
            fields: Fields::new(window, cx),
            host,
            window_key,
            sheet: None,
            busy: false,
            turn: 0,
            problem: None,
            link: None,
            _host: host_link,
        }
    }

    pub fn is_open(&self) -> bool {
        self.sheet.is_some() || self.problem.is_some() || self.link.is_some()
    }

    pub fn view(&self) -> Arc<AuthenticatorView> {
        self.host.authenticator().unwrap_or_default()
    }

    pub fn open(&mut self, kind: SheetKind, window: &mut Window, cx: &mut Context<Self>) {
        self.host.authenticator_opened();
        let phase = self.view().phase;
        let kind = match (kind, phase) {
            (SheetKind::StartOver, _) => kind,
            (_, Phase::Missing) => SheetKind::Create,
            (SheetKind::Create, _) => SheetKind::Unlock,
            _ => kind,
        };
        if kind == SheetKind::Unlock && phase == Phase::Open {
            return;
        }
        self.show(Sheet::of(kind), window, cx);
    }

    pub fn edit(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.view();
        let Some(entry) = view.entry(id) else {
            return;
        };
        self.show(Sheet::Edit(id.to_owned()), window, cx);
        for (field, text) in [
            (Field::Issuer, entry.issuer.clone()),
            (Field::Name, entry.name.clone()),
            (Field::Site, entry.sites.join(", ")),
        ] {
            self.fields.set(field, text, cx);
        }
    }

    pub fn lock(&self) {
        self.host.lock_authenticator();
    }

    pub fn set(&mut self, call: AuthenticatorCall, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_open() {
            return;
        }
        self.ask(call, window, cx, |_, _, _, _| {});
    }

    pub fn open_wanted(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = cx
            .has_global::<WantedSheet>()
            .then(|| cx.global_mut::<WantedSheet>().0.take())
            .flatten();
        if let Some(link) = self.host.take_setup_link() {
            self.open_link(link, window, cx);
        } else if let Some(kind) = wanted {
            self.open(kind, window, cx);
        }
    }

    pub(super) fn show(&mut self, sheet: Sheet, window: &mut Window, cx: &mut Context<Self>) {
        let locked = self.view().phase == Phase::Locked;
        let sheet = match sheet.unlock_first() {
            Some(unlock) if locked => unlock,
            _ => sheet,
        };
        self.turn += 1;
        self.busy = false;
        self.problem = None;
        self.fields.clear(cx);
        let first = sheet.fields().first().copied();
        self.sheet = Some(sheet);
        if let Some(first) = first {
            let input = self.fields.get(first).clone();
            cx.defer_in(window, move |_, window, cx| focus_input(&input, window, cx));
        }
        cx.notify();
    }

    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.sheet, Some(Sheet::RecoveryKey { kept: false, .. })) {
            self.close(cx);
        }
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.turn += 1;
        self.busy = false;
        self.problem = None;
        self.sheet = None;
        self.link = None;
        self.fields.clear(cx);
        cx.notify();
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let phase = self.view().phase;
        let unlock = self.sheet.as_ref().and_then(Sheet::unlock_first);
        if let (Phase::Locked, Some(unlock)) = (phase, unlock) {
            self.show(unlock, window, cx);
        }
        if let (Phase::Open, Some(Sheet::Unlock { then })) = (phase, &self.sheet)
            && !self.busy
        {
            let then = *then;
            self.after_unlock(then, window, cx);
        }
        if self.link.is_some() && self.sheet.is_none() && !self.busy {
            self.go_on_with_link(window, cx);
        }
        cx.notify();
    }

    pub(super) fn ask(
        &mut self,
        call: AuthenticatorCall,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, AuthenticatorAnswer, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.ask_or(call, window, cx, then, |_, _, _| {});
    }

    pub(super) fn ask_or(
        &mut self,
        call: AuthenticatorCall,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, AuthenticatorAnswer, &mut Window, &mut Context<Self>) + 'static,
        failed: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.busy {
            return;
        }
        self.turn += 1;
        let turn = self.turn;
        self.busy = true;
        self.problem = None;
        let reply = self.host.authenticator_call(call);
        cx.spawn_in(window, async move |view, cx| {
            let outcome = reply.await.unwrap_or(Err(AuthenticatorProblem::Stopped));
            let _ = view.update_in(cx, |view, window, cx| {
                if view.turn != turn {
                    return;
                }
                view.busy = false;
                match outcome {
                    Ok(answer) => then(view, answer, window, cx),
                    Err(AuthenticatorProblem::Cancelled) => {}
                    Err(AuthenticatorProblem::Locked) if view.sheet.is_none() => {
                        view.show(Sheet::Unlock { then: None }, window, cx)
                    }
                    Err(problem) => {
                        failed(view, window, cx);
                        view.problem = Some(problem);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn drawn(&self, sheet: &Sheet, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        match sheet {
            Sheet::Unlock { .. } => self.unlock_sheet(p, cx),
            Sheet::Create => self.create_sheet(p, cx),
            Sheet::RecoveryKey { key, kept, first } => {
                self.recovery_key_sheet(key, *kept, *first, p, cx)
            }
            Sheet::DeviceOffer => self.device_sheet(p, cx),
            Sheet::Ready => self.ready_sheet(p, cx),
            Sheet::Recover => self.recover_sheet(p, cx),
            Sheet::Add => self.add_sheet(p, cx),
            Sheet::Edit(id) => self.edit_sheet(id, p, cx),
            Sheet::Import => self.import_sheet(p, cx),
            Sheet::Paste => self.paste_sheet(p, cx),
            Sheet::BackupPassword => self.backup_password_sheet(p, cx),
            Sheet::Preview {
                preview,
                chosen,
                trash,
            } => self.preview_sheet(preview, chosen, *trash, p, cx),
            Sheet::Added {
                added,
                already,
                file_left,
            } => self.added_sheet(*added, *already, *file_left, p, cx),
            Sheet::Export(to) => self.export_sheet(*to, p, cx),
            Sheet::Saved { path, readable } => self.saved_sheet(path, *readable, p, cx),
            Sheet::Pictures {
                pictures,
                skipped,
                at,
            } => self.pictures_sheet(pictures, skipped, *at, p, cx),
            Sheet::ChangePassword => self.change_password_sheet(p, cx),
            Sheet::NewRecoveryKey => self.new_recovery_key_sheet(p, cx),
            Sheet::Combine => self.combine_sheet(p, cx),
            Sheet::Erase => self.erase_sheet(p, cx),
            Sheet::StartOver { understood } => self.start_over_sheet(*understood, p, cx),
            Sheet::Trouble => self.trouble_sheet(p, cx),
        }
    }
}

impl Render for AuthenticatorSheets {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sheet = match (&self.sheet, &self.problem) {
            (Some(sheet), _) => sheet.clone(),
            (None, Some(_)) => Sheet::Trouble,
            (None, None) => return div().into_any_element(),
        };
        let state = self.host.store().snapshot();
        let look = Look::new(&state, &self.window_key, window.appearance());
        self.fields.set_style(text_field_style(&look), cx);
        let drawn = self.drawn(&sheet, &look.p, cx);
        deferred(
            div()
                .id("authenticator-sheets")
                .absolute()
                .inset_0()
                .child(drawn),
        )
        .with_priority(crate::window::overlay_layers::MODAL_PRIORITY)
        .into_any_element()
    }
}

pub fn want(sheet: Option<SheetKind>, cx: &mut App) {
    cx.set_global(WantedSheet(sheet));
}
