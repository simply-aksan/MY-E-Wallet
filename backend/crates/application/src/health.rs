//! System readiness use-case delegating dependency probes through `domain::HealthCheckPort`.

use domain::{HealthCheckPort, SystemHealthReport};
use std::sync::Arc;

#[derive(Clone)]
pub struct ReadinessUseCase {
    health_port: Arc<dyn HealthCheckPort>,
}

impl ReadinessUseCase {
    #[must_use]
    pub fn new(health_port: Arc<dyn HealthCheckPort>) -> Self {
        Self { health_port }
    }

    pub async fn execute(&self) -> SystemHealthReport {
        self.health_port.check_readiness().await
    }
}
