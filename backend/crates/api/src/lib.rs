//! Aurelia Pay HTTP API edge crate (`crates/api`).

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented
)]

pub mod error;
pub mod openapi;
pub mod response;
pub mod routes;
pub mod shutdown;
pub mod state;

pub use openapi::{ApiDoc, export_openapi_json};
pub use routes::build_router;
pub use state::AppState;
