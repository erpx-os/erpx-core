//! Owner-local HTTP ingress for the native Legal upload subpaths:
//! `POST /legal/upload/{id}` (raw bytes), `POST
//! /legal/items/{id}/executed-copies` (multipart) and `POST
//! /legal/documents/{id}/ocr|verify`.
//!
//! Transport facts only: exact registered Holding target, Origin,
//! idempotency key, retained body bounds (10 MiB raw, 10 MiB + 64 KiB
//! multipart), the `X-Record-Version`/`X-File-Name` headers, bounded
//! multipart field extraction and owner error mapping. Composition
//! resolves the Account session to `LegalAuxiliaryActor`, binds the
//! Files staging ports, and calls the `execute_*_upload` pool entries
//! in `postgres_legal_uploads`. There is no multipart dependency in
//! this crate's graph, so the executed-copies form is parsed here with
//! a strict bounded splitter over the retained fields (`file`,
//! `metadata`, `expectedVersion`).
use crate::domain::{auxiliary::LegalAuxiliaryActor, legal_records::sha256_hex};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, post,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, Clock, CommandKey, FailureKind};
use serde::Serialize;
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub const UPLOAD_BODY_LIMIT: usize = 10 * 1024 * 1024;
pub const MULTIPART_BODY_LIMIT: usize = 10 * 1024 * 1024 + 65536;
pub const METADATA_CHAR_LIMIT: usize = 30_000;
const MULTIPART_PART_LIMIT: usize = 16;

pub struct LegalUploadsHttpSessionRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// One upload subpath command transported to the backend.
#[derive(Clone, Debug)]
pub enum LegalUploadHttpCommand<'a> {
    Document {
        id: &'a str,
        expected_version: i64,
        name: &'a str,
        media_type: &'a str,
        bytes: &'a [u8],
    },
    ExecutedCopy {
        id: &'a str,
        expected_version: i64,
        metadata: &'a Value,
        name: &'a str,
        media_type: &'a str,
        bytes: &'a [u8],
    },
    Inspect {
        document_id: &'a str,
        kind: &'a str,
    },
}

pub struct LegalUploadsHttpCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub actor: &'a LegalAuxiliaryActor,
    pub pool: &'a DatabasePool,
    pub now: i64,
    pub key: &'a CommandKey,
    pub request_hash: &'a str,
    pub command: &'a LegalUploadHttpCommand<'a>,
}

pub type LegalUploadsHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Value, BusinessError>> + Send + 'a>>;
pub type LegalUploadsActorFuture<'a> =
    Pin<Box<dyn Future<Output = Result<LegalAuxiliaryActor, BusinessError>> + Send + 'a>>;

/// Composition implements both methods. `resolve_actor` derives the
/// current actor from the Account proof; `command` calls the matching
/// `execute_*` pool entry with its bound staging ports.
pub trait LegalUploadsHttpBackend: Send + Sync {
    fn resolve_actor<'a>(
        &'a self,
        request: LegalUploadsHttpSessionRequest<'a>,
    ) -> LegalUploadsActorFuture<'a>;
    fn command<'a>(
        &'a self,
        request: LegalUploadsHttpCommandRequest<'a>,
    ) -> LegalUploadsHttpFuture<'a>;
}

pub struct LegalUploadsHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub pool: DatabasePool,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub backend: Arc<dyn LegalUploadsHttpBackend>,
}

#[derive(Debug, Serialize)]
pub struct LegalUploadsCommandReply {
    pub data: Value,
}

pub struct LegalUploadsHttpService {
    targets: BTreeMap<(String, String), LegalUploadsHttpTarget>,
}

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, "LEGAL_INVALID", message)
}

fn malformed(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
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

fn private_json(value: &impl Serialize) -> Response {
    let mut response = (StatusCode::OK, Json(value)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed(
            "LEGAL_REQUEST_INVALID",
            "Use one unambiguous request header value.",
        ));
    }
    first
        .map(|value| {
            value
                .to_str()
                .map_err(|_| malformed("LEGAL_REQUEST_INVALID", "Use a valid request header."))
        })
        .transpose()
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

/// Origin and Idempotency-Key gate shared by all three subpaths.
fn parse_common(expected_origin: &str, headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
    let origin = unique_header(headers, header::ORIGIN)?;
    if origin != Some(expected_origin) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    match unique_header(headers, HeaderName::from_static("idempotency-key"))? {
        Some(key) => CommandKey::new(key),
        None => Err(BusinessError::new(
            FailureKind::InvalidInput,
            "COMMAND_KEY_REQUIRED",
            "Idempotency-Key is required.",
        )),
    }
}

fn parse_version_header(value: Option<&str>) -> Result<i64, BusinessError> {
    value
        .and_then(|value| value.trim().parse::<i64>().ok())
        .filter(|version| *version > 0)
        .ok_or_else(|| invalid("Use a valid Legal record version."))
}

/// `decodeURIComponent` parity: percent-decoded UTF-8, `+` stays literal.
fn percent_decode(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = bytes
                .get(index + 1..index + 3)
                .ok_or_else(|| invalid("Use a valid Legal file name."))?;
            let hex = std::str::from_utf8(hex)
                .ok()
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
                .ok_or_else(|| invalid("Use a valid Legal file name."))?;
            out.push(hex);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).map_err(|_| invalid("Use a valid Legal file name."))
}

/// The retained executed-copies form fields.
#[derive(Debug)]
pub struct MultipartUpload {
    pub file_name: String,
    pub file_media_type: String,
    pub file_bytes: Vec<u8>,
    pub metadata: Value,
    pub expected_version: i64,
}

fn find_subslice(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    let last = haystack.len() - needle.len();
    let mut index = from;
    while index <= last {
        if &haystack[index..index + needle.len()] == needle {
            return Some(index);
        }
        index += 1;
    }
    None
}

fn disposition_param(disposition: &str, param: &str) -> Option<String> {
    let needle = format!("{param}=");
    let start = disposition.find(&needle)? + needle.len();
    let rest = &disposition[start..];
    if let Some(quoted) = rest.strip_prefix('"') {
        let end = quoted.find('"')?;
        Some(quoted[..end].to_owned())
    } else {
        let end = rest.find(';').unwrap_or(rest.len());
        Some(rest[..end].trim().to_owned())
    }
}

/// Strict bounded multipart extraction for the executed-copies form:
/// one `file` part with a filename, one `metadata` JSON text part and
/// one `expectedVersion` text part. Any other shape fails with the
/// retained route's errors.
pub fn parse_multipart(body: &[u8], content_type: &str) -> Result<MultipartUpload, BusinessError> {
    if !content_type.starts_with("multipart/form-data;") {
        return Err(malformed(
            "MULTIPART_REQUIRED",
            "Choose a signed PDF or scanned image.",
        ));
    }
    let boundary = content_type
        .split(';')
        .find_map(|part| part.trim().strip_prefix("boundary="))
        .map(|value| value.trim().trim_matches('"'))
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            malformed(
                "MULTIPART_REQUIRED",
                "Choose a signed PDF or scanned image.",
            )
        })?;
    let marker = format!("--{boundary}");
    let mut parts: Vec<(String, Option<String>, String, Vec<u8>)> = Vec::new();
    let mut cursor = 0;
    while let Some(start) = find_subslice(body, marker.as_bytes(), cursor) {
        let after = start + marker.len();
        if body[after..].starts_with(b"--") {
            break;
        }
        let segment_start = if body[after..].starts_with(b"\r\n") {
            after + 2
        } else if body[after..].starts_with(b"\n") {
            after + 1
        } else {
            break;
        };
        let Some(next) = find_subslice(body, marker.as_bytes(), segment_start) else {
            break;
        };
        let mut segment = &body[segment_start..next];
        if segment.ends_with(b"\r\n") {
            segment = &segment[..segment.len() - 2];
        } else if segment.ends_with(b"\n") {
            segment = &segment[..segment.len() - 1];
        }
        let header_end = find_subslice(segment, b"\r\n\r\n", 0)
            .map(|end| (end, 4))
            .or_else(|| find_subslice(segment, b"\n\n", 0).map(|end| (end, 2)));
        let Some((header_end, separator_len)) = header_end else {
            break;
        };
        let headers = String::from_utf8_lossy(&segment[..header_end]).into_owned();
        let part_body = segment[header_end + separator_len..].to_vec();
        let mut name: Option<String> = None;
        let mut filename: Option<String> = None;
        let mut media_type = String::new();
        for line in headers.lines() {
            if let Some((key, value)) = line.split_once(':') {
                let value = value.trim();
                match key.trim().to_lowercase().as_str() {
                    "content-disposition" => {
                        name = disposition_param(value, "name");
                        filename = disposition_param(value, "filename");
                    }
                    "content-type" => media_type = value.to_owned(),
                    _ => {}
                }
            }
        }
        if let Some(name) = name {
            parts.push((name, filename, media_type, part_body));
            if parts.len() > MULTIPART_PART_LIMIT {
                return Err(invalid("Use a valid Legal executed-copy upload."));
            }
        }
        cursor = next;
    }
    let metadata_required = || {
        malformed(
            "EXECUTED_METADATA_REQUIRED",
            "Supply the signed file and its signing details.",
        )
    };
    let file = parts
        .iter()
        .find(|(name, filename, _, _)| name == "file" && filename.is_some())
        .ok_or_else(metadata_required)?;
    let metadata_text = parts
        .iter()
        .find(|(name, _, _, _)| name == "metadata")
        .map(|(_, _, _, bytes)| String::from_utf8_lossy(bytes).into_owned())
        .ok_or_else(metadata_required)?;
    if metadata_text.chars().count() > METADATA_CHAR_LIMIT {
        return Err(metadata_required());
    }
    let metadata: Value = serde_json::from_str(&metadata_text)
        .map_err(|_| malformed("INVALID_JSON", "Signing details are invalid."))?;
    let expected_version = parts
        .iter()
        .find(|(name, _, _, _)| name == "expectedVersion")
        .map(|(_, _, _, bytes)| String::from_utf8_lossy(bytes).into_owned())
        .ok_or_else(|| invalid("Use a valid Legal record version."))?;
    let expected_version = expected_version
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|version| *version > 0)
        .ok_or_else(|| invalid("Use a valid Legal record version."))?;
    Ok(MultipartUpload {
        file_name: file.1.clone().unwrap_or_default(),
        file_media_type: file.2.clone(),
        file_bytes: file.3.clone(),
        metadata,
        expected_version,
    })
}

struct UploadRun<'a> {
    target: &'a LegalUploadsHttpTarget,
    host: &'a str,
    holding_slug: &'a str,
    headers: &'a HeaderMap,
    key: &'a CommandKey,
    request_hash: &'a str,
    command: &'a LegalUploadHttpCommand<'a>,
}

impl LegalUploadsHttpService {
    pub fn new(targets: Vec<LegalUploadsHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            let key = (target.host.clone(), target.holding_slug.clone());
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || !valid_origin(&target.origin)
                || configured.contains_key(&key)
            {
                return Err(BusinessError::invalid(
                    "LEGAL_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
            configured.insert(key, target);
        }
        Ok(Self {
            targets: configured,
        })
    }

    fn target<'a>(
        &'a self,
        host: &str,
        holding_slug: &str,
        headers: &HeaderMap,
    ) -> Result<&'a LegalUploadsHttpTarget, BusinessError> {
        self.targets
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .or_else(|| {
                unique_header(headers, header::HOST)
                    .ok()
                    .flatten()
                    .and_then(|registered| {
                        self.targets
                            .get(&(registered.to_owned(), holding_slug.to_owned()))
                    })
            })
            .ok_or_else(|| BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found."))
    }

    async fn run(&self, req: UploadRun<'_>) -> Response {
        let UploadRun {
            target,
            host,
            holding_slug,
            headers,
            key,
            request_hash,
            command,
        } = req;
        let actor = match target
            .backend
            .resolve_actor(LegalUploadsHttpSessionRequest {
                host,
                holding_slug,
                headers,
            })
            .await
        {
            Ok(actor) => actor,
            Err(error) => return error_response(error),
        };
        let now = target.clock.now().get();
        match target
            .backend
            .command(LegalUploadsHttpCommandRequest {
                host,
                holding_slug,
                headers,
                actor: &actor,
                pool: &target.pool,
                now,
                key,
                request_hash,
                command,
            })
            .await
        {
            Ok(data) => private_json(&LegalUploadsCommandReply { data }),
            Err(error) => error_response(error),
        }
    }

    /// `POST /legal/upload/{id}`: raw bytes with `X-Record-Version` and
    /// `X-File-Name` headers; the named media type is `Content-Type`.
    #[allow(clippy::too_many_arguments)]
    pub async fn document(
        &self,
        host: &str,
        holding_slug: &str,
        headers: &HeaderMap,
        id: &str,
        version_header: Option<&str>,
        name_header: Option<&str>,
        media_type: Option<&str>,
        body: &[u8],
    ) -> Response {
        let target = match self.target(host, holding_slug, headers) {
            Ok(target) => target,
            Err(error) => return error_response(error),
        };
        let key = match parse_common(&target.origin, headers) {
            Ok(key) => key,
            Err(error) => return error_response(error),
        };
        if body.len() > UPLOAD_BODY_LIMIT {
            return error_response(BusinessError::new(
                FailureKind::InvalidInput,
                "BODY_TOO_LARGE",
                "Use a smaller Legal request.",
            ));
        }
        let expected_version = match parse_version_header(version_header) {
            Ok(version) => version,
            Err(error) => return error_response(error),
        };
        let name = match name_header {
            Some(value) => match percent_decode(value) {
                Ok(name) => name,
                Err(error) => return error_response(error),
            },
            None => "Document".to_owned(),
        };
        let request_hash = sha256_hex(body);
        let command = LegalUploadHttpCommand::Document {
            id,
            expected_version,
            name: &name,
            media_type: media_type.unwrap_or_default(),
            bytes: body,
        };
        self.run(UploadRun {
            target,
            host,
            holding_slug,
            headers,
            key: &key,
            request_hash: &request_hash,
            command: &command,
        })
        .await
    }

    /// `POST /legal/items/{id}/executed-copies`: bounded multipart with
    /// `file`, `metadata` and `expectedVersion` fields.
    pub async fn executed(
        &self,
        host: &str,
        holding_slug: &str,
        headers: &HeaderMap,
        id: &str,
        content_type: Option<&str>,
        body: &[u8],
    ) -> Response {
        let target = match self.target(host, holding_slug, headers) {
            Ok(target) => target,
            Err(error) => return error_response(error),
        };
        let key = match parse_common(&target.origin, headers) {
            Ok(key) => key,
            Err(error) => return error_response(error),
        };
        if body.len() > MULTIPART_BODY_LIMIT {
            return error_response(BusinessError::new(
                FailureKind::InvalidInput,
                "BODY_TOO_LARGE",
                "Use a smaller Legal request.",
            ));
        }
        let parsed = match parse_multipart(body, content_type.unwrap_or_default()) {
            Ok(parsed) => parsed,
            Err(error) => return error_response(error),
        };
        let request_hash = sha256_hex(body);
        let command = LegalUploadHttpCommand::ExecutedCopy {
            id,
            expected_version: parsed.expected_version,
            metadata: &parsed.metadata,
            name: &parsed.file_name,
            media_type: &parsed.file_media_type,
            bytes: &parsed.file_bytes,
        };
        self.run(UploadRun {
            target,
            host,
            holding_slug,
            headers,
            key: &key,
            request_hash: &request_hash,
            command: &command,
        })
        .await
    }

    /// `POST /legal/documents/{id}/ocr|verify`: queue an inspection job
    /// for the document's owning record.
    pub async fn inspect(
        &self,
        host: &str,
        holding_slug: &str,
        headers: &HeaderMap,
        document_id: &str,
        kind: &str,
    ) -> Response {
        let target = match self.target(host, holding_slug, headers) {
            Ok(target) => target,
            Err(error) => return error_response(error),
        };
        if !matches!(kind, "ocr" | "verify") {
            return error_response(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Unknown Legal action.",
            ));
        }
        let key = match parse_common(&target.origin, headers) {
            Ok(key) => key,
            Err(error) => return error_response(error),
        };
        let request_hash = sha256_hex(format!("{document_id}:{kind}").as_bytes());
        let command = LegalUploadHttpCommand::Inspect { document_id, kind };
        self.run(UploadRun {
            target,
            host,
            holding_slug,
            headers,
            key: &key,
            request_hash: &request_hash,
            command: &command,
        })
        .await
    }
}

struct LegalUploadsHttpState {
    service: Arc<LegalUploadsHttpService>,
}

fn header_text(headers: &HeaderMap, name: HeaderName) -> Option<String> {
    unique_header(headers, name)
        .ok()
        .flatten()
        .map(str::to_owned)
}

fn host_of(headers: &HeaderMap) -> String {
    header_text(headers, header::HOST).unwrap_or_default()
}

async fn document_handler(
    State(state): State<Arc<LegalUploadsHttpState>>,
    Path((holding_slug, id)): Path<(String, String)>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let body = match to_bytes(request.into_body(), UPLOAD_BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => {
            return error_response(BusinessError::new(
                FailureKind::InvalidInput,
                "BODY_TOO_LARGE",
                "Use a smaller Legal request.",
            ));
        }
    };
    let version = header_text(&headers, HeaderName::from_static("x-record-version"));
    let name = header_text(&headers, HeaderName::from_static("x-file-name"));
    let media_type = header_text(&headers, header::CONTENT_TYPE);
    state
        .service
        .document(
            &host_of(&headers),
            &holding_slug,
            &headers,
            &id,
            version.as_deref(),
            name.as_deref(),
            media_type.as_deref(),
            &body,
        )
        .await
}

async fn executed_handler(
    State(state): State<Arc<LegalUploadsHttpState>>,
    Path((holding_slug, id)): Path<(String, String)>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let body = match to_bytes(request.into_body(), MULTIPART_BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => {
            return error_response(BusinessError::new(
                FailureKind::InvalidInput,
                "BODY_TOO_LARGE",
                "Use a smaller Legal request.",
            ));
        }
    };
    let content_type = header_text(&headers, header::CONTENT_TYPE);
    state
        .service
        .executed(
            &host_of(&headers),
            &holding_slug,
            &headers,
            &id,
            content_type.as_deref(),
            &body,
        )
        .await
}

async fn inspect_handler(
    State(state): State<Arc<LegalUploadsHttpState>>,
    Path((holding_slug, document_id, kind)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    state
        .service
        .inspect(
            &host_of(&headers),
            &holding_slug,
            &headers,
            &document_id,
            &kind,
        )
        .await
}

/// Mount point for composition: the three retained upload subpaths.
pub fn legal_uploads_router(targets: Vec<LegalUploadsHttpTarget>) -> Result<Router, BusinessError> {
    let service = Arc::new(LegalUploadsHttpService::new(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/legal/upload/{id}",
            post(document_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/legal/items/{id}/executed-copies",
            post(executed_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/legal/documents/{id}/{kind}",
            post(inspect_handler),
        )
        .with_state(Arc::new(LegalUploadsHttpState { service })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn multipart_body() -> Vec<u8> {
        let boundary = "test-boundary";
        let mut body = Vec::new();
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            b"Content-Disposition: form-data; name=\"file\"; filename=\"Signed.PDF\"\r\nContent-Type: application/pdf\r\n\r\n",
        );
        body.extend_from_slice(b"%PDF-bytes");
        body.extend_from_slice(format!("\r\n--{boundary}\r\n").as_bytes());
        body.extend_from_slice(b"Content-Disposition: form-data; name=\"metadata\"\r\n\r\n");
        body.extend_from_slice(b"{\"signer\":\"Acme\"}");
        body.extend_from_slice(format!("\r\n--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            b"Content-Disposition: form-data; name=\"expectedVersion\"\r\n\r\n4",
        );
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        body
    }

    #[test]
    fn multipart_extracts_file_metadata_and_version() {
        let parsed = parse_multipart(
            &multipart_body(),
            "multipart/form-data; boundary=test-boundary",
        )
        .unwrap();
        assert_eq!(parsed.file_name, "Signed.PDF");
        assert_eq!(parsed.file_media_type, "application/pdf");
        assert_eq!(parsed.file_bytes, b"%PDF-bytes");
        assert_eq!(parsed.metadata["signer"], "Acme");
        assert_eq!(parsed.expected_version, 4);
    }

    #[test]
    fn multipart_rejects_non_multipart_and_bad_metadata() {
        let not_multipart = parse_multipart(b"{}", "application/json").unwrap_err();
        assert_eq!(not_multipart.code, "MULTIPART_REQUIRED");
        let missing = parse_multipart(
            b"--b\r\nContent-Disposition: form-data; name=\"metadata\"\r\n\r\n{}\r\n--b--\r\n",
            "multipart/form-data; boundary=b",
        )
        .unwrap_err();
        assert_eq!(missing.code, "EXECUTED_METADATA_REQUIRED");
    }

    #[test]
    fn version_header_and_percent_decoding_follow_the_route() {
        assert_eq!(parse_version_header(Some("7")).unwrap(), 7);
        assert!(parse_version_header(None).is_err());
        assert!(parse_version_header(Some("0")).is_err());
        assert!(parse_version_header(Some("NaN")).is_err());
        assert_eq!(
            percent_decode("signed%20copy%2Epdf").unwrap(),
            "signed copy.pdf"
        );
        assert_eq!(percent_decode("a+b.pdf").unwrap(), "a+b.pdf");
        assert!(percent_decode("%zz").is_err());
    }

    #[tokio::test]
    async fn unregistered_targets_fail_closed() {
        let service = LegalUploadsHttpService::new(vec![]).unwrap();
        let headers = HeaderMap::new();
        let response = service
            .inspect("acme.example", "acme", &headers, "doc-1", "ocr")
            .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
}
