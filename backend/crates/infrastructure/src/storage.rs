//! MinIO / S3-compatible object storage client for the encrypted e-KYC vault (`kyc-vault`).

use crate::config::StorageConfig;
use crate::error::InfraError;
use aws_config::{BehaviorVersion, Region};
use aws_credential_types::Credentials;
use aws_sdk_s3::Client;
use aws_sdk_s3::config::timeout::TimeoutConfig;
use secrecy::ExposeSecret;
use std::time::Duration;

#[derive(Clone)]
pub struct ObjectStorageClient {
    client: Client,
    bucket_kyc: String,
}

impl ObjectStorageClient {
    /// Initializes an S3-compatible client configured for MinIO (path-style URLs, Tokio sleep
    /// impl, default rustls HTTP client, and bounded connect/operation timeouts).
    pub async fn new(cfg: &StorageConfig) -> Result<Self, InfraError> {
        if cfg.endpoint.trim().is_empty() || cfg.bucket_kyc.trim().is_empty() {
            return Err(InfraError::Config(
                "S3_ENDPOINT and S3_BUCKET_KYC must not be empty".to_owned(),
            ));
        }

        let credentials = Credentials::new(
            cfg.access_key.expose_secret(),
            cfg.secret_key.expose_secret(),
            None,
            None,
            "aurelia-static-config",
        );

        let timeout_config = TimeoutConfig::builder()
            .connect_timeout(Duration::from_secs(2))
            .operation_attempt_timeout(Duration::from_secs(3))
            .operation_timeout(Duration::from_secs(5))
            .build();

        // Load AWS SDK defaults with explicit static credentials and region so the default
        // HTTP client and Tokio sleep_impl (required for timeout enforcement) are wired cleanly
        // without querying EC2/ECS metadata endpoints.
        let shared_config = aws_config::defaults(BehaviorVersion::latest())
            .region(Region::new(cfg.region.clone()))
            .endpoint_url(&cfg.endpoint)
            .credentials_provider(credentials)
            .timeout_config(timeout_config)
            .load()
            .await;

        let s3_config = aws_sdk_s3::config::Builder::from(&shared_config)
            .force_path_style(cfg.force_path_style)
            .build();

        Ok(Self {
            client: Client::from_conf(s3_config),
            bucket_kyc: cfg.bucket_kyc.clone(),
        })
    }

    #[must_use]
    pub fn client(&self) -> &Client {
        &self.client
    }

    #[must_use]
    pub fn bucket_kyc(&self) -> &str {
        &self.bucket_kyc
    }

    /// Probes live MinIO/S3 connectivity and confirms the configured `kyc-vault` bucket exists.
    pub async fn ping_bucket(&self) -> Result<(), InfraError> {
        self.client
            .head_bucket()
            .bucket(&self.bucket_kyc)
            .send()
            .await
            .map(|_| ())
            .map_err(|e| {
                InfraError::Storage(format!(
                    "MinIO/S3 head_bucket('{}') failed: {e}",
                    self.bucket_kyc
                ))
            })
    }
}
