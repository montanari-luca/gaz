use crate::companion::Abilities;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalTabRecord {
    pub url: String,
    pub title: String,
    pub last_active_ms: i64,
    pub profile_sync_id: Option<String>,
    pub used_at_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalVisitRecord {
    pub url: String,
    pub title: String,
    pub visited_at_ms: Vec<i64>,
    pub profile_sync_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalBrowsing {
    pub device_name: String,
    pub tabs: Option<Vec<LocalTabRecord>>,
    pub visits: Option<Vec<LocalVisitRecord>>,
    pub fetched_due: Vec<String>,
    pub can: Abilities,
    pub tells_use: bool,
}
