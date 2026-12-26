//! CLI integration tests verifying `--export-openapi` stdout/file byte-for-byte parity
//! and synchronization with the committed `backend/openapi.json` contract.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented
)]

use std::env;
use std::error::Error;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use uuid::Uuid;

#[test]
fn cli_export_openapi_stdout_and_file_are_byte_identical_and_match_committed_spec()
-> Result<(), Box<dyn Error>> {
    let bin = env!("CARGO_BIN_EXE_api");

    // 1. Export to stdout
    let stdout_output = Command::new(bin).arg("--export-openapi").output()?;
    assert!(
        stdout_output.status.success(),
        "stdout export failed: {}",
        String::from_utf8_lossy(&stdout_output.stderr)
    );
    assert!(
        stdout_output.stderr.is_empty(),
        "unexpected stderr during stdout export: {}",
        String::from_utf8_lossy(&stdout_output.stderr)
    );
    assert!(
        stdout_output.stdout.ends_with(b"\n"),
        "stdout OpenAPI export must end with a single trailing LF"
    );
    assert!(
        !stdout_output.stdout.ends_with(b"\n\n"),
        "stdout OpenAPI export must not emit double trailing newlines"
    );
    assert!(
        !stdout_output.stdout.contains(&b'\r'),
        "stdout OpenAPI export must use LF line endings only"
    );

    // 2. Export to file and compare raw bytes against stdout
    let temp_path = env::temp_dir().join(format!("aurelia-openapi-cli-{}.json", Uuid::now_v7()));
    let file_output = Command::new(bin)
        .arg("--export-openapi")
        .arg(&temp_path)
        .output();
    let file_bytes = fs::read(&temp_path);
    let _ = fs::remove_file(&temp_path);

    let file_output = file_output?;
    assert!(
        file_output.status.success(),
        "file export failed: {}",
        String::from_utf8_lossy(&file_output.stderr)
    );
    assert!(
        file_output.stdout.is_empty(),
        "file export must not write to stdout"
    );
    assert!(
        file_output.stderr.is_empty(),
        "unexpected stderr during file export: {}",
        String::from_utf8_lossy(&file_output.stderr)
    );

    let file_bytes = file_bytes?;
    assert_eq!(
        stdout_output.stdout, file_bytes,
        "--export-openapi stdout and file output must be byte-for-byte identical"
    );

    // 3. Verify committed backend/openapi.json is byte-for-byte identical
    let committed_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../openapi.json");
    let committed_bytes = fs::read(&committed_path)?;
    assert_eq!(
        stdout_output.stdout,
        committed_bytes,
        "committed {} is out of sync with --export-openapi output",
        committed_path.display()
    );

    // 4. Verify output parses as valid OpenAPI 3.1 JSON
    let parsed: serde_json::Value = serde_json::from_slice(&stdout_output.stdout)?;
    assert_eq!(parsed["openapi"], "3.1.0");

    Ok(())
}

#[test]
fn cli_rejects_unknown_flags_empty_path_and_extra_arguments() -> Result<(), Box<dyn Error>> {
    let bin = env!("CARGO_BIN_EXE_api");

    let unknown = Command::new(bin).arg("--unknown-flag").output()?;
    assert!(!unknown.status.success());

    let extra = Command::new(bin)
        .args(["--export-openapi", "a.json", "extra.json"])
        .output()?;
    assert!(!extra.status.success());

    let empty_path = Command::new(bin).args(["--export-openapi", ""]).output()?;
    assert!(!empty_path.status.success());

    // Flag-like token after --export-openapi MUST be rejected without creating a file on disk.
    let temp_dir = env::temp_dir().join(format!("aurelia-openapi-cli-dir-{}", Uuid::now_v7()));
    fs::create_dir_all(&temp_dir)?;
    let flag_as_path = Command::new(bin)
        .current_dir(&temp_dir)
        .args(["--export-openapi", "--help"])
        .output();
    let created_entries: Vec<_> = fs::read_dir(&temp_dir)?.collect::<Result<Vec<_>, _>>()?;
    let _ = fs::remove_dir_all(&temp_dir);

    let flag_as_path = flag_as_path?;
    assert!(!flag_as_path.status.success());
    assert!(
        created_entries.is_empty(),
        "rejected --help argument must not create files in working directory"
    );

    Ok(())
}

#[test]
fn cli_export_openapi_handles_broken_stdout_pipe_without_panicking() -> Result<(), Box<dyn Error>> {
    let bin = env!("CARGO_BIN_EXE_api");

    let mut child = Command::new(bin)
        .arg("--export-openapi")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    // Immediately close the read end of stdout to trigger a real broken pipe.
    drop(child.stdout.take());

    let output = child.wait_with_output()?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("panicked at"),
        "broken pipe must return an Err cleanly rather than panicking: {stderr}"
    );

    Ok(())
}
