//! Owner-local axum ingress for the deferred payroll reads:
//! `GET .../people/payroll/runs/{id}/readiness`,
//! `GET .../people/payroll/runs/{id}/other-liabilities`,
//! `GET .../people/{id}`.
//!
//! Subpath dispatch, gates, the `{data: ...}` envelope, status codes and
//! `private, no-store` headers mirror the retained Next catch-all,
//! including the route-level people trim and the other-liabilities
//! no-query rejection. Purchase wrappers are bound through
//! `DeferredPorts` (packet §5); with no port bound they follow the wave-2
//! deviation (gateway permissions trusted). Like the sibling R3 slices,
//! `canonicalDestinationLinks` wrapping stays with the retained route
//! until composition mounts this router.

use super::application::{
    CompositionPorts, DeferredPorts, PayrollDeferredRead, get_person, other_liabilities,
    payroll_readiness,
};
use super::domain::{
    DeferredActor, configuration_invalid, full_profile, invalid, invalid_query, trimmed_person,
    valid_id, valid_slug,
};
use super::postgres::{PgPayrollAdjustmentPort, PgPayrollDeferredRead, PgThaiEvidencePort};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_ROLE: HeaderName = HeaderName::from_static("x-erpx-context-role");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");

/// One exact registered browser origin/Holding pair.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeferredTarget {
    pub host: String,
    pub holding_slug: String,
}

struct TargetEntry {
    reader: Arc<dyn PayrollDeferredRead>,
    ports: DeferredPorts,
}

struct DeferredState {
    targets: BTreeMap<(String, String), TargetEntry>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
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
        Json(json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn unique(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}

fn required(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    unique(headers, name)?
        .filter(|value| valid_id(value))
        .map(str::to_owned)
        .ok_or_else(invalid)
}

fn optional_id(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    match unique(headers, name)? {
        None => Ok(None),
        Some(value) if valid_id(value) => Ok(Some(value.to_owned())),
        Some(_) => Err(invalid()),
    }
}

fn actor(headers: &HeaderMap) -> Result<DeferredActor, BusinessError> {
    let permissions = unique(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(DeferredActor {
        company_id: required(headers, CONTEXT_COMPANY)?,
        user_id: required(headers, CONTEXT_USER)?,
        assignment_id: required(headers, CONTEXT_ASSIGNMENT)?,
        role: unique(headers, CONTEXT_ROLE)?
            .unwrap_or_default()
            .to_owned(),
        permissions,
        branch_id: optional_id(headers, WORKSPACE_BRANCH)?,
        department_id: optional_id(headers, WORKSPACE_DEPARTMENT)?,
    })
}

fn configure(
    entries: impl IntoIterator<Item = (DeferredTarget, TargetEntry)>,
) -> Result<BTreeMap<(String, String), TargetEntry>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, entry) in entries {
        if target.host.is_empty()
            || target.host.len() > 253
            || !valid_slug(&target.holding_slug)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), entry)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(configured)
}

fn finish(configured: BTreeMap<(String, String), TargetEntry>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/runs/{id}/readiness",
            get(readiness),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/runs/{id}/other-liabilities",
            get(other_liabilities_route),
        )
        .route("/api/v1/holdings/{holding_slug}/people/{id}", get(person))
        .with_state(Arc::new(DeferredState {
            targets: configured,
        }))
}

/// Native router with one Pg owner reader per registered Holding pool.
/// Composition supplies the cross-owner ports (benefits, finance,
/// purchase, enforcement, workforce purchase); the owner-local Thai and
/// adjustment ports are built from the same pool.
pub fn router(
    targets: Vec<(DeferredTarget, DatabasePool, CompositionPorts)>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets.into_iter().map(
        |(target, pool, composition)| {
            let thai = Arc::new(PgThaiEvidencePort::new(pool.clone()));
            let adjustment = Arc::new(PgPayrollAdjustmentPort::new(pool.clone(), thai.clone()));
            (
                target,
                TargetEntry {
                    reader: Arc::new(PgPayrollDeferredRead::new(pool))
                        as Arc<dyn PayrollDeferredRead>,
                    ports: DeferredPorts {
                        thai,
                        adjustment,
                        benefits: composition.benefits,
                        finance: composition.finance,
                        purchase: composition.purchase,
                        enforcement: composition.enforcement,
                        workforce_purchase: composition.workforce_purchase,
                        now_ms: None,
                    },
                },
            )
        },
    ))?))
}

/// Reader/port-injection path used by owner-local contract tests.
pub fn router_with_reader(
    targets: Vec<(DeferredTarget, Arc<dyn PayrollDeferredRead>, DeferredPorts)>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets.into_iter().map(
        |(target, reader, ports)| (target, TargetEntry { reader, ports }),
    ))?))
}

fn entry_for<'a>(
    state: &'a DeferredState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a TargetEntry, BusinessError> {
    let host = unique(headers, header::HOST)?
        .filter(|host| !host.is_empty() && host.len() <= 253)
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn ok(data: Value) -> Response {
    let mut response = (StatusCode::OK, Json(json!({"data": data}))).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}

async fn readiness(
    State(state): State<Arc<DeferredState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let entry = entry_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        let dto = payroll_readiness(entry.reader.as_ref(), &entry.ports, &who, &id).await?;
        serde_json::to_value(dto).map_err(|_| invalid())
    }
    .await;
    match result {
        Ok(data) => ok(data),
        Err(error) => error_response(error),
    }
}

async fn other_liabilities_route(
    State(state): State<Arc<DeferredState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    // Retained route rejects any query selector before the reader runs.
    let has_query = request.uri().query().is_some();
    let result = async {
        let entry = entry_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        if has_query {
            return Err(invalid_query());
        }
        other_liabilities(entry.reader.as_ref(), &entry.ports, &who, &id).await
    }
    .await;
    match result {
        Ok(data) => ok(data),
        Err(error) => error_response(error),
    }
}

async fn person(
    State(state): State<Arc<DeferredState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let entry = entry_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        let mut detail = get_person(entry.reader.as_ref(), &entry.ports, &who, &id).await?;
        // Route-level trim (retained route.ts people branch).
        let person_user_id = detail
            .get("person")
            .and_then(|p| p.get("user_id"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        if !full_profile(&who, person_user_id.as_deref())
            && let Some(map) = detail.as_object_mut()
        {
            if let Some(person) = map.get("person").and_then(Value::as_object) {
                let trimmed = trimmed_person(person);
                map.insert("person".into(), Value::Object(trimmed));
            }
            for field in ["leave", "time"] {
                map.insert(field.into(), Value::Array(vec![]));
            }
            for field in ["recommendedPay", "recommendedLeave", "leaveAssignment"] {
                map.insert(field.into(), Value::Null);
            }
        }
        Ok::<_, BusinessError>(detail)
    }
    .await;
    match result {
        Ok(data) => ok(data),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::super::application::{
        DeferredFuture, EnforcementPort, PayrollAdjustmentPort, PayrollBenefitSourcePort,
        PayrollDeferredRead, PayrollOtherFinancePort, PayrollOtherFinanceState, PurchasedAccess,
        PurchasedAccessPort, Purpose, ThaiEvidencePort, WorkforcePurchasePort,
    };
    use super::*;
    use crate::adapters::native_r3_payroll_deferred::domain::{
        ReadinessRun, ThaiEvidence, business, snapshot_digest,
    };

    type _Unused = serde_json::Map<String, Value>;
    use std::sync::atomic::{AtomicI32, Ordering};

    fn run_row(input_digest: Option<String>) -> ReadinessRun {
        ReadinessRun {
            id: "run-1".into(),
            company_id: "acme-co".into(),
            pay_group_id: "group-1".into(),
            country_pack_id: None,
            scope_engagement_id: None,
            period_start: "2026-01-01".into(),
            period_end: "2026-01-31".into(),
            pay_date: "2026-02-10".into(),
            currency: "THB".into(),
            mode: "standard".into(),
            status: "preview".into(),
            version: 2,
            revision: 1,
            input_digest,
            submitted_by: None,
            submitted_digest: None,
            adjustment_of_run_id: None,
        }
    }

    fn engagement_row() -> Value {
        json!({"id":"eng-1","version":3,"person_id":"person-1","worker_type":"employee","employment_type":"salaried","start_date":"2025-01-01","end_date":null,"job_title":"Chef","branch_id":null,"department_id":null})
    }

    fn payee_row() -> Value {
        json!({"id":"person-1","version":2,"legal_name":"Ada","preferred_name":null})
    }

    fn compensation_row() -> Value {
        json!({"id":"comp-1","version":4,"hourly_rate_minor":2000})
    }

    fn snapshot() -> Value {
        json!({
            "engagement": engagement_row(),
            "payee": payee_row(),
            "compensation": compensation_row(),
            "hours": {"entries": [], "handoffs": []},
            "costAssignments": [],
            "benefitInputs": [],
            "advanceRepayments": [],
            "policy": {"overtimeMultiplierBps": 15000, "prorationMethod": "calendar_days"}
        })
    }

    #[derive(Clone)]
    struct FakeRead {
        run: ReadinessRun,
        today: String,
        employees: i64,
        contractors: i64,
        missing: Vec<Value>,
        pending: i64,
        cost_engagements: Vec<Value>,
        cost_assignments: Vec<Value>,
        cost_time: Vec<Value>,
        comp_mismatch: bool,
        other: Option<super::super::domain::OtherSource>,
        schema: bool,
        person: Value,
    }

    impl FakeRead {
        fn base() -> Self {
            let digest = snapshot_digest(&[snapshot()]);
            Self {
                run: run_row(Some(digest)),
                today: "2026-02-01".into(),
                employees: 1,
                contractors: 0,
                missing: vec![],
                pending: 0,
                cost_engagements: vec![],
                cost_assignments: vec![],
                cost_time: vec![],
                comp_mismatch: false,
                other: Some(super::super::domain::OtherSource {
                    run: json!({"id":"run-1","company_id":"acme-co","version":7,"currency":"THB","period_end":"2026-01-31","status":"posted"}),
                    journal_id: "j-1".into(),
                    posting_command_id: "cmd-1".into(),
                    image: "img".into(),
                    identity: "idn".into(),
                }),
                schema: true,
                person: json!({"id":"person-1","user_id":"user-2","engagement_id":"eng-1","engagement_version":3,"pay_group_id":"group-1","currency":"THB","phone":"02-1","position_id":"pos-1","level_id":"lvl-1"}),
            }
        }
    }

    impl PayrollDeferredRead for FakeRead {
        fn readiness_run<'a>(
            &'a self,
            _c: &'a str,
            _r: &'a str,
        ) -> DeferredFuture<'a, Option<ReadinessRun>> {
            let run = self.run.clone();
            Box::pin(async move { Ok(Some(run)) })
        }
        fn readiness_today<'a>(
            &'a self,
            _c: &'a str,
            _g: &'a str,
            _n: i64,
        ) -> DeferredFuture<'a, String> {
            let today = self.today.clone();
            Box::pin(async move { Ok(today) })
        }
        fn readiness_employees<'a>(
            &'a self,
            _c: &'a str,
            _g: &'a str,
            _cu: &'a str,
            _pe: &'a str,
            _ps: &'a str,
            _s: Option<&'a str>,
        ) -> DeferredFuture<'a, i64> {
            Box::pin(async move { Ok(self.employees) })
        }
        fn readiness_contractors<'a>(
            &'a self,
            _c: &'a str,
            _g: &'a str,
            _pe: &'a str,
            _ps: &'a str,
        ) -> DeferredFuture<'a, i64> {
            Box::pin(async move { Ok(self.contractors) })
        }
        fn readiness_missing<'a>(
            &'a self,
            _c: &'a str,
            _g: &'a str,
            _cu: &'a str,
            _pe: &'a str,
            _ps: &'a str,
            _s: Option<&'a str>,
        ) -> DeferredFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(self.missing.clone()) })
        }
        fn readiness_missing_overtime<'a>(
            &'a self,
            _c: &'a str,
            _g: &'a str,
            _cu: &'a str,
            _ps: &'a str,
            _pe: &'a str,
            _s: Option<&'a str>,
        ) -> DeferredFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn readiness_pending_time<'a>(
            &'a self,
            _c: &'a str,
            _g: &'a str,
            _ps: &'a str,
            _pe: &'a str,
        ) -> DeferredFuture<'a, i64> {
            Box::pin(async move { Ok(self.pending) })
        }
        fn cost_engagements<'a>(&'a self, _r: &'a ReadinessRun) -> DeferredFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(self.cost_engagements.clone()) })
        }
        fn cost_assignments<'a>(
            &'a self,
            _e: &'a str,
            _c: &'a str,
            _pe: &'a str,
            _ps: &'a str,
        ) -> DeferredFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(self.cost_assignments.clone()) })
        }
        fn cost_time<'a>(
            &'a self,
            _e: &'a str,
            _ps: &'a str,
            _pe: &'a str,
        ) -> DeferredFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(self.cost_time.clone()) })
        }
        fn source_rows<'a>(&'a self, _r: &'a str) -> DeferredFuture<'a, Vec<Value>> {
            Box::pin(async move {
                Ok(vec![
                    json!({"engagement_id":"eng-1","input_snapshot_json": snapshot().to_string()}),
                ])
            })
        }
        fn source_current<'a>(&'a self, _r: &'a ReadinessRun) -> DeferredFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![json!({"id":"eng-1"})]) })
        }
        fn source_group<'a>(
            &'a self,
            _g: &'a str,
            _c: &'a str,
        ) -> DeferredFuture<'a, Option<Value>> {
            Box::pin(async move {
                Ok(Some(
                    json!({"overtime_multiplier_bps":15000,"proration_method":"calendar_days"}),
                ))
            })
        }
        fn source_engagement<'a>(
            &'a self,
            _e: &'a str,
            _c: &'a str,
        ) -> DeferredFuture<'a, Option<Value>> {
            Box::pin(async move { Ok(Some(engagement_row())) })
        }
        fn source_payee<'a>(
            &'a self,
            _p: &'a str,
            _c: &'a str,
        ) -> DeferredFuture<'a, Option<Value>> {
            Box::pin(async move { Ok(Some(payee_row())) })
        }
        fn source_compensation<'a>(
            &'a self,
            _e: &'a str,
            _pe: &'a str,
            _ps: &'a str,
        ) -> DeferredFuture<'a, Option<Value>> {
            let mismatch = self.comp_mismatch;
            Box::pin(async move {
                Ok(Some(if mismatch {
                    json!({"id":"comp-1","version":9,"hourly_rate_minor":2000})
                } else {
                    compensation_row()
                }))
            })
        }
        fn source_entries<'a>(
            &'a self,
            _e: &'a str,
            _ps: &'a str,
            _pe: &'a str,
        ) -> DeferredFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn source_cost_assignments<'a>(
            &'a self,
            _e: &'a str,
            _c: &'a str,
            _ae: &'a str,
            _as: &'a str,
        ) -> DeferredFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn source_handoffs<'a>(
            &'a self,
            _e: &'a str,
            _ps: &'a str,
            _pe: &'a str,
        ) -> DeferredFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn source_advances<'a>(
            &'a self,
            _c: &'a str,
            _e: &'a str,
            _pe: &'a str,
            _ps: &'a str,
            _r: &'a str,
        ) -> DeferredFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn other_source<'a>(
            &'a self,
            _c: &'a str,
            _r: &'a str,
        ) -> DeferredFuture<'a, Option<super::super::domain::OtherSource>> {
            Box::pin(async move { Ok(self.other.clone()) })
        }
        fn other_schema_available<'a>(&'a self) -> DeferredFuture<'a, bool> {
            Box::pin(async move { Ok(self.schema) })
        }
        fn directory_person<'a>(
            &'a self,
            _a: &'a DeferredActor,
            _p: &'a str,
            _e: Option<&'a str>,
        ) -> DeferredFuture<'a, Option<Value>> {
            Box::pin(async move { Ok(Some(self.person.clone())) })
        }
        fn person_compensation<'a>(&'a self, _e: &'a str) -> DeferredFuture<'a, Option<Value>> {
            Box::pin(async move {
                Ok(Some(
                    json!({"base_amount_minor":9000,"compensation_effective_from":"2026-01-01"}),
                ))
            })
        }
        fn person_leave<'a>(
            &'a self,
            _p: &'a str,
            _c: &'a str,
            _b: Option<&'a str>,
            _e: bool,
        ) -> DeferredFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![json!({"id":"leave-1"})]) })
        }
        fn person_time<'a>(&'a self, _e: &'a str, _en: bool) -> DeferredFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![json!({"id":"time-1"})]) })
        }
        fn person_revisions<'a>(&'a self, _e: &'a str) -> DeferredFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![json!({"id":"rev-1"})]) })
        }
        fn person_recommended_pay<'a>(
            &'a self,
            _c: &'a str,
            _p: &'a str,
        ) -> DeferredFuture<'a, Option<Value>> {
            Box::pin(async move {
                Ok(Some(
                    json!({"currency":"THB","monthly_amount_minor":5000,"version":1}),
                ))
            })
        }
        fn person_recommended_leave<'a>(
            &'a self,
            _c: &'a str,
            _l: &'a str,
        ) -> DeferredFuture<'a, Option<Value>> {
            Box::pin(async move {
                Ok(Some(
                    json!({"name":"Standard","version":1,"annual_days":10,"sick_days":5}),
                ))
            })
        }
        fn person_leave_assignment<'a>(
            &'a self,
            _c: &'a str,
            _e: &'a str,
        ) -> DeferredFuture<'a, Option<Value>> {
            Box::pin(async move { Ok(Some(json!({"name":"Standard","version":1}))) })
        }
    }

    struct FakeThai;
    impl ThaiEvidencePort for FakeThai {
        fn thai_evidence<'a>(
            &'a self,
            _r: &'a ReadinessRun,
            _e: &'a str,
        ) -> DeferredFuture<'a, ThaiEvidence> {
            Box::pin(async move {
                Ok(ThaiEvidence {
                    pack_id: "pack-1".into(),
                    pack_record_version: 1,
                    source_digest: "d".into(),
                    rules_json: "{}".into(),
                    profile: json!({"id":"profile-1"}),
                    prior_items: vec![],
                })
            })
        }
    }

    struct FakeAdjustment {
        fresh_error: Option<(&'static str, &'static str)>,
        inputs_error: Option<(&'static str, &'static str)>,
    }
    impl PayrollAdjustmentPort for FakeAdjustment {
        fn adjustment_inputs<'a>(&'a self, _r: &'a ReadinessRun) -> DeferredFuture<'a, Value> {
            match self.inputs_error {
                Some((code, message)) => {
                    Box::pin(async move { Err(business(FailureKind::Conflict, code, message)) })
                }
                None => Box::pin(async move { Ok(json!({"adjustment":{}})) }),
            }
        }
        fn adjustment_fresh<'a>(&'a self, _r: &'a ReadinessRun) -> DeferredFuture<'a, ()> {
            match self.fresh_error {
                Some((code, message)) => {
                    Box::pin(async move { Err(business(FailureKind::Conflict, code, message)) })
                }
                None => Box::pin(async move { Ok(()) }),
            }
        }
    }

    struct FakeBenefits;
    impl PayrollBenefitSourcePort for FakeBenefits {
        fn benefit_inputs<'a>(
            &'a self,
            _co: &'a str,
            _e: &'a str,
            _c: &'a str,
            _pe: &'a str,
            _ps: &'a str,
        ) -> DeferredFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![]) })
        }
    }

    struct FakeFinance {
        state: PayrollOtherFinanceState,
        changed_second: bool,
        calls: Arc<AtomicI32>,
    }
    impl PayrollOtherFinancePort for FakeFinance {
        fn finance_state<'a>(
            &'a self,
            _c: &'a str,
            _s: &'a super::super::domain::OtherSource,
        ) -> DeferredFuture<'a, PayrollOtherFinanceState> {
            let mut state = self.state.clone();
            let call = self.calls.fetch_add(1, Ordering::SeqCst);
            if self.changed_second && call > 0 {
                state.lines = vec![];
            }
            Box::pin(async move { Ok(state) })
        }
    }

    struct FakePurchase {
        fail: bool,
        settle: bool,
    }
    impl PurchasedAccessPort for FakePurchase {
        fn require<'a>(
            &'a self,
            _c: &'a str,
            _cap: &'a str,
            _p: Purpose,
        ) -> DeferredFuture<'a, ()> {
            Box::pin(async move {
                if self.fail {
                    Err(business(
                        FailureKind::Forbidden,
                        "PACKAGE_REQUIRED",
                        "A Payroll purchase or retained history is required.",
                    ))
                } else {
                    Ok(())
                }
            })
        }
        fn access<'a>(&'a self, _c: &'a str, _cap: &'a str) -> DeferredFuture<'a, PurchasedAccess> {
            let settle = self.settle;
            Box::pin(async move {
                Ok(PurchasedAccess {
                    settle_existing: settle,
                    ..Default::default()
                })
            })
        }
    }

    struct FakeEnforcement;
    impl EnforcementPort for FakeEnforcement {
        fn enforced<'a>(&'a self) -> DeferredFuture<'a, bool> {
            Box::pin(async move { Ok(false) })
        }
    }

    struct FakeWorkforce;
    impl WorkforcePurchasePort for FakeWorkforce {
        fn workforce_purchase<'a>(
            &'a self,
            _c: &'a str,
            _u: &'a str,
        ) -> DeferredFuture<'a, Option<Value>> {
            Box::pin(async move { Ok(Some(json!({"history": true}))) })
        }
    }

    fn finance_state() -> PayrollOtherFinanceState {
        PayrollOtherFinanceState {
            header: json!({"id":"j-1","chart_id":"chart-1"}),
            lines: vec![
                json!({"description":"Payroll benefit","account_id":"acct-liab","credit_minor":1000,"debit_minor":0}),
            ],
            accounts: vec![
                json!({"id":"acct-liab","code":"2100","name":"Benefit liability","status":"active","category":"liability","control_kind":"none","currency":"THB"}),
                json!({"id":"bank-1","code":"1000","name":"Bank","status":"active","category":"asset","control_kind":"bank","currency":"THB"}),
            ],
            periods: vec![
                json!({"state":"open","start_date":"2026-01-01","end_date":"2026-12-31"}),
            ],
            remittances: vec![
                json!({"kind":"benefit","liability_account_id":"acct-liab","amount_minor":250}),
            ],
            evidence: vec![],
            reference_image: "ref".into(),
            accrual_image: "acc".into(),
        }
    }

    fn ports(fake: &FakeRead, adjustment: FakeAdjustment) -> DeferredPorts {
        let _ = fake;
        DeferredPorts {
            thai: Arc::new(FakeThai),
            adjustment: Arc::new(adjustment),
            benefits: Some(Arc::new(FakeBenefits)),
            finance: Some(Arc::new(FakeFinance {
                state: finance_state(),
                changed_second: false,
                calls: Arc::new(AtomicI32::new(0)),
            })),
            purchase: None,
            enforcement: Some(Arc::new(FakeEnforcement)),
            workforce_purchase: Some(Arc::new(FakeWorkforce)),
            now_ms: Some(1_769_817_600_000),
        }
    }

    fn target(host: &str, slug: &str) -> DeferredTarget {
        DeferredTarget {
            host: host.into(),
            holding_slug: slug.into(),
        }
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (status, text, body)
    }

    fn get(path: &str, permissions: &str, branch: Option<&str>) -> String {
        let branch_header = branch
            .map(|b| format!("x-erpx-workspace-branch: {b}\r\n"))
            .unwrap_or_default();
        format!(
            "GET {path} HTTP/1.1\r\nHost: acme.test\r\nConnection: close\r\n\
             x-erpx-context-company: acme-co\r\nx-erpx-context-user: user-1\r\n\
             x-erpx-context-assignment: assign-1\r\nx-erpx-context-permissions: {permissions}\r\n\
             {branch_header}\r\n"
        )
    }

    async fn serve(router: Router) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        (addr, server)
    }

    fn router_for(fake: FakeRead, adjustment: FakeAdjustment) -> Router {
        let p = ports(&fake, adjustment);
        router_with_reader(vec![(
            target("acme.test", "acme"),
            Arc::new(fake) as Arc<dyn PayrollDeferredRead>,
            p,
        )])
        .unwrap()
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        let fake = FakeRead::base();
        let p = ports(
            &fake,
            FakeAdjustment {
                fresh_error: None,
                inputs_error: None,
            },
        );
        let one = |fake: FakeRead, p: DeferredPorts| {
            (
                target("acme.test", "acme"),
                Arc::new(fake) as Arc<dyn PayrollDeferredRead>,
                p,
            )
        };
        assert!(router_with_reader(vec![one(fake.clone(), p.clone())]).is_ok());
        assert!(router_with_reader(vec![one(fake.clone(), p.clone()), one(fake, p)]).is_err());
        assert!(router_with_reader(vec![]).is_err());
    }

    #[tokio::test]
    async fn readiness_ready_path_and_blockers() {
        let base = "/api/v1/holdings/acme/people/payroll/runs/run-1/readiness";
        let router = router_for(
            FakeRead::base(),
            FakeAdjustment {
                fresh_error: None,
                inputs_error: None,
            },
        );
        let (addr, server) = serve(router).await;
        let ready = http(addr, get(base, "payroll.read", None)).await;
        assert_eq!(ready.0, 200, "{}", ready.2);
        let data: Value = serde_json::from_str(&ready.2).unwrap();
        assert_eq!(data["data"]["readyToCalculate"], true);
        assert_eq!(data["data"]["readyToSubmit"], true);
        assert_eq!(data["data"]["sourceFresh"], true);
        assert_eq!(data["data"]["blockers"], json!([]));
        assert!(ready.1.contains("cache-control: private, no-store"));

        let denied = http(addr, get(base, "people.view", None)).await;
        assert_eq!(denied.0, 403);
        assert!(denied.2.contains("PERMISSION_REQUIRED"));

        let scoped = http(addr, get(base, "payroll.read", Some("br-1"))).await;
        assert_eq!(scoped.0, 403);
        assert!(scoped.2.contains("COMPANY_PAYROLL_SCOPE_REQUIRED"));
        server.abort();

        // Period open + empty + missing compensation blockers.
        let mut blocked = FakeRead::base();
        blocked.today = "2026-01-31".into();
        blocked.employees = 0;
        blocked.missing = vec![json!({"id":"eng-9","legal_name":"Bea","person_id":"person-9"})];
        let router = router_for(
            blocked,
            FakeAdjustment {
                fresh_error: None,
                inputs_error: None,
            },
        );
        let (addr, server) = serve(router).await;
        let res = http(addr, get(base, "payroll.read", None)).await;
        assert_eq!(res.0, 200, "{}", res.2);
        let data: Value = serde_json::from_str(&res.2).unwrap();
        let codes: Vec<&str> = data["data"]["blockers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["code"].as_str().unwrap())
            .collect();
        assert!(codes.contains(&"PERIOD_OPEN"), "{codes:?}");
        assert!(codes.contains(&"PAYROLL_EMPTY"), "{codes:?}");
        assert!(codes.contains(&"COMPENSATION_MISSING"), "{codes:?}");
        let missing = data["data"]["blockers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["code"] == "COMPENSATION_MISSING")
            .unwrap();
        assert_eq!(missing["href"], "/people/person-9");
        assert_eq!(data["data"]["readyToCalculate"], false);
        server.abort();
    }

    #[tokio::test]
    async fn readiness_digest_change_and_adjustment_branch() {
        let base = "/api/v1/holdings/acme/people/payroll/runs/run-1/readiness";
        let mut stale = FakeRead::base();
        stale.run.input_digest = Some("0".repeat(64));
        let router = router_for(
            stale,
            FakeAdjustment {
                fresh_error: None,
                inputs_error: None,
            },
        );
        let (addr, server) = serve(router).await;
        let res = http(addr, get(base, "payroll.read", None)).await;
        let data: Value = serde_json::from_str(&res.2).unwrap();
        assert_eq!(
            data["data"]["blockers"][0]["code"],
            "PREVIEW_DIGEST_CHANGED"
        );
        assert_eq!(data["data"]["sourceFresh"], false);
        assert_eq!(data["data"]["readyToSubmit"], false);
        assert_eq!(data["data"]["readyToCalculate"], true);
        server.abort();

        // Adjustment run: fresh passes, inputs pass, period closed (now is
        // 2026-01-31 UTC == period_end, so PERIOD_OPEN applies).
        let mut adj = FakeRead::base();
        adj.run.adjustment_of_run_id = Some("orig-1".into());
        let router = router_for(
            adj.clone(),
            FakeAdjustment {
                fresh_error: None,
                inputs_error: None,
            },
        );
        let (addr, server) = serve(router).await;
        let res = http(addr, get(base, "payroll.read", None)).await;
        let data: Value = serde_json::from_str(&res.2).unwrap();
        assert_eq!(data["data"]["sourceFresh"], true, "{}", res.2);
        assert_eq!(data["data"]["readyToCalculate"], false);
        assert_eq!(data["data"]["blockers"][0]["code"], "PERIOD_OPEN");
        server.abort();

        // Adjustment inputs failure becomes a blocker.
        let router = router_for(
            adj,
            FakeAdjustment {
                fresh_error: None,
                inputs_error: Some((
                    "PAYROLL_PAYEE_INVALID",
                    "Verify the original employee identity before correcting payroll.",
                )),
            },
        );
        let (addr, server) = serve(router).await;
        let res = http(addr, get(base, "payroll.read", None)).await;
        let data: Value = serde_json::from_str(&res.2).unwrap();
        let codes: Vec<&str> = data["data"]["blockers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["code"].as_str().unwrap())
            .collect();
        assert!(codes.contains(&"PAYROLL_PAYEE_INVALID"), "{codes:?}");
        server.abort();
    }

    #[tokio::test]
    async fn other_liabilities_view_schema_gate_and_query_reject() {
        let base = "/api/v1/holdings/acme/people/payroll/runs/run-1/other-liabilities";
        let router = router_for(
            FakeRead::base(),
            FakeAdjustment {
                fresh_error: None,
                inputs_error: None,
            },
        );
        let (addr, server) = serve(router).await;
        let res = http(addr, get(base, "finance.pay,finance.write", None)).await;
        assert_eq!(res.0, 200, "{}", res.2);
        let data: Value = serde_json::from_str(&res.2).unwrap();
        assert_eq!(data["data"]["schemaAvailable"], true);
        assert_eq!(data["data"]["canRemit"], true);
        assert_eq!(data["data"]["canImportBankEvidence"], true);
        assert_eq!(data["data"]["obligations"][0]["accountCode"], "2100");
        assert_eq!(data["data"]["obligations"][0]["outstandingMinor"], 750);
        assert_eq!(data["data"]["bankAccounts"][0]["id"], "bank-1");
        assert!(data["data"]["contextKey"].as_str().unwrap().len() == 64);

        let queried = http(addr, get(&format!("{base}?x=1"), "finance.pay", None)).await;
        assert_eq!(queried.0, 422);
        assert!(queried.2.contains("INVALID_QUERY"));
        server.abort();

        let mut no_schema = FakeRead::base();
        no_schema.schema = false;
        let router = router_for(
            no_schema,
            FakeAdjustment {
                fresh_error: None,
                inputs_error: None,
            },
        );
        let (addr, server) = serve(router).await;
        let res = http(addr, get(base, "finance.pay", None)).await;
        let data: Value = serde_json::from_str(&res.2).unwrap();
        assert_eq!(data["data"]["schemaAvailable"], false);
        assert_eq!(data["data"]["unavailableReason"], "schema-required");
        assert_eq!(data["data"]["contextKey"], Value::Null);
        assert_eq!(data["data"]["obligations"], json!([]));
        server.abort();

        let mut missing = FakeRead::base();
        missing.other = None;
        let router = router_for(
            missing,
            FakeAdjustment {
                fresh_error: None,
                inputs_error: None,
            },
        );
        let (addr, server) = serve(router).await;
        let res = http(addr, get(base, "finance.pay", None)).await;
        assert_eq!(res.0, 409);
        assert!(res.2.contains("PAYROLL_POSTING_MISSING"));
        server.abort();
    }

    #[tokio::test]
    async fn person_private_manager_trim_and_forbidden() {
        let base = "/api/v1/holdings/acme/people/person-1";
        let router = router_for(
            FakeRead::base(),
            FakeAdjustment {
                fresh_error: None,
                inputs_error: None,
            },
        );
        let (addr, server) = serve(router).await;

        // Compensation permission: private, but route trims (not manager/self).
        let res = http(addr, get(base, "people.compensation.read", None)).await;
        assert_eq!(res.0, 200, "{}", res.2);
        let data: Value = serde_json::from_str(&res.2).unwrap();
        assert_eq!(data["data"]["privateAccess"], true);
        let person = &data["data"]["person"];
        assert!(person.get("phone").is_none(), "{person}");
        assert!(person.get("base_amount_minor").is_none(), "{person}");
        assert_eq!(person["id"], "person-1");
        assert_eq!(data["data"]["leave"], json!([]));
        assert_eq!(data["data"]["recommendedPay"], Value::Null);
        assert_eq!(data["data"]["workforcePurchase"]["history"], true);

        // Manager without private access: full profile, phone nulled,
        // leave/time empty from the application, recommendedLeave present.
        let res = http(addr, get(base, "people.manage", None)).await;
        assert_eq!(res.0, 200, "{}", res.2);
        let data: Value = serde_json::from_str(&res.2).unwrap();
        assert_eq!(data["data"]["privateAccess"], false);
        assert_eq!(data["data"]["person"]["phone"], Value::Null);
        assert_eq!(data["data"]["leave"], json!([]));
        assert_eq!(data["data"]["recommendedLeave"]["name"], "Standard");
        assert_eq!(data["data"]["recommendedPay"], Value::Null);

        // No access at all: retained 403.
        let res = http(addr, get(base, "people.view", None)).await;
        assert_eq!(res.0, 403);
        assert!(res.2.contains("PERSON_DETAILS_FORBIDDEN"));
        server.abort();
    }

    #[tokio::test]
    async fn purchase_failure_fails_closed() {
        let fake = FakeRead::base();
        let mut p = ports(
            &fake,
            FakeAdjustment {
                fresh_error: None,
                inputs_error: None,
            },
        );
        p.purchase = Some(Arc::new(FakePurchase {
            fail: true,
            settle: false,
        }));
        let router = router_with_reader(vec![(
            target("acme.test", "acme"),
            Arc::new(fake) as Arc<dyn PayrollDeferredRead>,
            p,
        )])
        .unwrap();
        let (addr, server) = serve(router).await;
        let res = http(
            addr,
            get(
                "/api/v1/holdings/acme/people/payroll/runs/run-1/readiness",
                "payroll.read",
                None,
            ),
        )
        .await;
        assert_eq!(res.0, 403);
        assert!(res.2.contains("PACKAGE_REQUIRED"));
        server.abort();
    }
}
