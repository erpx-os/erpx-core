use std::{
    collections::BTreeSet,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    Json, Router,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use erpx_catalog::{
    Ed25519Trust, Manifest, ProductId, Surface, TrustError, TrustPort, TrustSnapshot, TrustedEntry,
};
use serde::{Deserialize, Serialize};

pub const PATH: &str = "/api/v1/catalog/verify";
pub const TRUST_ENV: &str = "ERPX_CATALOG_TRUST_CONFIG";
pub const MAX_BODY: usize = 1_048_576;
const MAX_CONFIG: usize = 1_048_576;
const MAX_PACKAGE: usize = 512 * 1024 * 1024;
const HOST_API_MAJOR: u32 = 3;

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
    UnapprovedModule,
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
    #[serde(default)]
    approved_module_roots: Option<Vec<String>>,
}

struct Pin {
    entry: TrustedEntry,
    roots: Option<BTreeSet<String>>,
}

pub struct TrustedPolicy {
    pins: Vec<Pin>,
    trust: Ed25519Trust,
    snapshot: TrustSnapshot,
}

impl TrustedPolicy {
    pub fn verify(&self, manifest: &Manifest, package: &[u8]) -> Result<Verdict, Fail> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .map_err(|_| Fail::Stale)?;
        let trust =
            Ed25519Trust::from_snapshot(self.snapshot.clone(), now).map_err(|_| Fail::Stale)?;
        let pinned: Vec<&Pin> = self
            .pins
            .iter()
            .filter(|pin| {
                pin.entry.publisher == manifest.publisher
                    && pin.entry.owner == manifest.owner
                    && pin.entry.product_id == manifest.product_id
            })
            .collect();
        if pinned.is_empty() {
            return Ok(Verdict::UnknownSigner);
        }
        if pinned.iter().any(|pin| pin.entry.revoked) {
            return Ok(Verdict::Revoked);
        }
        if pinned.iter().all(|pin| {
            pin.entry
                .expires_at
                .is_some_and(|expires_at| now >= expires_at)
        }) {
            return Ok(Verdict::Expired);
        }
        let specified: Vec<&BTreeSet<String>> =
            pinned.iter().filter_map(|pin| pin.roots.as_ref()).collect();
        if !specified.is_empty() {
            let declared: BTreeSet<&str> = manifest
                .depends_on
                .iter()
                .map(|dependency| dependency.module.as_str())
                .collect();
            let approved: BTreeSet<BTreeSet<&str>> = specified
                .iter()
                .map(|set| set.iter().map(String::as_str).collect())
                .collect();
            if approved.len() != 1
                || declared.len() != manifest.depends_on.len()
                || !approved.contains(&declared)
            {
                return Ok(Verdict::UnapprovedModule);
            }
        }
        let verdict = match trust.package(package).verify(manifest) {
            Ok(_) => Verdict::Valid,
            Err(TrustError::DigestMismatch) => Verdict::DigestMismatch,
            Err(TrustError::Revoked) => Verdict::Revoked,
            Err(TrustError::Expired) => Verdict::Expired,
            Err(TrustError::Unsigned | TrustError::UnknownSigner(_)) => Verdict::BadSignature,
        };
        Ok(verdict)
    }

    pub fn approved_roots(
        &self,
        publisher: &str,
        owner: &str,
        product_id: &ProductId,
    ) -> Option<&BTreeSet<String>> {
        let mut found: Option<&BTreeSet<String>> = None;
        for pin in &self.pins {
            if pin.entry.publisher != publisher
                || pin.entry.owner != owner
                || &pin.entry.product_id != product_id
            {
                continue;
            }
            if let Some(roots) = &pin.roots {
                match found {
                    None => found = Some(roots),
                    Some(current) if current == roots => {}
                    Some(_) => return None,
                }
            }
        }
        found
    }

    pub fn trust(&self) -> &Ed25519Trust {
        &self.trust
    }

    pub fn into_trust(self) -> Ed25519Trust {
        self.trust
    }
}

pub enum Fail {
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
    match evaluate(cfg, manifest, package) {
        Ok(verdict) => out(verdict, Some(manifest)),
        Err(error) => error.response(),
    }
}

fn evaluate(cfg: &Cfg, manifest: &Manifest, package: &[u8]) -> Result<Verdict, Fail> {
    load(cfg)?.verify(manifest, package)
}

pub fn verify_product_files(
    requested: &str,
    manifest_path: &Path,
    package_path: &Path,
    trust_path: &Path,
) -> Result<Manifest, String> {
    verify_product_files_with_policy(requested, manifest_path, package_path, trust_path)
        .map(|(manifest, _policy)| manifest)
}

pub fn verify_product_files_with_policy(
    requested: &str,
    manifest_path: &Path,
    package_path: &Path,
    trust_path: &Path,
) -> Result<(Manifest, TrustedPolicy), String> {
    let requested = ProductId::new(requested).map_err(|_| "PRODUCT_INVALID_ID".to_owned())?;
    let raw = read_bounded(manifest_path, MAX_CONFIG, "PRODUCT_MANIFEST_UNAVAILABLE")?;
    let text = String::from_utf8(raw).map_err(|_| "PRODUCT_INVALID_MANIFEST".to_owned())?;
    let manifest = Manifest::from_json(&text).map_err(|_| "PRODUCT_INVALID_MANIFEST".to_owned())?;
    if manifest.product_id != requested {
        return Err("PRODUCT_MISMATCH".to_owned());
    }
    if manifest.signature.as_deref().is_none_or(str::is_empty) {
        return Err("PRODUCT_UNSIGNED".to_owned());
    }
    if !manifest.surfaces.contains(&Surface::Standalone) {
        return Err("PRODUCT_SURFACE_UNSUPPORTED".to_owned());
    }
    if !manifest.decide_install(HOST_API_MAJOR).is_allowed() {
        return Err("PRODUCT_API_INCOMPATIBLE".to_owned());
    }
    let package = read_bounded(package_path, MAX_PACKAGE, "PRODUCT_PACKAGE_UNAVAILABLE")?;
    let policy = load(&Cfg {
        path: Some(trust_path.to_path_buf()),
    })
    .map_err(|error| match error {
        Fail::Unavailable => "TRUST_CONFIG_UNAVAILABLE",
        Fail::Invalid => "TRUST_CONFIG_INVALID",
        Fail::Stale => "TRUST_SNAPSHOT_STALE",
    })?;
    let verdict = policy.verify(&manifest, &package).map_err(|error| match error {
        Fail::Unavailable => "TRUST_CONFIG_UNAVAILABLE",
        Fail::Invalid => "TRUST_CONFIG_INVALID",
        Fail::Stale => "TRUST_SNAPSHOT_STALE",
    })?;
    match verdict {
        Verdict::Valid => Ok((manifest, policy)),
        Verdict::UnknownSigner => Err("PRODUCT_UNKNOWN".to_owned()),
        Verdict::Revoked => Err("PRODUCT_REVOKED".to_owned()),
        Verdict::Expired => Err("PRODUCT_EXPIRED".to_owned()),
        Verdict::DigestMismatch => Err("PRODUCT_DIGEST_MISMATCH".to_owned()),
        Verdict::BadSignature => Err("PRODUCT_BAD_SIGNATURE".to_owned()),
        Verdict::InvalidManifest => Err("PRODUCT_INVALID_MANIFEST".to_owned()),
        Verdict::UnapprovedModule => Err("PRODUCT_UNAPPROVED_MODULE".to_owned()),
    }
}

fn read_bounded(path: &Path, max: usize, code: &'static str) -> Result<Vec<u8>, String> {
    let mut file = File::open(path).map_err(|_| code.to_owned())?;
    let mut raw = Vec::new();
    file.by_ref()
        .take(max as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(|_| code.to_owned())?;
    if raw.len() > max {
        return Err(code.to_owned());
    }
    Ok(raw)
}

fn load(cfg: &Cfg) -> Result<TrustedPolicy, Fail> {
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
    let mut pins: Vec<Pin> = Vec::with_capacity(snapshot.entries.len());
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
        let roots = match entry.approved_module_roots {
            None => None,
            Some(list) => {
                let mut set = BTreeSet::new();
                for name in list {
                    if !valid_text(&name) || !set.insert(name) {
                        return Err(Fail::Invalid);
                    }
                }
                Some(set)
            }
        };
        if let Some(roots) = &roots {
            let conflict = pins.iter().any(|pin| {
                pin.entry.publisher == trusted.publisher
                    && pin.entry.owner == trusted.owner
                    && pin.entry.product_id == trusted.product_id
                    && pin.roots.as_ref().is_some_and(|existing| existing != roots)
            });
            if conflict {
                return Err(Fail::Invalid);
            }
        }
        pins.push(Pin {
            entry: trusted,
            roots,
        });
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .map_err(|_| Fail::Stale)?;
    let entries: Vec<TrustedEntry> = pins.iter().map(|pin| pin.entry.clone()).collect();
    let snapshot = TrustSnapshot::new(entries, snapshot.issued_at_unix, snapshot.max_age_secs);
    let trust = Ed25519Trust::from_snapshot(snapshot.clone(), now).map_err(|_| Fail::Stale)?;
    Ok(TrustedPolicy {
        pins,
        trust,
        snapshot,
    })
}

pub fn load_trusted_policy(path: &Path) -> Result<TrustedPolicy, Fail> {
    load(&Cfg {
        path: Some(path.to_path_buf()),
    })
}

pub(crate) fn load_trust_snapshot(path: &Path) -> Result<Ed25519Trust, Fail> {
    let cfg = Cfg {
        path: Some(path.to_path_buf()),
    };
    load(&cfg).map(|policy| policy.trust)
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
    use super::{Cfg, HOST_API_MAJOR, Input, Manifest, PATH, Surface, Verdict, core, fail, out};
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

    fn launch_compatible(manifest: &Manifest) -> bool {
        manifest.decide_install(HOST_API_MAJOR).is_allowed()
    }

    fn shell_launchable(manifest: &Manifest) -> bool {
        launch_compatible(manifest) && manifest.surfaces.contains(&Surface::Shell)
    }

    fn company_selector(headers: &HeaderMap, holding_id: &str) -> Option<CompanyId> {
        let cookie = format!("erpx_company_{holding_id}=");
        let mut cookies: Vec<&str> = Vec::new();
        for value in headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(';'))
            .map(str::trim)
            .filter_map(|pair| pair.strip_prefix(cookie.as_str()))
            .filter(|value| !value.is_empty())
        {
            if !cookies.contains(&value) {
                cookies.push(value);
            }
        }
        let mut requested: Vec<&str> = Vec::new();
        for value in headers
            .get_all("x-erpx-requested-company")
            .iter()
            .filter_map(|value| value.to_str().ok())
            .filter(|value| !value.is_empty())
        {
            if !requested.contains(&value) {
                requested.push(value);
            }
        }
        if cookies.len() > 1 || requested.len() > 1 {
            return None;
        }
        let value = cookies
            .first()
            .copied()
            .or_else(|| requested.first().copied())?;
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
                    company_id: company.clone(),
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
        core_bound(&state, request, facts, holding_id, company).await
    }

    async fn core_bound(
        state: &BoundState,
        request: Request,
        facts: Facts,
        holding_id: HoldingId,
        requested: CompanyId,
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
        if facts.company_id != requested {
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
        if !shell_launchable(&manifest) {
            return denied();
        }
        core(&state.cfg, &manifest, &package)
    }

    #[cfg(test)]
    mod tests {
        use super::{Manifest, Surface, company_selector, launch_compatible, shell_launchable};
        use axum::http::{HeaderMap, HeaderName, HeaderValue, header};

        fn picked(headers: &HeaderMap) -> Option<String> {
            company_selector(headers, "h001").map(|company| company.as_str().to_owned())
        }

        fn manifest(provides: u32, requires: u32) -> Manifest {
            serde_json::from_value(serde_json::json!({
                "schema": 1,
                "product_id": "external.example.kitchen",
                "owner": "kitchen-team",
                "publisher": "Example Kitchen Ltd",
                "version": "1.4.0",
                "digest": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                "provides_api_major": provides,
                "requires_api_major_min": requires,
                "surfaces": ["standalone"],
                "permissions": ["kitchen.read"],
                "routes": ["/kitchen"],
                "entrypoint": "/kitchen",
                "depends_on": [],
                "companies": ["acme"],
                "migration": {"id": "kitchen-0001", "reversible": true}
            }))
            .unwrap()
        }

        #[test]
        fn bound_company_selector_rejects_contradictory_cookies() {
            let mut headers = HeaderMap::new();
            headers.append(
                header::COOKIE,
                HeaderValue::from_static("erpx_company_h001=acme; erpx_company_h001=northstar"),
            );
            headers.append(
                HeaderName::from_static("x-erpx-requested-company"),
                HeaderValue::from_static("acme"),
            );
            assert_eq!(picked(&headers), None);
        }

        #[test]
        fn bound_company_selector_rejects_contradictory_requested_headers() {
            let mut headers = HeaderMap::new();
            headers.append(
                HeaderName::from_static("x-erpx-requested-company"),
                HeaderValue::from_static("acme"),
            );
            headers.append(
                HeaderName::from_static("x-erpx-requested-company"),
                HeaderValue::from_static("northstar"),
            );
            assert_eq!(picked(&headers), None);
        }

        #[test]
        fn bound_company_selector_cookie_precedence_and_duplicates() {
            let mut headers = HeaderMap::new();
            headers.append(
                header::COOKIE,
                HeaderValue::from_static(
                    "erpx_company_h001=; erpx_company_h001=acme; erpx_company_h001=acme; erpx_company_h002=northstar",
                ),
            );
            headers.append(
                HeaderName::from_static("x-erpx-requested-company"),
                HeaderValue::from_static("northstar"),
            );
            headers.append(
                HeaderName::from_static("x-erpx-requested-company"),
                HeaderValue::from_static("northstar"),
            );
            assert_eq!(picked(&headers).as_deref(), Some("acme"));
        }

        #[test]
        fn bound_launch_compatible_rejects_unsupported_api_major() {
            assert!(launch_compatible(&manifest(3, 2)));
            assert!(launch_compatible(&manifest(2, 2)));
            assert!(!launch_compatible(&manifest(1, 2)));
            assert!(!launch_compatible(&manifest(4, 2)));
            assert!(!launch_compatible(&manifest(3, 1)));
            assert!(!launch_compatible(&manifest(3, 4)));
        }

        #[test]
        fn bound_shell_launchable_requires_shell_surface_and_preserves_n1() {
            let mut current = manifest(3, 2);
            assert!(!shell_launchable(&current));
            current.surfaces.push(Surface::Shell);
            assert!(shell_launchable(&current));
            let mut previous = manifest(2, 2);
            previous.surfaces.push(Surface::Shell);
            assert!(shell_launchable(&previous));
            let mut unsupported = manifest(1, 2);
            unsupported.surfaces.push(Surface::Shell);
            assert!(!shell_launchable(&unsupported));
        }
    }
}

#[cfg(all(feature = "private-field-api", feature = "existing-business"))]
pub use bound::{CatalogVerifyTarget, router_for_holdings};

#[cfg(test)]
mod tests {
    use super::{Fail, load_trust_snapshot, load_trusted_policy};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn now() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
    }

    fn write(name: &str, body: String) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, body).unwrap();
        path
    }

    #[test]
    fn shared_loader_accepts_fresh_snapshot() {
        let path = write(
            "erpx-catalog-verify-trust-fresh.json",
            format!(
                "{{\"issued_at_unix\":{},\"max_age_secs\":3600,\"entries\":[]}}",
                now()
            ),
        );
        let loaded = load_trust_snapshot(&path);
        let _ = std::fs::remove_file(&path);
        assert!(loaded.is_ok());
    }

    #[test]
    fn shared_loader_rejects_stale_snapshot() {
        let path = write(
            "erpx-catalog-verify-trust-stale.json",
            format!(
                "{{\"issued_at_unix\":{},\"max_age_secs\":60,\"entries\":[]}}",
                now() - 3600
            ),
        );
        let rejected = load_trust_snapshot(&path);
        let _ = std::fs::remove_file(&path);
        assert!(matches!(rejected, Err(Fail::Stale)));
    }

    #[test]
    fn shared_loader_rejects_invalid_and_missing_snapshots() {
        let missing = std::env::temp_dir().join("erpx-catalog-verify-trust-missing.json");
        let _ = std::fs::remove_file(&missing);
        assert!(matches!(
            load_trust_snapshot(&missing),
            Err(Fail::Unavailable)
        ));
        let invalid = write(
            "erpx-catalog-verify-trust-invalid.json",
            format!(
                "{{\"issued_at_unix\":{},\"max_age_secs\":3600,\"entries\":[],\"extra\":1}}",
                now()
            ),
        );
        let rejected = load_trust_snapshot(&invalid);
        let _ = std::fs::remove_file(&invalid);
        assert!(matches!(rejected, Err(Fail::Invalid)));
        let bad_entry = write(
            "erpx-catalog-verify-trust-bad-entry.json",
            format!(
                "{{\"issued_at_unix\":{},\"max_age_secs\":3600,\"entries\":[{{\"publisher\":\"\",\"owner\":\"o\",\"product_id\":\"finance\",\"public_key_hex\":\"00\"}}]}}",
                now()
            ),
        );
        let rejected = load_trust_snapshot(&bad_entry);
        let _ = std::fs::remove_file(&bad_entry);
        assert!(matches!(rejected, Err(Fail::Invalid)));
    }

    fn rooted_entry(roots: &str) -> String {
        format!(
            "{{\"publisher\":\"p\",\"owner\":\"o\",\"product_id\":\"finance\",\"public_key_hex\":\"{}\",\"approved_module_roots\":{}}}",
            "ab".repeat(32),
            roots
        )
    }

    #[test]
    fn shared_loader_rejects_duplicate_root_names() {
        let path = write(
            "erpx-catalog-verify-trust-duplicate-roots.json",
            format!(
                "{{\"issued_at_unix\":{},\"max_age_secs\":3600,\"entries\":[{}]}}",
                now(),
                rooted_entry("[\"pos\",\"pos\"]")
            ),
        );
        let rejected = load_trusted_policy(&path);
        let _ = std::fs::remove_file(&path);
        assert!(matches!(rejected, Err(Fail::Invalid)));
    }

    #[test]
    fn shared_loader_rejects_conflicting_roots_for_same_pin() {
        let path = write(
            "erpx-catalog-verify-trust-conflicting-roots.json",
            format!(
                "{{\"issued_at_unix\":{},\"max_age_secs\":3600,\"entries\":[{},{}]}}",
                now(),
                rooted_entry("[\"pos\"]"),
                rooted_entry("[\"finance\"]")
            ),
        );
        let rejected = load_trusted_policy(&path);
        let _ = std::fs::remove_file(&path);
        assert!(matches!(rejected, Err(Fail::Invalid)));
    }

    #[test]
    fn shared_policy_reports_explicit_empty_roots() {
        use std::collections::BTreeSet;
        let path = write(
            "erpx-catalog-verify-trust-empty-roots.json",
            format!(
                "{{\"issued_at_unix\":{},\"max_age_secs\":3600,\"entries\":[{}]}}",
                now(),
                rooted_entry("[]")
            ),
        );
        let loaded = load_trusted_policy(&path);
        let _ = std::fs::remove_file(&path);
        let policy = match loaded {
            Ok(policy) => policy,
            Err(Fail::Unavailable) => panic!("explicit empty roots load: unavailable"),
            Err(Fail::Invalid) => panic!("explicit empty roots load: invalid"),
            Err(Fail::Stale) => panic!("explicit empty roots load: stale"),
        };
        let product = super::ProductId::new("finance").unwrap();
        let empty: BTreeSet<String> = BTreeSet::new();
        assert_eq!(policy.approved_roots("p", "o", &product), Some(&empty));
        assert_eq!(
            policy.approved_roots("p", "o", &super::ProductId::new("other.product").unwrap()),
            None
        );
    }

    const PKG: &[u8] = b"package";

    fn signed(provides: u32) -> (super::Manifest, String) {
        use erpx_catalog::{RingSeal, SealPort as _, sign};
        let key = RingSeal.generate().unwrap();
        let mut manifest = super::Manifest {
            schema: 1,
            product_id: super::ProductId::new("finance").unwrap(),
            owner: "o".to_owned(),
            publisher: "p".to_owned(),
            version: erpx_catalog::Version::new(1, 4, 0),
            digest: erpx_catalog::package_digest(PKG),
            signature: None,
            provides_api_major: provides,
            requires_api_major_min: 2,
            surfaces: vec![erpx_catalog::Surface::Standalone],
            permissions: vec![],
            routes: vec!["/finance".to_owned()],
            entrypoint: "/finance".to_owned(),
            depends_on: vec![],
            companies: vec![],
            migration: erpx_catalog::Migration {
                id: "m1".to_owned(),
                reversible: true,
            },
            default_workflow: None,
        };
        manifest.signature = Some(sign(key.pkcs8(), &manifest).unwrap());
        (manifest, hex::encode(key.public_key()))
    }

    #[test]
    fn reused_policy_rejects_stale_snapshot() {
        let (manifest, _) = signed(3);
        let policy = super::TrustedPolicy {
            pins: vec![],
            trust: erpx_catalog::Ed25519Trust::new(vec![], now()),
            snapshot: erpx_catalog::TrustSnapshot::new(vec![], now() - 7200, 3600),
        };
        assert!(matches!(policy.verify(&manifest, PKG), Err(Fail::Stale)));
    }

    #[test]
    fn reused_policy_rejects_removed_product_grant() {
        let (manifest, _) = signed(3);
        let policy = super::TrustedPolicy {
            pins: vec![],
            trust: erpx_catalog::Ed25519Trust::new(vec![], now()),
            snapshot: erpx_catalog::TrustSnapshot::new(vec![], now(), 3600),
        };
        assert!(matches!(
            policy.verify(&manifest, PKG),
            Ok(super::Verdict::UnknownSigner)
        ));
    }

    #[test]
    fn reused_policy_rejects_expired_entry() {
        let (manifest, hex) = signed(3);
        let entry = erpx_catalog::TrustedEntry::new(
            "p",
            "o",
            super::ProductId::new("finance").unwrap(),
            &hex,
        )
        .unwrap()
        .expires_at(now() - 60);
        let policy = super::TrustedPolicy {
            pins: vec![super::Pin {
                entry: entry.clone(),
                roots: None,
            }],
            trust: erpx_catalog::Ed25519Trust::new(vec![entry.clone()], 0),
            snapshot: erpx_catalog::TrustSnapshot::new(vec![entry], now(), 3600),
        };
        assert!(matches!(
            policy.verify(&manifest, PKG),
            Ok(super::Verdict::Expired)
        ));
    }

    #[test]
    fn policy_preserves_signed_n_minus_1_release() {
        let (manifest, hex) = signed(2);
        let path = write(
            "erpx-catalog-verify-trust-n1.json",
            format!(
                "{{\"issued_at_unix\":{},\"max_age_secs\":3600,\"entries\":[{{\"publisher\":\"p\",\"owner\":\"o\",\"product_id\":\"finance\",\"public_key_hex\":\"{}\"}}]}}",
                now(),
                hex
            ),
        );
        let loaded = load_trusted_policy(&path);
        let _ = std::fs::remove_file(&path);
        let policy = loaded.unwrap_or_else(|_| panic!("fresh policy"));
        assert!(matches!(
            policy.verify(&manifest, PKG),
            Ok(super::Verdict::Valid)
        ));
    }

    fn file_case(
        tag: &str,
        manifest: &super::Manifest,
        hex: &str,
    ) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
        let mp = write(
            &format!("erpx-catalog-verify-file-{tag}-manifest.json"),
            manifest.to_json().unwrap(),
        );
        let pp = write(
            &format!("erpx-catalog-verify-file-{tag}-package.bin"),
            String::from_utf8_lossy(PKG).into_owned(),
        );
        let tp = write(
            &format!("erpx-catalog-verify-file-{tag}-trust.json"),
            format!(
                "{{\"issued_at_unix\":{},\"max_age_secs\":3600,\"entries\":[{{\"publisher\":\"p\",\"owner\":\"o\",\"product_id\":\"finance\",\"public_key_hex\":\"{}\"}}]}}",
                now(),
                hex
            ),
        );
        (mp, pp, tp)
    }

    #[test]
    fn file_verify_rejects_wrong_product_surface_and_api_preserving_n1() {
        let (n1, hex) = signed(2);
        let (mp, pp, tp) = file_case("n1", &n1, &hex);
        assert!(
            super::verify_product_files_with_policy("finance", &mp, &pp, &tp).is_ok()
        );
        assert_eq!(
            super::verify_product_files_with_policy("other.product", &mp, &pp, &tp)
                .err()
                .expect("wrong product"),
            "PRODUCT_MISMATCH"
        );
        let _ = std::fs::remove_file(&mp);
        let _ = std::fs::remove_file(&pp);
        let _ = std::fs::remove_file(&tp);
        let (mut shell_only, hex) = signed(3);
        shell_only.surfaces = vec![super::Surface::Shell];
        let (mp, pp, tp) = file_case("shell", &shell_only, &hex);
        assert_eq!(
            super::verify_product_files_with_policy("finance", &mp, &pp, &tp)
                .err()
                .expect("shell only"),
            "PRODUCT_SURFACE_UNSUPPORTED"
        );
        let _ = std::fs::remove_file(&mp);
        let _ = std::fs::remove_file(&pp);
        let _ = std::fs::remove_file(&tp);
        let (old, hex) = signed(1);
        let (mp, pp, tp) = file_case("old", &old, &hex);
        assert_eq!(
            super::verify_product_files_with_policy("finance", &mp, &pp, &tp)
                .err()
                .expect("unsupported api"),
            "PRODUCT_API_INCOMPATIBLE"
        );
        let _ = std::fs::remove_file(&mp);
        let _ = std::fs::remove_file(&pp);
        let _ = std::fs::remove_file(&tp);
    }
}
