//! Native public publication content:
//! `GET /api/public/holdings/{holding_slug}/media-publications/{publication_id}/content`.
//!
//! Mounted by composition patch 004 (N491) beside `mount_publications`,
//! with the same per-Holding pool + `MinioPublicationFileStore` binding.
//! The read mirrors TS `withPublicationContentRead` exactly: one
//! serializable transaction, `LOCK TABLE attachment_publications IN SHARE
//! ROW EXCLUSIVE MODE`, row fingerprint (`to_jsonb(... )::text`) before and
//! after the object read (409 `PUBLICATION_READ_CHANGED` on change),
//! approved-derivative row by id only (Holding isolation comes from the
//! per-Holding pool/prefix plus the exact host+slug target check), object
//! fetch, and SHA-256 verification against `derivative_checksum_sha256`
//! (503 `FILE_UNAVAILABLE`). No auth, session or Origin check (public route).
//! Response headers are the TS route's: row `Content-Type`,
//! `Cache-Control: no-store`, `nosniff`, quoted-manifest `ETag`, and
//! `Content-Security-Policy: sandbox; default-src 'none'`.

use std::{
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    sync::Arc,
};

use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router,
    State, StatusCode, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};

use crate::adapters::native_media_publications::{PublicationFileStore, PublicationObject};
use crate::adapters::native_r3_profile_media::valid_slug;

pub type ContentFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Exact registered Holding target for the public route. Slug exactness is
/// the only authority check (plus the gateway's host pin).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublicContentTarget {
    pub host: String,
    pub holding_slug: String,
}

/// Approved-derivative row (`RD_FILES_PUBLICATION_APPROVED_DERIVATIVE`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ApprovedDerivative {
    pub object_key: String,
    pub media_type: String,
    pub checksum_sha256: String,
}

/// Bytes ready for the wire, with the row media type and the store ETag.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublicContent {
    pub bytes: Vec<u8>,
    pub media_type: String,
    pub etag: String,
}

/// Fresh transactional read port. The PG implementation holds the table
/// lock across the object fetch, exactly like TS.
pub trait PublicationContentRead: Send + Sync {
    fn read<'a>(
        &'a self,
        publication_id: &'a str,
        files: Arc<dyn PublicationFileStore>,
    ) -> ContentFuture<'a, PublicContent>;
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PUBLICATION_NOT_FOUND",
        "Published media is unavailable.",
    )
}

fn file_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILE_UNAVAILABLE",
        "Published media is temporarily unavailable.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MEDIA_PUBLIC_CONTENT_UNAVAILABLE",
        "Published media is temporarily unavailable.",
    )
}

fn read_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PUBLICATION_READ_CHANGED",
        "The published media changed while it was being read.",
    )
}

/// Pure checksum gate: TS verifies `sha256(bytes)` against the row
/// derivative checksum after the fetch (the store already verified the
/// manifest digest against the same bytes).
pub fn content_from(
    row: &ApprovedDerivative,
    object: PublicationObject,
) -> Result<PublicContent, BusinessError> {
    if hex::encode(Sha256::digest(&object.bytes)) != row.checksum_sha256 {
        return Err(file_unavailable());
    }
    Ok(PublicContent {
        bytes: object.bytes,
        media_type: row.media_type.clone(),
        etag: object.etag,
    })
}

/// Verbatim owner statements from `files_wave1b.rs`
/// (`SQL_RD_FILES_PUBLICATION_CONTENT_LOCK`, `SQL_RD_FILES_PUBLICATION_IMAGE`,
/// `SQL_RD_FILES_PUBLICATION_APPROVED_DERIVATIVE`).
pub const CONTENT_LOCK_SQL: &str =
    "LOCK TABLE attachment_publications IN SHARE ROW EXCLUSIVE MODE";
pub const IMAGE_SQL: &str =
    "SELECT to_jsonb(publication)::text image FROM attachment_publications publication WHERE id=$1";
pub const APPROVED_SQL: &str = "SELECT derivative_object_key,derivative_media_type,derivative_checksum_sha256,alt_text,revision FROM attachment_publications WHERE id=$1 AND state='approved'";

async fn fingerprint(
    connection: &mut PgConnection,
    publication_id: &str,
) -> Result<Option<String>, PgTransactionError<BusinessError>> {
    let row = sqlx::query(IMAGE_SQL)
        .bind(publication_id)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(row
        .and_then(|found| found.try_get::<Option<String>, _>("image").ok())
        .flatten())
}

/// Per-Holding PG fresh-read store over that Holding's pool.
pub struct PgPublicationContentRead {
    pool: DatabasePool,
}

impl PgPublicationContentRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl PublicationContentRead for PgPublicationContentRead {
    fn read<'a>(
        &'a self,
        publication_id: &'a str,
        files: Arc<dyn PublicationFileStore>,
    ) -> ContentFuture<'a, PublicContent> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let id = publication_id.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let id = id.clone();
                let files = files.clone();
                Box::pin(async move {
                    sqlx::query(CONTENT_LOCK_SQL)
                        .execute(&mut *connection)
                        .await?;
                    let before = fingerprint(connection, &id).await?;
                    let row = sqlx::query(APPROVED_SQL)
                        .bind(id.as_str())
                        .fetch_optional(&mut *connection)
                        .await?;
                    let Some(row) = row else {
                        return Err(PgTransactionError::Business(not_found()));
                    };
                    let approved = ApprovedDerivative {
                        object_key: row
                            .try_get::<String, _>("derivative_object_key")
                            .map_err(PgTransactionError::from)?,
                        media_type: row
                            .try_get::<String, _>("derivative_media_type")
                            .map_err(PgTransactionError::from)?,
                        checksum_sha256: row
                            .try_get::<String, _>("derivative_checksum_sha256")
                            .map_err(PgTransactionError::from)?,
                    };
                    let object = files
                        .get(&approved.object_key)
                        .await
                        .map_err(|_| PgTransactionError::Business(file_unavailable()))?
                        .ok_or_else(|| PgTransactionError::Business(file_unavailable()))?;
                    let content = content_from(&approved, object)
                        .map_err(PgTransactionError::Business)?;
                    let after = fingerprint(connection, &id).await?;
                    if after != before {
                        return Err(PgTransactionError::Business(read_changed()));
                    }
                    Ok(content)
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }
}

// adapters: axum transport -----------------------------------------------------

struct ContentState {
    targets: BTreeMap<
        (String, String),
        (
            Arc<dyn PublicationContentRead>,
            Arc<dyn PublicationFileStore>,
        ),
    >,
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn content_response(content: PublicContent) -> Response {
    let mut response = (StatusCode::OK, content.bytes.clone()).into_response();
    let media_type = HeaderValue::from_str(&content.media_type)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    let etag = HeaderValue::from_str(&content.etag)
        .unwrap_or_else(|_| HeaderValue::from_static("\"\""));
    for (name, value) in [
        (header::CONTENT_TYPE, media_type),
        (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        (
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ),
        (header::ETAG, etag),
        (
            HeaderName::from_static("content-security-policy"),
            HeaderValue::from_static("sandbox; default-src 'none'"),
        ),
    ] {
        response.headers_mut().insert(name, value);
    }
    response
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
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

/// Per-Holding constructor for patch 004: each target owns that Holding's
/// pool reader plus its publication file store. Never merge per-Holding
/// copies (identical paths panic in Axum).
pub fn public_content_router_per_target(
    targets: Vec<(PublicContentTarget, DatabasePool, Arc<dyn PublicationFileStore>)>,
) -> Result<Router, BusinessError> {
    public_content_router_with_readers(
        targets
            .into_iter()
            .map(|(target, pool, files)| {
                (
                    target,
                    Arc::new(PgPublicationContentRead::new(pool))
                        as Arc<dyn PublicationContentRead>,
                    files,
                )
            })
            .collect(),
    )
}

/// Constructor with explicit readers (composition wiring / tests).
pub fn public_content_router_with_readers(
    targets: Vec<(
        PublicContentTarget,
        Arc<dyn PublicationContentRead>,
        Arc<dyn PublicationFileStore>,
    )>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, reader, files) in targets {
        if target.host.is_empty() || !valid_slug(&target.holding_slug) {
            return Err(BusinessError::invalid(
                "FILES_PUBLIC_CONTENT_ROUTE_CONFIG_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
        if configured
            .insert((target.host, target.holding_slug), (reader, files))
            .is_some()
        {
            return Err(BusinessError::invalid(
                "FILES_PUBLIC_CONTENT_ROUTE_CONFIG_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    if configured.is_empty() {
        return Err(BusinessError::invalid(
            "FILES_PUBLIC_CONTENT_ROUTE_CONFIG_INVALID",
            "Use exact distinct registered Holding targets.",
        ));
    }
    Ok(Router::new()
        .route(
            "/api/public/holdings/{holding_slug}/media-publications/{publication_id}/content",
            get(content),
        )
        .with_state(Arc::new(ContentState {
            targets: configured,
        })))
}

async fn content(
    State(state): State<Arc<ContentState>>,
    Path((slug, publication_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let host = unique_header(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
            })?;
        let Some((reader, files)) = state.targets.get(&(host, slug)) else {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ));
        };
        reader.read(&publication_id, files.clone()).await
    }
    .await;
    match result {
        Ok(value) => content_response(value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_media_publications::PublicationFuture;
    use std::sync::Mutex;

    struct FakeReader {
        result: Result<PublicContent, BusinessError>,
        calls: Arc<Mutex<u32>>,
    }

    impl PublicationContentRead for FakeReader {
        fn read<'a>(
            &'a self,
            _publication_id: &'a str,
            _files: Arc<dyn PublicationFileStore>,
        ) -> ContentFuture<'a, PublicContent> {
            *self.calls.lock().unwrap() += 1;
            let result = self.result.clone();
            Box::pin(async move { result })
        }
    }

    struct FakeFiles;

    impl PublicationFileStore for FakeFiles {
        fn get(&self, _: &str) -> PublicationFuture<'_, Option<PublicationObject>> {
            Box::pin(async { Ok(None) })
        }
        fn put_once(&self, _: &str, _: &[u8], _: &str, _: &str) -> PublicationFuture<'_, ()> {
            Box::pin(async { Ok(()) })
        }
    }

    fn target() -> PublicContentTarget {
        PublicContentTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
        }
    }

    #[test]
    fn content_from_verifies_checksum_and_keeps_store_etag() {
        let bytes = b"published-bytes".to_vec();
        let checksum = hex::encode(Sha256::digest(&bytes));
        let row = ApprovedDerivative {
            object_key: "holding-1/published/pub-1/r1".into(),
            media_type: "image/webp".into(),
            checksum_sha256: checksum.clone(),
        };
        let object = PublicationObject {
            bytes: bytes.clone(),
            media_type: "image/jpeg".into(),
            etag: format!("\"{checksum}\""),
        };
        let content = content_from(&row, object).expect("verified");
        assert_eq!(content.bytes, bytes);
        assert_eq!(content.media_type, "image/webp");
        assert_eq!(content.etag, format!("\"{checksum}\""));

        let object = PublicationObject {
            bytes: b"tampered".to_vec(),
            media_type: "image/webp".into(),
            etag: "\"x\"".into(),
        };
        assert_eq!(
            content_from(&row, object).unwrap_err().code,
            "FILE_UNAVAILABLE"
        );
    }

    #[tokio::test]
    async fn router_serves_exact_headers_and_gates_host_slug() {
        let calls = Arc::new(Mutex::new(0));
        let checksum = hex::encode(Sha256::digest(b"published-bytes"));
        let reader = Arc::new(FakeReader {
            result: Ok(PublicContent {
                bytes: b"published-bytes".to_vec(),
                media_type: "image/webp".into(),
                etag: format!("\"{checksum}\""),
            }),
            calls: calls.clone(),
        });
        let router = public_content_router_with_readers(vec![
            (
                target(),
                reader.clone(),
                Arc::new(FakeFiles),
            ),
            (
                PublicContentTarget {
                    host: "booking-dev-erpx.jesadakorn.com".into(),
                    holding_slug: "acme".into(),
                },
                reader.clone(),
                Arc::new(FakeFiles),
            ),
            (
                PublicContentTarget {
                    host: "forms-dev-erpx.jesadakorn.com".into(),
                    holding_slug: "acme".into(),
                },
                reader,
                Arc::new(FakeFiles),
            ),
        ])
        .expect("router");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router)
                .await;
        });
        let send = |raw: String| async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
            stream.write_all(raw.as_bytes()).await.unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.unwrap();
            String::from_utf8_lossy(&bytes).into_owned()
        };
        let ok = send(
            "GET /api/public/holdings/acme/media-publications/pub-1/content HTTP/1.1\r\nHost: acme.jesadakorn.com\r\nConnection: close\r\n\r\n"
                .into(),
        )
        .await;
        assert!(ok.contains(" 200 "), "{ok}");
        assert!(ok.contains("content-type: image/webp"), "{ok}");
        assert!(ok.contains("cache-control: no-store"), "{ok}");
        assert!(ok.contains("x-content-type-options: nosniff"), "{ok}");
        assert!(
            ok.contains(&format!("etag: \"{checksum}\"")),
            "{ok}"
        );
        assert!(
            ok.contains("content-security-policy: sandbox; default-src 'none'"),
            "{ok}"
        );
        assert!(ok.ends_with("published-bytes"), "{ok}");
        assert_eq!(*calls.lock().unwrap(), 1);

        let booking_alias = send(
            "GET /api/public/holdings/acme/media-publications/pub-1/content HTTP/1.1\r\nHost: booking-dev-erpx.jesadakorn.com\r\nConnection: close\r\n\r\n"
                .into(),
        )
        .await;
        assert!(booking_alias.contains(" 200 "), "{booking_alias}");
        assert!(booking_alias.ends_with("published-bytes"), "{booking_alias}");
        assert_eq!(*calls.lock().unwrap(), 2);

        let booking_wrong_slug = send(
            "GET /api/public/holdings/northstar/media-publications/pub-1/content HTTP/1.1\r\nHost: booking-dev-erpx.jesadakorn.com\r\nConnection: close\r\n\r\n"
                .into(),
        )
        .await;
        assert!(booking_wrong_slug.contains(" 404 "), "{booking_wrong_slug}");

        let forms_alias = send(
            "GET /api/public/holdings/acme/media-publications/pub-1/content HTTP/1.1\r\nHost: forms-dev-erpx.jesadakorn.com\r\nConnection: close\r\n\r\n"
                .into(),
        )
        .await;
        assert!(forms_alias.contains(" 200 "), "{forms_alias}");
        assert!(forms_alias.ends_with("published-bytes"), "{forms_alias}");
        assert_eq!(*calls.lock().unwrap(), 3);

        let forms_wrong_slug = send(
            "GET /api/public/holdings/northstar/media-publications/pub-1/content HTTP/1.1\r\nHost: forms-dev-erpx.jesadakorn.com\r\nConnection: close\r\n\r\n"
                .into(),
        )
        .await;
        assert!(forms_wrong_slug.contains(" 404 "), "{forms_wrong_slug}");

        let wrong_host = send(
            "GET /api/public/holdings/acme/media-publications/pub-1/content HTTP/1.1\r\nHost: northstar.jesadakorn.com\r\nConnection: close\r\n\r\n"
                .into(),
        )
        .await;
        assert!(wrong_host.contains(" 404 "), "{wrong_host}");
        let wrong_slug = send(
            "GET /api/public/holdings/northstar/media-publications/pub-1/content HTTP/1.1\r\nHost: acme.jesadakorn.com\r\nConnection: close\r\n\r\n"
                .into(),
        )
        .await;
        assert!(wrong_slug.contains(" 404 "), "{wrong_slug}");
        assert_eq!(*calls.lock().unwrap(), 3, "gated requests never reach the reader");
    }

    #[tokio::test]
    async fn router_maps_reader_errors_to_retained_codes() {
        let reader = Arc::new(FakeReader {
            result: Err(file_unavailable()),
            calls: Arc::new(Mutex::new(0)),
        });
        let router = public_content_router_with_readers(vec![(
            target(),
            reader,
            Arc::new(FakeFiles),
        )])
        .expect("router");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router)
                .await;
        });
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream
            .write_all(b"GET /api/public/holdings/acme/media-publications/pub-1/content HTTP/1.1\r\nHost: acme.jesadakorn.com\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains(" 503 "), "{text}");
        assert!(text.contains("FILE_UNAVAILABLE"), "{text}");
    }
}
