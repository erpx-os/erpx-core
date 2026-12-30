//! Composition seams for the Executive evidence-read and MCP backends
//! (`PgExecutiveEvidenceReadBackend`, `PgExecutiveMcpBackend`).
//! The evidence resolver is real; the MCP engine serves the metric
//! catalogue and fails the data tools closed until the generation
//! worker metric port is promoted (see `query_metric_read`).
use crate::business_http::BusinessScopeSlugs;
use crate::executive_generation_worker::ExecutiveContextView;
use crate::executive_report_commands::{
    catalog_available_ids, current_authority_actor, metric_catalog_values,
};
use erpx_commercial_server::public::{
    asset_package_mode::{ResolvedPackageEnvironment, resolve_assets_package_mode},
    purchases::{
        CapabilityPurpose, CommercialCatalogue, CompanyPackageGrant, CompanyPackageHistoryRight,
        CompanyPurchaseReadPort, PackageEnforcementMode, PgCompanyPurchaseReader,
        current_package_catalogue,
    },
};
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    effective_authority::{
        HoldingWorkAuthorizer, HoldingWorkSourcePreparation, WorkAuthorizationRequest,
        WorkPermissionRequirement,
    },
};
use erpx_platform_runtime_server::public::{
    executive_evidence::{
        DispatchRead, DispatchSearch, ExecutiveEvidenceActorResolver, ExecutiveEvidenceAuditWrite,
        ExecutiveEvidenceDispatch, ExecutiveEvidenceDispatchFuture, ExecutiveEvidenceReadActor,
        EvidenceFilters,
    },
    executive_mcp::{
        ExecutiveMcpHoldingPools, ExecutiveMcpMetricEngine, Filters as McpFilters, McpActor,
        McpToolFuture,
    },
    http_support::HeaderMap,
    postgres::{DatabasePool, PgTransactionError, PgWorkFuture},
};
use erpx_maintenance_server::public::read::{
    MaintenanceDowntimeCursor, MaintenanceDowntimeEvidenceProof, MaintenanceDowntimeQuery,
    read_maintenance_downtime_evidence_for_proof,
};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXECUTIVE_EVIDENCE_UNAVAILABLE",
        "The native Executive evidence service is unavailable.",
    )
}

fn missing_target() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn business(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct EvidenceReadSources;

impl HoldingWorkSourcePreparation for EvidenceReadSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

/// One registered Holding target for the report-scoped evidence reads.
/// The authorizer is the per-Holding one PDA already builds for the
/// executive targets; the company is selected per request (see §2.1a).
pub struct ExecutiveEvidenceResolver {
    host: String,
    holding_slug: String,
    holding: HoldingId,
    companies: Vec<CompanyId>,
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    authorizer: Arc<HoldingWorkAuthorizer>,
}

impl ExecutiveEvidenceResolver {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        host: String,
        holding_slug: String,
        holding: HoldingId,
        companies: Vec<CompanyId>,
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        authorizer: Arc<HoldingWorkAuthorizer>,
    ) -> Self {
        Self {
            host,
            holding_slug,
            holding,
            companies,
            policy,
            scopes,
            authorizer,
        }
    }

    /// §2.1a company selection: the `x-erpx-context-company` header
    /// (same selection rule as `executive_reports::resolve_target`),
    /// falling back to the holding's only registered company.
    fn company(&self, headers: &HeaderMap) -> Result<CompanyId, BusinessError> {
        match unique_request_header(headers, "x-erpx-context-company")? {
            Some(requested) => self
                .companies
                .iter()
                .find(|company| company.as_str() == requested)
                .cloned()
                .ok_or_else(missing_target),
            None if self.companies.len() == 1 => Ok(self.companies[0].clone()),
            None if self.companies.is_empty() => Err(missing_target()),
            None => Err(BusinessError::new(
                FailureKind::Conflict,
                "WORK_COMPANY_REQUIRED",
                "Select the Company before reading this Holding workspace.",
            )),
        }
    }
}

impl ExecutiveEvidenceActorResolver for ExecutiveEvidenceResolver {
    fn resolve<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        holding_slug: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<ExecutiveEvidenceReadActor, BusinessError>> + Send + 'a>>
    {
        Box::pin(async move {
            if host != self.host || holding_slug != self.holding_slug {
                return Err(missing_target());
            }
            let inbound = parse_inbound_account_request(&self.policy, headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(missing_target());
            }
            if unique_request_header(headers, "origin")?
                .is_some_and(|value| value != inbound.expected_origin())
            {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "ORIGIN_FORBIDDEN",
                    "Use the application origin.",
                ));
            }
            let company = self.company(headers)?;
            let (branch, department) = self.scopes.slugs(headers)?;
            let captured = CapturedHoldingMutation::capture(headers, branch, department);
            let expected_company = company.clone();
            let holding = self.holding.clone();
            self.authorizer
                .execute_with_sources_deferred(
                    host,
                    inbound.into_proof(),
                    move || captured.resolve_read(company),
                    WorkAuthorizationRequest {
                        permission: WorkPermissionRequirement::SelectedAssignment,
                        module: None,
                        destination: "executive/evidence".into(),
                        api: true,
                    },
                    EvidenceReadSources,
                    move |_connection, current| {
                        let holding = holding.clone();
                        let company = expected_company.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(missing_target().into());
                            }
                            let selected = current.selection();
                            let workspace = selected.workspace();
                            let assignment = selected.assignment();
                            let work_proof: Arc<dyn std::any::Any + Send + Sync> = Arc::new(
                                MaintenanceDowntimeEvidenceProof::from_authorized_work_context(
                                    current,
                                ),
                            );
                            Ok(ExecutiveEvidenceReadActor {
                                user_id: current.user_id().as_str().to_owned(),
                                company_id: workspace.company_id.as_str().to_owned(),
                                assignment_id: assignment.id.as_str().to_owned(),
                                branch_id: workspace
                                    .branch_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned()),
                                department_id: workspace
                                    .department_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned()),
                                role: assignment.role.clone(),
                                permissions: current.command_iam_metadata().permissions.clone(),
                                modules: current.modules().to_vec(),
                                expires_at: current.expires_at(),
                                beta: current.beta(),
                                assignment_version: assignment.version,
                                role_revision: selected.role_revision(),
                                identity_version: current.command_iam_metadata().identity_version,
                                emergency_until: current.emergency_until(),
                                session_id: current.session_id().as_str().to_owned(),
                                session_revision: selected.revision(),
                                work_proof: Some(work_proof.into()),
                            })
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }

    fn current_authority<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a ExecutiveEvidenceReadActor,
        now: i64,
    ) -> Pin<Box<dyn Future<Output = Result<(), BusinessError>> + Send + 'a>> {
        Box::pin(async move {
            current_authority_actor(
                connection,
                &actor.assignment_id,
                &actor.company_id,
                &actor.user_id,
                &actor.role,
                actor.branch_id.as_deref(),
                actor.department_id.as_deref(),
                Some(actor.assignment_version),
                Some(actor.role_revision),
                Some(actor.identity_version),
                actor.emergency_until,
                Some(actor.session_id.as_str()),
                Some(actor.session_revision),
                now,
            )
            .await
            .map_err(business)
        })
    }
}

const DOWNTIME_METRIC: &str = "asset-downtime";
const DOWNTIME_CAPABILITY: &str = "assets.downtime";
const DOWNTIME_PROVIDER: &str = "maintenance-downtime-work-orders";
const DOWNTIME_SEARCH_FIELDS: [&str; 7] = [
    "title",
    "status",
    "asset_code",
    "asset_name",
    "downtime_started_at",
    "downtime_ended_at",
    "version",
];

fn evidence_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "EVIDENCE_FORBIDDEN",
        "This source record is not available in the current role or scope.",
    )
}

fn evidence_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "EVIDENCE_NOT_FOUND",
        "This source record is unavailable in the selected role, scope or filters.",
    )
}

fn evidence_cursor_invalid() -> BusinessError {
    BusinessError::invalid(
        "EVIDENCE_CURSOR_INVALID",
        "The source record cursor is invalid. Refresh the evidence list.",
    )
}

fn evidence_value_invalid(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, "EVIDENCE_VALUE_INVALID", message)
}

fn evidence_number(value: &str, message: &'static str) -> Result<i64, BusinessError> {
    let parsed: i64 = value
        .trim()
        .parse()
        .map_err(|_| evidence_value_invalid(message))?;
    if parsed.checked_abs().is_none_or(|abs| abs > 9_007_199_254_740_991) {
        return Err(evidence_value_invalid(message));
    }
    Ok(parsed)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn day_ms(value: &str) -> Result<i64, BusinessError> {
    let invalid = || {
        BusinessError::invalid(
            "EXECUTIVE_EVIDENCE_REQUEST_INVALID",
            "Use one bounded Executive evidence search or read.",
        )
    };
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return Err(invalid());
    }
    let num = |range: std::ops::Range<usize>| -> Result<i64, BusinessError> {
        let part = value.get(range).ok_or_else(invalid)?;
        if !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(invalid());
        }
        part.parse().map_err(|_| invalid())
    };
    let year = num(0..4)?;
    let month = num(5..7)?;
    let day = num(8..10)?;
    if !(1..=12).contains(&month) || day < 1 {
        return Err(invalid());
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max_day = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if day > max_day {
        return Err(invalid());
    }
    Ok(days_from_civil(year, month, day) * 86_400_000)
}

fn decode_downtime_cursor(raw: &str) -> Result<MaintenanceDowntimeCursor, BusinessError> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(raw)
        .map_err(|_| evidence_cursor_invalid())?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| evidence_cursor_invalid())?;
    let ended_at = value
        .get("endedAt")
        .and_then(Value::as_i64)
        .filter(|v| {
            v.checked_abs()
                .is_some_and(|abs| abs <= 9_007_199_254_740_991)
        })
        .ok_or_else(evidence_cursor_invalid)?;
    let id = value
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty() && id.encode_utf16().count() <= 200)
        .ok_or_else(evidence_cursor_invalid)?
        .to_owned();
    Ok(MaintenanceDowntimeCursor { ended_at, id })
}

fn encode_downtime_cursor(ended_at: i64, id: &str) -> String {
    use base64::Engine;
    #[derive(Serialize)]
    struct Cursor<'a> {
        #[serde(rename = "endedAt")]
        ended_at: i64,
        id: &'a str,
    }
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(serde_json::to_vec(&Cursor { ended_at, id }).unwrap_or_default())
}

fn encode_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*'
            | b'\'' | b'(' | b')' => out.push(char::from(byte)),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[derive(Serialize)]
struct DowntimeFilters<'a> {
    from: &'a str,
    to: &'a str,
    currency: &'a str,
}

#[derive(Serialize)]
struct DowntimeSearchHash<'a> {
    #[serde(rename = "providerId")]
    provider_id: &'a str,
    metric: &'a str,
    filters: DowntimeFilters<'a>,
    query: &'a str,
    cursor: Option<&'a str>,
}

#[derive(Serialize)]
struct DowntimeReadHash<'a> {
    #[serde(rename = "providerId")]
    provider_id: &'a str,
    metric: &'a str,
    filters: DowntimeFilters<'a>,
    #[serde(rename = "recordId")]
    record_id: &'a str,
}

fn downtime_hash(input: &str) -> String {
    hex::encode(Sha256::digest(input.as_bytes()))
}

fn downtime_view(holding_id: &HoldingId, actor: &ExecutiveEvidenceReadActor) -> ExecutiveContextView {
    ExecutiveContextView {
        holding_id: holding_id.as_str().to_owned(),
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        role: actor.role.clone(),
        scope_kind: if actor.department_id.is_some() {
            "department"
        } else if actor.branch_id.is_some() {
            "branch"
        } else {
            "holding"
        },
        role_revision: actor.role_revision,
        identity_version: actor.identity_version,
        beta: actor.beta,
        permissions: actor.permissions.clone(),
        modules: actor.modules.clone(),
    }
}

fn downtime_proof(
    actor: &ExecutiveEvidenceReadActor,
) -> Result<&MaintenanceDowntimeEvidenceProof, BusinessError> {
    actor
        .work_proof
        .as_ref()
        .and_then(|proof| proof.get::<MaintenanceDowntimeEvidenceProof>())
        .ok_or_else(unavailable)
}

fn downtime_purchase_mode() -> Result<PackageEnforcementMode, BusinessError> {
    let raw_mode = std::env::var_os("ERPX_ASSETS_PACKAGE_ENFORCEMENT");
    resolve_assets_package_mode(
        raw_mode
            .as_deref()
            .map(|value| value.to_str().unwrap_or("")),
        || {
            Ok(ResolvedPackageEnvironment::from_trusted_runtime(
                std::env::var("ERPX_ENVIRONMENT").unwrap_or_default(),
            ))
        },
    )
}

fn downtime_purchase_gate(
    mode: PackageEnforcementMode,
    catalogue: &CommercialCatalogue,
    grants: &[CompanyPackageGrant],
    history: &[CompanyPackageHistoryRight],
    company: &str,
    now: i64,
) -> Result<(), BusinessError> {
    let decision = catalogue.purchased_capability(
        grants,
        company,
        DOWNTIME_CAPABILITY,
        CapabilityPurpose::History,
        now,
        history,
    );
    if mode.permits(decision) {
        return Ok(());
    }
    Err(evidence_forbidden())
}

async fn require_downtime_purchase(
    connection: &mut PgConnection,
    holding_id: &HoldingId,
    company: &CompanyId,
    now: i64,
) -> Result<(), BusinessError> {
    let mode = downtime_purchase_mode()?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(());
    }
    let catalogue = current_package_catalogue()?;
    let facts =
        PgCompanyPurchaseReader::new(holding_id.clone(), company.clone(), connection, &catalogue)
            .read(company)
            .await
            .map_err(business)?;
    downtime_purchase_gate(
        mode,
        &catalogue,
        &facts.grants,
        &facts.history,
        company.as_str(),
        now,
    )
}

async fn require_downtime_gate(
    connection: &mut PgConnection,
    holding_id: &HoldingId,
    actor: &ExecutiveEvidenceReadActor,
    now: i64,
) -> Result<(), BusinessError> {
    let view = downtime_view(holding_id, actor);
    let available = catalog_available_ids(connection, &view)
        .await
        .map_err(business)?;
    if !available.contains(DOWNTIME_METRIC) {
        return Err(evidence_forbidden());
    }
    let company = CompanyId::new(actor.company_id.clone())?;
    require_downtime_purchase(connection, holding_id, &company, now).await
}

fn map_downtime_error(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error)
            if matches!(error.code, "PERMISSION_REQUIRED" | "MODULE_FORBIDDEN") =>
        {
            evidence_forbidden()
        }
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn downtime_window(filters: &EvidenceFilters) -> Result<(i64, i64), BusinessError> {
    Ok((day_ms(&filters.from)?, day_ms(&filters.to)? + 86_400_000))
}

async fn downtime_rows(
    connection: &mut PgConnection,
    actor: &ExecutiveEvidenceReadActor,
    query: MaintenanceDowntimeQuery,
    now: i64,
) -> Result<Vec<erpx_maintenance_server::public::read::MaintenanceDowntimeEvidenceRow>, BusinessError> {
    let proof = downtime_proof(actor)?;
    read_maintenance_downtime_evidence_for_proof(
        connection,
        proof,
        &query,
        TimestampMillis::new(now),
    )
    .await
    .map_err(map_downtime_error)
}

fn downtime_metric_gate(metric: &str) -> Result<(), BusinessError> {
    if metric != DOWNTIME_METRIC {
        return Err(unavailable());
    }
    Ok(())
}

pub struct ExecutiveDowntimeDispatch {
    holding: HoldingId,
}

impl ExecutiveDowntimeDispatch {
    pub fn new(holding: HoldingId) -> Self {
        Self { holding }
    }
}

impl ExecutiveEvidenceDispatch for ExecutiveDowntimeDispatch {
    fn search<'a>(&'a self, request: DispatchSearch<'a>) -> ExecutiveEvidenceDispatchFuture<'a> {
        Box::pin(async move {
            downtime_metric_gate(request.metric)?;
            require_downtime_gate(
                request.connection,
                &self.holding,
                request.actor,
                request.now,
            )
            .await?;
            let cursor = match request.cursor {
                Some(raw) => Some(decode_downtime_cursor(raw)?),
                None => None,
            };
            let (from, to) = downtime_window(request.filters)?;
            let limit = i32::try_from(request.limit).unwrap_or(i32::MAX);
            let rows = downtime_rows(
                request.connection,
                request.actor,
                MaintenanceDowntimeQuery {
                    from,
                    to,
                    query: request.query.to_owned(),
                    limit,
                    cursor,
                    record_id: None,
                },
                request.now,
            )
            .await?;
            let has_more = rows.len() > request.limit as usize;
            let items: Vec<_> = rows.into_iter().take(request.limit as usize).collect();
            let mut audit_rows = Vec::with_capacity(items.len());
            let mut payload_items = Vec::with_capacity(items.len());
            for row in &items {
                let started = evidence_number(
                    &row.downtime_started_at,
                    "The source returned an invalid downtime start.",
                )?;
                let ended = evidence_number(
                    &row.downtime_ended_at,
                    "The source returned an invalid downtime end.",
                )?;
                let version = evidence_number(&row.version, "The source returned an invalid version.")?;
                audit_rows.push((row.id.clone(), version));
                payload_items.push(json!({
                    "id": row.id,
                    "title": row.title,
                    "status": row.status,
                    "asset_code": row.asset_code,
                    "asset_name": row.asset_name,
                    "downtime_started_at": started,
                    "downtime_ended_at": ended,
                    "version": version,
                    "href": format!("/maintenance/{}", encode_component(&row.id)),
                    "label": row.title,
                    "summary": format!("{} · {} · {}", row.asset_code, row.asset_name, row.status),
                }));
            }
            let query_hash = downtime_hash(
                &serde_json::to_string(&DowntimeSearchHash {
                    provider_id: DOWNTIME_PROVIDER,
                    metric: request.metric,
                    filters: DowntimeFilters {
                        from: &request.filters.from,
                        to: &request.filters.to,
                        currency: &request.filters.currency,
                    },
                    query: request.query,
                    cursor: request.cursor,
                })
                .map_err(|_| unavailable())?,
            );
            let next_cursor = match (has_more, items.last()) {
                (true, Some(row)) => Some(encode_downtime_cursor(
                    evidence_number(&row.downtime_ended_at, "The source returned an invalid downtime end.")?,
                    &row.id,
                )),
                _ => None,
            };
            Ok((
                json!({
                    "provider": DOWNTIME_PROVIDER,
                    "metric": request.metric,
                    "fields": DOWNTIME_SEARCH_FIELDS,
                    "items": payload_items,
                    "hasMore": has_more,
                    "nextCursor": next_cursor,
                    "queryHash": query_hash,
                }),
                Some(ExecutiveEvidenceAuditWrite {
                    provider: DOWNTIME_PROVIDER.to_owned(),
                    fields: DOWNTIME_SEARCH_FIELDS.iter().map(|f| f.to_string()).collect(),
                    query_hash,
                    rows: audit_rows,
                }),
            ))
        })
    }

    fn read<'a>(&'a self, request: DispatchRead<'a>) -> ExecutiveEvidenceDispatchFuture<'a> {
        Box::pin(async move {
            downtime_metric_gate(request.metric)?;
            require_downtime_gate(
                request.connection,
                &self.holding,
                request.actor,
                request.now,
            )
            .await?;
            let (from, to) = downtime_window(request.filters)?;
            let rows = downtime_rows(
                request.connection,
                request.actor,
                MaintenanceDowntimeQuery {
                    from,
                    to,
                    query: String::new(),
                    limit: 1,
                    cursor: None,
                    record_id: Some(request.record_id.to_owned()),
                },
                request.now,
            )
            .await?;
            let Some(row) = rows.into_iter().next() else {
                return Err(evidence_not_found());
            };
            let started = evidence_number(
                &row.downtime_started_at,
                "The source returned an invalid downtime start.",
            )?;
            let ended = evidence_number(
                &row.downtime_ended_at,
                "The source returned an invalid downtime end.",
            )?;
            let version = evidence_number(&row.version, "The source returned an invalid version.")?;
            let query_hash = downtime_hash(
                &serde_json::to_string(&DowntimeReadHash {
                    provider_id: DOWNTIME_PROVIDER,
                    metric: DOWNTIME_METRIC,
                    filters: DowntimeFilters {
                        from: &request.filters.from,
                        to: &request.filters.to,
                        currency: &request.filters.currency,
                    },
                    record_id: request.record_id,
                })
                .map_err(|_| unavailable())?,
            );
            Ok((
                json!({
                    "provider": DOWNTIME_PROVIDER,
                    "metric": DOWNTIME_METRIC,
                    "fields": DOWNTIME_SEARCH_FIELDS,
                    "record": {
                        "id": row.id,
                        "title": row.title,
                        "status": row.status,
                        "asset_code": row.asset_code,
                        "asset_name": row.asset_name,
                        "downtime_started_at": started,
                        "downtime_ended_at": ended,
                        "duration_ms": (i128::from(ended) - i128::from(started)).to_string(),
                        "version": version,
                        "href": format!("/maintenance/{}", encode_component(&row.id)),
                    },
                    "queryHash": query_hash,
                }),
                Some(ExecutiveEvidenceAuditWrite {
                    provider: DOWNTIME_PROVIDER.to_owned(),
                    fields: DOWNTIME_SEARCH_FIELDS.iter().map(|f| f.to_string()).collect(),
                    query_hash,
                    rows: vec![(row.id.clone(), version)],
                }),
            ))
        })
    }
}

fn mcp_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXECUTIVE_UNAVAILABLE",
        "Executive MCP is temporarily unavailable. Retry later.",
    )
}

fn mcp_business(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(_) => mcp_unavailable(),
    }
}

fn work_strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Composition metric engine behind `data` / `catalog` / `metric`.
pub struct ExecutiveMcpEngine {
    pools: Arc<dyn ExecutiveMcpHoldingPools>,
}

impl ExecutiveMcpEngine {
    pub fn new(pools: Arc<dyn ExecutiveMcpHoldingPools>) -> Self {
        Self { pools }
    }

    fn view(actor: &McpActor) -> ExecutiveContextView {
        let work = &actor.work;
        ExecutiveContextView {
            holding_id: work
                .get("holdingId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            company_id: actor.company_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            user_id: actor.user_id.clone(),
            assignment_id: work
                .get("assignmentId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            role: work
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            scope_kind: if actor.department_id.is_some() {
                "department"
            } else if actor.branch_id.is_some() {
                "branch"
            } else {
                "holding"
            },
            role_revision: work
                .get("iam")
                .and_then(|iam| iam.get("queuedAssignmentVersion"))
                .and_then(Value::as_i64)
                .unwrap_or(0),
            identity_version: work
                .get("iam")
                .and_then(|iam| iam.get("identityVersion"))
                .and_then(Value::as_i64)
                .unwrap_or(0),
            beta: work.get("beta").and_then(Value::as_bool).unwrap_or(false),
            permissions: work_strings(work.get("permissions")),
            modules: work_strings(work.get("modules")),
        }
    }
}

impl ExecutiveMcpMetricEngine for ExecutiveMcpEngine {
    fn data<'a>(
        &'a self,
        _actor: &'a McpActor,
        _dashboard_id: &'a str,
        _filters: Option<&'a McpFilters>,
    ) -> McpToolFuture<'a, Value> {
        Box::pin(async { Err(mcp_unavailable()) })
    }

    fn catalog<'a>(&'a self, actor: &'a McpActor) -> McpToolFuture<'a, Value> {
        Box::pin(async move {
            let holding_id = actor
                .work
                .get("holdingId")
                .and_then(Value::as_str)
                .ok_or_else(mcp_unavailable)?;
            let pool: DatabasePool = self
                .pools
                .holding_pool(holding_id)
                .ok_or_else(mcp_unavailable)?;
            let view = Self::view(actor);
            let mut connection = pool.raw().acquire().await.map_err(|_| mcp_unavailable())?;
            let values = metric_catalog_values(&mut connection, &view)
                .await
                .map_err(mcp_business)?;
            serde_json::to_value(values).map_err(|_| mcp_unavailable())
        })
    }

    fn metric<'a>(
        &'a self,
        _actor: &'a McpActor,
        _metric: &'a str,
        _filters: &'a McpFilters,
        _breakdown: &'a str,
    ) -> McpToolFuture<'a, Value> {
        Box::pin(async { Err(mcp_unavailable()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;

    fn actor(permissions: &[&str], modules: &[&str]) -> ExecutiveEvidenceReadActor {
        ExecutiveEvidenceReadActor {
            user_id: "user-1".into(),
            company_id: "company-1".into(),
            assignment_id: "assignment-1".into(),
            branch_id: None,
            department_id: None,
            role: "viewer".into(),
            permissions: permissions.iter().map(|p| p.to_string()).collect(),
            modules: modules.iter().map(|m| m.to_string()).collect(),
            expires_at: 2_000_000_000_000,
            beta: false,
            assignment_version: 1,
            role_revision: 2,
            identity_version: 3,
            emergency_until: None,
            session_id: "session-1".into(),
            session_revision: 4,
            work_proof: None,
        }
    }

    #[test]
    fn downtime_cursor_round_trips() {
        let encoded = encode_downtime_cursor(1_700_000_000_000, "work-1");
        let decoded = decode_downtime_cursor(&encoded).unwrap();
        assert_eq!(decoded.ended_at, 1_700_000_000_000);
        assert_eq!(decoded.id, "work-1");
    }

    #[test]
    fn downtime_cursor_rejects_invalid_shapes() {
        for raw in [
            "!!!not-base64!!!".to_string(),
            base64::engine::general_purpose::URL_SAFE_NO_PAD
                .encode(br#"{"endedAt":"soon","id":"work-1"}"#),
            base64::engine::general_purpose::URL_SAFE_NO_PAD
                .encode(br#"{"endedAt":1.5,"id":"work-1"}"#),
            base64::engine::general_purpose::URL_SAFE_NO_PAD
                .encode(br#"{"endedAt":9007199254740993,"id":"work-1"}"#),
            base64::engine::general_purpose::URL_SAFE_NO_PAD
                .encode(br#"{"endedAt":1,"id":""}"#),
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(br#"{"endedAt":1}"#),
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b"not json"),
        ] {
            let error = decode_downtime_cursor(&raw).unwrap_err();
            assert_eq!(error.code, "EVIDENCE_CURSOR_INVALID", "{raw}");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
    }

    #[test]
    fn evidence_number_rejects_unsafe_and_invalid() {
        assert_eq!(evidence_number("42", "x").unwrap(), 42);
        assert_eq!(evidence_number("-7", "x").unwrap(), -7);
        for raw in ["", "abc", "1.5", "1e3", "9007199254740993", "99999999999999999999999"] {
            assert_eq!(
                evidence_number(raw, "x").unwrap_err().code,
                "EVIDENCE_VALUE_INVALID",
                "{raw}"
            );
        }
    }

    #[test]
    fn downtime_cursor_accepts_safe_integer_max_only() {
        let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(br#"{"endedAt":9007199254740991,"id":"work-1"}"#);
        assert_eq!(decode_downtime_cursor(&raw).unwrap().ended_at, 9_007_199_254_740_991);
        let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(br#"{"endedAt":9007199254740992,"id":"work-1"}"#);
        assert_eq!(
            decode_downtime_cursor(&raw).unwrap_err().code,
            "EVIDENCE_CURSOR_INVALID"
        );
    }

    #[test]
    fn day_ms_rejects_impossible_or_signed_dates() {
        for raw in ["2026-02-29", "2026-04-31", "2026-13-01", "+026-01-01", "2026-00-10", "2026-01-00"] {
            assert_eq!(
                day_ms(raw).unwrap_err().code,
                "EXECUTIVE_EVIDENCE_REQUEST_INVALID",
                "{raw}"
            );
        }
        assert!(day_ms("2024-02-29").is_ok());
    }

    #[test]
    fn downtime_window_matches_ts_day_bounds() {
        let filters = EvidenceFilters {
            from: "2026-01-01".into(),
            to: "2026-12-31".into(),
            currency: "THB".into(),
        };
        let (from, to) = downtime_window(&filters).unwrap();
        assert_eq!(from, 1_767_225_600_000);
        assert_eq!(to, 1_798_761_600_000);
    }

    #[test]
    fn downtime_hash_matches_search_and_read_shapes() {
        let search = serde_json::to_string(&DowntimeSearchHash {
            provider_id: DOWNTIME_PROVIDER,
            metric: DOWNTIME_METRIC,
            filters: DowntimeFilters { from: "2026-01-01", to: "2026-12-31", currency: "THB" },
            query: "",
            cursor: None,
        })
        .unwrap();
        assert_eq!(
            search,
            r#"{"providerId":"maintenance-downtime-work-orders","metric":"asset-downtime","filters":{"from":"2026-01-01","to":"2026-12-31","currency":"THB"},"query":"","cursor":null}"#
        );
        let read = serde_json::to_string(&DowntimeReadHash {
            provider_id: DOWNTIME_PROVIDER,
            metric: DOWNTIME_METRIC,
            filters: DowntimeFilters { from: "2026-01-01", to: "2026-12-31", currency: "THB" },
            record_id: "work-1",
        })
        .unwrap();
        assert_eq!(
            read,
            r#"{"providerId":"maintenance-downtime-work-orders","metric":"asset-downtime","filters":{"from":"2026-01-01","to":"2026-12-31","currency":"THB"},"recordId":"work-1"}"#
        );
        assert_eq!(downtime_hash("").len(), 64);
    }

    #[test]
    fn downtime_proof_requires_sealed_work_proof() {
        let unsealed = actor(&["records.read"], &["maintenance"]);
        assert_eq!(
            downtime_proof(&unsealed).unwrap_err().code,
            "EXECUTIVE_EVIDENCE_UNAVAILABLE"
        );
    }

    #[test]
    fn downtime_view_derives_scope_kind() {
        let holding = HoldingId::new("holding-1").unwrap();
        let mut scoped = actor(&["records.read"], &["maintenance"]);
        scoped.branch_id = Some("branch-1".into());
        assert_eq!(downtime_view(&holding, &scoped).scope_kind, "branch");
        scoped.department_id = Some("dept-1".into());
        let view = downtime_view(&holding, &scoped);
        assert_eq!(view.scope_kind, "department");
        assert_eq!(view.role_revision, 2);
        assert_eq!(view.identity_version, 3);
    }

    fn grant(company: &str) -> CompanyPackageGrant {
        CompanyPackageGrant {
            company_id: company.to_owned(),
            package_id: "assets".into(),
            package_version: 1,
            state: "active".into(),
            starts_at: 0,
            ends_at: None,
            version: 1,
            reason: String::new(),
            evidence: String::new(),
        }
    }

    fn history_right(company: &str) -> CompanyPackageHistoryRight {
        CompanyPackageHistoryRight {
            company_id: company.to_owned(),
            package_id: "assets".into(),
            package_version: 1,
            source_grant_version: 1,
            source_event_id: "event-1".into(),
            retained_at: 0,
        }
    }

    #[test]
    fn downtime_purchase_gate_denies_without_history_proof_when_enforced() {
        let catalogue = current_package_catalogue().unwrap();
        let now = 1_700_000_000_000;
        let denied = downtime_purchase_gate(
            PackageEnforcementMode::Enforced,
            &catalogue,
            &[],
            &[],
            "company-1",
            now,
        )
        .unwrap_err();
        assert_eq!(denied.code, "EVIDENCE_FORBIDDEN");
        assert_eq!(denied.kind, FailureKind::Forbidden);
        let other_company = [grant("company-2")];
        let denied = downtime_purchase_gate(
            PackageEnforcementMode::Enforced,
            &catalogue,
            &other_company,
            &[],
            "company-1",
            now,
        )
        .unwrap_err();
        assert_eq!(denied.code, "EVIDENCE_FORBIDDEN");
    }

    #[test]
    fn downtime_purchase_gate_allows_grant_or_retained_history() {
        let catalogue = current_package_catalogue().unwrap();
        let now = 1_700_000_000_000;
        let grants = [grant("company-1")];
        assert!(
            downtime_purchase_gate(
                PackageEnforcementMode::Enforced,
                &catalogue,
                &grants,
                &[],
                "company-1",
                now,
            )
            .is_ok()
        );
        let history = [history_right("company-1")];
        assert!(
            downtime_purchase_gate(
                PackageEnforcementMode::Enforced,
                &catalogue,
                &[],
                &history,
                "company-1",
                now,
            )
            .is_ok()
        );
        assert!(
            downtime_purchase_gate(
                PackageEnforcementMode::Shadow,
                &catalogue,
                &[],
                &[],
                "company-1",
                now,
            )
            .is_ok()
        );
        assert!(
            downtime_purchase_gate(
                PackageEnforcementMode::Disabled,
                &catalogue,
                &[],
                &[],
                "company-1",
                now,
            )
            .is_ok()
        );
    }

    #[test]
    fn non_downtime_metric_stays_fail_closed() {
        assert!(downtime_metric_gate(DOWNTIME_METRIC).is_ok());
        for metric in ["active-legal-holds", "open-work-orders", ""] {
            assert_eq!(
                downtime_metric_gate(metric).unwrap_err().code,
                "EXECUTIVE_EVIDENCE_UNAVAILABLE",
                "{metric}"
            );
        }
    }

}
