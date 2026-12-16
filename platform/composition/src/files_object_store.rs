//! Read-only compatibility with the Files MinIO bucket and Holding namespaces.

use std::{sync::Arc, time::Duration};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use erpx_files_server::public::canonical_original::{
    LocalOriginalStore, ORIGINAL_LIMIT, OriginalByteStore,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, HoldingId};
use reqwest::{
    Client, Method, Response, StatusCode,
    header::{AUTHORIZATION, CONTENT_LENGTH, ETAG, HOST, HeaderMap, HeaderValue, IF_MATCH},
};
use ring::hmac;
use sha2::{Digest, Sha256};
use time::{OffsetDateTime, macros::format_description};
use tokio::sync::Semaphore;
use url::Url;

const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
const AWS_DATE: &str = "x-amz-date";
const AWS_PAYLOAD_SHA: &str = "x-amz-content-sha256";

pub(crate) struct MinioOriginalConfig {
    pub(crate) endpoint: Url,
    pub(crate) bucket: String,
    pub(crate) access: String,
    pub(crate) secret: String,
    pub(crate) region: String,
}

pub(crate) struct MinioOriginalStore {
    client: Client,
    endpoint: Url,
    host: String,
    bucket: String,
    prefix: String,
    access: String,
    signing_secret: hmac::Key,
    region: String,
    fallback: Option<Arc<LocalOriginalStore>>,
    readers: Semaphore,
}

impl MinioOriginalStore {
    /// Creates a reader for the registered Holding and configured deployment.
    pub(crate) fn for_holding(
        config: MinioOriginalConfig,
        environment: &str,
        holding_id: &HoldingId,
        fallback: Option<Arc<LocalOriginalStore>>,
    ) -> Result<Self, BusinessError> {
        let MinioOriginalConfig {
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
            readers: Semaphore::new(8),
        })
    }

    async fn request(
        &self,
        method: Method,
        url: Url,
        etag: Option<&str>,
    ) -> Result<Response, BusinessError> {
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
        let (precondition, header_names) = match etag {
            Some(etag) => (
                format!("if-match:{etag}\n"),
                "host;if-match;x-amz-content-sha256;x-amz-date",
            ),
            None => (String::new(), "host;x-amz-content-sha256;x-amz-date"),
        };
        let canonical_request = format!(
            "{method}\n{}\n\nhost:{}\n{precondition}{AWS_PAYLOAD_SHA}:{EMPTY_SHA256}\n{AWS_DATE}:{timestamp}\n\n{header_names}\n{EMPTY_SHA256}",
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
        )).map_err(|_| storage_failure())?;
        auth.set_sensitive(true);
        let mut request = self
            .client
            .request(method, url)
            .header(HOST, &self.host)
            .header(AWS_DATE, timestamp)
            .header(AWS_PAYLOAD_SHA, EMPTY_SHA256)
            .header(AUTHORIZATION, auth);
        if let Some(etag) = etag {
            request = request.header(IF_MATCH, etag);
        }
        request.send().await.map_err(|_| storage_failure())
    }
}

impl OriginalByteStore for MinioOriginalStore {
    async fn read_verified(
        &self,
        key: &str,
        size: usize,
        checksum: &str,
        limit: usize,
    ) -> Result<Vec<u8>, BusinessError> {
        if key.is_empty()
            || key.len() > 4096
            || key.contains('\0')
            || key
                .split(['/', '\\'])
                .any(|part| part == "." || part == "..")
            || size == 0
            || size > limit
            || limit > ORIGINAL_LIMIT
            || checksum.len() != 64
            || !checksum
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(storage_failure());
        }
        let permit = self
            .readers
            .acquire()
            .await
            .map_err(|_| storage_failure())?;
        let mut url = self.endpoint.clone();
        url.set_path(&format!(
            "/{}/{}/{}",
            self.bucket,
            self.prefix,
            hex::encode(Sha256::digest(key.as_bytes())),
        ));
        let head = self.request(Method::HEAD, url.clone(), None).await?;
        if head.status() == StatusCode::NOT_FOUND {
            drop(permit);
            return match &self.fallback {
                Some(fallback) => fallback.read_verified(key, size, checksum, limit).await,
                None => Err(storage_failure()),
            };
        }
        if head.status() != StatusCode::OK {
            return Err(storage_failure());
        }
        let headers = head.headers();
        let etag = unique_header(headers, ETAG.as_str())?;
        if !etag.starts_with('"')
            || !etag.ends_with('"')
            || etag.len() < 3
            || unique_header(headers, "x-amz-meta-erpx-key")? != URL_SAFE_NO_PAD.encode(key)
            || unique_header(headers, "x-amz-meta-erpx-sha256")? != checksum
            || unique_header(headers, CONTENT_LENGTH.as_str())?.parse::<usize>() != Ok(size)
        {
            return Err(storage_failure());
        }
        for name in ["x-amz-meta-erpx-http", "x-amz-meta-erpx-custom"] {
            if headers.contains_key(name) {
                serde_json::from_str::<serde_json::Value>(unique_header(headers, name)?)
                    .map_err(|_| storage_failure())?;
            }
        }
        let mut response = self.request(Method::GET, url, Some(etag)).await?;
        if response.status() != StatusCode::OK
            || unique_header(response.headers(), ETAG.as_str())? != etag
            || unique_header(response.headers(), CONTENT_LENGTH.as_str())?.parse::<usize>()
                != Ok(size)
        {
            return Err(storage_failure());
        }
        let mut body = Vec::with_capacity(size);
        while let Some(chunk) = response.chunk().await.map_err(|_| storage_failure())? {
            if chunk.len() > size - body.len() {
                return Err(storage_failure());
            }
            body.extend_from_slice(&chunk);
        }
        if body.len() != size || hex::encode(Sha256::digest(&body)) != checksum {
            return Err(storage_failure());
        }
        Ok(body)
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

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<&'a str, BusinessError> {
    let values = headers.get_all(name);
    let mut iter = values.iter();
    let value = iter.next().ok_or_else(storage_failure)?;
    if iter.next().is_some() {
        return Err(storage_failure());
    }
    value.to_str().map_err(|_| storage_failure())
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

/// Deployment MinIO config for `MinioOriginalStore::for_holding`, parsed
/// from the same `ERPX_MINIO_*` environment as `HoldingOriginalStore`
/// (unset endpoint = local-only deployment, no MinIO config).
pub(crate) fn minio_config_for_holding(
    _holding_id: &HoldingId,
) -> Result<Option<MinioOriginalConfig>, BusinessError> {
    let configured = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    let Some(endpoint) = configured("ERPX_MINIO_ENDPOINT") else {
        if configured("ERPX_MINIO_BUCKET").is_some() {
            return Err(storage_failure());
        }
        return Ok(None);
    };
    Ok(Some(MinioOriginalConfig {
        endpoint: Url::parse(&endpoint).map_err(|_| storage_failure())?,
        bucket: configured("ERPX_MINIO_BUCKET").ok_or_else(storage_failure)?,
        access: configured("ERPX_MINIO_ACCESS_KEY").ok_or_else(storage_failure)?,
        secret: configured("ERPX_MINIO_SECRET_KEY").ok_or_else(storage_failure)?,
        region: configured("ERPX_MINIO_REGION").unwrap_or_else(|| "us-east-1".to_owned()),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires the isolated real MinIO proof fixture"]
    async fn reads_minio_originals_and_rejects_corruption() {
        let required = |name| std::env::var(name).expect("missing MinIO proof fixture setting");
        let endpoint = Url::parse(&required("ERPX_MINIO_PROOF_ENDPOINT")).unwrap();
        let root = std::path::PathBuf::from(required("ERPX_MINIO_PROOF_LOCAL_ROOT"));
        let fallback = Arc::new(LocalOriginalStore::open(&root, 1).unwrap());
        let store = |endpoint: &Url, holding, fallback| {
            MinioOriginalStore::for_holding(
                MinioOriginalConfig {
                    endpoint: endpoint.clone(),
                    bucket: required("ERPX_MINIO_PROOF_BUCKET"),
                    access: required("ERPX_MINIO_PROOF_ACCESS_KEY"),
                    secret: required("ERPX_MINIO_PROOF_SECRET_KEY"),
                    region: "us-east-1".to_owned(),
                },
                "local",
                &HoldingId::new(holding).unwrap(),
                fallback,
            )
            .unwrap()
        };
        async fn read(
            store: &MinioOriginalStore,
            key: &str,
            expected: &[u8],
        ) -> Result<Vec<u8>, BusinessError> {
            let checksum = hex::encode(Sha256::digest(expected));
            store
                .read_verified(key, expected.len(), &checksum, 128)
                .await
        }
        let first = store(&endpoint, "h001", Some(fallback.clone()));
        let second = store(&endpoint, "h002", None);
        for (store, key, expected) in [
            (
                &first,
                "proof/original",
                b"MinIO Holding h001 original bytes\n".as_slice(),
            ),
            (
                &first,
                "proof/preview",
                b"MinIO Holding h001 preview bytes\n".as_slice(),
            ),
            (
                &second,
                "proof/original",
                b"MinIO Holding h002 original bytes\n".as_slice(),
            ),
            (
                &first,
                "proof/missing",
                b"MinIO Holding h001 fallback bytes\n".as_slice(),
            ),
        ] {
            assert_eq!(read(store, key, expected).await.unwrap(), expected, "{key}");
        }
        for (store, key, expected) in [
            (
                &first,
                "proof/bad-metadata",
                b"MinIO Holding h001 original bytes\n".as_slice(),
            ),
            (
                &first,
                "proof/bad-digest",
                b"MinIO Holding h001 digest good\n".as_slice(),
            ),
            (
                &second,
                "proof/missing",
                b"MinIO Holding h001 fallback bytes\n".as_slice(),
            ),
        ] {
            assert_eq!(
                read(store, key, expected).await.unwrap_err().code,
                "FILE_ORIGINAL_STORAGE",
                "{key}"
            );
        }
        if let Ok(address) = std::env::var("ERPX_MINIO_PROOF_REPLACE_ENDPOINT") {
            let proxy = store(&Url::parse(&address).unwrap(), "h001", Some(fallback));
            let error = read(
                &proxy,
                "proof/replaced",
                b"MinIO Holding h001 original bytes\n",
            )
            .await
            .unwrap_err();
            assert_eq!(error.code, "FILE_ORIGINAL_STORAGE");
        }
    }
}

/// The registered Holding's selected read provider. A configured remote reader
/// owns its own local fallback and only consults it after S3 reports no object.
pub(crate) enum HoldingOriginalStore {
    Local(Arc<LocalOriginalStore>),
    Minio(Box<MinioOriginalStore>),
}

impl HoldingOriginalStore {
    pub(crate) fn from_runtime(
        holding_id: &HoldingId,
        environment: &str,
        local: Option<Arc<LocalOriginalStore>>,
        allow_minio: bool,
    ) -> Result<Option<Arc<Self>>, BusinessError> {
        let local = local.or_else(|| {
            let data = std::env::var_os("ERPX_DATA_DIR")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| std::path::PathBuf::from(".runtime/local"));
            if !path_segment(holding_id.as_str()) {
                return None;
            }
            let root = std::env::current_dir()
                .ok()?
                .join(data)
                .join("files")
                .join(holding_id.as_str());
            LocalOriginalStore::open(&root, 8).ok().map(Arc::new)
        });
        let configured = |name| std::env::var(name).ok().filter(|value| !value.is_empty());
        if !allow_minio {
            return Ok(local.map(|store| Arc::new(Self::Local(store))));
        }
        let Some(endpoint) = configured("ERPX_MINIO_ENDPOINT") else {
            if configured("ERPX_MINIO_BUCKET").is_some() {
                return Err(storage_failure());
            }
            return Ok(local.map(|store| Arc::new(Self::Local(store))));
        };
        let store = MinioOriginalStore::for_holding(
            MinioOriginalConfig {
                endpoint: Url::parse(&endpoint).map_err(|_| storage_failure())?,
                bucket: configured("ERPX_MINIO_BUCKET").ok_or_else(storage_failure)?,
                access: configured("ERPX_MINIO_ACCESS_KEY").ok_or_else(storage_failure)?,
                secret: configured("ERPX_MINIO_SECRET_KEY").ok_or_else(storage_failure)?,
                region: configured("ERPX_MINIO_REGION").unwrap_or_else(|| "us-east-1".to_owned()),
            },
            environment,
            holding_id,
            local,
        )?;
        Ok(Some(Arc::new(Self::Minio(Box::new(store)))))
    }
}

impl OriginalByteStore for HoldingOriginalStore {
    async fn read_verified(
        &self,
        key: &str,
        size: usize,
        checksum: &str,
        limit: usize,
    ) -> Result<Vec<u8>, BusinessError> {
        match self {
            Self::Local(store) => store.read_verified(key, size, checksum, limit).await,
            Self::Minio(store) => store.read_verified(key, size, checksum, limit).await,
        }
    }
}

impl MinioOriginalStore {
    /// HEAD-only facts for one key: `(size, checksum)` from the same
    /// metadata `read_verified` validates, or the local fallback's
    /// manifest facts after a MinIO 404, or `Ok(None)` when neither
    /// store holds the object.
    async fn head_facts(&self, key: &str) -> Result<Option<(usize, String)>, BusinessError> {
        if key.is_empty()
            || key.len() > 4096
            || key.contains('\0')
            || key
                .split(['/', '\\'])
                .any(|part| part == "." || part == "..")
        {
            return Err(storage_failure());
        }
        let mut url = self.endpoint.clone();
        url.set_path(&format!(
            "/{}/{}/{}",
            self.bucket,
            self.prefix,
            hex::encode(Sha256::digest(key.as_bytes())),
        ));
        let head = self.request(Method::HEAD, url, None).await?;
        if head.status() == StatusCode::NOT_FOUND {
            return match &self.fallback {
                Some(fallback) => fallback.head(key).await,
                None => Ok(None),
            };
        }
        if head.status() != StatusCode::OK {
            return Err(storage_failure());
        }
        let headers = head.headers();
        let etag = unique_header(headers, ETAG.as_str())?;
        if !etag.starts_with('"') || !etag.ends_with('"') || etag.len() < 3 {
            return Err(storage_failure());
        }
        if unique_header(headers, "x-amz-meta-erpx-key")? != URL_SAFE_NO_PAD.encode(key) {
            return Err(storage_failure());
        }
        let checksum = unique_header(headers, "x-amz-meta-erpx-sha256")?;
        if checksum.len() != 64
            || !checksum
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(storage_failure());
        }
        let size: usize = unique_header(headers, CONTENT_LENGTH.as_str())?
            .parse()
            .map_err(|_| storage_failure())?;
        if size > ORIGINAL_LIMIT {
            return Err(storage_failure());
        }
        Ok(Some((size, checksum.to_owned())))
    }
}

// ── Block B2: Holding store head (composition files_object_store.rs) ──

impl HoldingOriginalStore {
    /// Manifest/head facts for one key on the selected provider:
    /// `Ok(None)` when the object is absent from both the remote store
    /// and its local fallback. Pair with `read_verified` for the
    /// verified byte read (parity with TS `files.get` + hash check).
    pub(crate) async fn head(&self, key: &str) -> Result<Option<(usize, String)>, BusinessError> {
        match self {
            Self::Local(store) => store.head(key).await,
            Self::Minio(store) => store.head_facts(key).await,
        }
    }
}
