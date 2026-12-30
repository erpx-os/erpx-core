//! PostgreSQL backend for the report-scoped Executive evidence reads.
//!
//! The router (`executive_evidence_read_http`) owns transport validation. This
//! backend owns the Holding-side sequencing the retained TS stack performed in
//! `reportAccess` + `application/executive/evidence.ts`: resolve the sealed
//! actor, recheck current authority, run the report-access gate on the
//! Runtime-owned `executive_reports` / `executive_report_shares` tables, call
//! the per-metric dispatch port on the same serializable Holding connection,
//! then append the evidence-access audit rows in that transaction before
//! returning the dispatch payload.
//!
//! Two seams stay composition-owned because their facts live in other owner
//! crates and cannot be imported here without a dependency cycle:
//! [`ExecutiveEvidenceActorResolver`] (IAM/WorkContext facts behind the PDA
//! verified headers) and [`ExecutiveEvidenceDispatch`] (per-metric owner
//! reads). Both ship fail-closed defaults (`EXECUTIVE_EVIDENCE_UNAVAILABLE`);
//! the lead supplies real ports in composition. The legal application layer
//! (`search_legal_evidence` / `read_legal_evidence`) fits the dispatch port
//! directly once legal facts are supplied.
use crate::adapters::executive_connections_postgres::active_executive_engagement;
use crate::adapters::executive_evidence_read_http::{
    EvidenceFilters, ExecutiveEvidenceReadBackend, ExecutiveEvidenceReadFuture,
    ExecutiveEvidenceReadRequest, ExecutiveEvidenceSearchRequest,
};
use crate::domain::executive_evidence::unavailable;
use crate::public::http_support::HeaderMap;
use crate::public::postgres::{DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;
pub type ExecutiveEvidenceDispatchFuture<'a> = Pin<
    Box<
        dyn Future<Output = Result<(Value, Option<ExecutiveEvidenceAuditWrite>), BusinessError>>
            + Send
            + 'a,
    >,
>;

/// `executiveReportsSql('*', reportByIdCompany)` from
/// `read-tail-sources.json`, renumbered for PostgreSQL.
pub const REPORT_ACCESS_SQL: &str = "SELECT id,company_id,owner_id,definition_json,filters_json,version,updated_at \
     FROM executive_reports WHERE id=$1 AND company_id=$2";
/// `executiveReportSharesSql('*', reportShareByRecipient)`, renumbered.
pub const SHARE_ACCESS_SQL: &str = "SELECT id,report_id,company_id,recipient_id,recipient_name,role,mode,widget_ids_json,\
     definition_json,filters_json,publisher_json,expires_at,revoked_at,version \
     FROM executive_report_shares WHERE report_id=$1 AND company_id=$2 AND recipient_id=$3 \
     AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at>$4)";
/// `people_payroll_rd_exec_report_access` (binds: company, user): the share
/// recipient must still hold an active people engagement.
pub const SHARE_RECIPIENT_EFFECT_SQL: &str = "SELECT 1 FROM hr_people p JOIN hr_engagements e \
     ON e.person_id=p.id AND e.company_id=p.company_id \
     WHERE p.company_id=$1 AND p.user_id=$2 AND p.status='active' AND p.merged_into_id IS NULL \
     AND e.status='active' \
     AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') \
     AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) LIMIT 1";

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "REPORT_NOT_FOUND",
        "This report is unavailable or has not been shared with you.",
    )
}

fn author_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "EXECUTIVE_AUTHOR_REQUIRED",
        "Executive authoring requires an active Level 1 or Level 2 engagement and a reviewed Executive access grant. Holding owners are also eligible.",
    )
}

fn persistence(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(_) => unavailable(),
    }
}

/// Opaque sealed work proof minted by the composition resolver from the
/// sealed `AuthorizedWorkContext` and redeemed only by the owning dispatch
/// port. The runtime backend never interprets it.
#[derive(Clone)]
pub struct ExecutiveEvidenceWorkProof(Arc<dyn std::any::Any + Send + Sync>);

impl ExecutiveEvidenceWorkProof {
    pub fn get<T: 'static>(&self) -> Option<&T> {
        self.0.downcast_ref::<T>()
    }
}

impl From<Arc<dyn std::any::Any + Send + Sync>> for ExecutiveEvidenceWorkProof {
    fn from(proof: Arc<dyn std::any::Any + Send + Sync>) -> Self {
        Self(proof)
    }
}

impl std::fmt::Debug for ExecutiveEvidenceWorkProof {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ExecutiveEvidenceWorkProof(..)")
    }
}

impl PartialEq for ExecutiveEvidenceWorkProof {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for ExecutiveEvidenceWorkProof {}

/// Sealed actor facts the composition resolver derives from the PDA verified
/// context headers. Only the scope ids, role and permission/module sets are
/// read here; the opaque WorkContext stays with the dispatch ports. The
/// version facts are the sealed context's authoritative current values and
/// are rechecked against the Holding tables on every authority recheck.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutiveEvidenceReadActor {
    pub user_id: String,
    pub company_id: String,
    pub assignment_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub role: String,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
    pub expires_at: i64,
    pub beta: bool,
    pub assignment_version: i64,
    pub role_revision: i64,
    pub identity_version: i64,
    pub emergency_until: Option<i64>,
    pub session_id: String,
    pub session_revision: i64,
    pub work_proof: Option<ExecutiveEvidenceWorkProof>,
}

impl ExecutiveEvidenceReadActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|held| held == permission)
    }
}

/// One evidence-access audit write returned by a dispatch port. Rows keep the
/// retained `(recordId, recordVersion)` shape: version `0` (or empty id) is
/// the TS blank/null placeholder and is stored as SQL NULL.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutiveEvidenceAuditWrite {
    pub provider: String,
    pub fields: Vec<String>,
    pub query_hash: String,
    pub rows: Vec<(String, i64)>,
}

/// Composition-owned actor resolution and authority recheck. `resolve` maps
/// the verified PDA headers to the sealed actor; `current_authority` mirrors
/// TS `currentAuthority(actor)` on the caller's Holding connection and fails
/// `EXECUTIVE_ACCESS_CHANGED` when the assignment/IAM facts moved.
pub trait ExecutiveEvidenceActorResolver: Send + Sync {
    fn resolve<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        holding_slug: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<ExecutiveEvidenceReadActor, BusinessError>> + Send + 'a>>;
    fn current_authority<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a ExecutiveEvidenceReadActor,
        now: i64,
    ) -> Pin<Box<dyn Future<Output = Result<(), BusinessError>> + Send + 'a>>;
}

/// Fail-closed resolver: no composition supply wired yet.
pub struct FailClosedEvidenceActorResolver;

impl ExecutiveEvidenceActorResolver for FailClosedEvidenceActorResolver {
    fn resolve<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _host: &'a str,
        _holding_slug: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<ExecutiveEvidenceReadActor, BusinessError>> + Send + 'a>>
    {
        Box::pin(async { Err(unavailable()) })
    }

    fn current_authority<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a ExecutiveEvidenceReadActor,
        _now: i64,
    ) -> Pin<Box<dyn Future<Output = Result<(), BusinessError>> + Send + 'a>> {
        Box::pin(async { Err(unavailable()) })
    }
}

/// Per-metric owner dispatch on the backend's serializable Holding
/// connection. Implementations mirror the TS `searchXEvidence` /
/// `readXEvidence` sequencing for their metric family (including internal
/// authority rechecks) and return the inner payload plus the audit write the
/// backend appends in the same transaction. Metrics without a native port
/// must fail closed with `EXECUTIVE_EVIDENCE_UNAVAILABLE`, never TS SQL.
pub struct DispatchSearch<'a> {
    pub connection: &'a mut PgConnection,
    pub actor: &'a ExecutiveEvidenceReadActor,
    pub report_id: &'a str,
    pub metric: &'a str,
    pub filters: &'a EvidenceFilters,
    pub query: &'a str,
    pub cursor: Option<&'a str>,
    pub limit: u32,
    pub now: i64,
}

pub struct DispatchRead<'a> {
    pub connection: &'a mut PgConnection,
    pub actor: &'a ExecutiveEvidenceReadActor,
    pub report_id: &'a str,
    pub metric: &'a str,
    pub record_id: &'a str,
    pub filters: &'a EvidenceFilters,
    pub now: i64,
}

pub trait ExecutiveEvidenceDispatch: Send + Sync {
    fn search<'a>(&'a self, request: DispatchSearch<'a>) -> ExecutiveEvidenceDispatchFuture<'a>;
    fn read<'a>(&'a self, request: DispatchRead<'a>) -> ExecutiveEvidenceDispatchFuture<'a>;
}

/// Fail-closed dispatch: every metric is unavailable until composition
/// supplies the per-metric owner ports.
pub struct FailClosedEvidenceDispatch;

impl ExecutiveEvidenceDispatch for FailClosedEvidenceDispatch {
    fn search<'a>(&'a self, _request: DispatchSearch<'a>) -> ExecutiveEvidenceDispatchFuture<'a> {
        Box::pin(async { Err(unavailable()) })
    }

    fn read<'a>(&'a self, _request: DispatchRead<'a>) -> ExecutiveEvidenceDispatchFuture<'a> {
        Box::pin(async { Err(unavailable()) })
    }
}

/// Mirrors TS `executiveEligible`: holding owners with `company.owner` pass
/// directly; everyone else needs an active Level 1/2 engagement.
async fn eligible(
    connection: &mut PgConnection,
    actor: &ExecutiveEvidenceReadActor,
) -> Result<bool, Error> {
    if actor.role == "holding_owner" && actor.has_permission("company.owner") {
        return Ok(true);
    }
    active_executive_engagement(connection, &actor.company_id, &actor.user_id).await
}

/// Mirrors TS `requireAuthor` (default permission `executive.report.create`)
/// after the resolver's `currentAuthority` recheck.
async fn require_author(
    connection: &mut PgConnection,
    actor: &ExecutiveEvidenceReadActor,
) -> Result<(), Error> {
    let granted = actor.has_permission("executive.access")
        && actor.has_permission("executive.report.create")
        && eligible(connection, actor).await?;
    if !granted {
        return Err(author_required().into());
    }
    Ok(())
}

/// The retained `reportAccess` gate, evidence subset: unknown report and
/// unshared non-owner both collapse to `REPORT_NOT_FOUND` (TS `missing()`),
/// an owner without author authority fails `EXECUTIVE_AUTHOR_REQUIRED`, and a
/// share recipient whose engagement lapsed also collapses to not-found.
async fn report_gate(
    connection: &mut PgConnection,
    actor: &ExecutiveEvidenceReadActor,
    report_id: &str,
    now: i64,
) -> Result<(), Error> {
    let report =
        sqlx::query("SELECT owner_id FROM executive_reports WHERE id=$1 AND company_id=$2")
            .bind(report_id)
            .bind(&actor.company_id)
            .fetch_optional(&mut *connection)
            .await?;
    let Some(report) = report else {
        return Err(not_found().into());
    };
    let owner_id: String = report.get("owner_id");
    if owner_id == actor.user_id {
        return require_author(connection, actor).await;
    }
    let share: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM executive_report_shares WHERE report_id=$1 AND company_id=$2 AND recipient_id=$3 \
         AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at>$4)",
    )
    .bind(report_id)
    .bind(&actor.company_id)
    .bind(&actor.user_id)
    .bind(now)
    .fetch_optional(&mut *connection)
    .await?;
    if share.is_none() {
        return Err(not_found().into());
    }
    let active: Option<i32> = sqlx::query_scalar(SHARE_RECIPIENT_EFFECT_SQL)
        .bind(&actor.company_id)
        .bind(&actor.user_id)
        .fetch_optional(&mut *connection)
        .await?;
    if active.is_none() {
        return Err(not_found().into());
    }
    Ok(())
}

/// Append the dispatch audit rows with the retained NULLIF placeholder
/// semantics (`PgEvidenceAccessCommand::insert_events`) and the native
/// marker CTE `record_executive_evidence_access` sets for same-unit native
/// evidence transports.
async fn write_audit(
    connection: &mut PgConnection,
    actor: &ExecutiveEvidenceReadActor,
    metric: &str,
    action: &str,
    audit: &ExecutiveEvidenceAuditWrite,
    now: i64,
) -> Result<(), Error> {
    if audit.rows.is_empty() && action == "search" {
        return Ok(());
    }
    let records = serde_json::json!(
        audit
            .rows
            .iter()
            .map(|(id, version)| serde_json::json!({"record_id": id, "record_version": version}))
            .collect::<Vec<_>>()
    );
    sqlx::query(
        "WITH events AS MATERIALIZED(SELECT 'executive-evidence-'||gen_random_uuid()::text id,$1::text company_id,$2::text actor_id,$3::text assignment_id,$4::text provider_id,$5::text metric_id,$6::text action,NULLIF(item.record_id,''),NULLIF(item.record_version,0),$7::jsonb field_ids,$8::text query_hash,$9::bigint created_at FROM jsonb_to_recordset($10::jsonb) AS item(record_id text,record_version bigint)),marker AS MATERIALIZED(SELECT set_config('erpx.native_field_evidence',jsonb_build_object('unit',pg_current_xact_id()::text,'rows',coalesce(jsonb_agg(to_jsonb(events)),'[]'::jsonb))::text,true),set_config('erpx.native_benefits_evidence',jsonb_build_object('unit',pg_current_xact_id()::text,'rows',coalesce(jsonb_agg(to_jsonb(events)),'[]'::jsonb))::text,true) FROM events) INSERT INTO executive_evidence_access_events(id,company_id,actor_id,assignment_id,provider_id,metric_id,action,record_id,record_version,field_ids,query_hash,created_at) SELECT events.* FROM events CROSS JOIN marker",
    )
    .bind(&actor.company_id)
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind(&audit.provider)
    .bind(metric)
    .bind(action)
    .bind(serde_json::json!(audit.fields).to_string())
    .bind(&audit.query_hash)
    .bind(now)
    .bind(records.to_string())
    .execute(&mut *connection)
    .await?;
    Ok(())
}

/// Holding-scoped Pg backend. `holding_id` is the sealed Holding scope (also
/// the target's Holding id); `clock` supplies committed millisecond stamps.
pub struct PgExecutiveEvidenceReadBackend {
    holding: DatabasePool,
    holding_id: String,
    clock: Arc<dyn Fn() -> i64 + Send + Sync>,
    resolver: Arc<dyn ExecutiveEvidenceActorResolver>,
    dispatch: Arc<dyn ExecutiveEvidenceDispatch>,
}

impl PgExecutiveEvidenceReadBackend {
    pub fn new(
        holding: DatabasePool,
        holding_id: impl Into<String>,
        clock: Arc<dyn Fn() -> i64 + Send + Sync>,
        resolver: Arc<dyn ExecutiveEvidenceActorResolver>,
        dispatch: Arc<dyn ExecutiveEvidenceDispatch>,
    ) -> Self {
        Self {
            holding,
            holding_id: holding_id.into(),
            clock,
            resolver,
            dispatch,
        }
    }

    /// Backend with both composition seams fail-closed. Mounting it serves
    /// `EXECUTIVE_EVIDENCE_UNAVAILABLE` for every metric; it exists so the
    /// lead can wire the transport before supplying the ports.
    pub fn with_fail_closed_ports(
        holding: DatabasePool,
        holding_id: impl Into<String>,
        clock: Arc<dyn Fn() -> i64 + Send + Sync>,
    ) -> Self {
        Self::new(
            holding,
            holding_id,
            clock,
            Arc::new(FailClosedEvidenceActorResolver),
            Arc::new(FailClosedEvidenceDispatch),
        )
    }

    pub fn holding_id(&self) -> &str {
        &self.holding_id
    }
}

impl ExecutiveEvidenceReadBackend for PgExecutiveEvidenceReadBackend {
    fn search<'a>(
        &'a self,
        request: ExecutiveEvidenceSearchRequest<'a>,
    ) -> ExecutiveEvidenceReadFuture<'a> {
        Box::pin(async move {
            let headers = request.headers.clone();
            let host = request.host.to_owned();
            let slug = request.holding_slug.to_owned();
            let report_id = request.report_id.to_owned();
            let metric = request.metric.to_owned();
            let filters = request.filters.clone();
            let query = request.query.to_owned();
            let cursor = request.cursor.map(str::to_owned);
            let limit = request.limit;
            let resolver = self.resolver.clone();
            let dispatch = self.dispatch.clone();
            let now = (self.clock)();
            PgUnitOfWork::new(self.holding.clone())
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let headers = headers.clone();
                    let host = host.clone();
                    let slug = slug.clone();
                    let report_id = report_id.clone();
                    let metric = metric.clone();
                    let filters = filters.clone();
                    let query = query.clone();
                    let cursor = cursor.clone();
                    let resolver = resolver.clone();
                    let dispatch = dispatch.clone();
                    Box::pin(async move {
                        let actor = resolver.resolve(&headers, &host, &slug).await?;
                        resolver
                            .current_authority(&mut *connection, &actor, now)
                            .await?;
                        report_gate(&mut *connection, &actor, &report_id, now).await?;
                        let (payload, audit) = dispatch
                            .search(DispatchSearch {
                                connection: &mut *connection,
                                actor: &actor,
                                report_id: &report_id,
                                metric: &metric,
                                filters: &filters,
                                query: &query,
                                cursor: cursor.as_deref(),
                                limit,
                                now,
                            })
                            .await?;
                        resolver
                            .current_authority(&mut *connection, &actor, now)
                            .await?;
                        if let Some(audit) = &audit {
                            write_audit(&mut *connection, &actor, &metric, "search", audit, now)
                                .await?;
                        }
                        resolver
                            .current_authority(&mut *connection, &actor, now)
                            .await?;
                        Ok(payload)
                    })
                })
                .await
                .map_err(persistence)
        })
    }

    fn read<'a>(
        &'a self,
        request: ExecutiveEvidenceReadRequest<'a>,
    ) -> ExecutiveEvidenceReadFuture<'a> {
        Box::pin(async move {
            let headers = request.headers.clone();
            let host = request.host.to_owned();
            let slug = request.holding_slug.to_owned();
            let report_id = request.report_id.to_owned();
            let metric = request.metric.to_owned();
            let record_id = request.record_id.to_owned();
            let filters = request.filters.clone();
            let resolver = self.resolver.clone();
            let dispatch = self.dispatch.clone();
            let now = (self.clock)();
            PgUnitOfWork::new(self.holding.clone())
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let headers = headers.clone();
                    let host = host.clone();
                    let slug = slug.clone();
                    let report_id = report_id.clone();
                    let metric = metric.clone();
                    let record_id = record_id.clone();
                    let filters = filters.clone();
                    let resolver = resolver.clone();
                    let dispatch = dispatch.clone();
                    Box::pin(async move {
                        let actor = resolver.resolve(&headers, &host, &slug).await?;
                        resolver
                            .current_authority(&mut *connection, &actor, now)
                            .await?;
                        report_gate(&mut *connection, &actor, &report_id, now).await?;
                        let (payload, audit) = dispatch
                            .read(DispatchRead {
                                connection: &mut *connection,
                                actor: &actor,
                                report_id: &report_id,
                                metric: &metric,
                                record_id: &record_id,
                                filters: &filters,
                                now,
                            })
                            .await?;
                        resolver
                            .current_authority(&mut *connection, &actor, now)
                            .await?;
                        if let Some(audit) = &audit {
                            write_audit(&mut *connection, &actor, &metric, "open", audit, now)
                                .await?;
                        }
                        resolver
                            .current_authority(&mut *connection, &actor, now)
                            .await?;
                        Ok(payload)
                    })
                })
                .await
                .map_err(persistence)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::postgres::{DatabaseConfig, PoolLimits, connect_pool_lazy};
    use std::time::Duration;

    #[tokio::test]
    async fn fail_closed_resolver_reports_unavailable() {
        let headers = HeaderMap::new();
        let error = FailClosedEvidenceActorResolver
            .resolve(&headers, "acme.example.test", "acme")
            .await
            .unwrap_err();
        assert_eq!(error.code, "EXECUTIVE_EVIDENCE_UNAVAILABLE");
    }

    #[tokio::test]
    async fn fail_closed_backend_reports_unavailable() {
        let config = DatabaseConfig::from_url("postgres://unused.invalid/erpx").unwrap();
        let pool = connect_pool_lazy(
            &config,
            PoolLimits {
                max_connections: 1,
                acquire_timeout: Duration::from_secs(1),
            },
        )
        .unwrap();
        let backend = PgExecutiveEvidenceReadBackend::with_fail_closed_ports(
            pool,
            "h001",
            Arc::new(|| 1_700_000_000_000),
        );
        let filters = EvidenceFilters {
            from: "2026-01-01".into(),
            to: "2026-12-31".into(),
            currency: "THB".into(),
        };
        let headers = HeaderMap::new();
        let error = backend
            .search(ExecutiveEvidenceSearchRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                report_id: "report-1",
                metric: "active-legal-holds",
                filters: &filters,
                query: "",
                cursor: None,
                limit: 25,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "EXECUTIVE_EVIDENCE_UNAVAILABLE");
    }

    #[test]
    fn gate_sql_keeps_the_retained_report_and_share_predicates() {
        assert!(REPORT_ACCESS_SQL.contains("FROM executive_reports WHERE id=$1 AND company_id=$2"));
        assert!(
            SHARE_ACCESS_SQL
                .contains("revoked_at IS NULL AND (expires_at IS NULL OR expires_at>$4)")
        );
        assert!(SHARE_RECIPIENT_EFFECT_SQL.contains("FROM hr_people p JOIN hr_engagements e"));
    }
}
