//! OpenAPI 3.1 contract generation via `utoipa` and CLI export (`--export-openapi`).

use crate::response::{ApiErrorBody, ApiErrorEnvelope, ApiSuccess, ResponseMeta};
use crate::routes::{
    AppConfigResponse, DependencyCheckDto, DependencyStatusDto, FeatureFlagsDto, HealthResponse,
    MaintenanceDto, MinAppVersionsDto, ReadinessDependenciesDto, ReadinessResponse,
};
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use utoipa::OpenApi;

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Aurelia Pay Core API",
        version = "0.1.0",
        description = "Production-grade E-Wallet & Double-Entry Financial Ledger API."
    ),
    paths(
        crate::routes::health_handler,
        crate::routes::ready_handler,
        crate::routes::metrics_handler,
        crate::routes::app_config_handler
    ),
    components(
        schemas(
            ResponseMeta,
            ApiErrorBody,
            ApiErrorEnvelope,
            HealthResponse,
            DependencyStatusDto,
            DependencyCheckDto,
            ReadinessDependenciesDto,
            ReadinessResponse,
            MinAppVersionsDto,
            MaintenanceDto,
            FeatureFlagsDto,
            AppConfigResponse,
            ApiSuccess<HealthResponse>,
            ApiSuccess<ReadinessResponse>,
            ApiSuccess<AppConfigResponse>
        )
    ),
    tags(
        (name = "System", description = "Health, readiness, Prometheus metrics, and app bootstrap config")
    )
)]
pub struct ApiDoc;

/// Renders the OpenAPI 3.1 specification as pretty-printed JSON terminated by a single LF (`\n`).
///
/// WHY: Sharing one canonical renderer across file and stdout exports prevents trailing-newline
/// or formatting drift between `--export-openapi` and `--export-openapi <PATH>`.
pub fn render_openapi_json() -> Result<String, String> {
    let mut json = ApiDoc::openapi()
        .to_pretty_json()
        .map_err(|e| format!("failed to serialize OpenAPI JSON: {e}"))?;
    json.push('\n');
    Ok(json)
}

/// Writes pre-rendered OpenAPI JSON bytes to any `io::Write` sink without introducing extra
/// newlines or panicking on broken pipes.
fn write_openapi_bytes<W: Write>(mut writer: W, bytes: &[u8]) -> io::Result<()> {
    writer.write_all(bytes)?;
    writer.flush()
}

/// Serializes the OpenAPI specification as pretty-printed JSON and writes it to `output_path`
/// (or stdout when `output_path` is `None`), guaranteeing byte-for-byte identical output
/// (including a single trailing `\n`) for both destinations.
pub fn export_openapi_json(output_path: Option<&Path>) -> Result<(), String> {
    // Render before touching the filesystem so a serialization error never truncates an existing file.
    let json = render_openapi_json()?;
    match output_path {
        Some(path) => {
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("failed to create directory {}: {e}", parent.display()))?;
            }
            let file = fs::File::create(path)
                .map_err(|e| format!("failed to create OpenAPI file {}: {e}", path.display()))?;
            write_openapi_bytes(file, json.as_bytes())
                .map_err(|e| format!("failed to write OpenAPI file {}: {e}", path.display()))?;
        }
        None => {
            let stdout = io::stdout();
            write_openapi_bytes(stdout.lock(), json.as_bytes())
                .map_err(|e| format!("failed to write OpenAPI JSON to stdout: {e}"))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use uuid::Uuid;

    #[test]
    fn openapi_spec_contains_all_phase01_paths() -> Result<(), Box<dyn std::error::Error>> {
        let json = ApiDoc::openapi().to_pretty_json()?;
        let parsed: serde_json::Value = serde_json::from_str(&json)?;
        let paths = parsed
            .get("paths")
            .and_then(|v| v.as_object())
            .ok_or("missing paths object in OpenAPI spec")?;

        assert!(paths.contains_key("/health"));
        assert!(paths.contains_key("/ready"));
        assert!(paths.contains_key("/metrics"));
        assert!(paths.contains_key("/api/v1/app/config"));
        Ok(())
    }

    #[test]
    fn openapi_file_and_writer_export_are_byte_identical_with_single_trailing_newline()
    -> Result<(), Box<dyn std::error::Error>> {
        let rendered = render_openapi_json()?;
        assert!(rendered.ends_with('\n'));
        assert!(!rendered.ends_with("\n\n"));
        assert!(!rendered.contains('\r'));

        let mut writer_buf = Vec::new();
        write_openapi_bytes(&mut writer_buf, rendered.as_bytes())?;
        assert_eq!(writer_buf, rendered.as_bytes());

        let temp_path =
            env::temp_dir().join(format!("aurelia-openapi-unit-{}.json", Uuid::now_v7()));
        let export_result = export_openapi_json(Some(&temp_path));
        let file_bytes = fs::read(&temp_path);
        let _ = fs::remove_file(&temp_path);

        export_result?;
        assert_eq!(file_bytes?, writer_buf);
        Ok(())
    }
}
