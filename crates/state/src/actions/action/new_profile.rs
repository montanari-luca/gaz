use super::*;

#[derive(Clone, Debug, PartialEq)]
pub struct NewProfile {
    pub id: Option<ProfileId>,
    pub name: String,
    pub color: Option<ProfileColor>,
    pub icon: Option<String>,
    pub share_top_apps: bool,
}

impl NewProfile {
    pub fn named(name: impl Into<String>) -> NewProfile {
        NewProfile {
            id: None,
            name: name.into(),
            color: None,
            icon: None,
            share_top_apps: true,
        }
    }
}
