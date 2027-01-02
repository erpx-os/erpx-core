//! Concrete authority and object-store bindings for the R3 native
//! profile-media read (`native_r3_profile_media::router`).
//!
//! Authority mirrors the sibling Files slices (`native_r3_media_commands`,
//! `native_media_publications`): the gateway proves the session and the
//! active Holding membership upstream (TS `requireWorkContext`,
//! `authorization.ts:67`) and injects the bounded `x-erpx-context-*`
//! headers; this port only re-validates them. Any authenticated Holding
//! member may read another member's published avatar/cover, exactly as the
//! TS route allows (`route.ts:11-12`); the target-member active check lives
//! in `PgProfileMediaRowStore`.
//!
//! The file store mirrors the in-crate MinIO destruction store's client
//! construction and the TS `MinioFileStore.get` (`minio.ts:63`): HEAD the
//! `{prefix}/{sha256(key)}` object, verify the `erpx-key`/`erpx-sha256`
//! manifest metadata, then GET with the ETag precondition. A HEAD 404 is
//! `Ok(None)`, which the owner maps to the retained 503.

use std::{sync::Arc, time::Duration};

use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue,
    header::{AUTHORIZATION, HOST},
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, HoldingId, RecordId};
use reqwest::{Client, StatusCode};
use ring::hmac;
use sha2::{Digest, Sha256};
use time::{OffsetDateTime, macros::format_description};
use url::Url;

use crate::adapters::native_r3_profile_media::{
    MediaFuture, ProfileMediaAuthority, ProfileMediaContext, ProfileMediaFileStore,
};
use crate::domain::canonical_original::ORIGINAL_LIMIT;

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_HOLDING: HeaderName = HeaderName::from_static("x-erpx-context-holding");
const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
const AWS_DATE: &str = "x-amz-date";
const AWS_PAYLOAD_SHA: &str = "x-amz-content-sha256";

fn invalid() -> BusinessError {
    BusinessError::invalid("PROFILE_MEDIA_INVALID", "Use one bounded request.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROFILE_MEDIA_UNAVAILABLE",
        "Profile image temporarily unavailable.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}

fn identity(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let value = unique_header(headers, name)?
        .filter(|value| RecordId::new(*value).is_ok())
        .ok_or_else(invalid)?;
    Ok(value.to_owned())
}

/// Session-backed Work context from the gateway-injected bounded headers.
/// Host/slug exactness is already enforced by the owner router targets.
pub struct HeaderProfileMediaAuthority;

impl ProfileMediaAuthority for HeaderProfileMediaAuthority {
    fn context<'a>(
        &'a self,
        _host: &'a str,
        _holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> MediaFuture<'a, ProfileMediaContext> {
        let context = identity(headers, CONTEXT_COMPANY).and_then(|company| {
            identity(headers, CONTEXT_HOLDING).map(|holding_id| ProfileMediaContext {
                company,
                holding_id,
            })
        });
        Box::pin(async move { context })
    }
}

/// Same fields composition's read-only `MinioOriginalConfig` and the
/// in-crate `MinioDestructionConfig` carry.
pub struct MinioProfileMediaConfig {
    pub endpoint: Url,
    pub bucket: String,
    pub access: String,
    pub secret: String,
    pub region: String,
}

/// Per-Holding MinIO reader for profile-media objects. One instance serves
/// exactly one Holding prefix; mount one owner router per Holding.
pub struct MinioProfileMediaFileStore {
    client: Client,
    endpoint: Url,
    host: String,
    bucket: String,
    prefix: String,
    holding_id: String,
    access: String,
    signing_secret: hmac::Key,
    region: String,
}

impl MinioProfileMediaFileStore {
    /// Same client construction and validation as
    /// `MinioDestructionStore::for_holding`.
    pub fn for_holding(
        config: MinioProfileMediaConfig,
        environment: &str,
        holding_id: &HoldingId,
    ) -> Result<Self, BusinessError> {
        let MinioProfileMediaConfig {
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
            return Err(unavailable());
        }
        let hostname = endpoint.host_str().ok_or_else(unavailable)?;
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
        Ok(Self {
            client,
            endpoint,
            host,
            bucket,
            prefix,
            holding_id: holding_id.to_owned(),
            access,
            signing_secret: hmac::Key::new(hmac::HMAC_SHA256, format!("AWS4{secret}").as_bytes()),
            region,
        })
    }

    /// Builds the store from the same environment names the destruction
    /// store and the TS runtime use: `ERPX_MINIO_ENDPOINT`,
    /// `ERPX_MINIO_BUCKET`, `ERPX_MINIO_ACCESS_KEY`, `ERPX_MINIO_SECRET_KEY`
    /// and optional `ERPX_MINIO_REGION` (default `us-east-1`).
    pub fn from_env(environment: &str, holding_id: &HoldingId) -> Result<Self, BusinessError> {
        let configured = |name| std::env::var(name).ok().filter(|value| !value.is_empty());
        Self::for_holding(
            MinioProfileMediaConfig {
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

    fn scoped_key(&self, key: &str) -> Result<(), BusinessError> {
        if valid_key(key) && key.starts_with(&format!("{}/", self.holding_id)) {
            Ok(())
        } else {
            Err(unavailable())
        }
    }

    async fn signed(
        &self,
        method: reqwest::Method,
        url: Url,
        etag: Option<&str>,
    ) -> Result<reqwest::Response, BusinessError> {
        self.signed_request(method, url, etag, Vec::new(), Vec::new())
            .await
    }

    /// SigV4-signed request with a real payload hash (PUT) and sorted extra
    /// signed headers. With no extra headers and an empty body this is
    /// byte-identical to the previous GET/HEAD signing.
    async fn signed_request(
        &self,
        method: reqwest::Method,
        url: Url,
        etag: Option<&str>,
        extra_headers: Vec<(String, String)>,
        body: Vec<u8>,
    ) -> Result<reqwest::Response, BusinessError> {
        let payload_sha256 = if body.is_empty() {
            EMPTY_SHA256.to_owned()
        } else {
            hex::encode(Sha256::digest(&body))
        };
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
        if let Some(etag) = etag {
            signed.push(("if-match".to_owned(), etag.to_owned()));
        }
        signed.extend(extra_headers.iter().cloned());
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
        let mut auth = HeaderValue::from_str(&format!(
            "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={header_names}, Signature={signature}",
            self.access,
        ))
        .map_err(|_| unavailable())?;
        auth.set_sensitive(true);
        let mut request = self
            .client
            .request(method.clone(), url)
            .header(HOST, &self.host)
            .header(AWS_DATE, &timestamp)
            .header(AWS_PAYLOAD_SHA, &payload_sha256)
            .header(AUTHORIZATION, auth);
        if let Some(etag) = etag {
            request = request.header(reqwest::header::IF_MATCH, etag);
        }
        for (name, value) in &extra_headers {
            request = request.header(name.as_str(), value.as_str());
        }
        if method == reqwest::Method::PUT {
            request = request.body(body);
        }
        request.send().await.map_err(|_| unavailable())
    }
}

impl ProfileMediaFileStore for MinioProfileMediaFileStore {
    fn get<'a>(&'a self, key: &'a str) -> MediaFuture<'a, Option<Vec<u8>>> {
        Box::pin(async move {
            self.scoped_key(key)?;
            let mut url = self.endpoint.clone();
            url.set_path(&format!(
                "/{}/{}/{}",
                self.bucket,
                self.prefix,
                hex::encode(Sha256::digest(key.as_bytes())),
            ));
            let head = self
                .signed(reqwest::Method::HEAD, url.clone(), None)
                .await?;
            if head.status() == StatusCode::NOT_FOUND {
                return Ok(None);
            }
            if head.status() != StatusCode::OK {
                return Err(unavailable());
            }
            let headers = head.headers();
            let etag = unique_meta(headers, "etag")?.ok_or_else(unavailable)?;
            let checksum = unique_meta(headers, "x-amz-meta-erpx-sha256")?
                .filter(|value| {
                    value.len() == 64
                        && value
                            .bytes()
                            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
                })
                .ok_or_else(unavailable)?;
            if !etag.starts_with('"') || !etag.ends_with('"') || etag.len() < 3 {
                return Err(unavailable());
            }
            if unique_meta(headers, "x-amz-meta-erpx-key")?.as_deref()
                != Some(base64url_nopad(key.as_bytes()).as_str())
            {
                return Err(unavailable());
            }
            let size: usize = unique_meta(headers, "content-length")?
                .ok_or_else(unavailable)?
                .parse()
                .map_err(|_| unavailable())?;
            if size > ORIGINAL_LIMIT {
                return Err(unavailable());
            }
            let mut response = self.signed(reqwest::Method::GET, url, Some(&etag)).await?;
            if response.status() != StatusCode::OK {
                return Err(unavailable());
            }
            if unique_meta(response.headers(), "etag")?.as_deref() != Some(etag.as_str()) {
                return Err(unavailable());
            }
            let mut body = Vec::with_capacity(size);
            while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
                if chunk.len() > ORIGINAL_LIMIT - body.len() {
                    return Err(unavailable());
                }
                body.extend_from_slice(&chunk);
            }
            if body.len() != size || hex::encode(Sha256::digest(&body)) != checksum {
                return Err(unavailable());
            }
            Ok(Some(body))
        })
    }

    /// TS `put` with `onlyIf.etagDoesNotMatch:"*"`: HEAD pre-check plus
    /// `If-None-Match:*`, manifest metadata exactly as `minio.ts:97`
    /// (`erpx-key`/`erpx-sha256`/`erpx-http`/`erpx-custom`). `Ok(false)` is
    /// the retained exists/race outcome; identical-key collisions are fresh
    /// UUID keys by construction, so a hit means a true collision.
    fn put<'a>(
        &'a self,
        key: &'a str,
        bytes: &'a [u8],
        media_type: &'a str,
        source_sha256: &'a str,
    ) -> MediaFuture<'a, bool> {
        let key = key.to_owned();
        let bytes = bytes.to_vec();
        let media_type = media_type.to_owned();
        let source_sha256 = source_sha256.to_owned();
        Box::pin(async move {
            if self.scoped_key(&key).is_err()
                || bytes.is_empty()
                || bytes.len() > ORIGINAL_LIMIT
                || !matches!(media_type.as_str(), "image/webp" | "image/jpeg")
                || source_sha256.len() != 64
                || !source_sha256
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            {
                return Err(unavailable());
            }
            let mut url = self.endpoint.clone();
            url.set_path(&format!(
                "/{}/{}/{}",
                self.bucket,
                self.prefix,
                hex::encode(Sha256::digest(key.as_bytes())),
            ));
            let head = self
                .signed(reqwest::Method::HEAD, url.clone(), None)
                .await?;
            if head.status() == StatusCode::OK {
                return Ok(false);
            }
            if head.status() != StatusCode::NOT_FOUND {
                return Err(unavailable());
            }
            let sha256 = hex::encode(Sha256::digest(&bytes));
            let http_meta = format!(
                "{{\"contentType\":\"{media_type}\",\"cacheControl\":\"private, no-store\"}}"
            );
            let custom_meta =
                format!("{{\"sanitized\":\"true\",\"sourceSha256\":\"{source_sha256}\"}}");
            let extra = vec![
                ("content-type".to_owned(), media_type.clone()),
                ("if-none-match".to_owned(), "*".to_owned()),
                ("x-amz-meta-erpx-custom".to_owned(), custom_meta),
                ("x-amz-meta-erpx-http".to_owned(), http_meta),
                (
                    "x-amz-meta-erpx-key".to_owned(),
                    base64url_nopad(key.as_bytes()),
                ),
                ("x-amz-meta-erpx-sha256".to_owned(), sha256),
            ];
            let response = self
                .signed_request(reqwest::Method::PUT, url, None, extra, bytes)
                .await?;
            match response.status() {
                StatusCode::OK | StatusCode::CREATED => Ok(true),
                StatusCode::PRECONDITION_FAILED => Ok(false),
                _ => Err(unavailable()),
            }
        })
    }

    fn remove<'a>(&'a self, key: &'a str) -> MediaFuture<'a, ()> {
        let key = key.to_owned();
        Box::pin(async move {
            self.scoped_key(&key)?;
            let mut url = self.endpoint.clone();
            url.set_path(&format!(
                "/{}/{}/{}",
                self.bucket,
                self.prefix,
                hex::encode(Sha256::digest(key.as_bytes())),
            ));
            let response = self.signed(reqwest::Method::DELETE, url, None).await?;
            match response.status() {
                StatusCode::OK | StatusCode::NO_CONTENT | StatusCode::NOT_FOUND => Ok(()),
                _ => Err(unavailable()),
            }
        })
    }
}

fn unique_meta(
    headers: &reqwest::header::HeaderMap,
    name: &str,
) -> Result<Option<String>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(unavailable());
    }
    match first {
        Some(value) => value
            .to_str()
            .map(|value| Some(value.to_owned()))
            .map_err(|_| unavailable()),
        None => Ok(None),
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

/// URL-safe base64 without padding, matching TS `Buffer.toString('base64url')`
/// for the `erpx-key` manifest check (the files crate has no base64 dep).
fn base64url_nopad(input: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        out.push(ALPHABET[(b[0] >> 2) as usize] as char);
        out.push(ALPHABET[(((b[0] & 0x03) << 4) | (b[1] >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[(((b[1] & 0x0f) << 2) | (b[2] >> 6)) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(b[2] & 0x3f) as usize] as char);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_r3_profile_media::{
        MediaKind, MediaRow, ProfileMediaRowStore, ProfileMediaTarget, router,
    };
    use erpx_platform_runtime_server::public::http_support::serve;

    fn config() -> MinioProfileMediaConfig {
        MinioProfileMediaConfig {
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

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.append(
                HeaderName::from_static(match *name {
                    "company" => "x-erpx-context-company",
                    _ => "x-erpx-context-holding",
                }),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        map
    }

    #[tokio::test]
    async fn authority_reads_gateway_context_headers() {
        let authority = HeaderProfileMediaAuthority;
        let map = headers(&[("company", "acme-co"), ("holding", "holding-1")]);
        let context = authority
            .context("acme.jesadakorn.com", "acme", &map)
            .await
            .unwrap();
        assert_eq!(context.company, "acme-co");
        assert_eq!(context.holding_id, "holding-1");
    }

    #[tokio::test]
    async fn authority_fails_closed_on_missing_or_duplicate_headers() {
        let authority = HeaderProfileMediaAuthority;
        let missing = headers(&[("company", "acme-co")]);
        let error = authority
            .context("acme.jesadakorn.com", "acme", &missing)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PROFILE_MEDIA_INVALID");

        let mut duplicate = headers(&[("company", "acme-co"), ("holding", "holding-1")]);
        duplicate.append(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("other-co"),
        );
        assert_eq!(
            authority
                .context("acme.jesadakorn.com", "acme", &duplicate)
                .await
                .unwrap_err()
                .code,
            "PROFILE_MEDIA_INVALID"
        );
    }

    #[test]
    fn for_holding_rejects_incomplete_config() {
        let mut incomplete = config();
        incomplete.secret.clear();
        assert!(MinioProfileMediaFileStore::for_holding(incomplete, "dev", &holding()).is_err());
        let mut incomplete = config();
        incomplete.bucket = "bad bucket".to_owned();
        assert!(MinioProfileMediaFileStore::for_holding(incomplete, "dev", &holding()).is_err());
        assert!(MinioProfileMediaFileStore::for_holding(config(), "dev", &holding()).is_ok());
    }

    #[tokio::test]
    async fn file_get_rejects_traversal_without_network() {
        let store = MinioProfileMediaFileStore::for_holding(config(), "dev", &holding()).unwrap();
        assert_eq!(
            store
                .get("holding-1/../escape.webp")
                .await
                .unwrap_err()
                .code,
            "PROFILE_MEDIA_UNAVAILABLE"
        );
        assert!(store.get("").await.is_err());
    }

    #[tokio::test]
    async fn file_store_rejects_cross_tenant_keys_without_network() {
        let store = MinioProfileMediaFileStore::for_holding(config(), "dev", &holding()).unwrap();
        assert!(store
            .scoped_key("holding-1/profiles/user-1/avatar/x.webp")
            .is_ok());
        for foreign in [
            "holding-2/profiles/user-1/avatar/x.webp",
            "holding-1evil/profiles/user-1/avatar/x.webp",
            "holding-1",
            "holding-1/../escape.webp",
            "profiles/user-1/avatar/x.webp",
        ] {
            assert!(store.scoped_key(foreign).is_err(), "{foreign}");
        }
        let foreign = "holding-2/profiles/user-1/avatar/x.webp";
        assert_eq!(
            store.get(foreign).await.unwrap_err().code,
            "PROFILE_MEDIA_UNAVAILABLE"
        );
        assert_eq!(
            store
                .put(foreign, b"webp-bytes", "image/webp", &"a".repeat(64))
                .await
                .unwrap_err()
                .code,
            "PROFILE_MEDIA_UNAVAILABLE"
        );
        assert_eq!(
            store.remove(foreign).await.unwrap_err().code,
            "PROFILE_MEDIA_UNAVAILABLE"
        );
    }

    #[test]
    fn base64url_matches_buffer_encoding() {
        assert_eq!(base64url_nopad(b""), "");
        assert_eq!(base64url_nopad(b"f"), "Zg");
        assert_eq!(base64url_nopad(b"fo"), "Zm8");
        assert_eq!(base64url_nopad(b"foo"), "Zm9v");
        assert_eq!(
            base64url_nopad(b"holding-1/profiles/user-1/avatar/x.webp"),
            "aG9sZGluZy0xL3Byb2ZpbGVzL3VzZXItMS9hdmF0YXIveC53ZWJw"
        );
    }

    struct Rows;

    impl ProfileMediaRowStore for Rows {
        fn row<'a>(
            &'a self,
            _context: &ProfileMediaContext,
            _user_id: &'a str,
            _kind: MediaKind,
        ) -> MediaFuture<'a, Option<MediaRow>> {
            Box::pin(async {
                Ok(Some(MediaRow {
                    key: Some("holding-1/profiles/user-1/avatar/x.webp".into()),
                    media_type: Some("image/webp".into()),
                }))
            })
        }
    }

    struct Files;

    impl ProfileMediaFileStore for Files {
        fn get<'a>(&'a self, _key: &'a str) -> MediaFuture<'a, Option<Vec<u8>>> {
            Box::pin(async { Ok(Some(b"webp-bytes".to_vec())) })
        }
    }

    #[tokio::test]
    async fn router_with_concrete_authority_serves_and_fails_closed() {
        let router = router(
            vec![ProfileMediaTarget {
                host: "acme.jesadakorn.com".into(),
                holding_slug: "acme".into(),
            }],
            Arc::new(HeaderProfileMediaAuthority),
            Arc::new(Rows),
            Arc::new(Files),
        )
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let send = |raw: String| async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
            stream.write_all(raw.as_bytes()).await.unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.unwrap();
            let text = String::from_utf8_lossy(&bytes).to_string();
            let status: u16 = text
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .and_then(|value| value.parse().ok())
                .unwrap();
            let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
            (status, body)
        };
        let (status, body) = send(
            "GET /api/v1/holdings/acme/profiles/user-1/media/avatar HTTP/1.1\r\nHost: acme.jesadakorn.com\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-holding: holding-1\r\nConnection: close\r\n\r\n"
                .to_owned(),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body, "webp-bytes");

        let (status, body) = send(
            "GET /api/v1/holdings/acme/profiles/user-1/media/avatar HTTP/1.1\r\nHost: acme.jesadakorn.com\r\nConnection: close\r\n\r\n"
                .to_owned(),
        )
        .await;
        assert_eq!(status, 422);
        assert!(body.contains("PROFILE_MEDIA_INVALID"));
        server.abort();
    }
}
