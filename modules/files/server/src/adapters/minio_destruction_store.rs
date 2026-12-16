//! MinIO/S3 byte destruction for preserved objects, mirroring TS
//! `MinioFileStore.destroyPreserved` (`platform/runtime/server/src/adapters/
//! runtime/minio.ts:131`): one SigV4 `DELETE` per key against the same
//! `{bucket}/{prefix}/{sha256(key)}` object the read store serves, then the
//! local fallback for that key. S3 `DELETE` on a missing key succeeds, so
//! replaying a destruction is safe. The caller asserts destruction
//! authority and manifest scope; this port only removes bytes.
use std::{sync::Arc, time::Duration};

use erpx_platform_shared_server::public::{BusinessError, FailureKind, HoldingId};
use reqwest::{
    Client, StatusCode,
    header::{AUTHORIZATION, HOST, HeaderValue},
};
use ring::hmac;
use sha2::{Digest, Sha256};
use time::{OffsetDateTime, macros::format_description};
use url::Url;

use crate::{
    adapters::local_original_store::LocalOriginalStore,
    application::canonical_original::OriginalDestructionStore,
};

const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
const AWS_DATE: &str = "x-amz-date";
const AWS_PAYLOAD_SHA: &str = "x-amz-content-sha256";

/// Same fields composition's read-only `MinioOriginalConfig` carries
/// (`platform/composition/src/files_object_store.rs:24`).
pub struct MinioDestructionConfig {
    pub endpoint: Url,
    pub bucket: String,
    pub access: String,
    pub secret: String,
    pub region: String,
}

pub struct MinioDestructionStore {
    client: Client,
    endpoint: Url,
    host: String,
    bucket: String,
    prefix: String,
    access: String,
    signing_secret: hmac::Key,
    region: String,
    fallback: Option<Arc<LocalOriginalStore>>,
}

impl MinioDestructionStore {
    /// Same client construction and validation as the composition read
    /// store's `for_holding`; only the HTTP method differs (DELETE).
    pub fn for_holding(
        config: MinioDestructionConfig,
        environment: &str,
        holding_id: &HoldingId,
        fallback: Option<Arc<LocalOriginalStore>>,
    ) -> Result<Self, BusinessError> {
        let MinioDestructionConfig {
            endpoint,
            bucket,
            access,
            secret,
            region,
        } = config;
        let holding_id = holding_id.as_str();
        let prefix = format!("environments/{environment}/holdings/{holding_id}");
        if !matches!(endpoint.scheme(), "https" | "http")
            || !endpoint.username().is_empty()
            || endpoint.password().is_some()
            || endpoint.path() != "/"
            || endpoint.query().is_some()
            || endpoint.fragment().is_some()
            || !path_segment(&bucket)
            || prefix.len() + 65 > 1024
            || !path_segment(environment)
            || !path_segment(holding_id)
            || access.is_empty()
            || access.len() > 256
            || !access
                .bytes()
                .all(|byte| byte.is_ascii_graphic() && !matches!(byte, b',' | b'/'))
            || secret.is_empty()
            || !region
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            || region.is_empty()
            || region.len() > 64
        {
            return Err(storage_failure());
        }
        let hostname = endpoint.host_str().ok_or_else(storage_failure)?;
        let host = match endpoint.port() {
            Some(port) => format!("{hostname}:{port}"),
            None => hostname.to_owned(),
        };
        let roots =
            rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|_| storage_failure())?
        .with_root_certificates(roots)
        .with_no_client_auth();
        let client = Client::builder()
            .tls_backend_preconfigured(tls)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|_| storage_failure())?;
        Ok(Self {
            client,
            endpoint,
            host,
            bucket,
            prefix,
            access,
            signing_secret: hmac::Key::new(hmac::HMAC_SHA256, format!("AWS4{secret}").as_bytes()),
            region,
            fallback,
        })
    }

    /// Builds the store from the same environment names the composition read
    /// store and the TS runtime use: `ERPX_MINIO_ENDPOINT`,
    /// `ERPX_MINIO_BUCKET`, `ERPX_MINIO_ACCESS_KEY`, `ERPX_MINIO_SECRET_KEY`
    /// and optional `ERPX_MINIO_REGION` (default `us-east-1`). Fails closed
    /// when any required setting is absent.
    pub fn from_env(
        environment: &str,
        holding_id: &HoldingId,
        fallback: Option<Arc<LocalOriginalStore>>,
    ) -> Result<Self, BusinessError> {
        let configured = |name| std::env::var(name).ok().filter(|value| !value.is_empty());
        Self::for_holding(
            MinioDestructionConfig {
                endpoint: Url::parse(
                    &configured("ERPX_MINIO_ENDPOINT").ok_or_else(storage_failure)?,
                )
                .map_err(|_| storage_failure())?,
                bucket: configured("ERPX_MINIO_BUCKET").ok_or_else(storage_failure)?,
                access: configured("ERPX_MINIO_ACCESS_KEY").ok_or_else(storage_failure)?,
                secret: configured("ERPX_MINIO_SECRET_KEY").ok_or_else(storage_failure)?,
                region: configured("ERPX_MINIO_REGION").unwrap_or_else(|| "us-east-1".to_owned()),
            },
            environment,
            holding_id,
            fallback,
        )
    }

    /// Deletes the remote object for every key, then the local fallback
    /// object for that key (TS order, `minio.ts:138`). A missing remote key
    /// succeeds: S3 DELETE is idempotent and the TS store sends no
    /// precondition, so replay returns success.
    pub async fn destroy_preserved(&self, keys: &[String]) -> Result<(), BusinessError> {
        if keys.iter().any(|key| !valid_key(key)) {
            return Err(storage_failure());
        }
        for key in keys {
            let mut url = self.endpoint.clone();
            url.set_path(&format!(
                "/{}/{}/{}",
                self.bucket,
                self.prefix,
                hex::encode(Sha256::digest(key.as_bytes())),
            ));
            let response = self.delete(&url).await?;
            if !matches!(
                response.status(),
                StatusCode::OK | StatusCode::NO_CONTENT | StatusCode::NOT_FOUND
            ) {
                return Err(storage_failure());
            }
            if let Some(fallback) = &self.fallback {
                fallback
                    .destroy_preserved(std::slice::from_ref(key))
                    .await?;
            }
        }
        Ok(())
    }

    async fn delete(&self, url: &Url) -> Result<reqwest::Response, BusinessError> {
        let now = OffsetDateTime::now_utc();
        let date = now
            .format(format_description!("[year][month][day]"))
            .map_err(|_| storage_failure())?;
        let timestamp = now
            .format(format_description!(
                "[year][month][day]T[hour][minute][second]Z"
            ))
            .map_err(|_| storage_failure())?;
        let scope = format!("{date}/{}/s3/aws4_request", self.region);
        let header_names = "host;x-amz-content-sha256;x-amz-date";
        let canonical_request = format!(
            "DELETE\n{}\n\nhost:{}\n{AWS_PAYLOAD_SHA}:{EMPTY_SHA256}\n{AWS_DATE}:{timestamp}\n\n{header_names}\n{EMPTY_SHA256}",
            url.path(),
            self.host,
        );
        let string_to_sign = format!(
            "AWS4-HMAC-SHA256\n{timestamp}\n{scope}\n{}",
            hex::encode(Sha256::digest(canonical_request.as_bytes())),
        );
        let k_date = hmac::sign(&self.signing_secret, date.as_bytes());
        let k_region = sign(k_date.as_ref(), self.region.as_bytes());
        let k_service = sign(k_region.as_ref(), b"s3");
        let k_signing = sign(k_service.as_ref(), b"aws4_request");
        let signature = hex::encode(sign(k_signing.as_ref(), string_to_sign.as_bytes()).as_ref());
        let mut auth = HeaderValue::from_str(&format!(
            "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={header_names}, Signature={signature}",
            self.access,
        ))
        .map_err(|_| storage_failure())?;
        auth.set_sensitive(true);
        self.client
            .delete(url.clone())
            .header(HOST, &self.host)
            .header(AWS_DATE, timestamp)
            .header(AWS_PAYLOAD_SHA, EMPTY_SHA256)
            .header(AUTHORIZATION, auth)
            .send()
            .await
            .map_err(|_| storage_failure())
    }
}

impl OriginalDestructionStore for MinioDestructionStore {
    async fn destroy_preserved(&self, keys: &[String]) -> Result<(), BusinessError> {
        MinioDestructionStore::destroy_preserved(self, keys).await
    }
}

fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 4096
        && !key.contains('\0')
        && !key
            .split(['/', '\\'])
            .any(|part| part == "." || part == "..")
}

fn path_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && segment
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
}

fn sign(key: &[u8], value: &[u8]) -> hmac::Tag {
    hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), value)
}

fn storage_failure() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILE_ORIGINAL_STORAGE",
        "The private file is temporarily unavailable.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> MinioDestructionConfig {
        MinioDestructionConfig {
            endpoint: Url::parse("http://127.0.0.1:9000/").unwrap(),
            bucket: "erpx-files".to_owned(),
            access: "access".to_owned(),
            secret: "secret".to_owned(),
            region: "us-east-1".to_owned(),
        }
    }

    fn holding() -> HoldingId {
        HoldingId::new("acme").unwrap()
    }

    #[test]
    fn for_holding_rejects_incomplete_config() {
        let mut incomplete = config();
        incomplete.secret.clear();
        assert!(
            MinioDestructionStore::for_holding(incomplete, "dev", &holding(), None).is_err()
        );
        let mut incomplete = config();
        incomplete.bucket = "bad bucket".to_owned();
        assert!(
            MinioDestructionStore::for_holding(incomplete, "dev", &holding(), None).is_err()
        );
    }

    #[tokio::test]
    async fn destroy_preserved_rejects_traversal_without_network() {
        let store = MinioDestructionStore::for_holding(config(), "dev", &holding(), None).unwrap();
        assert!(
            store
                .destroy_preserved(&["legal/../escape".to_owned()])
                .await
                .is_err()
        );
        assert!(store.destroy_preserved(&[]).await.is_ok());
    }
}
