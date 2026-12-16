//! Owner-local byte-store adapters for document-page derivatives.
//!
//! `InMemoryDocumentDerivativeByteStore` is the test/composition-wiring
//! implementation: it enforces the pure domain put gate and verifies the
//! SHA-256 of the supplied bytes before storing, so tests exercise the same
//! fail-closed rules a durable adapter must. `UnavailableDocumentDerivativeByteStore`
//! is the fail-closed default: every operation errors until the composition
//! root binds a durable implementation of [`DocumentDerivativeByteStore`] —
//! no default ever silently accepts bytes.
//!
//! `MinioDerivativeByteStore` is that durable implementation: a SigV4
//! PUT/HEAD/DELETE store over the crate's existing `reqwest`/`ring` ports
//! (the same signing shape as `MinioDestructionStore` and the composition
//! originals reader), with the exact TS `MinioFileStore` addressing
//! (`{bucket}/{prefix}/{sha256(key)}`) and `erpx-*` user metadata, so a page
//! written here reads back through the retained file-store contract. Every
//! configuration fact is injected through [`MinioDerivativeConfig`]; nothing
//! here reads the process environment, and an incomplete configuration fails
//! closed at construction.
use crate::application::document_derivative::{DocumentDerivativeByteStore, StoreFuture};
use crate::domain::document_derivative::{
    DerivativeByteStat, is_derivative_checksum, valid_derivative_object_key,
    validate_derivative_put,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, HoldingId};
use reqwest::{Client, Method, header::HeaderValue};
use ring::hmac;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use time::{OffsetDateTime, macros::format_description};
use url::Url;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "DOCUMENT_DERIVATIVE_STORE_UNAVAILABLE",
        "The native document writer is unavailable.",
    )
}

fn invalid_key() -> BusinessError {
    BusinessError::invalid(
        "DERIVATIVE_OBJECT_KEY_INVALID",
        "The derivative object key is invalid.",
    )
}

struct StoredObject {
    bytes: Vec<u8>,
    checksum_sha256: String,
}

/// In-memory store for tests and local wiring checks. Bytes are copied in,
/// never shared with the caller, and `stat` reflects exactly what `put`
/// stored; `delete` of a missing key succeeds (replay-safe).
#[derive(Default)]
pub struct InMemoryDocumentDerivativeByteStore {
    objects: Mutex<HashMap<String, StoredObject>>,
}

impl InMemoryDocumentDerivativeByteStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Stored byte count, for test assertions only.
    pub fn len(&self) -> usize {
        self.objects.lock().unwrap().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl DocumentDerivativeByteStore for InMemoryDocumentDerivativeByteStore {
    fn put<'a>(&'a self, key: &'a str, bytes: &'a [u8], checksum: &'a str) -> StoreFuture<'a, ()> {
        let result = validate_derivative_put(key, bytes.len(), checksum).and_then(|()| {
            if hex::encode(Sha256::digest(bytes)) != checksum {
                return Err(BusinessError::invalid(
                    "DERIVATIVE_CHECKSUM_MISMATCH",
                    "The derivative checksum does not match the page bytes.",
                ));
            }
            self.objects.lock().unwrap().insert(
                key.to_owned(),
                StoredObject {
                    bytes: bytes.to_vec(),
                    checksum_sha256: checksum.to_owned(),
                },
            );
            Ok(())
        });
        Box::pin(async move { result })
    }

    fn delete<'a>(&'a self, key: &'a str) -> StoreFuture<'a, ()> {
        let result = if valid_derivative_object_key(key) {
            self.objects.lock().unwrap().remove(key);
            Ok(())
        } else {
            Err(invalid_key())
        };
        Box::pin(async move { result })
    }

    fn stat<'a>(&'a self, key: &'a str) -> StoreFuture<'a, Option<DerivativeByteStat>> {
        let result = if valid_derivative_object_key(key) {
            Ok(self
                .objects
                .lock()
                .unwrap()
                .get(key)
                .map(|object| DerivativeByteStat {
                    bytes: object.bytes.len() as u64,
                    checksum_sha256: object.checksum_sha256.clone(),
                }))
        } else {
            Err(invalid_key())
        };
        Box::pin(async move { result })
    }
}

/// Fail-closed default store. Bind this (or `PgDocumentDerivativeBackend::new_fail_closed`)
/// until composition supplies the durable MinIO/Postgres implementation.
#[derive(Default)]
pub struct UnavailableDocumentDerivativeByteStore;

impl DocumentDerivativeByteStore for UnavailableDocumentDerivativeByteStore {
    fn put<'a>(
        &'a self,
        _key: &'a str,
        _bytes: &'a [u8],
        _checksum: &'a str,
    ) -> StoreFuture<'a, ()> {
        Box::pin(async { Err(unavailable()) })
    }

    fn delete<'a>(&'a self, _key: &'a str) -> StoreFuture<'a, ()> {
        Box::pin(async { Err(unavailable()) })
    }

    fn stat<'a>(&'a self, _key: &'a str) -> StoreFuture<'a, Option<DerivativeByteStat>> {
        Box::pin(async { Err(unavailable()) })
    }
}

const AWS_DATE: &str = "x-amz-date";
const AWS_PAYLOAD_SHA: &str = "x-amz-content-sha256";
/// Derivative pages are rendered JPEGs (the application gate enforces the
/// JPEG signature before the store is touched); the durable object carries
/// exactly this content type, mirroring the TS file-store put.
const DERIVATIVE_CONTENT_TYPE: &str = "image/jpeg";

/// Injected MinIO/S3 configuration for [`MinioDerivativeByteStore`]. Same
/// fields the composition read store and `MinioDestructionConfig` carry;
/// composition reads the `ERPX_MINIO_*` settings and hands them in here —
/// this adapter never reads the environment itself.
#[derive(Clone)]
pub struct MinioDerivativeConfig {
    pub endpoint: Url,
    pub bucket: String,
    pub access: String,
    pub secret: String,
    pub region: String,
}

/// One signed object-store request handed to the transport. Header names are
/// lowercase; `authorization` is already SigV4-signed by the store.
pub(crate) struct DerivativeTransportRequest {
    pub method: &'static str,
    pub url: Url,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// One object-store response. Header names are lowercase.
pub(crate) struct DerivativeTransportResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// Executes one signed PUT/HEAD/DELETE. The production implementation is
/// `reqwest`; tests substitute a fake that records requests and scripts
/// responses, so signing, metadata and cleanup are proven without a server.
pub(crate) trait DerivativeTransport: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: &'a DerivativeTransportRequest,
    ) -> Pin<Box<dyn Future<Output = Result<DerivativeTransportResponse, BusinessError>> + Send + 'a>>;
}

struct ReqwestDerivativeTransport {
    client: Client,
}

impl DerivativeTransport for ReqwestDerivativeTransport {
    fn execute<'a>(
        &'a self,
        request: &'a DerivativeTransportRequest,
    ) -> Pin<Box<dyn Future<Output = Result<DerivativeTransportResponse, BusinessError>> + Send + 'a>>
    {
        Box::pin(async move {
            let method = match request.method {
                "PUT" => Method::PUT,
                "HEAD" => Method::HEAD,
                "DELETE" => Method::DELETE,
                _ => return Err(unavailable()),
            };
            let mut builder = self.client.request(method, request.url.clone());
            for (name, value) in &request.headers {
                let header_value = HeaderValue::from_str(value).map_err(|_| unavailable())?;
                if name.eq_ignore_ascii_case("authorization") {
                    let mut sensitive = header_value;
                    sensitive.set_sensitive(true);
                    builder = builder.header(name.as_str(), sensitive);
                } else {
                    builder = builder.header(name.as_str(), header_value);
                }
            }
            if request.method == "PUT" {
                builder = builder.body(request.body.clone());
            }
            let response = builder.send().await.map_err(|_| unavailable())?;
            let status = response.status().as_u16();
            let mut headers = Vec::new();
            for (name, value) in response.headers() {
                let value = value.to_str().map_err(|_| unavailable())?;
                headers.push((name.as_str().to_owned(), value.to_owned()));
            }
            let body = response.bytes().await.map_err(|_| unavailable())?.to_vec();
            Ok(DerivativeTransportResponse {
                status,
                headers,
                body,
            })
        })
    }
}

/// Durable MinIO/S3 derivative byte store. One instance serves one Holding
/// under the `environments/{environment}/holdings/{holding}` prefix, exactly
/// like the TS `MinioFileStore` and the composition originals reader, so the
/// object for application key `K` is `{prefix}/{sha256(K)}` with `erpx-key` /
/// `erpx-sha256` user metadata. `put` verifies the staged object with a HEAD
/// before returning and deletes it on any mismatch, so a successful `put`
/// always stats back exactly; `delete` of a missing key succeeds.
pub struct MinioDerivativeByteStore {
    transport: Arc<dyn DerivativeTransport>,
    endpoint: Url,
    host: String,
    bucket: String,
    prefix: String,
    holding_id: String,
    access: String,
    signing_secret: hmac::Key,
    region: String,
}

impl MinioDerivativeByteStore {
    /// Fails closed (`DOCUMENT_DERIVATIVE_STORE_UNAVAILABLE`) when any part
    /// of the injected configuration is missing or malformed; composition
    /// then binds [`UnavailableDocumentDerivativeByteStore`] instead.
    pub fn for_holding(
        config: MinioDerivativeConfig,
        environment: &str,
        holding_id: &HoldingId,
    ) -> Result<Self, BusinessError> {
        Self::build(config, environment, holding_id, None)
    }

    fn with_transport(
        config: MinioDerivativeConfig,
        environment: &str,
        holding_id: &HoldingId,
        transport: Arc<dyn DerivativeTransport>,
    ) -> Result<Self, BusinessError> {
        Self::build(config, environment, holding_id, Some(transport))
    }

    fn build(
        config: MinioDerivativeConfig,
        environment: &str,
        holding_id: &HoldingId,
        transport: Option<Arc<dyn DerivativeTransport>>,
    ) -> Result<Self, BusinessError> {
        let MinioDerivativeConfig {
            endpoint,
            bucket,
            access,
            secret,
            region,
        } = config;
        let holding_id = holding_id.as_str().to_owned();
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
            || !path_segment(&holding_id)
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
            return Err(unavailable());
        }
        let hostname = endpoint.host_str().ok_or_else(unavailable)?;
        let host = match endpoint.port() {
            Some(port) => format!("{hostname}:{port}"),
            None => hostname.to_owned(),
        };
        let transport = match transport {
            Some(transport) => transport,
            None => {
                let roots = rustls::RootCertStore::from_iter(
                    webpki_roots::TLS_SERVER_ROOTS.iter().cloned(),
                );
                let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
                    rustls::crypto::ring::default_provider(),
                ))
                .with_safe_default_protocol_versions()
                .map_err(|_| unavailable())?
                .with_root_certificates(roots)
                .with_no_client_auth();
                let client = Client::builder()
                    .tls_backend_preconfigured(tls)
                    .no_proxy()
                    .redirect(reqwest::redirect::Policy::none())
                    .connect_timeout(Duration::from_secs(3))
                    .timeout(Duration::from_secs(10))
                    .build()
                    .map_err(|_| unavailable())?;
                Arc::new(ReqwestDerivativeTransport { client })
            }
        };
        Ok(Self {
            transport,
            endpoint,
            host,
            bucket,
            prefix,
            holding_id,
            access,
            signing_secret: hmac::Key::new(hmac::HMAC_SHA256, format!("AWS4{secret}").as_bytes()),
            region,
        })
    }

    /// This per-Holding store only ever touches its own Holding's keys
    /// (`{holdingId}/document-pages/{id}`), never a foreign Holding's.
    fn scoped_key(&self, key: &str) -> Result<(), BusinessError> {
        if valid_derivative_object_key(key) && key.starts_with(&format!("{}/", self.holding_id)) {
            Ok(())
        } else {
            Err(invalid_key())
        }
    }

    fn object_url(&self, key: &str) -> Url {
        let mut url = self.endpoint.clone();
        url.set_path(&format!(
            "/{}/{}/{}",
            self.bucket,
            self.prefix,
            hex::encode(Sha256::digest(key.as_bytes())),
        ));
        url
    }

    async fn execute_signed(
        &self,
        method: &'static str,
        url: Url,
        extra_headers: Vec<(String, String)>,
        body: Vec<u8>,
    ) -> Result<DerivativeTransportResponse, BusinessError> {
        let payload_sha256 = hex::encode(Sha256::digest(&body));
        let now = OffsetDateTime::now_utc();
        let date = now
            .format(format_description!("[year][month][day]"))
            .map_err(|_| unavailable())?;
        let timestamp = now
            .format(format_description!(
                "[year][month][day]T[hour][minute][second]Z"
            ))
            .map_err(|_| unavailable())?;
        let mut signed: Vec<(String, String)> = vec![
            ("host".to_owned(), self.host.clone()),
            (AWS_PAYLOAD_SHA.to_owned(), payload_sha256.clone()),
            (AWS_DATE.to_owned(), timestamp.clone()),
        ];
        signed.extend(extra_headers);
        signed.sort_by(|a, b| a.0.cmp(&b.0));
        let header_names = signed
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>()
            .join(";");
        let canonical_headers = signed
            .iter()
            .map(|(name, value)| format!("{name}:{value}\n"))
            .collect::<String>();
        let scope = format!("{date}/{}/s3/aws4_request", self.region);
        let canonical_request = format!(
            "{method}\n{}\n\n{canonical_headers}\n{header_names}\n{payload_sha256}",
            url.path(),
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
        let mut headers = signed;
        headers.push((
            "authorization".to_owned(),
            format!(
                "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={header_names}, Signature={signature}",
                self.access,
            ),
        ));
        let request = DerivativeTransportRequest {
            method,
            url,
            headers,
            body,
        };
        self.transport.execute(&request).await
    }

    /// Strict HEAD: `404` is `None`; anything else that is not a well-formed
    /// derivative object (exact key/sha256 metadata, JPEG content type,
    /// parseable length) fails closed instead of vouching for the bytes.
    async fn head_stat(&self, key: &str) -> Result<Option<DerivativeByteStat>, BusinessError> {
        let response = self
            .execute_signed("HEAD", self.object_url(key), Vec::new(), Vec::new())
            .await?;
        if response.status == 404 {
            return Ok(None);
        }
        if response.status != 200 {
            return Err(unavailable());
        }
        let sha256 = single_header(&response.headers, "x-amz-meta-erpx-sha256")?;
        let object_key = single_header(&response.headers, "x-amz-meta-erpx-key")?;
        let content_type = single_header(&response.headers, "content-type")?;
        let content_length = single_header(&response.headers, "content-length")?;
        if !is_derivative_checksum(sha256)
            || object_key != base64url_no_pad(key.as_bytes())
            || content_type != DERIVATIVE_CONTENT_TYPE
        {
            return Err(unavailable());
        }
        let bytes: u64 = content_length.parse().map_err(|_| unavailable())?;
        Ok(Some(DerivativeByteStat {
            bytes,
            checksum_sha256: sha256.to_owned(),
        }))
    }

    async fn delete_object(&self, key: &str) -> Result<(), BusinessError> {
        let response = self
            .execute_signed("DELETE", self.object_url(key), Vec::new(), Vec::new())
            .await?;
        // S3 DELETE on a missing key succeeds, so a replayed cleanup is safe.
        if matches!(response.status, 200 | 204 | 404) {
            Ok(())
        } else {
            Err(unavailable())
        }
    }
}

impl DocumentDerivativeByteStore for MinioDerivativeByteStore {
    fn put<'a>(&'a self, key: &'a str, bytes: &'a [u8], checksum: &'a str) -> StoreFuture<'a, ()> {
        Box::pin(async move {
            validate_derivative_put(key, bytes.len(), checksum)?;
            self.scoped_key(key)?;
            if hex::encode(Sha256::digest(bytes)) != checksum {
                return Err(BusinessError::invalid(
                    "DERIVATIVE_CHECKSUM_MISMATCH",
                    "The derivative checksum does not match the page bytes.",
                ));
            }
            let bytes = bytes.to_vec();
            let checksum = checksum.to_owned();
            let extra_headers = vec![
                (
                    "content-type".to_owned(),
                    DERIVATIVE_CONTENT_TYPE.to_owned(),
                ),
                ("x-amz-meta-erpx-custom".to_owned(), "{}".to_owned()),
                ("x-amz-meta-erpx-http".to_owned(), "{}".to_owned()),
                (
                    "x-amz-meta-erpx-key".to_owned(),
                    base64url_no_pad(key.as_bytes()),
                ),
                ("x-amz-meta-erpx-sha256".to_owned(), checksum.clone()),
            ];
            let response = self
                .execute_signed("PUT", self.object_url(key), extra_headers, bytes.clone())
                .await?;
            if response.status != 200 {
                return Err(unavailable());
            }
            // Verify the staged object exactly as the application will:
            // any missing/mismatched/unverifiable object is deleted and the
            // put fails closed, never left behind as a silent orphan.
            match self.head_stat(key).await {
                Ok(Some(stat))
                    if stat.bytes == bytes.len() as u64 && stat.checksum_sha256 == checksum =>
                {
                    Ok(())
                }
                _ => {
                    let _ = self.delete_object(key).await;
                    Err(unavailable())
                }
            }
        })
    }

    fn delete<'a>(&'a self, key: &'a str) -> StoreFuture<'a, ()> {
        Box::pin(async move {
            self.scoped_key(key)?;
            self.delete_object(key).await
        })
    }

    fn stat<'a>(&'a self, key: &'a str) -> StoreFuture<'a, Option<DerivativeByteStat>> {
        Box::pin(async move {
            self.scoped_key(key)?;
            self.head_stat(key).await
        })
    }
}

fn path_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && segment
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
}

fn single_header<'a>(
    headers: &'a [(String, String)],
    name: &str,
) -> Result<&'a str, BusinessError> {
    let mut found: Option<&str> = None;
    for (header_name, value) in headers {
        if header_name.eq_ignore_ascii_case(name) {
            if found.is_some() {
                return Err(unavailable());
            }
            found = Some(value.as_str());
        }
    }
    found.ok_or_else(unavailable)
}

fn sign(key: &[u8], value: &[u8]) -> hmac::Tag {
    hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), value)
}

/// URL-safe base64 without padding, the `erpx-key` metadata encoding the TS
/// file store writes (`Buffer.toString('base64url')`).
fn base64url_no_pad(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut encoded = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let triple = (b0 << 16) | (b1 << 8) | b2;
        encoded.push(ALPHABET[(triple >> 18) as usize & 63] as char);
        encoded.push(ALPHABET[(triple >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            encoded.push(ALPHABET[(triple >> 6) as usize & 63] as char);
        }
        if chunk.len() > 2 {
            encoded.push(ALPHABET[triple as usize & 63] as char);
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg() -> Vec<u8> {
        vec![0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10]
    }

    fn checksum(bytes: &[u8]) -> String {
        hex::encode(Sha256::digest(bytes))
    }

    #[tokio::test]
    async fn put_stat_delete_roundtrip_and_replay_safe_delete() {
        let store = InMemoryDocumentDerivativeByteStore::new();
        let bytes = jpeg();
        let digest = checksum(&bytes);
        let key = "acme/document-pages/derivative-1";
        assert_eq!(store.stat(key).await.unwrap(), None);
        store.put(key, &bytes, &digest).await.unwrap();
        assert_eq!(
            store.stat(key).await.unwrap(),
            Some(DerivativeByteStat {
                bytes: bytes.len() as u64,
                checksum_sha256: digest,
            })
        );
        store.delete(key).await.unwrap();
        assert_eq!(store.stat(key).await.unwrap(), None);
        // Replay: deleting an already-deleted key succeeds.
        store.delete(key).await.unwrap();
        assert!(store.is_empty());
    }

    #[tokio::test]
    async fn put_rejects_mismatched_checksum_and_bad_keys() {
        let store = InMemoryDocumentDerivativeByteStore::new();
        let bytes = jpeg();
        let wrong = checksum(b"different bytes");
        let error = store
            .put("acme/document-pages/d1", &bytes, &wrong)
            .await
            .unwrap_err();
        assert_eq!(error.code, "DERIVATIVE_CHECKSUM_MISMATCH");
        assert_eq!(
            store
                .put("../escape", &bytes, &checksum(&bytes))
                .await
                .unwrap_err()
                .code,
            "DERIVATIVE_OBJECT_KEY_INVALID"
        );
        assert_eq!(
            store.delete("../escape").await.unwrap_err().code,
            "DERIVATIVE_OBJECT_KEY_INVALID"
        );
        assert_eq!(
            store.stat("../escape").await.unwrap_err().code,
            "DERIVATIVE_OBJECT_KEY_INVALID"
        );
        assert!(store.is_empty());
    }

    #[tokio::test]
    async fn unavailable_store_fails_closed_on_every_operation() {
        let store = UnavailableDocumentDerivativeByteStore;
        let bytes = jpeg();
        let digest = checksum(&bytes);
        for error in [
            store
                .put("acme/document-pages/d1", &bytes, &digest)
                .await
                .unwrap_err(),
            store.delete("acme/document-pages/d1").await.unwrap_err(),
            store.stat("acme/document-pages/d1").await.unwrap_err(),
        ] {
            assert_eq!(error.code, "DOCUMENT_DERIVATIVE_STORE_UNAVAILABLE");
            assert_eq!(error.kind, FailureKind::Unavailable);
        }
    }

    #[derive(Clone)]
    struct RecordedRequest {
        method: String,
        path: String,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    }

    impl RecordedRequest {
        fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|(header_name, _)| header_name == name)
                .map(|(_, value)| value.as_str())
        }
    }

    /// Scriptable in-memory S3: PUT stores the request metadata as the
    /// object HEAD later serves, HEAD/DELETE follow the stored state.
    #[derive(Clone)]
    struct FakeTransport {
        requests: Arc<Mutex<Vec<RecordedRequest>>>,
        objects: Arc<Mutex<HashMap<String, Vec<(String, String)>>>>,
        tamper_sha_on_put: bool,
        put_status: u16,
        delete_status: u16,
    }

    impl Default for FakeTransport {
        fn default() -> Self {
            Self {
                requests: Arc::new(Mutex::new(Vec::new())),
                objects: Arc::new(Mutex::new(HashMap::new())),
                tamper_sha_on_put: false,
                put_status: 200,
                delete_status: 204,
            }
        }
    }

    impl FakeTransport {
        fn recorded(&self) -> Vec<RecordedRequest> {
            self.requests.lock().unwrap().clone()
        }

        fn methods(&self) -> Vec<String> {
            self.recorded()
                .iter()
                .map(|request| request.method.clone())
                .collect()
        }

        fn tamper_stored_sha(&self) {
            for headers in self.objects.lock().unwrap().values_mut() {
                for (name, value) in headers.iter_mut() {
                    if name == "x-amz-meta-erpx-sha256" {
                        *value = "0".repeat(64);
                    }
                }
            }
        }
    }

    impl DerivativeTransport for FakeTransport {
        fn execute<'a>(
            &'a self,
            request: &'a DerivativeTransportRequest,
        ) -> Pin<
            Box<
                dyn Future<Output = Result<DerivativeTransportResponse, BusinessError>> + Send + 'a,
            >,
        > {
            let recorded = RecordedRequest {
                method: request.method.to_owned(),
                path: request.url.path().to_owned(),
                headers: request.headers.clone(),
                body: request.body.clone(),
            };
            self.requests.lock().unwrap().push(recorded);
            let response = match request.method {
                "PUT" => {
                    if self.put_status == 200 {
                        let mut stored = vec![
                            ("content-length".to_owned(), request.body.len().to_string()),
                            (
                                "content-type".to_owned(),
                                DERIVATIVE_CONTENT_TYPE.to_owned(),
                            ),
                        ];
                        for name in [
                            "x-amz-meta-erpx-custom",
                            "x-amz-meta-erpx-http",
                            "x-amz-meta-erpx-key",
                            "x-amz-meta-erpx-sha256",
                        ] {
                            let value = request
                                .headers
                                .iter()
                                .find(|(header_name, _)| header_name == name)
                                .map(|(_, value)| value.clone())
                                .unwrap_or_default();
                            let value =
                                if self.tamper_sha_on_put && name == "x-amz-meta-erpx-sha256" {
                                    "0".repeat(64)
                                } else {
                                    value
                                };
                            stored.push((name.to_owned(), value));
                        }
                        self.objects
                            .lock()
                            .unwrap()
                            .insert(request.url.path().to_owned(), stored);
                    }
                    DerivativeTransportResponse {
                        status: self.put_status,
                        headers: Vec::new(),
                        body: Vec::new(),
                    }
                }
                "HEAD" => match self.objects.lock().unwrap().get(request.url.path()) {
                    Some(headers) => DerivativeTransportResponse {
                        status: 200,
                        headers: headers.clone(),
                        body: Vec::new(),
                    },
                    None => DerivativeTransportResponse {
                        status: 404,
                        headers: Vec::new(),
                        body: Vec::new(),
                    },
                },
                "DELETE" => {
                    self.objects.lock().unwrap().remove(request.url.path());
                    DerivativeTransportResponse {
                        status: self.delete_status,
                        headers: Vec::new(),
                        body: Vec::new(),
                    }
                }
                _ => DerivativeTransportResponse {
                    status: 500,
                    headers: Vec::new(),
                    body: Vec::new(),
                },
            };
            Box::pin(async move { Ok(response) })
        }
    }

    fn durable_config() -> MinioDerivativeConfig {
        MinioDerivativeConfig {
            endpoint: Url::parse("http://127.0.0.1:9000/").unwrap(),
            bucket: "erpx-files".to_owned(),
            access: "access-key".to_owned(),
            secret: "secret".to_owned(),
            region: "us-east-1".to_owned(),
        }
    }

    fn durable_store(fake: FakeTransport) -> MinioDerivativeByteStore {
        MinioDerivativeByteStore::with_transport(
            durable_config(),
            "dev",
            &HoldingId::new("acme").unwrap(),
            Arc::new(fake),
        )
        .unwrap()
    }

    #[test]
    fn base64url_no_pad_matches_known_vectors() {
        assert_eq!(base64url_no_pad(b""), "");
        assert_eq!(base64url_no_pad(b"f"), "Zg");
        assert_eq!(base64url_no_pad(b"fo"), "Zm8");
        assert_eq!(base64url_no_pad(b"foo"), "Zm9v");
        assert_eq!(base64url_no_pad(&[0xfb, 0xff]), "-_8");
        assert_eq!(
            base64url_no_pad(b"acme/document-pages/derivative-1"),
            "YWNtZS9kb2N1bWVudC1wYWdlcy9kZXJpdmF0aXZlLTE"
        );
    }

    #[tokio::test]
    async fn durable_put_sends_jpeg_and_sha256_metadata_then_verifies_head() {
        let fake = FakeTransport::default();
        let store = durable_store(fake.clone());
        let bytes = jpeg();
        let digest = checksum(&bytes);
        let key = "acme/document-pages/derivative-1";
        store.put(key, &bytes, &digest).await.unwrap();
        let recorded = fake.recorded();
        assert_eq!(fake.methods(), ["PUT", "HEAD"]);
        let put = &recorded[0];
        assert_eq!(
            put.path,
            format!(
                "/erpx-files/environments/dev/holdings/acme/{}",
                hex::encode(Sha256::digest(key.as_bytes()))
            )
        );
        assert_eq!(put.header("content-type"), Some("image/jpeg"));
        assert_eq!(put.header("x-amz-meta-erpx-sha256"), Some(digest.as_str()));
        assert_eq!(
            put.header("x-amz-meta-erpx-key"),
            Some("YWNtZS9kb2N1bWVudC1wYWdlcy9kZXJpdmF0aXZlLTE")
        );
        assert_eq!(put.header(AWS_PAYLOAD_SHA), Some(digest.as_str()));
        let authorization = put.header("authorization").unwrap();
        assert!(
            authorization.starts_with("AWS4-HMAC-SHA256 Credential=access-key/"),
            "{authorization}"
        );
        assert!(
            authorization.contains(
                "SignedHeaders=content-type;host;x-amz-content-sha256;x-amz-date;\
                 x-amz-meta-erpx-custom;x-amz-meta-erpx-http;x-amz-meta-erpx-key;\
                 x-amz-meta-erpx-sha256"
            ),
            "{authorization}"
        );
        assert_eq!(put.body, bytes);
        assert_eq!(
            recorded[1].header(AWS_PAYLOAD_SHA),
            Some("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
        );
    }

    #[tokio::test]
    async fn durable_stat_roundtrip_and_missing_key_is_none() {
        let fake = FakeTransport::default();
        let store = durable_store(fake);
        let bytes = jpeg();
        let digest = checksum(&bytes);
        let key = "acme/document-pages/derivative-1";
        assert_eq!(store.stat(key).await.unwrap(), None);
        store.put(key, &bytes, &digest).await.unwrap();
        assert_eq!(
            store.stat(key).await.unwrap(),
            Some(DerivativeByteStat {
                bytes: bytes.len() as u64,
                checksum_sha256: digest,
            })
        );
        assert_eq!(store.stat("acme/document-pages/other").await.unwrap(), None);
    }

    #[tokio::test]
    async fn durable_put_head_sha_mismatch_deletes_staged_object_and_fails_closed() {
        let fake = FakeTransport {
            tamper_sha_on_put: true,
            ..FakeTransport::default()
        };
        let store = durable_store(fake.clone());
        let bytes = jpeg();
        let digest = checksum(&bytes);
        let key = "acme/document-pages/derivative-1";
        let error = store.put(key, &bytes, &digest).await.unwrap_err();
        assert_eq!(error.code, "DOCUMENT_DERIVATIVE_STORE_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(fake.methods(), ["PUT", "HEAD", "DELETE"]);
        assert!(fake.objects.lock().unwrap().is_empty());
        assert_eq!(store.stat(key).await.unwrap(), None);
    }

    #[tokio::test]
    async fn durable_stat_reports_tampered_sha_so_caller_cleans_up() {
        // `stat` reports what is actually stored; the application compares
        // it with `stat_matches` and deletes + fails closed on mismatch.
        // This proves the store half of that cleanup chain.
        let fake = FakeTransport::default();
        let store = durable_store(fake.clone());
        let bytes = jpeg();
        let digest = checksum(&bytes);
        let key = "acme/document-pages/derivative-1";
        store.put(key, &bytes, &digest).await.unwrap();
        fake.tamper_stored_sha();
        let stat = store.stat(key).await.unwrap().unwrap();
        assert_eq!(stat.bytes, bytes.len() as u64);
        assert!(!crate::domain::document_derivative::stat_matches(
            &stat,
            bytes.len(),
            &digest,
        ));
        store.delete(key).await.unwrap();
        assert_eq!(store.stat(key).await.unwrap(), None);
    }

    #[tokio::test]
    async fn durable_delete_is_idempotent_and_delete_failure_fails_closed() {
        let fake = FakeTransport::default();
        let store = durable_store(fake);
        let bytes = jpeg();
        let digest = checksum(&bytes);
        let key = "acme/document-pages/derivative-1";
        store.put(key, &bytes, &digest).await.unwrap();
        store.delete(key).await.unwrap();
        // Replay: deleting an already-deleted (or never-written) key succeeds.
        store.delete(key).await.unwrap();
        store
            .delete("acme/document-pages/never-written")
            .await
            .unwrap();

        let failing = durable_store(FakeTransport {
            delete_status: 500,
            ..FakeTransport::default()
        });
        failing.put(key, &bytes, &digest).await.unwrap();
        let error = failing.delete(key).await.unwrap_err();
        assert_eq!(error.code, "DOCUMENT_DERIVATIVE_STORE_UNAVAILABLE");
    }

    #[test]
    fn durable_unconfigured_config_fails_closed() {
        let holding = HoldingId::new("acme").unwrap();
        let mut incomplete = durable_config();
        incomplete.secret.clear();
        let error = MinioDerivativeByteStore::for_holding(incomplete, "dev", &holding)
            .err()
            .unwrap();
        assert_eq!(error.code, "DOCUMENT_DERIVATIVE_STORE_UNAVAILABLE");
        let mut incomplete = durable_config();
        incomplete.bucket = "bad bucket".to_owned();
        assert!(MinioDerivativeByteStore::for_holding(incomplete, "dev", &holding).is_err());
        let mut incomplete = durable_config();
        incomplete.access.clear();
        assert!(MinioDerivativeByteStore::for_holding(incomplete, "dev", &holding).is_err());
    }

    #[tokio::test]
    async fn durable_put_rejects_checksum_mismatch_and_foreign_keys_without_network() {
        let fake = FakeTransport::default();
        let store = durable_store(fake.clone());
        let bytes = jpeg();
        let error = store
            .put(
                "acme/document-pages/d1",
                &bytes,
                &checksum(b"different bytes"),
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "DERIVATIVE_CHECKSUM_MISMATCH");
        let digest = checksum(&bytes);
        for error in [
            store
                .put("other/document-pages/d1", &bytes, &digest)
                .await
                .unwrap_err(),
            store.delete("other/document-pages/d1").await.unwrap_err(),
            store.stat("other/document-pages/d1").await.unwrap_err(),
            store.stat("../escape").await.unwrap_err(),
        ] {
            assert_eq!(error.code, "DERIVATIVE_OBJECT_KEY_INVALID");
        }
        assert!(fake.recorded().is_empty());
    }

    /// Full put → stat (the store's read-back) → delete → stat roundtrip
    /// over the IN-PROCESS FAKE S3 transport. Only the HTTP wire is faked:
    /// signing, `{prefix}/{sha256(key)}` addressing, `erpx-*` metadata,
    /// post-put HEAD verification and replay-safe delete are the exact
    /// production code path. A real endpoint is covered by
    /// `real_minio_endpoint_roundtrip_or_self_skip_when_unconfigured`.
    #[tokio::test]
    async fn fake_s3_transport_full_put_stat_delete_roundtrip() {
        let fake = FakeTransport::default();
        let store = durable_store(fake.clone());
        let bytes = jpeg();
        let digest = checksum(&bytes);
        let key = "acme/document-pages/derivative-1";
        assert_eq!(store.stat(key).await.unwrap(), None);
        store.put(key, &bytes, &digest).await.unwrap();
        assert_eq!(
            store.stat(key).await.unwrap(),
            Some(DerivativeByteStat {
                bytes: bytes.len() as u64,
                checksum_sha256: digest.clone(),
            })
        );
        store.delete(key).await.unwrap();
        assert_eq!(store.stat(key).await.unwrap(), None);
        // Replay: deleting an already-deleted key succeeds (S3 semantics).
        store.delete(key).await.unwrap();
        assert_eq!(
            fake.methods(),
            ["HEAD", "PUT", "HEAD", "HEAD", "DELETE", "HEAD", "DELETE"]
        );
        assert!(fake.objects.lock().unwrap().is_empty());
    }

    /// Real MinIO/S3 roundtrip (put → stat → cross-store delete → stat)
    /// against the endpoint named by `ERPX_MINIO_ENDPOINT`,
    /// `ERPX_MINIO_BUCKET`, `ERPX_MINIO_ACCESS_KEY`, `ERPX_MINIO_SECRET_KEY`
    /// (optional `ERPX_MINIO_REGION`, `ERPX_MINIO_ENVIRONMENT`). When any
    /// required setting is absent the test self-skips cleanly, matching the
    /// admin-guard pattern: no network, no panic, explicit skip reason.
    /// The object is deleted on every path through the destruction store,
    /// which shares the derivative store's bucket/prefix/sha256 addressing.
    #[tokio::test]
    async fn real_minio_endpoint_roundtrip_or_self_skip_when_unconfigured() {
        let configured = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
        let (endpoint, bucket, access, secret) = match (
            configured("ERPX_MINIO_ENDPOINT"),
            configured("ERPX_MINIO_BUCKET"),
            configured("ERPX_MINIO_ACCESS_KEY"),
            configured("ERPX_MINIO_SECRET_KEY"),
        ) {
            (Some(endpoint), Some(bucket), Some(access), Some(secret)) => {
                (endpoint, bucket, access, secret)
            }
            _ => {
                eprintln!(
                    "SKIP real_minio_endpoint_roundtrip: ERPX_MINIO_ENDPOINT/ERPX_MINIO_BUCKET/ERPX_MINIO_ACCESS_KEY/ERPX_MINIO_SECRET_KEY not set (no local MinIO/S3 endpoint in this environment)"
                );
                return;
            }
        };
        let region = configured("ERPX_MINIO_REGION").unwrap_or_else(|| "us-east-1".to_owned());
        let environment = configured("ERPX_MINIO_ENVIRONMENT").unwrap_or_else(|| "dev".to_owned());
        let holding = HoldingId::new("acme").unwrap();
        let endpoint_url = Url::parse(&endpoint).unwrap();
        let store = MinioDerivativeByteStore::for_holding(
            MinioDerivativeConfig {
                endpoint: endpoint_url.clone(),
                bucket: bucket.clone(),
                access: access.clone(),
                secret: secret.clone(),
                region: region.clone(),
            },
            &environment,
            &holding,
        )
        .unwrap();
        let key = format!(
            "acme/document-pages/roundtrip-{}",
            uuid::Uuid::new_v4().simple()
        );
        let bytes = jpeg();
        let digest = checksum(&bytes);
        store.delete(&key).await.unwrap();
        assert_eq!(store.stat(&key).await.unwrap(), None);
        store.put(&key, &bytes, &digest).await.unwrap();
        assert_eq!(
            store.stat(&key).await.unwrap(),
            Some(DerivativeByteStat {
                bytes: bytes.len() as u64,
                checksum_sha256: digest,
            })
        );
        let destruction =
            crate::adapters::minio_destruction_store::MinioDestructionStore::for_holding(
                crate::adapters::minio_destruction_store::MinioDestructionConfig {
                    endpoint: endpoint_url,
                    bucket,
                    access,
                    secret,
                    region,
                },
                &environment,
                &holding,
                None,
            )
            .unwrap();
        destruction
            .destroy_preserved(std::slice::from_ref(&key))
            .await
            .unwrap();
        assert_eq!(store.stat(&key).await.unwrap(), None);
    }
}
