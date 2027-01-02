//! Composition port bindings for people catch-all mounts (fail-closed
//! interim binds; real cross-owner binds tracked per family waiver).

use erpx_benefits_server::public::payroll_source::{
    BenefitPayrollInputRow, BenefitsPayrollQuery, BenefitsPayrollScope, PgBenefitsPayrollSource,
    payroll_benefit_inputs,
};
use erpx_people_payroll_server::public::native_r3_payroll_deferred as deferred;
use erpx_people_payroll_server::public::native_r3_payroll_run_writes as run_writes;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::Value;
use sqlx::Row;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

fn unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

// ---------------------------------------------------------------------
// OrgGraphGuardPort — TWO distinct traits (lifecycle-writes and
// lifecycle-cases), same shape: `snapshot(company_id) -> String`
// (frozen org-graph digest re-checked inside the save transaction).
// WAIVER: real bind = Organization `org_read_organization_graph`
// owner read on the holding pool (per holding — ports are shared
// `Arc`s in the mount fns, so the impl must resolve the holding pool
// from `company_id` or be built per holding; lead decides). Until
// then both slaves fail closed and B8/B12/B13/B14 + cases saves 503.
// ---------------------------------------------------------------------

pub struct FailClosedOrgGuardWrites;

impl erpx_people_payroll_server::public::native_r3_people_lifecycle_writes::OrgGraphGuardPort
    for FailClosedOrgGuardWrites
{
    fn snapshot<'a>(
        &'a self,
        _company_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<String, BusinessError>> + Send + 'a>> {
        Box::pin(async move {
            Err(unavailable(
                "ORG_GRAPH_GUARD_UNAVAILABLE",
                "Organization graph snapshot is not bound in composition yet.",
            ))
        })
    }
}

pub struct FailClosedOrgGuardCases;

impl erpx_people_payroll_server::public::native_r3_people_lifecycle_cases::OrgGraphGuardPort
    for FailClosedOrgGuardCases
{
    fn snapshot<'a>(
        &'a self,
        _company_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<String, BusinessError>> + Send + 'a>> {
        Box::pin(async move {
            Err(unavailable(
                "ORG_GRAPH_GUARD_UNAVAILABLE",
                "Organization graph snapshot is not bound in composition yet.",
            ))
        })
    }
}

// ---------------------------------------------------------------------
// StaffOrganizationPort (lifecycle-cases):
// `validate(company_id, &StaffOrgFacts) -> Result<(), StaffOrgError>`.
// NOT `staff_settings.rs`'s Operations trait of the same name.
// WAIVER: real bind = retained `validateStaffOrganization` verdict
// (roster merge + reportingIssues + direct-report level fence);
// activation paths surface `MANAGER_LEVEL_INVALID` /
// `STAFF_ORGANIZATION_INCOMPLETE` — the adapter must preserve those
// codes, not collapse to 503. Draft fails closed until that lane lands.
// ---------------------------------------------------------------------

pub struct FailClosedStaffOrgCases;

impl erpx_people_payroll_server::public::native_r3_people_lifecycle_cases::StaffOrganizationPort
    for FailClosedStaffOrgCases
{
    fn validate<'a>(
        &'a self,
        _company_id: &'a str,
        _facts: &'a erpx_people_payroll_server::public::native_r3_people_lifecycle_cases::StaffOrgFacts,
    ) -> Pin<
        Box<
            dyn Future<
                    Output = Result<
                        (),
                        erpx_people_payroll_server::public::native_r3_people_lifecycle_cases::StaffOrgError,
                    >,
                > + Send
                + 'a,
        >,
    >{
        Box::pin(async move {
            Err(
                erpx_people_payroll_server::public::native_r3_people_lifecycle_cases::StaffOrgError::Unavailable,
            )
        })
    }
}

// ---------------------------------------------------------------------
// NotificationPort (lifecycle-cases):
// `plan_retirement(actor, key, company_id, owner, task_id, message,
// now_ms) -> PlannedStatement`. WAIVER: real bind = collaboration
// native notification-statement planner; failures must abort the
// save (retained staging order), so no fire-and-forget substitute.
// ---------------------------------------------------------------------

pub struct FailClosedNotificationCases;

impl erpx_people_payroll_server::public::native_r3_people_lifecycle_cases::NotificationPort
    for FailClosedNotificationCases
{
    fn plan_retirement<'a>(
        &'a self,
        _request: &'a erpx_people_payroll_server::public::native_r3_people_lifecycle_cases::RetirementNotifyRequest<'a>,
    ) -> Pin<
        Box<
            dyn Future<
                    Output = Result<
                        erpx_people_payroll_server::public::native_r3_people_lifecycle_cases::PlannedStatement,
                        BusinessError,
                    >,
                > + Send
                + 'a,
        >,
    >{
        Box::pin(async move {
            Err(unavailable(
                "NOTIFICATION_PORT_UNAVAILABLE",
                "Retirement notification planning is not bound in composition yet.",
            ))
        })
    }
}

// ---------------------------------------------------------------------
// CalendarTaskPort (lifecycle-cases):
// `complete(actor, task_id, expected_version, key) -> TaskResult`.
// Distinct from collaboration `calendar_http::CalendarTaskPort`.
// WAIVER: real bind = Calendar `task.complete` forwarder on the
// caller connection (cf. `PeoplePayrollRosterShiftRescheduler`
// adapter shape in holding_route_mounts.rs). Draft fails closed.
// ---------------------------------------------------------------------

pub struct FailClosedCalendarTaskCases;

impl erpx_people_payroll_server::public::native_r3_people_lifecycle_cases::CalendarTaskPort
    for FailClosedCalendarTaskCases
{
    fn complete<'a>(
        &'a self,
        _actor: &'a erpx_people_payroll_server::public::native_r3_people_lifecycle_cases::LifecycleActor,
        _task_id: &'a str,
        _expected_version: i64,
        _key: &'a str,
    ) -> Pin<
        Box<
            dyn Future<
                    Output = Result<
                        erpx_people_payroll_server::public::native_r3_people_lifecycle_cases::TaskResult,
                        BusinessError,
                    >,
                > + Send
                + 'a,
        >,
    >{
        Box::pin(async move {
            Err(unavailable(
                "CALENDAR_TASK_PORT_UNAVAILABLE",
                "Calendar task completion is not bound in composition yet.",
            ))
        })
    }
}

// ---------------------------------------------------------------------
// HireMoneyPort (hire-consume):
// `capture(&mut PgConnection, actor, plan) -> ()` on the owner unit
// connection (finance money-snapshot for talent_hire_compensation,
// base, scale 2). WAIVER: real bind = finance Pg snapshot producer
// (cf. core-writes D32 scale/FX path). Draft fails closed; a missing
// port must fail the commit closed (slice contract).
// ---------------------------------------------------------------------

pub struct FailClosedHireMoney;

impl erpx_people_payroll_server::public::native_r3_people_hire_consume::HireMoneyPort
    for FailClosedHireMoney
{
    fn capture<'a>(
        &'a self,
        _connection: &'a mut sqlx::PgConnection,
        _actor: &'a erpx_people_payroll_server::public::native_r3_people_hire_consume::HireActor,
        _plan: &'a erpx_people_payroll_server::public::native_r3_people_hire_consume::ConsumePlan,
    ) -> Pin<Box<dyn Future<Output = Result<(), BusinessError>> + Send + 'a>> {
        Box::pin(async move {
            Err(unavailable(
                "HIRE_MONEY_UNAVAILABLE",
                "Hire money snapshot is not bound in composition yet.",
            ))
        })
    }
}

// ---------------------------------------------------------------------
// HireBoundaryPort (hire-consume): `before(...) -> HireBoundaryWitness`
// / `after(..., witness) -> ()` — retained Talent purchase boundary
// (`hireCommand`): purchase fences + `people.manage` witness +
// source-image witness + enforced `recruit.offers`. WAIVER: real
// bind = commercial purchase decision on the owner connection;
// enforcement-disabled mode no-ops both halves. Draft fails closed.
// ---------------------------------------------------------------------

pub struct FailClosedHireBoundary;

impl erpx_people_payroll_server::public::native_r3_people_hire_consume::HireBoundaryPort
    for FailClosedHireBoundary
{
    fn before<'a>(
        &'a self,
        _connection: &'a mut sqlx::PgConnection,
        _actor: &'a erpx_people_payroll_server::public::native_r3_people_hire_consume::HireActor,
        _input: &'a erpx_people_payroll_server::public::native_r3_people_hire_consume::HireInput,
        _key: &'a str,
        _now_ms: i64,
    ) -> Pin<
        Box<
            dyn Future<
                    Output = Result<
                        erpx_people_payroll_server::public::native_r3_people_hire_consume::HireBoundaryWitness,
                        BusinessError,
                    >,
                > + Send
                + 'a,
        >,
    >{
        Box::pin(async move {
            Err(unavailable(
                "HIRE_BOUNDARY_UNAVAILABLE",
                "Hire purchase boundary is not bound in composition yet.",
            ))
        })
    }

    fn after<'a>(
        &'a self,
        _connection: &'a mut sqlx::PgConnection,
        _actor: &'a erpx_people_payroll_server::public::native_r3_people_hire_consume::HireActor,
        _input: &'a erpx_people_payroll_server::public::native_r3_people_hire_consume::HireInput,
        _key: &'a str,
        _now_ms: i64,
        _witness: &'a erpx_people_payroll_server::public::native_r3_people_hire_consume::HireBoundaryWitness,
    ) -> Pin<Box<dyn Future<Output = Result<(), BusinessError>> + Send + 'a>> {
        Box::pin(async move {
            Err(unavailable(
                "HIRE_BOUNDARY_UNAVAILABLE",
                "Hire purchase boundary is not bound in composition yet.",
            ))
        })
    }
}

// ---------------------------------------------------------------------
// PayrollFileRead (tail reads): `get(key) -> Option<String>` —
// object-store bytes for `payments/batches/{id}/file` + review-file
// legs. `Ok(None)` = retained row-level 404; missing object = 503.
// WAIVER W-FILEPORT: real bind = private object-store read. NEVER
// bind an empty-bytes stub (would fabricate 200s). Draft fails 503.
// ---------------------------------------------------------------------

pub struct FailClosedPayrollFileRead;

impl erpx_people_payroll_server::public::native_r3_payroll_tail_reads::PayrollFileRead
    for FailClosedPayrollFileRead
{
    fn get<'a>(
        &'a self,
        _key: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Option<String>, BusinessError>> + Send + 'a>> {
        Box::pin(async move {
            Err(unavailable(
                "PAYROLL_FILE_READ_UNAVAILABLE",
                "Payroll file read is not bound in composition yet.",
            ))
        })
    }
}

// ---------------------------------------------------------------------
// Deferred `CompositionPorts` + run-writes `RunWritePorts` assembly.
// Both are struct-valued (not `Arc<dyn>`): the draft builders below
// produce the all-`None` fail-closed forms the slices define
// (`None` => slice fails closed; never default a verdict — prep
// W-DEFERRED). Thai-evidence + adjustment Pg ports are owner-local
// inside `router(..)` and need no composition bind. The lead replaces
// each `None` with the real cross-owner impl as lanes land it:
// benefits source, finance state, purchase/access, enforcement,
// workforce purchase (deferred); money, journal, files, attachments,
// notifications, modules, benefit guards (run-writes). Byte-identity
// proofs owed before mounting deferred (prep §bind item 3).
// ---------------------------------------------------------------------

pub fn fail_closed_composition_ports()
-> erpx_people_payroll_server::public::native_r3_payroll_deferred::CompositionPorts {
    erpx_people_payroll_server::public::native_r3_payroll_deferred::CompositionPorts {
        benefits: None,
        finance: None,
        purchase: None,
        enforcement: None,
        workforce_purchase: None,
    }
}

/// Deferred ports for run-writes: owner Thai/adjustment Pg ports are
/// built by the run-writes slice itself; this draft supplies the
/// `None` composition half. Lead must fill `deferred` per holding
/// (pool-bound) before mounting — see REPORT.md waiver W-DEFERRED.
pub fn fail_closed_run_write_ports(
    deferred: erpx_people_payroll_server::public::native_r3_payroll_deferred::DeferredPorts,
) -> erpx_people_payroll_server::public::native_r3_payroll_run_writes::RunWritePorts {
    erpx_people_payroll_server::public::native_r3_payroll_run_writes::RunWritePorts {
        deferred,
        read: None,
        money: None,
        journal: None,
        files: None,
        attachments: None,
        notifications: None,
        modules: None,
        benefit_guards: None,
        now_ms: None,
    }
}

pub struct PgPayrollBenefitSource {
    pool: DatabasePool,
    company: CompanyId,
}

impl PgPayrollBenefitSource {
    pub fn new(pool: DatabasePool, company: CompanyId) -> Self {
        Self { pool, company }
    }
}

fn benefit_source_unavailable() -> BusinessError {
    unavailable(
        "PAYROLL_BENEFIT_SOURCE_UNAVAILABLE",
        "The benefits payroll source is unavailable.",
    )
}

impl deferred::PayrollBenefitSourcePort for PgPayrollBenefitSource {
    fn benefit_inputs<'a>(
        &'a self,
        engagement: &'a str,
        currency: &'a str,
        period_end: &'a str,
        period_start: &'a str,
    ) -> deferred::DeferredFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let company = self.company.clone();
        let engagement = engagement.to_owned();
        let currency = currency.to_owned();
        let period_end = period_end.to_owned();
        let period_start = period_start.to_owned();
        Box::pin(async move {
            let rows = PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| -> PgWorkFuture<'_, Vec<BenefitPayrollInputRow>, BusinessError> {
                    let scope = BenefitsPayrollScope::new(company.clone());
                    let query = BenefitsPayrollQuery {
                        engagement_id: engagement.clone(),
                        currency: currency.clone(),
                        period_start: period_start.clone(),
                        period_end: period_end.clone(),
                    };
                    Box::pin(async move {
                        let mut source = PgBenefitsPayrollSource::new(connection);
                        payroll_benefit_inputs(&mut source, &scope, &query).await
                    })
                })
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => benefit_source_unavailable(),
                })?;
            match serde_json::to_value(&rows) {
                Ok(Value::Array(values)) => Ok(values),
                _ => Err(benefit_source_unavailable()),
            }
        })
    }
}

pub struct PgPayrollBenefitGuards {
    company: CompanyId,
}

impl PgPayrollBenefitGuards {
    pub fn new(company: CompanyId) -> Self {
        Self { company }
    }
}

fn benefit_guard_unavailable() -> BusinessError {
    unavailable(
        "BENEFIT_GUARD_PORT_UNAVAILABLE",
        "The benefits payroll guard port is unavailable.",
    )
}

fn benefit_source_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PAYROLL_SOURCE_CHANGED",
        "Payroll inputs changed. Recalculate and submit this preview again.",
    )
}

const BENEFIT_COUNT_SQL: &str = "SELECT COUNT(*)::bigint FROM benefit_payroll_inputs b JOIN benefit_elections e ON e.id=b.election_id AND e.company_id=b.company_id JOIN benefit_plans p ON p.id=e.plan_id AND p.company_id=e.company_id WHERE b.company_id=$1 AND b.engagement_id=$2 AND b.currency=$3 AND b.status='released' AND b.effective_from<=$4 AND (b.effective_to IS NULL OR b.effective_to>=$5)";

const BENEFIT_ROW_SQL: &str = "SELECT b.employee_deduction_minor::bigint employee_deduction_minor,b.employer_cost_minor::bigint employer_cost_minor FROM benefit_payroll_inputs b JOIN benefit_elections e ON e.id=b.election_id AND e.company_id=b.company_id JOIN benefit_plans p ON p.id=e.plan_id AND p.company_id=e.company_id WHERE b.company_id=$1 AND b.id=$2 AND b.engagement_id=$3";

impl run_writes::PayrollBenefitGuardPort for PgPayrollBenefitGuards {
    fn benefit_count_guard<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        engagement: &'a str,
        currency: &'a str,
        period_end: &'a str,
        period_start: &'a str,
        count: i64,
    ) -> run_writes::RunWriteFuture<'a, ()> {
        Box::pin(async move {
            let actual = sqlx::query_scalar::<_, i64>(BENEFIT_COUNT_SQL)
                .bind(self.company.as_str())
                .bind(engagement)
                .bind(currency)
                .bind(period_end)
                .bind(period_start)
                .fetch_one(&mut *connection)
                .await
                .map_err(|_| benefit_guard_unavailable())?;
            if actual != count {
                return Err(benefit_source_changed());
            }
            Ok(())
        })
    }

    fn benefit_row_guard<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        benefit_id: &'a str,
        engagement: &'a str,
        employee_deduction_minor: i64,
        employer_cost_minor: i64,
    ) -> run_writes::RunWriteFuture<'a, ()> {
        Box::pin(async move {
            let row = sqlx::query(BENEFIT_ROW_SQL)
                .bind(self.company.as_str())
                .bind(benefit_id)
                .bind(engagement)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| benefit_guard_unavailable())?;
            let Some(row) = row else {
                return Err(benefit_source_changed());
            };
            let employee: i64 = row
                .try_get("employee_deduction_minor")
                .map_err(|_| benefit_guard_unavailable())?;
            let employer: i64 = row
                .try_get("employer_cost_minor")
                .map_err(|_| benefit_guard_unavailable())?;
            if employee != employee_deduction_minor || employer != employer_cost_minor {
                return Err(benefit_source_changed());
            }
            Ok(())
        })
    }
}

pub fn payroll_composition_ports(
    pool: &DatabasePool,
    company: Option<CompanyId>,
) -> deferred::CompositionPorts {
    deferred::CompositionPorts {
        benefits: company.map(|company| {
            Arc::new(PgPayrollBenefitSource::new(pool.clone(), company))
                as Arc<dyn deferred::PayrollBenefitSourcePort>
        }),
        finance: None,
        purchase: None,
        enforcement: None,
        workforce_purchase: None,
    }
}

pub fn payroll_run_write_ports(
    pool: &DatabasePool,
    company: Option<CompanyId>,
) -> run_writes::RunWritePorts {
    let thai = Arc::new(deferred::PgThaiEvidencePort::new(pool.clone()));
    run_writes::RunWritePorts {
        deferred: deferred::DeferredPorts {
            adjustment: Arc::new(deferred::PgPayrollAdjustmentPort::new(
                pool.clone(),
                thai.clone(),
            )),
            thai,
            benefits: company.clone().map(|company| {
                Arc::new(PgPayrollBenefitSource::new(pool.clone(), company))
                    as Arc<dyn deferred::PayrollBenefitSourcePort>
            }),
            finance: None,
            purchase: None,
            enforcement: None,
            workforce_purchase: None,
            now_ms: None,
        },
        read: None,
        money: None,
        journal: None,
        files: None,
        attachments: None,
        notifications: None,
        modules: None,
        benefit_guards: company.map(|company| {
            Arc::new(PgPayrollBenefitGuards::new(company))
                as Arc<dyn run_writes::PayrollBenefitGuardPort>
        }),
        now_ms: None,
    }
}

// ---------------------------------------------------------------------
// Purchase-admission wrappers (cross-cutting, composition-owned).
// Retained TS wraps delegates in `withPeoplePurchasedCommand` /
// `withPayrollPurchasedCommand` (`people-payroll.ts:395-408`,
// `payroll-statutory.ts:87-88`) and slices deliberately do NOT
// re-execute them owner-local. Draft: ONE PDA/gateway-side admission
// check per (capability, purpose) pair, fail-closed when unbound.
// Reuse target: commercial `checkPurchasedCapability` (posting
// `PurchasePort` doc) via the deferred `PurchasedAccessPort` /
// `WorkforcePurchasePort` traits — lead binds the commercial impl
// once and reuses it for every slice below; do not grow per-slice
// purchase code. Purposes seen in impl reports: `new-work`,
// `settle-existing`, `history` (posting/hire/country/thai).
// ---------------------------------------------------------------------

pub struct PeoplePurchaseAdmission;

impl PeoplePurchaseAdmission {
    /// WAIVER until bound: every admission denies (503). The lead
    /// replaces this body with the commercial decision; in-slice
    /// permission gates already ran, so this is the purchase fence
    /// only — never a permission substitute.
    pub fn check(
        &self,
        _capability: &'static str,
        _purpose: &'static str,
    ) -> Result<(), BusinessError> {
        Err(unavailable(
            "PEOPLE_PURCHASE_UNAVAILABLE",
            "People purchased-package admission is not bound in composition yet.",
        ))
    }
}

/// Shared handle the mount fns would receive. Held in an `Arc` so all
/// people slices admit through one commercial binding.
pub type SharedPeoplePurchaseAdmission = Arc<PeoplePurchaseAdmission>;

// ---------------------------------------------------------------------
// Beta-flag forwarding (D31 only, impl3 deviation 8). Retained gate:
// `x-erpx-context-beta: true` wins; else the `beta` permission proxy;
// absent both => fail-closed 409 `LIFECYCLE_REQUIRED`. Composition
// must forward the header from the work context — draft helper for
// the PDA/gateway header plumbing (header name pinned by
// `native_r3_people_core_writes::http::CONTEXT_BETA`).
// ---------------------------------------------------------------------

pub const CONTEXT_BETA_HEADER: &str = "x-erpx-context-beta";

/// True only on the exact retained truthy value `"true"`.
/// Lead wires this at the PDA arm: copy the session beta fact into
/// `x-erpx-context-beta` before routing to core-writes; do NOT trust
/// a client-supplied value (strip inbound, set from context).
pub fn beta_forwarded(headers: &[(String, String)]) -> bool {
    headers
        .iter()
        .any(|(name, value)| name.eq_ignore_ascii_case(CONTEXT_BETA_HEADER) && value == "true")
}

/// Fail-closed Thai evidence port (real bind: statutory Thai pack owner).
pub struct FailClosedThaiEvidence;

impl erpx_people_payroll_server::public::native_r3_payroll_deferred::ThaiEvidencePort
    for FailClosedThaiEvidence
{
    fn thai_evidence<'a>(
        &'a self,
        _run: &'a erpx_people_payroll_server::public::native_r3_payroll_deferred::ReadinessRun,
        _engagement: &'a str,
    ) -> erpx_people_payroll_server::public::native_r3_payroll_deferred::DeferredFuture<
        'a,
        erpx_people_payroll_server::public::native_r3_payroll_deferred::ThaiEvidence,
    > {
        Box::pin(async move {
            Err(unavailable(
                "THAI_EVIDENCE_UNAVAILABLE",
                "Thai payroll evidence is not bound in composition yet.",
            ))
        })
    }
}

/// Fail-closed payroll adjustment port (real bind: owner adjustment inputs).
pub struct FailClosedPayrollAdjustment;

impl erpx_people_payroll_server::public::native_r3_payroll_deferred::PayrollAdjustmentPort
    for FailClosedPayrollAdjustment
{
    fn adjustment_inputs<'a>(
        &'a self,
        _run: &'a erpx_people_payroll_server::public::native_r3_payroll_deferred::ReadinessRun,
    ) -> erpx_people_payroll_server::public::native_r3_payroll_deferred::DeferredFuture<
        'a,
        serde_json::Value,
    > {
        Box::pin(async move {
            Err(unavailable(
                "PAYROLL_ADJUSTMENT_UNAVAILABLE",
                "Payroll adjustment inputs are not bound in composition yet.",
            ))
        })
    }

    fn adjustment_fresh<'a>(
        &'a self,
        _run: &'a erpx_people_payroll_server::public::native_r3_payroll_deferred::ReadinessRun,
    ) -> erpx_people_payroll_server::public::native_r3_payroll_deferred::DeferredFuture<'a, ()>
    {
        Box::pin(async move {
            Err(unavailable(
                "PAYROLL_ADJUSTMENT_UNAVAILABLE",
                "Payroll adjustment freshness is not bound in composition yet.",
            ))
        })
    }
}

pub fn fail_closed_deferred_ports()
-> erpx_people_payroll_server::public::native_r3_payroll_deferred::DeferredPorts {
    erpx_people_payroll_server::public::native_r3_payroll_deferred::DeferredPorts {
        thai: Arc::new(FailClosedThaiEvidence),
        adjustment: Arc::new(FailClosedPayrollAdjustment),
        benefits: None,
        finance: None,
        purchase: None,
        enforcement: None,
        workforce_purchase: None,
        now_ms: None,
    }
}

/// Fail-closed lifecycle-extras ports (real binds owed per family:
/// template attributes = owner template store, IAM review = identity
/// review envelope, fresh MFA = Control, readiness = lifecycle-cases
/// preview, Thai pack = statutory pack selection).
pub struct FailClosedTemplateAttributes;

impl erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::TemplateAttributesPort
    for FailClosedTemplateAttributes
{
    fn attributes<'a>(
        &'a self,
        _company_id: &'a str,
    ) -> erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::ExtrasFuture<
        'a,
        Vec<erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::AttrRow>,
    > {
        Box::pin(async move {
            Err(unavailable(
                "TEMPLATE_ATTRIBUTES_UNAVAILABLE",
                "Template attributes are not bound in composition yet.",
            ))
        })
    }

    fn active_role<'a>(
        &'a self,
        _company_id: &'a str,
        _role: &'a str,
    ) -> erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::ExtrasFuture<'a, bool>
    {
        Box::pin(async move {
            Err(unavailable(
                "TEMPLATE_ATTRIBUTES_UNAVAILABLE",
                "Template attributes are not bound in composition yet.",
            ))
        })
    }

    fn group_references<'a>(
        &'a self,
        _company_id: &'a str,
        _value: &'a str,
    ) -> erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::ExtrasFuture<'a, i64>
    {
        Box::pin(async move {
            Err(unavailable(
                "TEMPLATE_ATTRIBUTES_UNAVAILABLE",
                "Template attributes are not bound in composition yet.",
            ))
        })
    }

    fn upsert_attribute<'a>(
        &'a self,
        _company_id: &'a str,
        _id: &'a str,
        _config_json: &'a str,
    ) -> erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::ExtrasFuture<'a, ()>
    {
        Box::pin(async move {
            Err(unavailable(
                "TEMPLATE_ATTRIBUTES_UNAVAILABLE",
                "Template attributes are not bound in composition yet.",
            ))
        })
    }

    fn attribute_history<'a>(
        &'a self,
        _company_id: &'a str,
        _id: &'a str,
        _version: i64,
        _config_json: &'a str,
        _now_ms: i64,
    ) -> erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::ExtrasFuture<'a, ()>
    {
        Box::pin(async move {
            Err(unavailable(
                "TEMPLATE_ATTRIBUTES_UNAVAILABLE",
                "Template attributes are not bound in composition yet.",
            ))
        })
    }
}

pub struct FailClosedIamReview;

impl erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::IamReviewPort
    for FailClosedIamReview
{
    fn validate_grant<'a>(
        &'a self,
        _grant_json: &'a str,
    ) -> erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::ExtrasFuture<'a, ()>
    {
        Box::pin(async move {
            Err(unavailable(
                "IAM_REVIEW_UNAVAILABLE",
                "IAM review port is not bound in composition yet.",
            ))
        })
    }

    fn propose_review<'a>(
        &'a self,
        _kind: &'a str,
        _payload_json: &'a str,
        _title: &'a str,
    ) -> erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::ExtrasFuture<
        'a,
        String,
    > {
        Box::pin(async move {
            Err(unavailable(
                "IAM_REVIEW_UNAVAILABLE",
                "IAM review port is not bound in composition yet.",
            ))
        })
    }
}

pub struct FailClosedExtrasFreshMfa;

impl erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::FreshMfaPort
    for FailClosedExtrasFreshMfa
{
    fn require_fresh<'a>(
        &'a self,
        _actor: &'a erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::ExtrasActor,
    ) -> erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::ExtrasFuture<'a, ()>
    {
        Box::pin(async move {
            Err(unavailable(
                "FRESH_MFA_UNAVAILABLE",
                "Fresh MFA verification is not bound in composition yet.",
            ))
        })
    }
}

pub struct FailClosedLifecycleReadiness;

impl erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::LifecycleReadinessPort
    for FailClosedLifecycleReadiness
{
    fn preview<'a>(
        &'a self,
        _actor: &'a erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::ExtrasActor,
        _definition_json: &'a str,
        _now_ms: i64,
    ) -> erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::ExtrasFuture<
        'a,
        erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::Readiness,
    > {
        Box::pin(async move {
            Err(unavailable(
                "LIFECYCLE_READINESS_UNAVAILABLE",
                "Lifecycle readiness preview is not bound in composition yet.",
            ))
        })
    }
}

pub struct FailClosedThaiPack;

impl erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::ThaiPackPort
    for FailClosedThaiPack
{
    fn select<'a>(
        &'a self,
        _company_id: &'a str,
        _pay_group_id: &'a str,
        _country_pack_id: &'a str,
        _pay_date: &'a str,
        _currency: &'a str,
    ) -> erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::ExtrasFuture<
        'a,
        erpx_people_payroll_server::public::native_r3_people_lifecycle_extras::ThaiPackRow,
    > {
        Box::pin(async move {
            Err(unavailable(
                "THAI_PACK_UNAVAILABLE",
                "Thai statutory pack selection is not bound in composition yet.",
            ))
        })
    }
}
