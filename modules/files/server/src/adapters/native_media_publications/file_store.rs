//! Durable `PublicationFileStore` binding over MinIO/S3, mirroring the TS
//! `MinioFileStore` (`platform/runtime/server/src/adapters/runtime/minio.ts`)
//! exactly as the publication create flow uses it (`service.ts:754-759`):
//! physical object `{prefix}/{sha256(key)}` under
//! `environments/{environment}/holdings/{holding_id}`, manifest user
//! metadata `erpx-key` (base64url of the logical key), `erpx-sha256`,
//! `erpx-http` (JSON `{contentType,cacheControl}`) and `erpx-custom`.
//! `get` HEADs, verifies the manifest, then GETs with the ETag `If-Match`
//! precondition and re-verifies size and SHA-256. `put_once` is the TS
//! `onlyIf.etagDoesNotMatch:"*"` put (HEAD pre-check plus `If-None-Match:*`,
//! 412 on race) with the trait contract: identical bytes replay as success,
//! different bytes are a conflict. Signing and client construction mirror
//! `MinioDerivativeByteStore` in this crate.
//!
//! Composition (lead, `media_r3::mount_publications`): build one store per
//! Holding with [`MinioPublicationFileStore::from_env`] and register every
//! Holding once through `media_publications_router_bundle`. Merging one
//! per-Holding `media_publications_router` copy per Holding panics in Axum
//! (identical method+path registrations), and the shared
//! `media_publications_router_for_holdings` files port must never serve two
//! Holding prefixes from one store.

use std::{future::Future, pin::Pin, sync::Arc, time::Duration};

use erpx_platform_shared_server::public::{BusinessError, FailureKind, HoldingId};
use reqwest::{Client, Method, header::HeaderValue};
use ring::hmac;
use sha2::{Digest, Sha256};
use time::{OffsetDateTime, macros::format_description};
use url::Url;

use super::application::{PublicationFileStore, PublicationFuture, PublicationObject};
use crate::domain::canonical_original::ORIGINAL_LIMIT;

const AWS_DATE: &str = "x-amz-date";
const AWS_PAYLOAD_SHA: &str = "x-amz-content-sha256";
const PUBLISHED_CONTENT_TYPE: &str = "image/jpeg";
const PUBLISHED_CONTENT_TYPE_WEBP: &str = "image/webp";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MEDIA_PUBLICATIONS_UNAVAILABLE",
        "The native media publication service is unavailable.",
    )
}

fn conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PUBLICATION_OBJECT_CONFLICT",
        "Published media already exists with different content.",
    )
}

fn checksum_mismatch() -> BusinessError {
    BusinessError::invalid(
        "PUBLICATION_CHECKSUM_MISMATCH",
        "The published media checksum does not match its bytes.",
    )
}

fn publishable_media_type(value: &str) -> bool {
    matches!(value, PUBLISHED_CONTENT_TYPE | PUBLISHED_CONTENT_TYPE_WEBP)
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Injected MinIO/S3 configuration. Same fields `MinioDerivativeConfig`
/// and `MinioProfileMediaConfig` carry; `from_env` reads the
/// `ERPX_MINIO_*` settings below.
pub struct MinioPublicationConfig {
    pub endpoint: Url,
    pub bucket: String,
    pub access: String,
    pub secret: String,
    pub region: String,
}

/// One signed object-store request handed to the transport. Header names
/// are lowercase; `authorization` is already SigV4-signed by the store.
struct PublicationTransportRequest {
    method: &'static str,
    url: Url,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

/// One object-store response. Header names are lowercase.
struct PublicationTransportResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

trait PublicationTransport: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: &'a PublicationTransportRequest,
    ) -> Pin<
        Box<dyn Future<Output = Result<PublicationTransportResponse, BusinessError>> + Send + 'a>,
    >;
}

struct ReqwestPublicationTransport {
    client: Client,
}

impl PublicationTransport for ReqwestPublicationTransport {
    fn execute<'a>(
        &'a self,
        request: &'a PublicationTransportRequest,
    ) -> Pin<
        Box<dyn Future<Output = Result<PublicationTransportResponse, BusinessError>> + Send + 'a>,
    > {
        Box::pin(async move {
            let method = match request.method {
                "PUT" => Method::PUT,
                "HEAD" => Method::HEAD,
                "GET" => Method::GET,
                _ => return Err(unavailable()),
            };
            let mut builder = self.client.request(method, request.url.clone());
            for (name, value) in &request.headers {
                let mut header_value = HeaderValue::from_str(value).map_err(|_| unavailable())?;
                if name.eq_ignore_ascii_case("authorization") {
                    header_value.set_sensitive(true);
                }
                builder = builder.header(name.as_str(), header_value);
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
            Ok(PublicationTransportResponse {
                status,
                headers,
                body,
            })
        })
    }
}

/// Per-Holding MinIO store for publication preview reads and the immutable
/// published-object write. One instance serves exactly one Holding prefix;
/// register it through the bundle router (one route for every Holding).
pub struct MinioPublicationFileStore {
    transport: Arc<dyn PublicationTransport>,
    endpoint: Url,
    host: String,
    bucket: String,
    prefix: String,
    holding_id: String,
    access: String,
    signing_secret: hmac::Key,
    region: String,
}

struct HeadFact {
    etag: String,
    sha256: String,
    size: u64,
    media_type: String,
}

impl MinioPublicationFileStore {
    /// Fails closed (`MEDIA_PUBLICATIONS_UNAVAILABLE`) when any part of the
    /// injected configuration is missing or malformed.
    pub fn for_holding(
        config: MinioPublicationConfig,
        environment: &str,
        holding_id: &HoldingId,
    ) -> Result<Self, BusinessError> {
        Self::build(config, environment, holding_id, None)
    }

    /// Builds the store from the same environment names the destruction
    /// store, the profile-media store and the TS runtime use:
    /// `ERPX_MINIO_ENDPOINT`, `ERPX_MINIO_BUCKET`, `ERPX_MINIO_ACCESS_KEY`,
    /// `ERPX_MINIO_SECRET_KEY` and optional `ERPX_MINIO_REGION`
    /// (default `us-east-1`). Fails closed when any required setting is
    /// absent, so composition can leave the slice unmounted.
    pub fn from_env(environment: &str, holding_id: &HoldingId) -> Result<Self, BusinessError> {
        let configured = |name| std::env::var(name).ok().filter(|value| !value.is_empty());
        Self::for_holding(
            MinioPublicationConfig {
                endpoint: Url::parse(&configured("ERPX_MINIO_ENDPOINT").ok_or_else(unavailable)?)
                    .map_err(|_| unavailable())?,
                bucket: configured("ERPX_MINIO_BUCKET").ok_or_else(unavailable)?,
                access: configured("ERPX_MINIO_ACCESS_KEY").ok_or_else(unavailable)?,
                secret: configured("ERPX_MINIO_SECRET_KEY").ok_or_else(unavailable)?,
                region: configured("ERPX_MINIO_REGION").unwrap_or_else(|| "us-east-1".to_owned()),
            },
            environment,
            holding_id,
        )
    }

    #[cfg(test)]
    fn with_transport(
        config: MinioPublicationConfig,
        environment: &str,
        holding_id: &HoldingId,
        transport: Arc<dyn PublicationTransport>,
    ) -> Result<Self, BusinessError> {
        Self::build(config, environment, holding_id, Some(transport))
    }

    fn build(
        config: MinioPublicationConfig,
        environment: &str,
        holding_id: &HoldingId,
        transport: Option<Arc<dyn PublicationTransport>>,
    ) -> Result<Self, BusinessError> {
        let MinioPublicationConfig {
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
                Arc::new(ReqwestPublicationTransport { client })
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

    /// This per-Holding store only ever touches its own Holding's logical
    /// keys (`{holdingId}/quarantine/...`, `{holdingId}/published/...`).
    fn scoped_key(&self, key: &str) -> Result<(), BusinessError> {
        if valid_key(key) && key.starts_with(&format!("{}/", self.holding_id)) {
            Ok(())
        } else {
            Err(unavailable())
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
    ) -> Result<PublicationTransportResponse, BusinessError> {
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
        let request = PublicationTransportRequest {
            method,
            url,
            headers,
            body,
        };
        self.transport.execute(&request).await
    }

    /// Strict HEAD, mirroring TS `metadata()` (`minio.ts:52`): `404` is
    /// `None`; anything else that is not a well-formed publication object
    /// (exact `erpx-key`, 64-hex `erpx-sha256`, publishable `contentType`
    /// in `erpx-http`, parseable bounded length) fails closed.
    async fn head_fact(&self, key: &str) -> Result<Option<HeadFact>, BusinessError> {
        let response = self
            .execute_signed("HEAD", self.object_url(key), Vec::new(), Vec::new())
            .await?;
        if response.status == 404 {
            return Ok(None);
        }
        if response.status != 200 {
            return Err(unavailable());
        }
        let etag = single_header(&response.headers, "etag")?.to_owned();
        let sha256 = single_header(&response.headers, "x-amz-meta-erpx-sha256")?.to_owned();
        let object_key = single_header(&response.headers, "x-amz-meta-erpx-key")?;
        let http_meta = single_header(&response.headers, "x-amz-meta-erpx-http")?;
        let content_length = single_header(&response.headers, "content-length")?;
        if !etag.starts_with('"') || !etag.ends_with('"') || etag.len() < 3 || !is_sha256(&sha256) {
            return Err(unavailable());
        }
        if object_key != base64url_no_pad(key.as_bytes()) {
            return Err(unavailable());
        }
        let parsed: serde_json::Value =
            serde_json::from_str(http_meta).map_err(|_| unavailable())?;
        let media_type = parsed
            .get("contentType")
            .and_then(serde_json::Value::as_str)
            .filter(|value| publishable_media_type(value))
            .ok_or_else(unavailable)?;
        let size: u64 = content_length.parse().map_err(|_| unavailable())?;
        if size > ORIGINAL_LIMIT as u64 {
            return Err(unavailable());
        }
        Ok(Some(HeadFact {
            etag,
            sha256,
            size,
            media_type: media_type.to_owned(),
        }))
    }

    /// HEAD-verified read: GET carries the HEAD ETag as `If-Match` (TS
    /// `GetObjectCommand.IfMatch`, `minio.ts:75`); size and SHA-256 are
    /// re-verified against the manifest before bytes are vouched for.
    async fn read_object(
        &self,
        key: &str,
        fact: &HeadFact,
    ) -> Result<PublicationObject, BusinessError> {
        let response = self
            .execute_signed(
                "GET",
                self.object_url(key),
                vec![("if-match".to_owned(), fact.etag.clone())],
                Vec::new(),
            )
            .await?;
        if response.status != 200 {
            return Err(unavailable());
        }
        let etag = single_header(&response.headers, "etag")?;
        if etag != fact.etag
            || response.body.len() as u64 != fact.size
            || response.body.is_empty()
            || hex::encode(Sha256::digest(&response.body)) != fact.sha256
        {
            return Err(unavailable());
        }
        Ok(PublicationObject {
            bytes: response.body,
            media_type: fact.media_type.clone(),
            // TS `httpEtag` is the quoted manifest digest (`minio.ts:57`),
            // already verified above to equal SHA-256 of the returned bytes.
            etag: format!("\"{}\"", fact.sha256),
        })
    }

    async fn existing_matches(
        &self,
        key: &str,
        fact: &HeadFact,
        bytes: &[u8],
        media_type: &str,
    ) -> Result<bool, BusinessError> {
        if fact.sha256 != hex::encode(Sha256::digest(bytes)) || fact.size != bytes.len() as u64 {
            return Ok(false);
        }
        let existing = self.read_object(key, fact).await?;
        Ok(existing.bytes == bytes && existing.media_type == media_type)
    }
}

impl PublicationFileStore for MinioPublicationFileStore {
    fn get<'a>(&'a self, key: &str) -> PublicationFuture<'a, Option<PublicationObject>> {
        let key = key.to_owned();
        Box::pin(async move {
            self.scoped_key(&key)?;
            match self.head_fact(&key).await? {
                None => Ok(None),
                Some(fact) => Ok(Some(self.read_object(&key, &fact).await?)),
            }
        })
    }

    fn put_once<'a>(
        &'a self,
        key: &str,
        bytes: &[u8],
        media_type: &str,
        checksum: &str,
    ) -> PublicationFuture<'a, ()> {
        let key = key.to_owned();
        let bytes = bytes.to_vec();
        let media_type = media_type.to_owned();
        let checksum = checksum.to_owned();
        Box::pin(async move {
            self.scoped_key(&key)?;
            if !publishable_media_type(&media_type)
                || bytes.is_empty()
                || bytes.len() > ORIGINAL_LIMIT
            {
                return Err(unavailable());
            }
            if !is_sha256(&checksum) || hex::encode(Sha256::digest(&bytes)) != checksum {
                return Err(checksum_mismatch());
            }
            // TS `put` short-circuits on an existing head (`minio.ts:94`);
            // the trait contract turns that into a byte-exact replay check.
            if let Some(fact) = self.head_fact(&key).await? {
                return if self
                    .existing_matches(&key, &fact, &bytes, &media_type)
                    .await?
                {
                    Ok(())
                } else {
                    Err(conflict())
                };
            }
            let http_meta = serde_json::json!({
                "contentType": media_type,
                "cacheControl": "no-store",
            })
            .to_string();
            let custom_meta = serde_json::json!({
                "sha256": checksum,
                "sanitized": "true",
            })
            .to_string();
            let extra_headers = vec![
                ("cache-control".to_owned(), "no-store".to_owned()),
                ("content-type".to_owned(), media_type.clone()),
                ("if-none-match".to_owned(), "*".to_owned()),
                ("x-amz-meta-erpx-custom".to_owned(), custom_meta),
                ("x-amz-meta-erpx-http".to_owned(), http_meta),
                (
                    "x-amz-meta-erpx-key".to_owned(),
                    base64url_no_pad(key.as_bytes()),
                ),
                ("x-amz-meta-erpx-sha256".to_owned(), checksum.clone()),
            ];
            let response = self
                .execute_signed("PUT", self.object_url(&key), extra_headers, bytes.clone())
                .await?;
            match response.status {
                200 => {
                    let fact = self.head_fact(&key).await?.ok_or_else(unavailable)?;
                    if fact.sha256 == checksum
                        && fact.size == bytes.len() as u64
                        && fact.media_type == media_type
                    {
                        Ok(())
                    } else {
                        Err(unavailable())
                    }
                }
                412 => match self.head_fact(&key).await? {
                    Some(fact)
                        if self
                            .existing_matches(&key, &fact, &bytes, &media_type)
                            .await? =>
                    {
                        Ok(())
                    }
                    Some(_) => Err(conflict()),
                    None => Err(unavailable()),
                },
                _ => Err(unavailable()),
            }
        })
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

/// URL-safe base64 without padding, the `erpx-key` metadata encoding the
/// TS file store writes (`Buffer.toString('base64url')`).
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
    use std::{collections::VecDeque, sync::Mutex};

    const KEY: &str = "holding-1/published/media-publication-abc/r1";
    const PREVIEW_KEY: &str = "holding-1/quarantine/upload-1/preview-abc.webp";

    fn config() -> MinioPublicationConfig {
        MinioPublicationConfig {
            endpoint: Url::parse("http://127.0.0.1:9000/").unwrap(),
            bucket: "erpx-files".to_owned(),
            access: "access".to_owned(),
            secret: "secret".to_owned(),
            region: "us-east-1".to_owned(),
        }
    }

    fn holding() -> HoldingId {
        HoldingId::new("holding-1").unwrap()
    }

    fn sha(bytes: &[u8]) -> String {
        hex::encode(Sha256::digest(bytes))
    }

    fn webp() -> Vec<u8> {
        vec![0xff, 0xd8, 0xff, 0xe0, 1, 2, 3, 4]
    }

    struct Recorded {
        method: &'static str,
        path: String,
        headers: Vec<(String, String)>,
    }

    struct FakeTransport {
        responses: Mutex<VecDeque<PublicationTransportResponse>>,
        recorded: Mutex<Vec<Recorded>>,
    }

    impl FakeTransport {
        fn new(responses: Vec<PublicationTransportResponse>) -> Arc<Self> {
            Arc::new(Self {
                responses: Mutex::new(responses.into()),
                recorded: Mutex::new(Vec::new()),
            })
        }

        fn methods(&self) -> Vec<&'static str> {
            self.recorded
                .lock()
                .unwrap()
                .iter()
                .map(|request| request.method)
                .collect()
        }

        fn header(&self, index: usize, name: &str) -> Option<String> {
            self.recorded.lock().unwrap()[index]
                .headers
                .iter()
                .find(|(header_name, _)| header_name == name)
                .map(|(_, value)| value.clone())
        }
    }

    impl PublicationTransport for FakeTransport {
        fn execute<'a>(
            &'a self,
            request: &'a PublicationTransportRequest,
        ) -> Pin<
            Box<
                dyn Future<Output = Result<PublicationTransportResponse, BusinessError>>
                    + Send
                    + 'a,
            >,
        > {
            Box::pin(async move {
                self.recorded.lock().unwrap().push(Recorded {
                    method: request.method,
                    path: request.url.path().to_owned(),
                    headers: request.headers.clone(),
                });
                self.responses
                    .lock()
                    .unwrap()
                    .pop_front()
                    .ok_or_else(unavailable)
            })
        }
    }

    fn response(
        status: u16,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    ) -> PublicationTransportResponse {
        PublicationTransportResponse {
            status,
            headers,
            body,
        }
    }

    fn head_ok(key: &str, bytes: &[u8], media_type: &str) -> PublicationTransportResponse {
        let digest = sha(bytes);
        response(
            200,
            vec![
                ("etag".to_owned(), format!("\"{digest}\"")),
                ("content-length".to_owned(), bytes.len().to_string()),
                (
                    "x-amz-meta-erpx-key".to_owned(),
                    base64url_no_pad(key.as_bytes()),
                ),
                ("x-amz-meta-erpx-sha256".to_owned(), digest),
                (
                    "x-amz-meta-erpx-http".to_owned(),
                    serde_json::json!({"contentType": media_type, "cacheControl": "no-store"})
                        .to_string(),
                ),
            ],
            Vec::new(),
        )
    }

    fn get_ok(bytes: &[u8]) -> PublicationTransportResponse {
        response(
            200,
            vec![("etag".to_owned(), format!("\"{}\"", sha(bytes)))],
            bytes.to_vec(),
        )
    }

    fn store(fake: Arc<FakeTransport>) -> MinioPublicationFileStore {
        MinioPublicationFileStore::with_transport(config(), "dev", &holding(), fake).unwrap()
    }

    #[test]
    fn for_holding_rejects_incomplete_config() {
        let mut incomplete = config();
        incomplete.secret.clear();
        assert!(MinioPublicationFileStore::for_holding(incomplete, "dev", &holding()).is_err());
        let mut incomplete = config();
        incomplete.bucket = "bad bucket".to_owned();
        assert!(MinioPublicationFileStore::for_holding(incomplete, "dev", &holding()).is_err());
        assert!(MinioPublicationFileStore::for_holding(config(), "dev", &holding()).is_ok());
    }

    #[tokio::test]
    async fn get_rejects_unscoped_keys_without_network() {
        let fake = FakeTransport::new(vec![]);
        let store = store(fake.clone());
        for key in [
            "",
            "holding-1/../escape.webp",
            "other-holding/published/x/r1",
        ] {
            assert_eq!(
                store.get(key).await.unwrap_err().code,
                "MEDIA_PUBLICATIONS_UNAVAILABLE"
            );
        }
        assert!(fake.recorded.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn get_missing_object_is_none() {
        let fake = FakeTransport::new(vec![response(404, vec![], vec![])]);
        let store = store(fake);
        assert_eq!(store.get(PREVIEW_KEY).await.unwrap(), None);
    }

    #[tokio::test]
    async fn get_verifies_manifest_etag_and_checksum() {
        let bytes = webp();
        let fake = FakeTransport::new(vec![
            head_ok(PREVIEW_KEY, &bytes, "image/webp"),
            get_ok(&bytes),
        ]);
        let store = store(fake.clone());
        let object = store
            .get(PREVIEW_KEY)
            .await
            .unwrap()
            .expect("verified object");
        assert_eq!(object.bytes, bytes);
        assert_eq!(object.media_type, "image/webp");
        assert_eq!(fake.methods(), ["HEAD", "GET"]);
        assert_eq!(
            fake.header(1, "if-match").as_deref(),
            Some(format!("\"{}\"", sha(&bytes)).as_str())
        );
        let expected_path = format!(
            "/erpx-files/environments/dev/holdings/holding-1/{}",
            sha(PREVIEW_KEY.as_bytes())
        );
        assert_eq!(fake.recorded.lock().unwrap()[0].path, expected_path);
    }

    #[tokio::test]
    async fn get_rejects_bad_manifest_and_body_checksum() {
        let bytes = webp();
        let mut bad_head = head_ok(PREVIEW_KEY, &bytes, "image/webp");
        bad_head.headers[2].1 = "d3Jvbmc".to_owned();
        let fake = FakeTransport::new(vec![bad_head]);
        let bad_store = store(fake);
        assert_eq!(
            bad_store.get(PREVIEW_KEY).await.unwrap_err().code,
            "MEDIA_PUBLICATIONS_UNAVAILABLE"
        );

        let fake = FakeTransport::new(vec![
            head_ok(PREVIEW_KEY, &bytes, "image/webp"),
            get_ok(b"tampered-bytes"),
        ]);
        let tampered_store = store(fake);
        assert_eq!(
            tampered_store.get(PREVIEW_KEY).await.unwrap_err().code,
            "MEDIA_PUBLICATIONS_UNAVAILABLE"
        );
    }

    #[tokio::test]
    async fn put_once_rejects_checksum_mismatch_without_network() {
        let fake = FakeTransport::new(vec![]);
        let store = store(fake.clone());
        let error = store
            .put_once(KEY, &webp(), "image/webp", &sha(b"other"))
            .await
            .unwrap_err();
        assert_eq!(error.code, "PUBLICATION_CHECKSUM_MISMATCH");
        assert!(fake.recorded.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn put_once_writes_with_if_none_match_and_ts_metadata() {
        let bytes = webp();
        let fake = FakeTransport::new(vec![
            response(404, vec![], vec![]),
            response(200, vec![], vec![]),
            head_ok(KEY, &bytes, "image/webp"),
        ]);
        let store = store(fake.clone());
        store
            .put_once(KEY, &bytes, "image/webp", &sha(&bytes))
            .await
            .unwrap();
        assert_eq!(fake.methods(), ["HEAD", "PUT", "HEAD"]);
        assert_eq!(fake.header(1, "if-none-match").as_deref(), Some("*"));
        assert_eq!(
            fake.header(1, "content-type").as_deref(),
            Some("image/webp")
        );
        assert_eq!(fake.header(1, "cache-control").as_deref(), Some("no-store"));
        assert_eq!(
            fake.header(1, "x-amz-meta-erpx-key").as_deref(),
            Some(base64url_no_pad(KEY.as_bytes()).as_str())
        );
        assert_eq!(
            fake.header(1, "x-amz-meta-erpx-sha256").as_deref(),
            Some(sha(&bytes).as_str())
        );
        let http_meta: serde_json::Value =
            serde_json::from_str(&fake.header(1, "x-amz-meta-erpx-http").unwrap()).unwrap();
        assert_eq!(http_meta["contentType"], "image/webp");
        assert_eq!(http_meta["cacheControl"], "no-store");
        let custom_meta: serde_json::Value =
            serde_json::from_str(&fake.header(1, "x-amz-meta-erpx-custom").unwrap()).unwrap();
        assert_eq!(custom_meta["sha256"], sha(&bytes));
        assert_eq!(custom_meta["sanitized"], "true");
        let signed = fake.header(1, "authorization").unwrap();
        assert!(signed.contains("SignedHeaders="));
        assert!(signed.contains("if-none-match"));
    }

    #[tokio::test]
    async fn put_once_replays_identical_bytes_without_putting() {
        let bytes = webp();
        let fake = FakeTransport::new(vec![head_ok(KEY, &bytes, "image/webp"), get_ok(&bytes)]);
        let store = store(fake.clone());
        store
            .put_once(KEY, &bytes, "image/webp", &sha(&bytes))
            .await
            .unwrap();
        assert_eq!(fake.methods(), ["HEAD", "GET"]);
    }

    #[tokio::test]
    async fn put_once_conflicts_on_different_existing_bytes() {
        let bytes = webp();
        let other = b"other-webp-bytes".to_vec();
        let fake = FakeTransport::new(vec![head_ok(KEY, &other, "image/webp"), get_ok(&other)]);
        let store = store(fake.clone());
        let error = store
            .put_once(KEY, &bytes, "image/webp", &sha(&bytes))
            .await
            .unwrap_err();
        assert_eq!(error.code, "PUBLICATION_OBJECT_CONFLICT");
        // HEAD manifest checksum already differs: conflict without a GET.
        assert_eq!(fake.methods(), ["HEAD"]);
    }

    #[tokio::test]
    async fn put_once_412_race_replays_identical_and_conflicts_on_different() {
        let bytes = webp();
        let fake = FakeTransport::new(vec![
            response(404, vec![], vec![]),
            response(412, vec![], vec![]),
            head_ok(KEY, &bytes, "image/webp"),
            get_ok(&bytes),
        ]);
        let first_store = store(fake.clone());
        first_store
            .put_once(KEY, &bytes, "image/webp", &sha(&bytes))
            .await
            .unwrap();
        assert_eq!(fake.methods(), ["HEAD", "PUT", "HEAD", "GET"]);

        let other = b"race-winner-bytes".to_vec();
        let fake = FakeTransport::new(vec![
            response(404, vec![], vec![]),
            response(412, vec![], vec![]),
            head_ok(KEY, &other, "image/webp"),
            get_ok(&other),
        ]);
        let race_store = store(fake);
        let error = race_store
            .put_once(KEY, &bytes, "image/webp", &sha(&bytes))
            .await
            .unwrap_err();
        assert_eq!(error.code, "PUBLICATION_OBJECT_CONFLICT");
    }

    #[test]
    fn base64url_matches_buffer_encoding() {
        assert_eq!(base64url_no_pad(b""), "");
        assert_eq!(base64url_no_pad(b"f"), "Zg");
        assert_eq!(base64url_no_pad(b"fo"), "Zm8");
        assert_eq!(base64url_no_pad(b"foo"), "Zm9v");
        assert_eq!(base64url_no_pad(&[0xfb, 0xff]), "-_8");
    }
}
