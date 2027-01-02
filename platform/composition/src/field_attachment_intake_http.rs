//! Private Field visit attachment-set transport with live readiness after replay selection.
use erpx_files_server::public::field_visit_intake::{FieldSetListRequest, FieldSetRequest};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};

/// Supplied by trusted composition configuration, never by an HTTP request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldIntakeMode {
    Disabled,
    ReadOnly,
    Enabled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldIntakePolicy {
    pub mode: FieldIntakeMode,
    pub uploads_frozen: bool,
}

pub use crate::field_attachment_intake_command::{
    FieldIntakeProviderReadiness, FieldIntakeProviderStatus,
};

impl FieldIntakePolicy {
    pub fn require_read(self) -> Result<bool, BusinessError> {
        match self.mode {
            FieldIntakeMode::Disabled => Err(disabled()),
            FieldIntakeMode::ReadOnly => Ok(true),
            FieldIntakeMode::Enabled => Ok(false),
        }
    }
    pub fn require_create(self) -> Result<(), BusinessError> {
        if self.mode != FieldIntakeMode::Enabled {
            return Err(disabled());
        }
        if self.uploads_frozen {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "ATTACHMENT_UPLOAD_FREEZE",
                "File intake is briefly paused for storage reconciliation.",
            ));
        }
        Ok(())
    }
}
fn disabled() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENTS_DISABLED",
        "The attachment platform is not enabled for this release.",
    )
}
fn invalid() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid file set.")
}
fn target_required() -> BusinessError {
    BusinessError::invalid(
        "ATTACHMENT_TARGET_REQUIRED",
        "Choose a record before listing files.",
    )
}
fn valid_len(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&value.encode_utf16().count())
}
fn component(value: &str) -> bool {
    matches!(
        value,
        "record" | "action" | "line" | "event" | "message" | "publication"
    )
}

/// Validate after selected Account ingress and before any Files SQL.
/// Unknown JSON fields are ignored, matching the original Zod object schema.
pub fn parse_create(body: &[u8]) -> Result<FieldSetRequest, BusinessError> {
    parse_create_for_owner(
        body,
        erpx_files_server::public::field_visit_intake::IntakeOwner::FieldVisit,
    )
}
pub(crate) fn parse_create_for_owner(
    body: &[u8],
    owner: erpx_files_server::public::field_visit_intake::IntakeOwner,
) -> Result<FieldSetRequest, BusinessError> {
    let mut value: serde_json::Value = serde_json::from_slice(body).map_err(|_| invalid())?;
    let object = value.as_object_mut().ok_or_else(invalid)?;
    if object.get("componentRef").is_some_and(|v| v.is_null()) {
        return Err(invalid());
    }
    // JSON numbers such as 1.0 are integers to JavaScript/Zod as well.
    if let Some(number) = object.get_mut("expectedTargetVersion")
        && let Some(n) = number.as_f64().filter(|n| {
            n.is_finite() && n.fract() == 0.0 && *n >= 1.0 && *n <= 9_007_199_254_740_991.0
        })
    {
        *number = serde_json::Value::from(n as i64);
    }
    let input: FieldSetRequest = serde_json::from_value(value).map_err(|_| invalid())?;
    if input.target_type != owner.target_type()
        || !valid_len(&input.target_id, 1, 180)
        || !component(&input.component_kind)
        || input
            .component_ref
            .as_ref()
            .is_some_and(|v| !valid_len(v, 0, 180))
        || !valid_len(&input.purpose_key, 1, 80)
        || !(1..=9_007_199_254_740_991).contains(&input.expected_target_version)
    {
        return Err(invalid());
    }
    Ok(input)
}

/// List fields are extracted using the original URLSearchParams first-value
/// semantics by the mounting HTTP layer; empty optional filters mean absent.
#[derive(Clone, Debug, Default)]
pub struct FieldIntakeListQuery {
    pub target_type: String,
    pub target_id: String,
    pub purpose_key: Option<String>,
    pub component_kind: Option<String>,
    pub expected_target_version: Option<i64>,
}
pub fn validate_list(query: FieldIntakeListQuery) -> Result<FieldSetListRequest, BusinessError> {
    validate_list_for_owner(
        query,
        erpx_files_server::public::field_visit_intake::IntakeOwner::FieldVisit,
    )
}
fn validate_list_for_owner(
    query: FieldIntakeListQuery,
    owner: erpx_files_server::public::field_visit_intake::IntakeOwner,
) -> Result<FieldSetListRequest, BusinessError> {
    if query.target_type.is_empty() || query.target_id.is_empty() {
        return Err(target_required());
    }
    if query.target_type != owner.target_type() {
        return Err(invalid());
    }
    Ok(FieldSetListRequest {
        target_type: query.target_type,
        target_id: query.target_id,
        purpose_key: query.purpose_key.filter(|v| !v.is_empty()),
        component_kind: query.component_kind.filter(|v| !v.is_empty()),
        expected_target_version: query.expected_target_version,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn create_fences_target_and_wire_shape() {
        let valid = br#"{"targetType":"field_service_visit","targetId":"visit","componentKind":"record","purposeKey":"site_photo","expectedTargetVersion":1,"ignored":true}"#;
        assert!(parse_create(valid).is_ok());
        for body in [br#"{"targetType":"other","targetId":"visit","componentKind":"record","purposeKey":"site_photo","expectedTargetVersion":1}"#.as_slice(), br#"{"targetType":"field_service_visit","targetId":"visit","componentKind":"bogus","purposeKey":"site_photo","expectedTargetVersion":1}"#, br#"{"targetType":"field_service_visit","targetId":"visit","componentKind":"record","purposeKey":"site_photo","expectedTargetVersion":0}"#] {
            assert_eq!(parse_create(body).unwrap_err().code, "VALIDATION_FAILED");
        }
    }
    #[test]
    fn number_query_matches_javascript_truthiness_and_integer_filters() {
        for (value, expected, never) in [
            ("0x3", Some(3), false),
            ("%EF%BB%BF3", Some(3), false),
            ("%C2%853", None, false),
            ("0b11", Some(3), false),
            ("0o3", Some(3), false),
            ("junk", None, false),
            ("NaN", None, false),
            ("0", None, false),
            ("-0", None, false),
            ("%20", None, false),
            ("1.5", None, true),
            ("Infinity", None, true),
            ("-Infinity", None, true),
            ("3e0", Some(3), false),
        ] {
            let raw = format!(
                "targetType=field_service_visit&targetId=visit&expectedTargetVersion={value}"
            );
            let parsed = query(Some(&raw)).unwrap();
            assert_eq!(
                (parsed.request.expected_target_version, parsed.never_matches),
                (expected, never),
                "{value}"
            );
        }
        let first=query(Some("targetType=field_service_visit&targetId=visit&expectedTargetVersion=3&expectedTargetVersion=4")).unwrap();
        assert_eq!(first.request.expected_target_version, Some(3));
    }
    #[test]
    fn mode_and_target_errors_are_typed() {
        let policy = FieldIntakePolicy {
            mode: FieldIntakeMode::ReadOnly,
            uploads_frozen: false,
        };
        assert_eq!(policy.require_read(), Ok(true));
        assert_eq!(
            policy.require_create().unwrap_err().kind,
            FailureKind::NotFound
        );
        let frozen = FieldIntakePolicy {
            mode: FieldIntakeMode::Enabled,
            uploads_frozen: true,
        };
        assert_eq!(
            frozen.require_create().unwrap_err().code,
            "ATTACHMENT_UPLOAD_FREEZE"
        );
        let wrong = FieldIntakeListQuery {
            target_type: "other".into(),
            target_id: "visit".into(),
            ..Default::default()
        };
        assert_eq!(validate_list(wrong).unwrap_err().code, "VALIDATION_FAILED");
        assert_eq!(
            validate_list(FieldIntakeListQuery::default())
                .unwrap_err()
                .code,
            "ATTACHMENT_TARGET_REQUIRED"
        );
    }
    #[test]
    fn proof_keys_cover_requires_exact_company_set() {
        let a = CompanyId::new("c001").unwrap();
        let b = CompanyId::new("c002").unwrap();
        let only_a = BTreeSet::from([a.clone()]);
        let both = BTreeSet::from([a.clone(), b.clone()]);
        let empty = BTreeSet::new();
        assert!(proof_keys_cover(Some(&only_a), &only_a));
        assert!(!proof_keys_cover(Some(&only_a), &both));
        assert!(!proof_keys_cover(Some(&both), &only_a));
        assert!(proof_keys_cover(Some(&empty), &empty));
        assert!(!proof_keys_cover(None, &only_a));
        assert!(!proof_keys_cover(None, &empty));
    }
    #[test]
    fn isolated_identity_requires_exact_database_and_role() {
        assert!(isolated_identity_matches("erpx_dev_files", "erpx_dev_files_app", "erpx_dev_files", "erpx_dev_files_app"));
        assert!(!isolated_identity_matches("erpx_dev_files", "erpx_dev_files_app", "erpx_dev_h001_write", "erpx_dev_files_app"));
        assert!(!isolated_identity_matches("erpx_dev_files", "erpx_dev_files_app", "erpx_dev_files", "erpx_dev_h001_write_app"));
        assert!(!isolated_identity_matches("erpx_dev_files", "erpx_dev_files_app", "", ""));
    }
}

use crate::field_attachment_intake::FieldAttachmentIntakeAuthority;
use crate::field_attachment_intake_command::{
    FieldAttachmentIntakeCommand, FieldAttachmentIntakeCommandSources,
    execute_field_attachment_intake_with_live_readiness,
};
use crate::http_scope::BusinessScopeSlugs;
use axum::{
    Json, Router,
    extract::{Path, RawQuery, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use erpx_commercial_server::public::purchases::CommercialCatalogue;
use erpx_files_server::public::field_visit_intake::{
    FieldIntakeAvailability, list_field_sets, prepare_field_intake,
};
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_holding_bindings::ConfiguredHoldingRegistry,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    effective_authority::{
        HoldingWorkAuthorizer, SelectedIngressFuture, SelectedTypedRequest, SelectedWorkIngress,
        WorkAuthorizationRequest,
    },
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{Clock, HoldingId};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use crate::files_system_scan::IsolatedFilesProof;
use crate::runtime_database::{
    IsolatedDatabaseBinding, RuntimeDatabase, require_trusted_files_database,
};
use erpx_files_server::public::attachment_scan::AttachmentScanScope;
use sqlx::{PgConnection, PgPool};

pub struct FieldIntakeTarget<C> {
    pub host: String,
    pub holding_slug: String,
    pub holding: HoldingId,
    pub company: crate::service_company_ownership::ServiceCompanyOwnership,
    pub companies: Option<std::collections::BTreeSet<erpx_platform_shared_server::public::CompanyId>>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<C>,
    pub policy: FieldIntakePolicy,
    pub readiness: Arc<dyn FieldIntakeProviderReadiness>,
}
impl<C> Clone for FieldIntakeTarget<C> {
    fn clone(&self) -> Self {
        Self {
            host: self.host.clone(),
            holding_slug: self.holding_slug.clone(),
            holding: self.holding.clone(),
            company: self.company.clone(),
            companies: self.companies.clone(),
            authorizer: self.authorizer.clone(),
            catalogue: self.catalogue.clone(),
            clock: self.clock.clone(),
            policy: self.policy,
            readiness: self.readiness.clone(),
        }
    }
}
impl<C> FieldIntakeTarget<C> {
    pub(crate) fn require_company(
        &self,
        actor: &erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext,
    ) -> Result<(), BusinessError> {
        self.company.current(&self.holding, actor)?;
        if self
            .companies
            .as_ref()
            .is_some_and(|companies| !companies.contains(&actor.selection().workspace().company_id))
        {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "FIELD_FILES_COMPANY_UNAVAILABLE",
                "Field files are unavailable for the selected Company.",
            ));
        }
        Ok(())
    }
}
pub(crate) struct HttpState<C> {
    pub(crate) policy: Arc<AccountPolicy>,
    pub(crate) scopes: Arc<dyn BusinessScopeSlugs>,
    pub(crate) targets: BTreeMap<(String, String), Arc<FieldIntakeTarget<C>>>,
}
pub(crate) struct IntakeState<C> {
    pub(crate) ingress: Arc<HttpState<C>>,
    pub(crate) isolated: BTreeMap<(String, String), Arc<IsolatedIntakeGuard>>,
}
pub fn field_intake_router<C: Clock + Send + Sync + 'static>(
    policy: Arc<AccountPolicy>,
    registry: Arc<ConfiguredHoldingRegistry>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: Vec<FieldIntakeTarget<C>>,
) -> Result<Router, BusinessError> {
    field_intake_router_inner(policy, registry, scopes, targets, Vec::new())
}
pub(crate) fn field_intake_router_isolated<C: Clock + Send + Sync + 'static>(
    policy: Arc<AccountPolicy>,
    registry: Arc<ConfiguredHoldingRegistry>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: Vec<IsolatedFieldIntakeTarget<C>>,
    owners: &[&RuntimeDatabase],
) -> Result<Router, BusinessError> {
    if targets.is_empty() || owners.is_empty() {
        return Err(isolated_unavailable());
    }
    let mut intake = Vec::with_capacity(targets.len());
    let mut guards = Vec::with_capacity(targets.len());
    for target in targets {
        let t = &target.target;
        let registration = policy
            .audience(&t.host)
            .and_then(|a| registry.expected_for_audience(&a).ok())
            .filter(|h| h.slug == t.holding_slug && h.holding_id == t.holding)
            .ok_or_else(isolated_unavailable)?;
        require_trusted_files_database(Some(&target.binding), owners)
            .map_err(|_| isolated_unavailable())?;
        if registration.files_binding.is_empty() || target.proofs.is_empty() {
            return Err(isolated_unavailable());
        }
        let proof_companies = target.proofs.keys().cloned().collect::<BTreeSet<CompanyId>>();
        if !proof_keys_cover(t.companies.as_ref(), &proof_companies) {
            return Err(isolated_unavailable());
        }
        for (company, proof) in &target.proofs {
            if proof.holding_id() != &t.holding || proof.company_id() != company {
                return Err(isolated_unavailable());
            }
            let proof_scope = AttachmentScanScope {
                holding_id: proof.holding_id().clone(),
                company_id: proof.company_id().clone(),
            };
            proof
                .require_matches(&target.binding, &proof_scope, &registration.files_binding)
                .map_err(|_| isolated_unavailable())?;
        }
        guards.push((
            (t.host.clone(), t.holding_slug.clone()),
            Arc::new(IsolatedIntakeGuard {
                holding_pool: target.holding_pool.clone(),
                binding: target.binding.clone(),
                proofs: target.proofs.clone(),
                files_binding: registration.files_binding.clone(),
            }),
        ));
        intake.push(target.target);
    }
    field_intake_router_inner(policy, registry, scopes, intake, guards)
}
fn field_intake_router_inner<C: Clock + Send + Sync + 'static>(
    policy: Arc<AccountPolicy>,
    registry: Arc<ConfiguredHoldingRegistry>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: Vec<FieldIntakeTarget<C>>,
    isolated: Vec<((String, String), Arc<IsolatedIntakeGuard>)>,
) -> Result<Router, BusinessError> {
    policy.validate()?;
    let mut map = BTreeMap::new();
    for target in targets {
        let valid = policy
            .audience(&target.host)
            .and_then(|a| registry.expected_for_audience(&a).ok())
            .is_some_and(|h| h.slug == target.holding_slug && h.holding_id == target.holding);
        if !valid
            || map
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    Arc::new(target),
                )
                .is_some()
        {
            return Err(BusinessError::invalid(
                "FIELD_INTAKE_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    let mut isolated_map = BTreeMap::new();
    for (key, guard) in isolated {
        if isolated_map.insert(key, guard).is_some() {
            return Err(isolated_unavailable());
        }
    }
    if !isolated_map.is_empty()
        && isolated_map.keys().collect::<Vec<_>>() != map.keys().collect::<Vec<_>>()
    {
        return Err(isolated_unavailable());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/field-service/attachment-sets",
            get(http_list::<C>).post(http_create::<C>),
        )
        .with_state(Arc::new(IntakeState {
            ingress: Arc::new(HttpState {
                policy,
                scopes,
                targets: map,
            }),
            isolated: isolated_map,
        })))
}
fn wire_error() -> PgTransactionError<BusinessError> {
    erpx_platform_runtime_server::public::postgres::PersistenceError::new("FIELD_INTAKE_WIRE_INVALID").into()
}
fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn isolated_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ISOLATED_FILES_PILOT_UNAVAILABLE",
        "The isolated Files pilot binding is unavailable.",
    )
}
pub(crate) struct IsolatedFieldIntakeTarget<C> {
    pub(crate) target: FieldIntakeTarget<C>,
    pub(crate) holding_pool: PgPool,
    pub(crate) binding: IsolatedDatabaseBinding,
    pub(crate) proofs: BTreeMap<CompanyId, Arc<IsolatedFilesProof>>,
}
pub(crate) struct IsolatedIntakeGuard {
    holding_pool: PgPool,
    binding: IsolatedDatabaseBinding,
    proofs: BTreeMap<CompanyId, Arc<IsolatedFilesProof>>,
    files_binding: String,
}
pub(crate) fn proof_keys_cover(
    companies: Option<&BTreeSet<CompanyId>>,
    proof_companies: &BTreeSet<CompanyId>,
) -> bool {
    match companies {
        Some(companies) => companies == proof_companies,
        None => false,
    }
}
pub(crate) fn isolated_identity_matches(
    expected_database: &str,
    expected_role: &str,
    database: &str,
    role: &str,
) -> bool {
    database == expected_database && role == expected_role
}
async fn require_isolated_intake(
    c: &mut PgConnection,
    guard: &IsolatedIntakeGuard,
    holding: &HoldingId,
    company: &CompanyId,
) -> Result<(), BusinessError> {
    use sqlx::Row as _;
    let row = sqlx::query("SELECT current_database()::text AS database,current_user::text AS role")
        .fetch_one(&mut *c)
        .await
        .map_err(|_| isolated_unavailable())?;
    let database: String = row.try_get("database").map_err(|_| isolated_unavailable())?;
    let role: String = row.try_get("role").map_err(|_| isolated_unavailable())?;
    let proof = guard.proofs.get(company).ok_or_else(isolated_unavailable)?;
    if !isolated_identity_matches(proof.database(), proof.role(), &database, &role) {
        return Err(isolated_unavailable());
    }
    let scope = AttachmentScanScope {
        holding_id: holding.clone(),
        company_id: company.clone(),
    };
    proof.require_matches(&guard.binding, &scope, &guard.files_binding)
}
async fn require_holding_company_authority(
    pool: &PgPool,
    company: &CompanyId,
) -> Result<(), BusinessError> {
    let mut connection = pool.acquire().await.map_err(|_| isolated_unavailable())?;
    let assigned = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM assignments WHERE company_id=$1)",
    )
    .bind(company.as_str())
    .fetch_one(&mut *connection)
    .await
    .map_err(|_| isolated_unavailable())?;
    let roles = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM iam_roles WHERE company_id=$1 AND status='active')",
    )
    .bind(company.as_str())
    .fetch_one(&mut *connection)
    .await
    .map_err(|_| isolated_unavailable())?;
    if assigned && roles {
        Ok(())
    } else {
        Err(isolated_unavailable())
    }
}
pub(crate) fn response(
    result: Result<serde_json::Value, PgTransactionError<BusinessError>>,
    created: bool,
) -> Response {
    let (status, value) = match result {
        Ok(value) => (
            if created {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            },
            serde_json::json!({"data":value}),
        ),
        Err(PgTransactionError::Business(e)) => (
            match e.kind {
                FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
                FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
                FailureKind::Forbidden => StatusCode::FORBIDDEN,
                FailureKind::NotFound => StatusCode::NOT_FOUND,
                FailureKind::Conflict if e.code == "ATTACHMENT_NOT_AVAILABLE" => StatusCode::LOCKED,
                FailureKind::Conflict => StatusCode::CONFLICT,
                FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            },
            serde_json::json!({"error":{"code":e.code,"message":e.message}}),
        ),
        Err(PgTransactionError::Persistence(_)) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            serde_json::json!({"error":{"code":"INTERNAL_ERROR","message":"The request could not be completed."}}),
        ),
    };
    let mut response = (status, Json(value)).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    response
}
fn decoded(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(a), Some(z)) = (
                (b[i + 1] as char).to_digit(16),
                (b[i + 2] as char).to_digit(16),
            ) {
                out.push((a * 16 + z) as u8);
                i += 3;
            } else {
                out.push(b[i]);
                i += 1;
            }
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
#[derive(Clone)]
pub(crate) struct ListIngress {
    pub(crate) request: FieldSetListRequest,
    pub(crate) never_matches: bool,
}
fn js_number(raw: &str) -> f64 {
    let s = erpx_files_server::public::field_visit_intake::component_ref(Some(raw)).unwrap_or("");
    if s.is_empty() {
        return 0.0;
    }
    if matches!(s, "Infinity" | "+Infinity") {
        return f64::INFINITY;
    }
    if s == "-Infinity" {
        return f64::NEG_INFINITY;
    }
    for (prefix, radix) in [
        ("0x", 16),
        ("0X", 16),
        ("0b", 2),
        ("0B", 2),
        ("0o", 8),
        ("0O", 8),
    ] {
        if let Some(digits) = s.strip_prefix(prefix) {
            if digits.is_empty() {
                return f64::NAN;
            }
            let mut result = 0.0;
            for c in digits.chars() {
                let Some(digit) = c.to_digit(radix) else {
                    return f64::NAN;
                };
                result = result * radix as f64 + digit as f64;
            }
            return result;
        }
    }
    if s.bytes()
        .any(|b| b.is_ascii_alphabetic() && !matches!(b, b'e' | b'E'))
    {
        return f64::NAN;
    }
    s.parse::<f64>().unwrap_or(f64::NAN)
}
fn query(raw: Option<&str>) -> Result<ListIngress, BusinessError> {
    query_for_owner(
        raw,
        erpx_files_server::public::field_visit_intake::IntakeOwner::FieldVisit,
    )
}
pub(crate) fn query_for_owner(
    raw: Option<&str>,
    owner: erpx_files_server::public::field_visit_intake::IntakeOwner,
) -> Result<ListIngress, BusinessError> {
    if raw.is_some_and(|s| s.len() > 2 * 1024 * 1024) {
        return Err(invalid());
    }
    let mut map = BTreeMap::new();
    for pair in raw.unwrap_or("").split('&').filter(|v| !v.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        map.entry(decoded(k)).or_insert_with(|| decoded(v));
    }
    let take = |k: &str| map.get(k).cloned();
    let number = take("expectedTargetVersion")
        .filter(|v| !v.is_empty())
        .map(|v| js_number(&v));
    // The legacy repository applies the SQL predicate only for truthy numbers.
    // Non-integral, infinite, or out-of-bigint parameters fail the legacy bigint bind.
    let never_matches = number.is_some_and(|n| {
        !n.is_nan()
            && n != 0.0
            && (!n.is_finite()
                || n.fract() != 0.0
                || n < i64::MIN as f64
                || n >= 9_223_372_036_854_775_808.0)
    });
    let version = number
        .filter(|n| !n.is_nan() && *n != 0.0 && !never_matches)
        .map(|n| n as i64);
    let request = validate_list_for_owner(
        FieldIntakeListQuery {
            target_type: take("targetType").unwrap_or_default(),
            target_id: take("targetId").unwrap_or_default(),
            purpose_key: take("purposeKey"),
            component_kind: take("componentKind"),
            expected_target_version: version,
        },
        owner,
    )?;
    Ok(ListIngress {
        request,
        never_matches,
    })
}

fn access() -> WorkAuthorizationRequest {
    WorkAuthorizationRequest {
        permission: "records.read".into(),
        module: Some("field_service".into()),
        destination: "service/orders".into(),
        api: true,
    }
}
pub(crate) type SelectionResolver = Box<
    dyn FnOnce() -> Result<
            erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest,
            BusinessError,
        > + Send,
>;
pub(crate) type PreparedIntake<C> = (
    Arc<FieldIntakeTarget<C>>,
    String,
    erpx_identity_access_server::public::DeviceProof,
    SelectionResolver,
);
pub(crate) fn ingress<C>(
    state: &HttpState<C>,
    headers: &HeaderMap,
    slug: String,
    write: bool,
) -> Result<PreparedIntake<C>, BusinessError> {
    let host = unique_request_header(headers, "host")?
        .ok_or_else(missing)?
        .to_owned();
    let target = state
        .targets
        .get(&(host.clone(), slug))
        .ok_or_else(missing)?
        .clone();
    let inbound = parse_inbound_account_request(&state.policy, headers)?;
    if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
        return Err(missing());
    }
    if write
        && unique_request_header(headers, "origin")?.is_some_and(|v| v != inbound.expected_origin())
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    let scope = state.scopes.slugs(headers);
    let (branch, department) = scope.as_ref().cloned().unwrap_or_default();
    let captured = CapturedHoldingMutation::capture(headers, branch, department);
    let company = target.company.clone();
    let selection = Box::new(move || {
        scope?;
        if write {
            captured.resolve()
        } else {
            match company {
                crate::service_company_ownership::ServiceCompanyOwnership::Fixed(company) => {
                    captured.resolve_read(company)
                }
                crate::service_company_ownership::ServiceCompanyOwnership::RegisteredHolding => {
                    captured.resolve()
                }
            }
        }
    });
    Ok((target, host, inbound.into_proof(), selection))
}
async fn http_list<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<IntakeState<C>>>,
    Path(slug): Path<String>,
    RawQuery(raw): RawQuery,
    headers: HeaderMap,
) -> Response {
    let result=async {
        let (target,host,proof,mut selection)=ingress(&state.ingress,&headers,slug,false)?;
        let guard=state.isolated.get(&(target.host.clone(),target.holding_slug.clone())).cloned();
        if let Some(guard)=guard.as_deref(){let request=selection()?;require_holding_company_authority(&guard.holding_pool,&request.company_id).await?;selection=Box::new(move||Ok::<_,BusinessError>(request)) as SelectionResolver;}
        let action_target=target.clone();
        target.authorizer.execute_with_selected_typed_transport_ingress_deferred(SelectedTypedRequest{host:&host,proof,input:selection,access:access(),preparation:crate::field_attachment::FieldAttachmentReadSources},move|_:&SelectedWorkIngress<'_>|->SelectedIngressFuture<ListIngress,BusinessError>{let raw=raw.clone();Box::pin(async move{query(raw.as_deref())})},|_,e|Err(e),move|c,actor,input:ListIngress,_fence|{let target=action_target.clone();let guard=guard.clone();Box::pin(async move{
            target.require_company(actor)?;let company=actor.selection().workspace().company_id.clone();
            if let Some(guard)=guard.as_deref(){require_isolated_intake(&mut *c,guard,&target.holding,&company).await?;}
            let read_only=target.policy.require_read()?;
            if input.never_matches {return Err(erpx_platform_runtime_server::public::postgres::PersistenceError::new("FILES_VERSION_BIND_INVALID").into());}
            if !erpx_files_server::public::field_visit_intake::field_set_query_has_rows(c,actor,&input.request,read_only).await? {return Ok(Ok(serde_json::Value::Array(Vec::new())));}
            let authority=FieldAttachmentIntakeAuthority::new(actor,&target.holding,&company,&target.catalogue,target.clock.as_ref());
            let guard=prepare_field_intake(c,&authority,actor,&input.request.target_id,false,target.clock.now().get()).await?;
            let data=list_field_sets(c,&guard,&input.request,read_only,target.clock.now().get()).await?;
            let data = data.into_iter().map(|v| crate::field_attachment_intake_contracts::checked_field_intake_set(v).map_err(|_|wire_error())).collect::<Result<Vec<_>,_>>()?;
            Ok(Ok(serde_json::Value::Array(data)))
        })}).await?.map_err(Into::into)
    }.await;
    response(result, false)
}
async fn http_create<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<IntakeState<C>>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let result=async {
        let (target,host,proof,mut selection)=ingress(&state.ingress,&parts.headers,slug,true)?;
        let key=unique_request_header(&parts.headers,"idempotency-key").map_err(|_|BusinessError::invalid("COMMAND_KEY_REQUIRED","A valid Idempotency-Key is required.")).and_then(|v|v.map(str::to_owned).ok_or_else(||BusinessError::invalid("COMMAND_KEY_REQUIRED","A valid Idempotency-Key is required.")));
        let body=Arc::new(tokio::sync::Mutex::new(Some(body)));let cache=Arc::new(tokio::sync::OnceCell::<Option<Vec<u8>>>::new());
        let action_target=target.clone();let ingress_target=target.clone();let guard=state.isolated.get(&(target.host.clone(),target.holding_slug.clone())).cloned();
        if let Some(guard)=guard.as_deref(){let request=selection()?;require_holding_company_authority(&guard.holding_pool,&request.company_id).await?;selection=Box::new(move||Ok::<_,BusinessError>(request)) as SelectionResolver;}
        target.authorizer.execute_with_selected_typed_transport_ingress_deferred(SelectedTypedRequest{host:&host,proof,input:selection,access:access(),preparation:FieldAttachmentIntakeCommandSources},move|selected:&SelectedWorkIngress<'_>|->SelectedIngressFuture<(FieldSetRequest,String),BusinessError>{let valid=selected.holding_id()==&ingress_target.holding&&match &ingress_target.company { crate::service_company_ownership::ServiceCompanyOwnership::Fixed(company)=>selected.company_id()==company, crate::service_company_ownership::ServiceCompanyOwnership::RegisteredHolding=>true };let body=body.clone();let cache=cache.clone();let key=key.clone();let policy=ingress_target.policy;Box::pin(async move{
            if !valid{return Err(missing());}
            let bytes=cache.get_or_init(||async{let body=body.lock().await.take()?;axum::body::to_bytes(body,2*1024*1024).await.ok().map(|v|v.to_vec())}).await.as_ref().ok_or_else(invalid)?;
            let input=parse_create(bytes)?;let key=key?;erpx_workflow_server::public::commands::validate_key(&key)?;policy.require_create()?;Ok((input,key))
        })},|_,e|Err(e),move|c,actor,(input,key):(FieldSetRequest,String),fence|{let target=action_target.clone();let guard=guard.clone();Box::pin(async move{
            target.require_company(actor)?;let company=actor.selection().workspace().company_id.clone();
            if let Some(guard)=guard.as_deref(){require_isolated_intake(&mut *c,guard,&target.holding,&company).await?;}
            let availability=FieldIntakeAvailability {uploads_frozen:target.policy.uploads_frozen,scanner_ready:false,preview_ready:false};
            let value=execute_field_attachment_intake_with_live_readiness(c,FieldAttachmentIntakeCommand {actor,fence,holding:&target.holding,company:&company,catalogue:&target.catalogue,clock:target.clock.as_ref(),input:&input,key:&key,availability:&availability},target.readiness.as_ref()).await?;
            let data = crate::field_attachment_intake_contracts::checked_field_intake_set(value.data).map_err(|_|wire_error())?;
            Ok(Ok(data))
        })}).await?.map_err(Into::into)
    }.await;
    response(result, true)
}
