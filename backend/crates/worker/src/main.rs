//! Aurelia Pay asynchronous background worker entrypoint.
//!
//! Hosts future outbox relay, scheduled/recurring transfer runner, hold/QR/split-bill
//! expiry sweeper, and periodic ledger + audit hash-chain reconciliation jobs.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented
)]

use infrastructure::{AppConfig, create_pg_pool_lazy, create_redis_pool, init_telemetry};
use std::process::ExitCode;
use std::time::Duration;
use tokio::sync::watch;

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("worker fatal error: {err}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), String> {
    let mut config = AppConfig::from_env().map_err(|e| e.to_string())?;
    if config.telemetry.service_name == "aurelia-api" {
        config.telemetry.service_name = "aurelia-worker".to_owned();
    }

    let mut telemetry_guard = init_telemetry(&config.telemetry).map_err(|e| e.to_string())?;
    let pg_pool = create_pg_pool_lazy(&config.database).map_err(|e| e.to_string())?;
    let _redis_pool = create_redis_pool(&config.redis).map_err(|e| e.to_string())?;

    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);

    let signal_task = tokio::spawn(async move {
        wait_for_shutdown_signal().await;
        let _ = shutdown_tx.send(true);
    });

    tracing::info!(
        app_env = %config.server.app_env,
        "aurelia-worker started; awaiting scheduled tasks and outbox consumers"
    );

    let mut heartbeat = tokio::time::interval(Duration::from_secs(30));
    loop {
        tokio::select! {
            _ = heartbeat.tick() => {
                tracing::debug!("aurelia-worker supervisor heartbeat");
            }
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    tracing::info!("aurelia-worker stopping background loops");
                    break;
                }
            }
        }
    }

    let _ = signal_task.await;
    pg_pool.close().await;
    tracing::info!("aurelia-worker shut down cleanly");
    telemetry_guard.shutdown_async().await;
    Ok(())
}

async fn wait_for_shutdown_signal() {
    let ctrl_c = async {
        if let Err(err) = tokio::signal::ctrl_c().await {
            tracing::error!(error = %err, "failed to listen for Ctrl+C");
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut stream) => {
                let _ = stream.recv().await;
            }
            Err(err) => {
                tracing::error!(error = %err, "failed to listen for SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {
            tracing::info!("worker received SIGINT");
        }
        () = terminate => {
            tracing::info!("worker received SIGTERM");
        }
    }
}
