use std::{
    fs::File,
    io::Read,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    Json, Router,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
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
    denied_router()
}

pub fn router_with_path(_path: PathBuf) -> Router {
    denied_router()
}

fn denied_router() -> Router {
    Router::new().route(PATH, post(legacy_denied))
}

async fn legacy_denied() -> Response {
    fail(
        StatusCode::SERVICE_UNAVAILABLE,
        "CATALOG_VERIFY_LEGACY_UNAVAILABLE",
        "Catalog verification requires an authenticated session.",
    )
}

fn core(cfg: &Cfg, manifest: &Manifest, package: &[u8]) -> Response {
    let (entries, trust, now) = match load(cfg) {
        Ok(loaded) => loaded,
        Err(error) => return error.response(),
    };
    let pinned: Vec<&TrustedEntry> = entries
        .iter()
        .filter(|entry| {
            entry.publisher == manifest.publisher
                && entry.owner == manifest.owner
                && entry.product_id == manifest.product_id
        })
        .collect();
    if pinned.is_empty() {
        return out(Verdict::UnknownSigner, Some(manifest));
    }
    if pinned.iter().any(|entry| entry.revoked) {
        return out(Verdict::Revoked, Some(manifest));
    }
    if pinned
        .iter()
        .all(|entry| entry.expires_at.is_some_and(|expires_at| now >= expires_at))
    {
        return out(Verdict::Expired, Some(manifest));
    }
    let verdict = match trust.package(package).verify(manifest) {
        Ok(_) => Verdict::Valid,
        Err(TrustError::DigestMismatch) => Verdict::DigestMismatch,
        Err(TrustError::Revoked) => Verdict::Revoked,
        Err(TrustError::Expired) => Verdict::Expired,
        Err(TrustError::Unsigned | TrustError::UnknownSigner(_)) => Verdict::BadSignature,
    };
    out(verdict, Some(manifest))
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

#[cfg(all(feature = "private-field-api", feature = "existing-business"))]
mod bound {
    use super::{Cfg, Input, Manifest, PATH, Verdict, core, fail, out};
    use crate::http_scope::BusinessScopeSlugs;
    use axum::{
        extract::{Request, State},
        http::{HeaderMap, StatusCode, header},
        routing::post,
    };
    use base64::{Engine, engine::general_purpose::STANDARD};
    use erpx_identity_access_server::public::{
        AccountPolicy, RequestAudience,
        account_inbound_http::parse_inbound_account_request,
        effective_authority::{
            HoldingWorkAuthorizer, HoldingWorkSourcePreparation, WorkAuthorizationRequest,
            WorkPermissionRequirement,
        },
        work_context::{HoldingWorkContextInspector, HoldingWorkspaceRequest},
    };
    use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
    use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, HoldingId};
    use sqlx::PgConnection;
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;

    pub struct CatalogVerifyTarget {
        pub host: String,
        pub holding_id: HoldingId,
        pub authorizer: Arc<HoldingWorkAuthorizer>,
        pub inspector: Arc<HoldingWorkContextInspector>,
    }

    struct BoundTarget {
        holding_id: HoldingId,
        authorizer: Arc<HoldingWorkAuthorizer>,
        inspector: Arc<HoldingWorkContextInspector>,
    }

    struct BoundState {
        cfg: Arc<Cfg>,
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        targets: BTreeMap<String, BoundTarget>,
    }

    struct Facts {
        holding_id: HoldingId,
        company_id: CompanyId,
        permissions: BTreeSet<String>,
    }

    #[derive(Clone)]
    struct NoSources;

    impl HoldingWorkSourcePreparation for NoSources {
        fn prepare<'c>(
            &'c self,
            _: &'c mut PgConnection,
        ) -> PgWorkFuture<'c, (), BusinessError> {
            Box::pin(async { Ok(()) })
        }
    }

    pub fn router_for_holdings(
        targets: Vec<CatalogVerifyTarget>,
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
    ) -> Result<axum::Router, BusinessError> {
        let mut map = BTreeMap::new();
        for target in targets {
            let bound = BoundTarget {
                holding_id: target.holding_id,
                authorizer: target.authorizer,
                inspector: target.inspector,
            };
            if map.insert(target.host, bound).is_some() {
                return Err(BusinessError::invalid(
                    "CATALOG_VERIFY_CONFIG_INVALID",
                    "Use exact distinct Holding hosts.",
                ));
            }
        }
        Ok(axum::Router::new()
            .route(PATH, post(verify_bound))
            .with_state(Arc::new(BoundState {
                cfg: Arc::new(Cfg { path: None }),
                policy,
                scopes,
                targets: map,
            })))
    }

    fn not_found() -> BusinessError {
        BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
    }

    fn unauthenticated() -> BusinessError {
        BusinessError::new(
            FailureKind::Unauthenticated,
            "UNAUTHENTICATED",
            "Sign in to continue.",
        )
    }

    fn changed() -> BusinessError {
        BusinessError::new(
            FailureKind::Conflict,
            "WORK_CONTEXT_CHANGED",
            "Your work role changed. Reload and review before retrying.",
        )
    }

    fn denied() -> axum::response::Response {
        fail(
            StatusCode::FORBIDDEN,
            "CATALOG_ACCESS_DENIED",
            "Your current role cannot verify this catalog package.",
        )
    }

    fn business_response(error: BusinessError) -> axum::response::Response {
        let status = match error.kind {
            FailureKind::InvalidInput => StatusCode::BAD_REQUEST,
            FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
            FailureKind::Forbidden => StatusCode::FORBIDDEN,
            FailureKind::NotFound => StatusCode::NOT_FOUND,
            FailureKind::Conflict => StatusCode::CONFLICT,
            FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        };
        fail(status, error.code, error.message)
    }

    fn tx_business(error: PgTransactionError<BusinessError>) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => BusinessError::new(
                FailureKind::Unavailable,
                "CATALOG_AUTHORITY_UNAVAILABLE",
                "Catalog authorization is unavailable.",
            ),
        }
    }

    fn company_selector(headers: &HeaderMap, holding_id: &str) -> Option<CompanyId> {
        let cookie = format!("erpx_company_{holding_id}=");
        let from_cookie = headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(';'))
            .map(str::trim)
            .find_map(|pair| pair.strip_prefix(cookie.as_str()))
            .filter(|value| !value.is_empty());
        let value = from_cookie.or_else(|| {
            headers
                .get("x-erpx-requested-company")
                .and_then(|value| value.to_str().ok())
        })?;
        CompanyId::new(value).ok()
    }

    async fn verify_bound(
        State(state): State<Arc<BoundState>>,
        request: Request,
    ) -> axum::response::Response {
        let headers = request.headers().clone();
        let inbound = match parse_inbound_account_request(&state.policy, &headers) {
            Ok(inbound) => inbound,
            Err(error) => return business_response(error),
        };
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return business_response(not_found());
        }
        let host = inbound.host().to_owned();
        let Some(target) = state.targets.get(&host) else {
            return business_response(not_found());
        };
        let holding_id = target.holding_id.clone();
        let authorizer = target.authorizer.clone();
        let inspector = target.inspector.clone();
        let proof = inbound.into_proof();
        if proof.active.is_none() {
            return business_response(unauthenticated());
        }
        let company = match company_selector(&headers, holding_id.as_str()) {
            Some(company) => company,
            None => {
                let result = inspector
                    .with_holding_account(&host, proof, NoSources, |_, _| {
                        Box::pin(async { Ok(()) })
                    })
                    .await;
                return match result {
                    Ok(()) => business_response(changed()),
                    Err(error) => business_response(tx_business(error)),
                };
            }
        };
        let (branch, department) = match state.scopes.slugs(&headers) {
            Ok(slugs) => slugs,
            Err(error) => return business_response(error),
        };
        let facts = match authorizer
            .execute(
                &host,
                proof,
                HoldingWorkspaceRequest {
                    company_id: company,
                    branch_slug: branch,
                    department_slug: department,
                    expected: None,
                    mutation: false,
                },
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::SelectedAssignment,
                    module: None,
                    destination: "catalog/verify".to_owned(),
                    api: true,
                },
                move |_connection, current| {
                    Box::pin(async move {
                        Ok(Facts {
                            holding_id: current.holding_id().clone(),
                            company_id: current.selection().workspace().company_id.clone(),
                            permissions: current
                                .command_iam_metadata()
                                .permissions
                                .iter()
                                .cloned()
                                .collect(),
                        })
                    })
                },
            )
            .await
        {
            Ok(facts) => facts,
            Err(error) => return business_response(tx_business(error)),
        };
        core_bound(&state, request, facts, holding_id).await
    }

    async fn core_bound(
        state: &BoundState,
        request: Request,
        facts: Facts,
        holding_id: HoldingId,
    ) -> axum::response::Response {
        let bytes = match axum::body::to_bytes(request.into_body(), super::MAX_BODY).await {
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
        let manifest: Manifest = match serde_json::from_value(input.manifest) {
            Ok(manifest) => manifest,
            Err(_) => return out(Verdict::InvalidManifest, None),
        };
        if manifest.validate().is_err() {
            return out(Verdict::InvalidManifest, None);
        }
        if facts.holding_id != holding_id {
            return denied();
        }
        if !manifest.companies.is_empty()
            && !manifest
                .companies
                .iter()
                .any(|company| company == facts.company_id.as_str())
        {
            return denied();
        }
        if !manifest
            .permissions
            .iter()
            .all(|permission| facts.permissions.contains(permission))
        {
            return denied();
        }
        core(&state.cfg, &manifest, &package)
    }
}

#[cfg(all(feature = "private-field-api", feature = "existing-business"))]
pub use bound::{CatalogVerifyTarget, router_for_holdings};
