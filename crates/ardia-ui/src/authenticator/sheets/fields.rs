use gpui::{AppContext, Context, Entity, Subscription, Window};

use super::AuthenticatorSheets;
use crate::authenticator::Secret;
use crate::primitives::text_input::{InputEvent, InputStyle, TextInput};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Current,
    OtherDevice,
    Password,
    Again,
    Backup,
    RecoveryKey,
    Issuer,
    Name,
    Key,
    Site,
    Paste,
}

impl Field {
    pub const ALL: [Field; 11] = [
        Field::Current,
        Field::OtherDevice,
        Field::Password,
        Field::Again,
        Field::Backup,
        Field::RecoveryKey,
        Field::Issuer,
        Field::Name,
        Field::Key,
        Field::Site,
        Field::Paste,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Field::Current => "Authenticator password",
            Field::OtherDevice => "Your other device’s authenticator password",
            Field::Password => "New password",
            Field::Again => "New password again",
            Field::Backup => "Backup password",
            Field::RecoveryKey => "Recovery key",
            Field::Issuer => "Name",
            Field::Name => "Account",
            Field::Key => "Setup key",
            Field::Site => "Websites",
            Field::Paste => "Setup links",
        }
    }

    fn placeholder(self) -> &'static str {
        match self {
            Field::Issuer => "Like GitHub",
            Field::Name => "Username or email",
            Field::Site => "Like github.com",
            Field::Paste => "otpauth://…",
            _ => "",
        }
    }

    fn hides(self) -> bool {
        matches!(
            self,
            Field::Current | Field::OtherDevice | Field::Password | Field::Again | Field::Backup
        )
    }
}

pub struct Fields {
    inputs: Vec<(Field, Entity<TextInput>)>,
    spare: Entity<TextInput>,
    _subscriptions: Vec<Subscription>,
}

impl Fields {
    pub fn new(window: &mut Window, cx: &mut Context<AuthenticatorSheets>) -> Fields {
        let mut inputs = Vec::with_capacity(Field::ALL.len());
        let mut subscriptions = Vec::with_capacity(Field::ALL.len());
        for field in Field::ALL {
            let input = cx.new(|cx| {
                let input = TextInput::exact(field.placeholder(), cx)
                    .labelled(crate::i18n::t(field.label()))
                    .tab_to_next();
                match field == Field::Paste {
                    true => input.multiline(),
                    false => input,
                }
            });
            input.update(cx, |input, cx| input.set_secure(field.hides(), cx));
            subscriptions.push(cx.subscribe_in(
                &input,
                window,
                |view: &mut AuthenticatorSheets, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Changed { .. } => {
                        view.host.authenticator_used();
                        view.problem = None;
                        cx.notify();
                    }
                    InputEvent::Submit(_) => view.submit(window, cx),
                    InputEvent::Cancel => view.close(cx),
                    _ => {}
                },
            ));
            inputs.push((field, input));
        }
        Fields {
            inputs,
            spare: cx.new(|cx| TextInput::exact("", cx)),
            _subscriptions: subscriptions,
        }
    }

    pub fn get(&self, field: Field) -> &Entity<TextInput> {
        self.inputs
            .iter()
            .find(|(at, _)| *at == field)
            .map_or(&self.spare, |(_, input)| input)
    }

    pub fn text(&self, field: Field, cx: &gpui::App) -> String {
        self.get(field).read(cx).text().trim().to_owned()
    }

    pub fn secret(&self, field: Field, cx: &gpui::App) -> Secret {
        Secret::new(self.get(field).read(cx).text())
    }

    pub fn set(&self, field: Field, text: String, cx: &mut gpui::App) {
        self.get(field)
            .update(cx, |input, cx| input.set_text(text, false, cx));
    }

    pub fn clear(&self, cx: &mut gpui::App) {
        for (_, input) in &self.inputs {
            input.update(cx, |input, cx| input.set_text("", false, cx));
        }
    }

    pub fn set_style(&self, style: InputStyle, cx: &mut gpui::App) {
        for (_, input) in &self.inputs {
            input.update(cx, |input, cx| input.set_style(style, cx));
        }
    }
}
