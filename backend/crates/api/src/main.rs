//! Aurelia Pay HTTP API binary entrypoint.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented
)]

use api::{AppState, build_router, export_openapi_json, shutdown};
use application::{AppConfigUseCase, ReadinessUseCase};
use infrastructure::{
    AppConfig, InfraHealthChecker, ObjectStorageClient, create_pg_pool_lazy, create_redis_pool,
    init_prometheus_metrics, init_telemetry,
};
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use tokio::net::TcpListener;

#[derive(Debug, PartialEq, Eq)]
enum CliMode {
    RunServer,
    ExportOpenApi(Option<PathBuf>),
}

fn parse_cli_args() -> Result<CliMode, String> {
    parse_cli_args_from(env::args().skip(1))
}

fn parse_cli_args_from<I, S>(args: I) -> Result<CliMode, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut args = args.into_iter().map(Into::into);
    match args.next().as_deref() {
        None => Ok(CliMode::RunServer),
        Some("--export-openapi") => {
            let output_path = match args.next() {
                None => None,
                Some(raw) if raw.trim().is_empty() => {
                    return Err("OpenAPI output path must not be empty".to_owned());
                }
                Some(raw) if raw.starts_with("--") => {
                    return Err(format!(
                        "unexpected flag '{raw}' after --export-openapi; expected optional file path"
                    ));
                }
                Some(raw) => Some(PathBuf::from(raw)),
            };
            if let Some(extra) = args.next() {
                return Err(format!("unexpected extra argument: {extra}"));
            }
            Ok(CliMode::ExportOpenApi(output_path))
        }
        Some(other) => Err(format!(
            "unknown CLI flag '{other}'; supported flag: --export-openapi [PATH]"
        )),
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("api fatal error: {err}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), String> {
    match parse_cli_args()? {
        CliMode::ExportOpenApi(path) => {
            return export_openapi_json(path.as_deref());
        }
        CliMode::RunServer => {}
    }

    let config = AppConfig::from_env().map_err(|e| e.to_string())?;
    let mut telemetry_guard = init_telemetry(&config.telemetry).map_err(|e| e.to_string())?;
    let prom_handle = init_prometheus_metrics().map_err(|e| e.to_string())?;

    let pg_pool = create_pg_pool_lazy(&config.database).map_err(|e| e.to_string())?;
    let redis_pool = create_redis_pool(&config.redis).map_err(|e| e.to_string())?;
    let storage = ObjectStorageClient::new(&config.storage)
        .await
        .map_err(|e| e.to_string())?;

    let health_checker = Arc::new(InfraHealthChecker::new(
        pg_pool.clone(),
        redis_pool,
        storage,
    ));
    let readiness_use_case = ReadinessUseCase::new(health_checker);
    let app_config_use_case = AppConfigUseCase::new(config.app_metadata.clone());
    let metrics_renderer = Arc::new(move || prom_handle.render());

    let state = AppState::new(readiness_use_case, app_config_use_case, metrics_renderer);
    let router = build_router(state);

    let listener = TcpListener::bind(&config.server.api_bind_addr)
        .await
        .map_err(|e| format!("failed to bind {}: {e}", config.server.api_bind_addr))?;

    tracing::info!(
        bind_addr = %config.server.api_bind_addr,
        app_env = %config.server.app_env,
        "aurelia-api listening"
    );

    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown::shutdown_signal())
        .await
        .map_err(|e| format!("axum serve error: {e}"))?;

    pg_pool.close().await;
    tracing::info!("aurelia-api shut down cleanly");
    telemetry_guard.shutdown_async().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_cli_args_validates_modes_and_rejects_flag_paths() {
        assert_eq!(
            parse_cli_args_from(Vec::<String>::new()),
            Ok(CliMode::RunServer)
        );
        assert_eq!(
            parse_cli_args_from(["--export-openapi"]),
            Ok(CliMode::ExportOpenApi(None))
        );
        assert_eq!(
            parse_cli_args_from(["--export-openapi", "openapi.json"]),
            Ok(CliMode::ExportOpenApi(Some(PathBuf::from("openapi.json"))))
        );

        assert!(parse_cli_args_from(["--export-openapi", ""]).is_err());
        assert!(parse_cli_args_from(["--export-openapi", "   "]).is_err());
        assert!(parse_cli_args_from(["--export-openapi", "--help"]).is_err());
        assert!(parse_cli_args_from(["--export-openapi", "a.json", "b.json"]).is_err());
        assert!(parse_cli_args_from(["--unknown"]).is_err());
    }
}
