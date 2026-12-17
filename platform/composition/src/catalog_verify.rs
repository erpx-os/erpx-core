use std::{
    fs::File,
    io::Read,
    path::PathBuf,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    Json, Router,
    body::Body,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use erpx_catalog::{
    Ed25519Trust, Manifest, ProductId, TrustError, TrustPort, TrustSnapshot, TrustedEntry,
};
use serde::{Deserialize, Serialize};

pub const PATH: &str = "/api/v1/catalog/verify";
pub const TRUST_ENV: &str = "ERPX_CATALOG_TRUST_CONFIG";
pub const MAX_BODY: usize = 1_048_576;
const MAX_CONFIG: usize = 1_048_576;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub manifest: serde_json::Value,
    pub package_b64: String,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Valid,
    Revoked,
    Expired,
    DigestMismatch,
    BadSignature,
    UnknownSigner,
    InvalidManifest,
}

#[derive(Debug, Serialize)]
pub struct Output {
    pub verdict: Verdict,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub product_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

struct Cfg {
    path: Option<PathBuf>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    issued_at_unix: u64,
    max_age_secs: u64,
    entries: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    publisher: String,
    owner: String,
    product_id: String,
    public_key_hex: String,
    #[serde(default)]
    revoked: bool,
    #[serde(default)]
    expires_at_unix: Option<u64>,
}

enum Fail {
    Unavailable,
    Invalid,
    Stale,
}

pub fn router() -> Router {
    with(None)
}

pub fn router_with_path(path: PathBuf) -> Router {
    with(Some(path))
}

fn with(path: Option<PathBuf>) -> Router {
    Router::new()
        .route(PATH, post(verify))
        .with_state(Arc::new(Cfg { path }))
}

async fn verify(State(cfg): State<Arc<Cfg>>, body: Body) -> Response {
    let bytes = match axum::body::to_bytes(body, MAX_BODY).await {
        Ok(bytes) => bytes,
        Err(_) => {
            return fail(
                StatusCode::PAYLOAD_TOO_LARGE,
                "BODY_TOO_LARGE",
                "The verification request is too large.",
            );
        }
    };
    let input: Input = match serde_json::from_slice(&bytes) {
        Ok(input) => input,
        Err(_) => {
            return fail(
                StatusCode::BAD_REQUEST,
                "INVALID_REQUEST",
                "The verification request is invalid.",
            );
        }
    };
    let package = match STANDARD.decode(input.package_b64.as_bytes()) {
        Ok(package) => package,
        Err(_) => {
            return fail(
                StatusCode::BAD_REQUEST,
                "INVALID_REQUEST",
                "The verification request is invalid.",
            );
        }
    };
    let (entries, trust, now) = match load(&cfg) {
        Ok(loaded) => loaded,
        Err(error) => return error.response(),
    };
    let manifest: Manifest = match serde_json::from_value(input.manifest) {
        Ok(manifest) => manifest,
        Err(_) => return out(Verdict::InvalidManifest, None),
    };
    if manifest.validate().is_err() {
        return out(Verdict::InvalidManifest, None);
    }
    let pinned: Vec<&TrustedEntry> = entries
        .iter()
        .filter(|entry| {
            entry.publisher == manifest.publisher
                && entry.owner == manifest.owner
                && entry.product_id == manifest.product_id
        })
        .collect();
    if pinned.is_empty() {
        return out(Verdict::UnknownSigner, Some(&manifest));
    }
    if pinned.iter().any(|entry| entry.revoked) {
        return out(Verdict::Revoked, Some(&manifest));
    }
    if pinned
        .iter()
        .all(|entry| entry.expires_at.is_some_and(|expires_at| now >= expires_at))
    {
        return out(Verdict::Expired, Some(&manifest));
    }
    let verdict = match trust.package(&package).verify(&manifest) {
        Ok(_) => Verdict::Valid,
        Err(TrustError::DigestMismatch) => Verdict::DigestMismatch,
        Err(TrustError::Revoked) => Verdict::Revoked,
        Err(TrustError::Expired) => Verdict::Expired,
        Err(TrustError::Unsigned | TrustError::UnknownSigner(_)) => Verdict::BadSignature,
    };
    out(verdict, Some(&manifest))
}

fn load(cfg: &Cfg) -> Result<(Vec<TrustedEntry>, Ed25519Trust, u64), Fail> {
    let path = match &cfg.path {
        Some(path) => path.clone(),
        None => match std::env::var(TRUST_ENV) {
            Ok(value) if !value.is_empty() => PathBuf::from(value),
            _ => return Err(Fail::Unavailable),
        },
    };
    let mut file = File::open(path).map_err(|_| Fail::Unavailable)?;
    let mut raw = Vec::new();
    file.by_ref()
        .take(MAX_CONFIG as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(|_| Fail::Unavailable)?;
    if raw.len() > MAX_CONFIG {
        return Err(Fail::Invalid);
    }
    let snapshot: Snapshot = serde_json::from_slice(&raw).map_err(|_| Fail::Invalid)?;
    let mut entries = Vec::with_capacity(snapshot.entries.len());
    for entry in snapshot.entries {
        let valid_text = |value: &str| {
            !value.is_empty()
                && value.chars().count() <= 512
                && !value.chars().any(char::is_control)
        };
        if !valid_text(&entry.publisher) || !valid_text(&entry.owner) {
            return Err(Fail::Invalid);
        }
        let product_id = ProductId::new(entry.product_id).map_err(|_| Fail::Invalid)?;
        let mut trusted = TrustedEntry::new(
            entry.publisher,
            entry.owner,
            product_id,
            &entry.public_key_hex,
        )
        .map_err(|_| Fail::Invalid)?;
        if entry.revoked {
            trusted = trusted.revoked();
        }
        if let Some(expires_at) = entry.expires_at_unix {
            trusted = trusted.expires_at(expires_at);
        }
        entries.push(trusted);
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .map_err(|_| Fail::Stale)?;
    let trust = Ed25519Trust::from_snapshot(
        TrustSnapshot::new(
            entries.clone(),
            snapshot.issued_at_unix,
            snapshot.max_age_secs,
        ),
        now,
    )
    .map_err(|_| Fail::Stale)?;
    Ok((entries, trust, now))
}

fn out(verdict: Verdict, manifest: Option<&Manifest>) -> Response {
    let output = Output {
        verdict,
        product_id: manifest.map(|manifest| manifest.product_id.to_string()),
        publisher: manifest.map(|manifest| manifest.publisher.clone()),
        version: manifest.map(|manifest| manifest.version.to_string()),
    };
    (StatusCode::OK, Json(output)).into_response()
}

fn fail(status: StatusCode, code: &'static str, message: &'static str) -> Response {
    (
        status,
        Json(serde_json::json!({"error": {"code": code, "message": message}})),
    )
        .into_response()
}

impl Fail {
    fn response(self) -> Response {
        match self {
            Self::Unavailable => fail(
                StatusCode::SERVICE_UNAVAILABLE,
                "TRUST_CONFIG_UNAVAILABLE",
                "Catalog trust configuration is unavailable.",
            ),
            Self::Invalid => fail(
                StatusCode::SERVICE_UNAVAILABLE,
                "TRUST_CONFIG_INVALID",
                "Catalog trust configuration is invalid.",
            ),
            Self::Stale => fail(
                StatusCode::SERVICE_UNAVAILABLE,
                "TRUST_SNAPSHOT_STALE",
                "Catalog trust snapshot is stale.",
            ),
        }
    }
}
