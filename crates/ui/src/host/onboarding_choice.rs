#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OnboardingSystemChoice {
    pub set_default: bool,
    pub trial: bool,
    pub login: Option<bool>,
    pub dock: bool,
    pub pdfs: Option<bool>,
}
