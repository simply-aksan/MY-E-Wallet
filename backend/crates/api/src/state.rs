//! Shared Axum application state.

use application::{AppConfigUseCase, ReadinessUseCase};
use std::sync::Arc;

pub type MetricsRenderer = Arc<dyn Fn() -> String + Send + Sync>;

#[derive(Clone)]
pub struct AppState {
    pub readiness: ReadinessUseCase,
    pub app_config: AppConfigUseCase,
    pub metrics_renderer: MetricsRenderer,
}

impl AppState {
    #[must_use]
    pub fn new(
        readiness: ReadinessUseCase,
        app_config: AppConfigUseCase,
        metrics_renderer: MetricsRenderer,
    ) -> Self {
        Self {
            readiness,
            app_config,
            metrics_renderer,
        }
    }
}
