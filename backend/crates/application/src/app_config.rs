//! Application runtime configuration use-case backing `GET /api/v1/app/config`.

use domain::Currency;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MinAppVersions {
    pub ios: String,
    pub android: String,
    pub web: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaintenanceState {
    pub enabled: bool,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeatureFlags {
    pub virtual_cards: bool,
    pub split_bills: bool,
    pub scheduled_transfers: bool,
    pub qr_pay: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppConfigSnapshot {
    pub min_versions: MinAppVersions,
    pub maintenance: MaintenanceState,
    pub feature_flags: FeatureFlags,
    pub supported_currencies: Vec<Currency>,
}

/// Provides validated client bootstrap configuration for mobile and web surfaces.
#[derive(Debug, Clone)]
pub struct AppConfigUseCase {
    snapshot: AppConfigSnapshot,
}

impl AppConfigUseCase {
    #[must_use]
    pub const fn new(snapshot: AppConfigSnapshot) -> Self {
        Self { snapshot }
    }

    #[must_use]
    pub fn get_config(&self) -> AppConfigSnapshot {
        self.snapshot.clone()
    }
}
