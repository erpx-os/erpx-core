//! Ports and orchestration for the deferred payroll reads. No SQL, no HTTP:
//! PostgreSQL execution lives in `postgres`, transport in `http`. The
//! orchestration mirrors the retained TypeScript applications step for step
//! (`payrollReadiness`/`sourceBlockers`/`costEvidenceBlockers` in
//! `application/payroll-readiness.ts`, `getPerson` in
//! `application/people-payroll.ts`, and the other-liabilities GET assembly in
//! `adapters/payroll-other-remittance.ts`).

use super::domain::{
    Blocker, DeferredActor, OtherSource, ReadinessDto, ReadinessRun, RetainedEvidence,
    ThaiEvidence, can_manage_people, can_read_compensation, encode_uri_component, equal, field_str,
    field_string, format_day, js_number_of, other_balances, other_retained_evidence, parse_day,
    payroll_other_context, posting_missing, remittance_source_changed, run_not_found,
    snapshot_digest, unavailable, utc_date,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Map, Value};
use std::{future::Future, pin::Pin, sync::Arc, time::SystemTime};

pub type DeferredFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner-local Thai evidence port (packet §1.2). The people-payroll Pg
/// implementation lives in `postgres` beside the readiness slice.
pub trait ThaiEvidencePort: Send + Sync {
    fn thai_evidence<'a>(
        &'a self,
        run: &'a ReadinessRun,
        engagement: &'a str,
    ) -> DeferredFuture<'a, ThaiEvidence>;
}

/// Owner-local adjustment inputs/freshness port (packet §1.2). `inputs`
/// returns the full assembled snapshot value; `fresh` fails with the
/// retained 409s, which the readiness branch turns into blockers.
pub trait PayrollAdjustmentPort: Send + Sync {
    fn adjustment_inputs<'a>(&'a self, run: &'a ReadinessRun) -> DeferredFuture<'a, Value>;
    fn adjustment_fresh<'a>(&'a self, run: &'a ReadinessRun) -> DeferredFuture<'a, ()>;
}

/// Benefits-owner composition port (packet §1.2/§1.3): `benefitPayrollInputs`
/// rows for one engagement. Bound by composition; a missing port fails
/// closed because the source comparison needs the rows.
pub trait PayrollBenefitSourcePort: Send + Sync {
    fn benefit_inputs<'a>(
        &'a self,
        company: &'a str,
        engagement: &'a str,
        currency: &'a str,
        period_end: &'a str,
        period_start: &'a str,
    ) -> DeferredFuture<'a, Vec<Value>>;
}

/// Finance-owner state crossed by the other-liabilities port (packet §2.2).
/// Balances and retained-evidence verification run in this crate's domain
/// over the full crossed state (the packet's "iff the full state crosses"
/// clause), mirroring finance `payrollOtherLiabilityBalances` and
/// `payrollOtherRetainedBankEvidence` exactly.
#[derive(Clone, Debug, Default)]
pub struct PayrollOtherFinanceState {
    pub header: Value,
    pub lines: Vec<Value>,
    pub accounts: Vec<Value>,
    pub periods: Vec<Value>,
    pub remittances: Vec<Value>,
    /// Raw `finance_rd_payroll_other_bank_evidence` rows.
    pub evidence: Vec<Value>,
    /// `JSON.stringify(references)` image.
    pub reference_image: String,
    /// `JSON.stringify([header, lines])` image.
    pub accrual_image: String,
}

impl PayrollOtherFinanceState {
    /// Canonical whole-state fingerprint for the read-state guard
    /// (`validatePayrollOtherReadState` compares `JSON.stringify`).
    pub fn fingerprint(&self) -> String {
        super::domain::js_stringify_sorted(&serde_json::json!({
            "header": self.header,
            "lines": self.lines,
            "accrualImage": self.accrual_image,
            "references": {
                "accounts": self.accounts,
                "periods": self.periods,
            },
            "referenceImage": self.reference_image,
            "remittances": self.remittances,
            "evidence": self.evidence,
        }))
    }
}

/// Finance-owner composition port (packet §2.2). The finance implementation
/// is lead/composition work; the RD SQL kinds it executes already exist.
pub trait PayrollOtherFinancePort: Send + Sync {
    fn finance_state<'a>(
        &'a self,
        company: &'a str,
        source: &'a OtherSource,
    ) -> DeferredFuture<'a, PayrollOtherFinanceState>;
}

/// Purchased-access facts (packet §5).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PurchasedAccess {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: bool,
}

/// Purchase purpose for a `require` check (packet §5).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Purpose {
    History,
    SettleExisting,
    NewWork,
}

/// Shared commercial purchase port (packet §5). Bound as `Option`:
/// `None` is the wave-2 deviation (gateway permissions trusted, like the
/// sibling tail reads); `Some` failing fails closed.
pub trait PurchasedAccessPort: Send + Sync {
    fn require<'a>(
        &'a self,
        company: &'a str,
        capability: &'a str,
        purpose: Purpose,
    ) -> DeferredFuture<'a, ()>;
    fn access<'a>(
        &'a self,
        company: &'a str,
        capability: &'a str,
    ) -> DeferredFuture<'a, PurchasedAccess>;
}

/// Commercial enforcement-mode input for the enforced/open person
/// leave/time statement pair (packet §3.3). `None` selects the open pair,
/// matching disabled mode.
pub trait EnforcementPort: Send + Sync {
    fn enforced<'a>(&'a self) -> DeferredFuture<'a, bool>;
}

/// Optional workforce purchase controls merged into `people/{id}`
/// (packet §3.4.3). `None` (port or value) omits the key, like wave 2.
pub trait WorkforcePurchasePort: Send + Sync {
    fn workforce_purchase<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
    ) -> DeferredFuture<'a, Option<Value>>;
}

/// Cross-owner ports bundle for one deferred target. Thai/adjustment are
/// owner-local and always supplied (Pg in `postgres`, fakes in tests);
/// the rest are composition-bound and fail closed or deviate as documented
/// per port when `None`.
#[derive(Clone)]
pub struct DeferredPorts {
    pub thai: Arc<dyn ThaiEvidencePort>,
    pub adjustment: Arc<dyn PayrollAdjustmentPort>,
    pub benefits: Option<Arc<dyn PayrollBenefitSourcePort>>,
    pub finance: Option<Arc<dyn PayrollOtherFinancePort>>,
    pub purchase: Option<Arc<dyn PurchasedAccessPort>>,
    pub enforcement: Option<Arc<dyn EnforcementPort>>,
    pub workforce_purchase: Option<Arc<dyn WorkforcePurchasePort>>,
    /// Fixed clock for tests; `None` reads the system clock per request.
    pub now_ms: Option<i64>,
}

impl DeferredPorts {
    pub fn now(&self) -> i64 {
        self.now_ms.unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or_default()
        })
    }

    async fn require_purchase(
        &self,
        company: &str,
        capability: &str,
        purpose: Purpose,
    ) -> Result<(), BusinessError> {
        match &self.purchase {
            Some(port) => port.require(company, capability, purpose).await,
            None => Ok(()),
        }
    }

    async fn enforced(&self) -> Result<bool, BusinessError> {
        match &self.enforcement {
            Some(port) => port.enforced().await,
            None => Ok(false),
        }
    }
}

/// Composition-bound ports (everything except the owner-local Pg ports).
/// With all `None` this reproduces the wave-2 deviation: purchase checks
/// skipped, enforced pairs open, workforce key omitted; benefits and
/// finance reads fail closed instead.
#[derive(Clone, Default)]
pub struct CompositionPorts {
    pub benefits: Option<Arc<dyn PayrollBenefitSourcePort>>,
    pub finance: Option<Arc<dyn PayrollOtherFinancePort>>,
    pub purchase: Option<Arc<dyn PurchasedAccessPort>>,
    pub enforcement: Option<Arc<dyn EnforcementPort>>,
    pub workforce_purchase: Option<Arc<dyn WorkforcePurchasePort>>,
}

/// Owner reader behind the axum router: the ~20 readiness RD reads, the
/// other-liabilities owner reads, and the `people/{id}` owner reads
/// (directory person included: its owner contract
/// `people_payroll_rd_org_directory_person` carries the same 10 binds as
/// the organization statement, packet §3.3). Wide rows cross as JSON.
pub trait PayrollDeferredRead: Send + Sync {
    fn readiness_run<'a>(
        &'a self,
        company: &'a str,
        run: &'a str,
    ) -> DeferredFuture<'a, Option<ReadinessRun>>;

    /// Retained `localDate(now, timezone)`: the pay group's timezone date
    /// for `now_ms` ("UTC" when the group row is missing). Invalid zones
    /// fail with `PAYROLL_TIMEZONE_INVALID`.
    fn readiness_today<'a>(
        &'a self,
        company: &'a str,
        group: &'a str,
        now_ms: i64,
    ) -> DeferredFuture<'a, String>;

    fn readiness_employees<'a>(
        &'a self,
        company: &'a str,
        group: &'a str,
        currency: &'a str,
        period_end: &'a str,
        period_start: &'a str,
        scope: Option<&'a str>,
    ) -> DeferredFuture<'a, i64>;

    fn readiness_contractors<'a>(
        &'a self,
        company: &'a str,
        group: &'a str,
        period_end: &'a str,
        period_start: &'a str,
    ) -> DeferredFuture<'a, i64>;

    fn readiness_missing<'a>(
        &'a self,
        company: &'a str,
        group: &'a str,
        currency: &'a str,
        period_end: &'a str,
        period_start: &'a str,
        scope: Option<&'a str>,
    ) -> DeferredFuture<'a, Vec<Value>>;

    fn readiness_missing_overtime<'a>(
        &'a self,
        company: &'a str,
        group: &'a str,
        currency: &'a str,
        period_start: &'a str,
        period_end: &'a str,
        scope: Option<&'a str>,
    ) -> DeferredFuture<'a, Vec<Value>>;

    fn readiness_pending_time<'a>(
        &'a self,
        company: &'a str,
        group: &'a str,
        period_start: &'a str,
        period_end: &'a str,
    ) -> DeferredFuture<'a, i64>;

    fn cost_engagements<'a>(&'a self, run: &'a ReadinessRun) -> DeferredFuture<'a, Vec<Value>>;

    fn cost_assignments<'a>(
        &'a self,
        engagement: &'a str,
        company: &'a str,
        period_end: &'a str,
        period_start: &'a str,
    ) -> DeferredFuture<'a, Vec<Value>>;

    fn cost_time<'a>(
        &'a self,
        engagement: &'a str,
        period_start: &'a str,
        period_end: &'a str,
    ) -> DeferredFuture<'a, Vec<Value>>;

    /// Preview rows `(engagement_id, input_snapshot_json)`.
    fn source_rows<'a>(&'a self, run: &'a str) -> DeferredFuture<'a, Vec<Value>>;

    fn source_current<'a>(&'a self, run: &'a ReadinessRun) -> DeferredFuture<'a, Vec<Value>>;

    fn source_group<'a>(
        &'a self,
        group: &'a str,
        company: &'a str,
    ) -> DeferredFuture<'a, Option<Value>>;

    fn source_engagement<'a>(
        &'a self,
        engagement: &'a str,
        company: &'a str,
    ) -> DeferredFuture<'a, Option<Value>>;

    fn source_payee<'a>(
        &'a self,
        person: &'a str,
        company: &'a str,
    ) -> DeferredFuture<'a, Option<Value>>;

    fn source_compensation<'a>(
        &'a self,
        engagement: &'a str,
        period_end: &'a str,
        period_start: &'a str,
    ) -> DeferredFuture<'a, Option<Value>>;

    fn source_entries<'a>(
        &'a self,
        engagement: &'a str,
        period_start: &'a str,
        period_end: &'a str,
    ) -> DeferredFuture<'a, Vec<Value>>;

    fn source_cost_assignments<'a>(
        &'a self,
        engagement: &'a str,
        company: &'a str,
        active_end: &'a str,
        active_start: &'a str,
    ) -> DeferredFuture<'a, Vec<Value>>;

    fn source_handoffs<'a>(
        &'a self,
        engagement: &'a str,
        period_start: &'a str,
        period_end: &'a str,
    ) -> DeferredFuture<'a, Vec<Value>>;

    fn source_advances<'a>(
        &'a self,
        company: &'a str,
        engagement: &'a str,
        period_end: &'a str,
        period_start: &'a str,
        run: &'a str,
    ) -> DeferredFuture<'a, Vec<Value>>;

    /// Exactly-one posted source through its retained receipt fence;
    /// `Ok(None)` is the retained 409 `PAYROLL_POSTING_MISSING` outcome.
    fn other_source<'a>(
        &'a self,
        company: &'a str,
        run: &'a str,
    ) -> DeferredFuture<'a, Option<OtherSource>>;

    fn other_schema_available<'a>(&'a self) -> DeferredFuture<'a, bool>;

    /// Wide directory person row (organization facts over the owner
    /// contract); `Ok(None)` is the retained 404 `PERSON_NOT_FOUND`.
    fn directory_person<'a>(
        &'a self,
        actor: &'a DeferredActor,
        person: &'a str,
        engagement: Option<&'a str>,
    ) -> DeferredFuture<'a, Option<Value>>;

    fn person_compensation<'a>(&'a self, engagement: &'a str) -> DeferredFuture<'a, Option<Value>>;

    fn person_leave<'a>(
        &'a self,
        person: &'a str,
        company: &'a str,
        branch: Option<&'a str>,
        enforced: bool,
    ) -> DeferredFuture<'a, Vec<Value>>;

    fn person_time<'a>(
        &'a self,
        engagement: &'a str,
        enforced: bool,
    ) -> DeferredFuture<'a, Vec<Value>>;

    fn person_revisions<'a>(&'a self, engagement: &'a str) -> DeferredFuture<'a, Vec<Value>>;

    fn person_recommended_pay<'a>(
        &'a self,
        company: &'a str,
        position: &'a str,
    ) -> DeferredFuture<'a, Option<Value>>;

    fn person_recommended_leave<'a>(
        &'a self,
        company: &'a str,
        level: &'a str,
    ) -> DeferredFuture<'a, Option<Value>>;

    fn person_leave_assignment<'a>(
        &'a self,
        company: &'a str,
        engagement: &'a str,
    ) -> DeferredFuture<'a, Option<Value>>;
}

/// `costEvidenceBlockers` (`application/payroll-readiness.ts:63-82`).
async fn cost_evidence_blockers(
    read: &dyn PayrollDeferredRead,
    run: &ReadinessRun,
) -> Result<Vec<Blocker>, BusinessError> {
    let engagements = read.cost_engagements(run).await?;
    let mut blockers = Vec::new();
    for engagement in &engagements {
        let engagement_id = field_string(engagement, "id");
        let legal_name = field_string(engagement, "legal_name");
        let assignments = read
            .cost_assignments(
                &engagement_id,
                &run.company_id,
                &run.period_end,
                &run.period_start,
            )
            .await?;
        let start_text = match field_str(engagement, "start_date") {
            Some(start) if start > run.period_start.as_str() => start.to_owned(),
            _ => run.period_start.clone(),
        };
        let end_text = match field_str(engagement, "end_date") {
            Some(end) if !end.is_empty() && end < run.period_end.as_str() => end.to_owned(),
            _ => run.period_end.clone(),
        };
        let on = |date: &str| -> Vec<&Value> {
            assignments
                .iter()
                .filter(|row| {
                    field_str(row, "effective_from").is_some_and(|from| from <= date)
                        && match row.get("effective_to") {
                            None | Some(Value::Null) => true,
                            Some(Value::String(to)) => to.as_str() >= date,
                            Some(_) => false,
                        }
                })
                .collect()
        };
        let mut complete = true;
        if let (Some(start), Some(end)) = (parse_day(&start_text), parse_day(&end_text)) {
            let mut day = start;
            while day <= end {
                let date = format_day(day);
                let matches = on(&date);
                if matches.len() != 1
                    || field_str(matches[0], "evidence_status") != Some("verified")
                {
                    complete = false;
                    break;
                }
                day += 1;
            }
        }
        if !complete {
            blockers.push(Blocker::linked(
                "COST_ASSIGNMENT_UNVERIFIED",
                format!("Verify dated branch and department assignment for {legal_name}."),
                format!(
                    "/people/{}",
                    encode_uri_component(&field_string(engagement, "person_id"))
                ),
            ));
            continue;
        }
        let time_entries = read
            .cost_time(&engagement_id, &run.period_start, &run.period_end)
            .await?;
        let mismatched = time_entries.iter().any(|entry| {
            let date = field_string(entry, "work_date");
            let matches = on(&date);
            matches.len() != 1
                || entry.get("cost_assignment_id") != matches[0].get("id")
                || entry.get("cost_branch_id") != matches[0].get("branch_id")
                || entry.get("cost_department_id") != matches[0].get("department_id")
        });
        if mismatched {
            blockers.push(Blocker::linked(
                "TIME_COST_EVIDENCE_MISSING",
                format!("Approved time needs a dated cost unit for {legal_name}."),
                "/people/time".into(),
            ));
        }
    }
    Ok(blockers)
}

fn snapshot_of(row: &Value) -> Result<Value, BusinessError> {
    match row.get("input_snapshot_json") {
        Some(Value::String(text)) => serde_json::from_str(text).map_err(|_| unavailable()),
        Some(other) => Ok(other.clone()),
        None => Err(unavailable()),
    }
}

/// `sourceBlockers` (`application/payroll-readiness.ts:83-123`).
async fn source_blockers(
    read: &dyn PayrollDeferredRead,
    ports: &DeferredPorts,
    run: &ReadinessRun,
) -> Result<Vec<Blocker>, BusinessError> {
    if run.input_digest.is_none() {
        return Ok(vec![Blocker::new(
            "PREVIEW_REQUIRED",
            "Calculate a payroll preview first.",
        )]);
    }
    let rows = read.source_rows(&run.id).await?;
    if rows.is_empty() {
        return Ok(vec![Blocker::new(
            "PAYROLL_EMPTY",
            "Add employees to this pay group before review.",
        )]);
    }
    let mut snapshots = Vec::with_capacity(rows.len());
    for row in &rows {
        snapshots.push(snapshot_of(row)?);
    }
    if snapshot_digest(&snapshots) != run.input_digest.as_deref().unwrap_or("") {
        return Ok(vec![Blocker::new(
            "PREVIEW_DIGEST_CHANGED",
            "Payroll review evidence changed. Recalculate the preview.",
        )]);
    }
    if run.adjustment_of_run_id.is_some() {
        return Ok(match ports.adjustment.adjustment_fresh(run).await {
            Ok(()) => Vec::new(),
            Err(error) => vec![Blocker::from_error(&error)],
        });
    }
    let current = read.source_current(run).await?;
    let current_ids: Vec<Value> = current
        .iter()
        .map(|row| row.get("id").cloned().unwrap_or(Value::Null))
        .collect();
    let row_ids: Vec<Value> = rows
        .iter()
        .map(|row| row.get("engagement_id").cloned().unwrap_or(Value::Null))
        .collect();
    if !equal(
        Some(&Value::Array(current_ids)),
        Some(&Value::Array(row_ids)),
    ) {
        return Ok(vec![Blocker::new(
            "PAYROLL_EMPLOYEES_CHANGED",
            "Employees in this pay group changed. Recalculate the preview.",
        )]);
    }
    let group = read
        .source_group(&run.pay_group_id, &run.company_id)
        .await?;
    let Some(group) = group else {
        return Ok(vec![Blocker::new(
            "PAY_GROUP_CHANGED",
            "The pay group is no longer active.",
        )]);
    };
    let benefits_port = ports.benefits.as_ref().ok_or_else(unavailable)?;
    let mut blockers: Vec<Blocker> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let snapshot = &snapshots[index];
        let engagement_id = field_string(row, "engagement_id");
        let thai = snapshot.get("thaiStatutory").filter(|v| !v.is_null());
        if let Some(thai_snapshot) = thai {
            match ports.thai.thai_evidence(run, &engagement_id).await {
                Ok(evidence) => {
                    if !equal(Some(thai_snapshot), Some(&evidence.to_value())) {
                        blockers.push(Blocker::new(
                            "PAYROLL_STATUTORY_SOURCE_CHANGED",
                            "Statutory rules, allowances or prior payroll changed. Recalculate this payroll.",
                        ));
                    }
                }
                Err(error) => blockers.push(Blocker::from_error(&error)),
            }
            if !blockers.is_empty() {
                break;
            }
        } else if run.mode == "production" {
            blockers.push(Blocker::new(
                "PAYROLL_STATUTORY_ADAPTER_REQUIRED",
                "Calculate this run with its active Thai statutory adapter.",
            ));
            break;
        }
        let engagement = read
            .source_engagement(&engagement_id, &run.company_id)
            .await?;
        let person_id = engagement
            .as_ref()
            .and_then(|row| field_str(row, "person_id"))
            .unwrap_or("")
            .to_owned();
        let payee = read.source_payee(&person_id, &run.company_id).await?;
        let compensation = read
            .source_compensation(&engagement_id, &run.period_end, &run.period_start)
            .await?;
        let entries = read
            .source_entries(&engagement_id, &run.period_start, &run.period_end)
            .await?;
        let active_start = engagement
            .as_ref()
            .and_then(|row| field_str(row, "start_date"))
            .filter(|start| *start > run.period_start.as_str())
            .map(str::to_owned)
            .unwrap_or_else(|| run.period_start.clone());
        let active_end = engagement
            .as_ref()
            .and_then(|row| field_str(row, "end_date"))
            .filter(|end| !end.is_empty() && *end < run.period_end.as_str())
            .map(str::to_owned)
            .unwrap_or_else(|| run.period_end.clone());
        let cost_assignments = read
            .source_cost_assignments(&engagement_id, &run.company_id, &active_end, &active_start)
            .await?;
        let handoffs = read
            .source_handoffs(&engagement_id, &run.period_start, &run.period_end)
            .await?;
        let benefits = benefits_port
            .benefit_inputs(
                &run.company_id,
                &engagement_id,
                &run.currency,
                &run.period_end,
                &run.period_start,
            )
            .await?;
        let advances = read
            .source_advances(
                &run.company_id,
                &engagement_id,
                &run.period_end,
                &run.period_start,
                &run.id,
            )
            .await?;
        let hours = snapshot.get("hours");
        let policy = snapshot.get("policy");
        let policy_matches = policy.is_some_and(|policy| {
            js_number_of(policy.get("overtimeMultiplierBps"))
                == js_number_of(group.get("overtime_multiplier_bps"))
                && policy.get("prorationMethod") == group.get("proration_method")
        });
        let unchanged = equal(snapshot.get("engagement"), engagement.as_ref())
            && equal(snapshot.get("payee"), payee.as_ref())
            && equal(snapshot.get("compensation"), compensation.as_ref())
            && equal(
                hours.and_then(|h| h.get("entries")),
                Some(&Value::Array(entries)),
            )
            && equal(
                hours.and_then(|h| h.get("handoffs")),
                Some(&Value::Array(handoffs)),
            )
            && equal(
                snapshot.get("costAssignments"),
                Some(&Value::Array(cost_assignments)),
            )
            && equal(snapshot.get("benefitInputs"), Some(&Value::Array(benefits)))
            && equal(
                snapshot.get("advanceRepayments"),
                Some(&Value::Array(advances)),
            )
            && policy_matches;
        if !unchanged {
            blockers.push(Blocker::linked(
                "PAYROLL_SOURCE_CHANGED",
                "An employee's pay source changed. Recalculate the preview.".into(),
                format!("/people/{}", encode_uri_component(&person_id)),
            ));
            break;
        }
    }
    Ok(blockers)
}

/// `payrollReadiness` (`application/payroll-readiness.ts:166-202`), discounting
/// the retained authorize/prepare steps the gateway owns in Rust slices.
pub async fn payroll_readiness(
    read: &dyn PayrollDeferredRead,
    ports: &DeferredPorts,
    actor: &DeferredActor,
    run_id: &str,
) -> Result<ReadinessDto, BusinessError> {
    ports
        .require_purchase(&actor.company_id, "people.payroll", Purpose::History)
        .await?;
    super::domain::require_permission(actor, "payroll.read")?;
    super::domain::require_company_scope(
        actor,
        "Company-wide payroll requires a holding-level assignment.",
    )?;
    let run = read
        .readiness_run(&actor.company_id, run_id)
        .await?
        .ok_or_else(run_not_found)?;
    if run.adjustment_of_run_id.is_some() {
        let mut blockers = source_blockers(read, ports, &run).await?;
        let source_fresh = blockers.is_empty();
        let mut ready_to_calculate = true;
        match ports.adjustment.adjustment_inputs(&run).await {
            Ok(_) => {}
            Err(error) => {
                ready_to_calculate = false;
                blockers.push(Blocker::from_error(&error));
            }
        }
        if utc_date(ports.now()).as_str() <= run.period_end.as_str() {
            ready_to_calculate = false;
            blockers.push(Blocker::new(
                "PERIOD_OPEN",
                "The original work period must be closed before correcting payroll.",
            ));
        }
        return Ok(ReadinessDto {
            ready_to_submit: ready_to_calculate && source_fresh && run.status == "preview",
            ready_to_approve: ready_to_calculate
                && source_fresh
                && run.status == "in_review"
                && run.submitted_by.is_some()
                && run.submitted_digest == run.input_digest,
            run_id: run.id.clone(),
            status: run.status.clone(),
            version: run.version,
            input_digest: run.input_digest.clone(),
            ready_to_calculate,
            source_fresh,
            blockers,
        });
    }
    let today = read
        .readiness_today(&run.pay_group_id, &actor.company_id, ports.now())
        .await?;
    let mut blockers: Vec<Blocker> = Vec::new();
    if today <= run.period_end {
        blockers.push(Blocker::new(
            "PERIOD_OPEN",
            "Payroll preview is available after the work period closes.",
        ));
    }
    if run.pay_date < run.period_end || (run.pay_date == run.period_end && run.mode != "final_pay")
    {
        blockers.push(Blocker::new(
            "PAY_DATE_INVALID",
            if run.mode == "final_pay" {
                "Final pay must be on or after the last work day."
            } else {
                "Pay date must follow the work period."
            },
        ));
    }
    let scope = run.scope_engagement_id.as_deref();
    let employees = read
        .readiness_employees(
            &actor.company_id,
            &run.pay_group_id,
            &run.currency,
            &run.period_end,
            &run.period_start,
            scope,
        )
        .await?;
    if employees == 0 {
        blockers.push(Blocker::new(
            "PAYROLL_EMPTY",
            "Assign employees to this pay group before calculating.",
        ));
    }
    if run.mode != "final_pay" {
        let contractors = read
            .readiness_contractors(
                &actor.company_id,
                &run.pay_group_id,
                &run.period_end,
                &run.period_start,
            )
            .await?;
        if contractors > 0 {
            blockers.push(Blocker::new(
                "CONTRACTOR_PAYABLE_ROUTE",
                "Move contractors to the Finance payable flow before submitting this payroll.",
            ));
        }
    }
    let missing = read
        .readiness_missing(
            &actor.company_id,
            &run.pay_group_id,
            &run.currency,
            &run.period_end,
            &run.period_start,
            scope,
        )
        .await?;
    for row in &missing {
        blockers.push(Blocker::linked(
            "COMPENSATION_MISSING",
            format!(
                "Approved compensation is missing for {}.",
                field_string(row, "legal_name")
            ),
            format!(
                "/people/{}",
                encode_uri_component(&field_string(row, "person_id"))
            ),
        ));
    }
    let missing_overtime = read
        .readiness_missing_overtime(
            &actor.company_id,
            &run.pay_group_id,
            &run.currency,
            &run.period_start,
            &run.period_end,
            scope,
        )
        .await?;
    for row in &missing_overtime {
        blockers.push(Blocker::linked(
            "OVERTIME_RATE_MISSING",
            format!(
                "Approved hourly rate is missing for {}'s overtime.",
                field_string(row, "legal_name")
            ),
            format!(
                "/people/{}",
                encode_uri_component(&field_string(row, "person_id"))
            ),
        ));
    }
    let pending = read
        .readiness_pending_time(
            &actor.company_id,
            &run.pay_group_id,
            &run.period_start,
            &run.period_end,
        )
        .await?;
    if pending > 0 {
        blockers.push(Blocker::linked(
            "TIME_PENDING",
            "Approve or reject time entries in this period before payroll review.".into(),
            "/people/time".into(),
        ));
    }
    blockers.extend(cost_evidence_blockers(read, &run).await?);
    let source = source_blockers(read, ports, &run).await?;
    let source_fresh = source.is_empty();
    if run.input_digest.is_some() {
        blockers.extend(source);
    }
    let ready_to_calculate = !blockers
        .iter()
        .any(|b| super::domain::NOT_READY_CODES.contains(&b.code.as_str()));
    Ok(ReadinessDto {
        ready_to_submit: ready_to_calculate && source_fresh && run.status == "preview",
        ready_to_approve: ready_to_calculate
            && source_fresh
            && run.status == "in_review"
            && run.submitted_by.is_some()
            && run.submitted_digest == run.input_digest,
        run_id: run.id.clone(),
        status: run.status.clone(),
        version: run.version,
        input_digest: run.input_digest.clone(),
        ready_to_calculate,
        source_fresh,
        blockers,
    })
}

fn account_text(account: &Value, field: &str) -> String {
    match account.get(field) {
        Some(Value::String(text)) => text.clone(),
        Some(other) => super::domain::js_stringify(other),
        None => "undefined".into(),
    }
}

/// `getPayrollOtherLiabilities` view assembly
/// (`adapters/payroll-other-remittance.ts:65-71` + unit :41-60 read kind),
/// without the retained transaction/leases/queued-authority reload: the
/// read-state guard re-runs finance state + source image and the purchase
/// check, matching the unit's end-of-unit rechecks that can run read-only.
pub async fn other_liabilities(
    read: &dyn PayrollDeferredRead,
    ports: &DeferredPorts,
    actor: &DeferredActor,
    run_id: &str,
) -> Result<Value, BusinessError> {
    super::domain::require_permission(actor, "finance.pay")?;
    super::domain::require_company_scope(
        actor,
        "Use a Company Treasury assignment for this original Payroll liability.",
    )?;
    ports
        .require_purchase(&actor.company_id, "people.payroll", Purpose::History)
        .await?;
    let source = read
        .other_source(&actor.company_id, run_id)
        .await?
        .ok_or_else(|| {
            posting_missing("Use the original independently approved and posted Payroll accrual.")
        })?;
    let finance = ports.finance.as_ref().ok_or_else(unavailable)?;
    let state = finance.finance_state(&actor.company_id, &source).await?;
    if !read.other_schema_available().await? {
        return Ok(serde_json::json!({
            "companyId": actor.company_id,
            "runId": run_id,
            "runVersion": source.run_version(),
            "currency": source.currency(),
            "schemaAvailable": false,
            "contextKey": Value::Null,
            "canRemit": false,
            "canImportBankEvidence": false,
            "obligations": [],
            "bankAccounts": [],
            "bankEvidence": [],
            "unavailableReason": "schema-required",
        }));
    }
    let due = other_balances(&state.lines, &state.remittances)?;
    let settle = match &ports.purchase {
        // `readPurchasedAccess(...).settleExisting` (adapter :68). With no
        // port bound this is the wave-2 deviation: gateway trusted.
        Some(port) => {
            port.access(&actor.company_id, "people.payroll")
                .await?
                .settle_existing
        }
        None => true,
    };
    let currency = source.currency();
    let bank_accounts: Vec<Value> = state
        .accounts
        .iter()
        .filter(|row| {
            field_str(row, "status") == Some("active")
                && field_str(row, "category") == Some("asset")
                && field_str(row, "control_kind") == Some("bank")
                && field_str(row, "currency") == Some(currency.as_str())
        })
        .map(|row| {
            serde_json::json!({
                "id": account_text(row, "id"),
                "code": account_text(row, "code"),
                "name": account_text(row, "name"),
                "currency": account_text(row, "currency"),
            })
        })
        .collect();
    let evidence = other_retained_evidence(&state.evidence, &source)?;
    let obligations: Vec<Value> = due
        .iter()
        .map(|item| {
            let account = state
                .accounts
                .iter()
                .find(|row| account_text(row, "id") == item.account_id);
            let label = |field: &str| {
                account
                    .map(|row| account_text(row, field))
                    .unwrap_or_else(|| item.account_id.clone())
            };
            serde_json::json!({
                "kind": item.kind,
                "accountId": item.account_id,
                "accruedMinor": item.accrued_minor,
                "remittedMinor": item.remitted_minor,
                "outstandingMinor": item.outstanding_minor,
                "accountCode": label("code"),
                "accountName": label("name"),
            })
        })
        .collect();
    let bank_evidence: Vec<Value> = evidence
        .iter()
        .map(|item| evidence_view(item, &due, &bank_accounts, &state.periods, settle, actor))
        .collect();
    let context_key = payroll_other_context(
        actor,
        &source.image,
        &state.reference_image,
        &Value::Array(state.remittances.clone()),
        &Value::Array(state.evidence.clone()),
    );
    let view = serde_json::json!({
        "companyId": actor.company_id,
        "runId": run_id,
        "runVersion": source.run_version(),
        "currency": currency,
        "schemaAvailable": true,
        "contextKey": context_key,
        "canRemit": settle,
        "canImportBankEvidence": settle && actor.has("finance.write"),
        "obligations": obligations,
        "bankAccounts": bank_accounts,
        "bankEvidence": bank_evidence,
        "unavailableReason": Value::Null,
    });
    // End-of-unit rechecks (unit :54-57, read-kind subset): source image,
    // finance read state, purchase. Failures reject the whole view.
    let source_now = read
        .other_source(&actor.company_id, run_id)
        .await?
        .ok_or_else(|| {
            posting_missing("Use the original independently approved and posted Payroll accrual.")
        })?;
    if source_now.image != source.image {
        return Err(super::domain::business(
            erpx_platform_shared_server::public::FailureKind::Conflict,
            "PAYROLL_REMITTANCE_SOURCE_CHANGED",
            "The original approved Payroll accrual changed before completion.",
        ));
    }
    let state_now = finance.finance_state(&actor.company_id, &source).await?;
    if state_now.fingerprint() != state.fingerprint()
        || state_now.accrual_image != state.accrual_image
    {
        return Err(remittance_source_changed());
    }
    ports
        .require_purchase(&actor.company_id, "people.payroll", Purpose::History)
        .await?;
    Ok(view)
}

fn evidence_view(
    item: &RetainedEvidence,
    due: &[super::domain::OtherLiability],
    bank_accounts: &[Value],
    periods: &[Value],
    settle: bool,
    actor: &DeferredActor,
) -> Value {
    let movement = &item.movement;
    let liability = due
        .iter()
        .find(|row| row.kind == item.kind && row.account_id == item.liability_account_id);
    let match_status = field_string(movement, "match_status");
    let open_or_proposed = match_status == "unmatched" || match_status == "proposed";
    let amount = js_number_of(movement.get("amount_minor"));
    let transaction_date = field_string(movement, "transaction_date");
    let open_periods = periods
        .iter()
        .filter(|period| {
            field_str(period, "state") == Some("open")
                && field_string(period, "start_date") <= transaction_date
                && field_string(period, "end_date") >= transaction_date
        })
        .count();
    let can_remit = settle
        && liability.is_some()
        && bank_accounts
            .iter()
            .any(|bank| field_string(bank, "id") == item.bank_account_id)
        && open_periods == 1
        && open_or_proposed
        && amount < 0.0
        && -amount <= liability.map_or(0.0, |row| row.outstanding_minor as f64);
    serde_json::json!({
        "id": field_string(movement, "id"),
        "version": js_number_of(movement.get("version")) as i64,
        "kind": item.kind,
        "liabilityAccountId": item.liability_account_id,
        "bankAccountId": item.bank_account_id,
        "transactionDate": transaction_date,
        "reference": field_string(movement, "external_id"),
        "amountMinor": amount as i64,
        "currency": field_string(movement, "currency"),
        "matchStatus": match_status,
        "canIgnore": settle && actor.has("finance.write") && open_or_proposed && !item.ignored,
        "canRemit": can_remit,
    })
}

/// `getPerson` (`application/people-payroll.ts:680-699`) plus the retained
/// workforce-purchase merge (`adapters/people-payroll.ts:393`). The route
/// trim for non-full profiles lives in `http` (retained route layer).
pub async fn get_person(
    read: &dyn PayrollDeferredRead,
    ports: &DeferredPorts,
    actor: &DeferredActor,
    person_id: &str,
) -> Result<Value, BusinessError> {
    ports
        .require_purchase(&actor.company_id, "people.directory", Purpose::History)
        .await?;
    let mut person = read
        .directory_person(actor, person_id, None)
        .await?
        .ok_or_else(super::domain::person_not_found)?;
    let private_access = can_read_compensation(actor, field_str(&person, "user_id"));
    if !can_manage_people(actor) && !private_access {
        return Err(super::domain::person_details_forbidden());
    }
    let engagement_id = field_str(&person, "engagement_id").map(str::to_owned);
    let compensation = if private_access {
        match &engagement_id {
            Some(engagement) => read.person_compensation(engagement).await?,
            None => None,
        }
    } else {
        None
    };
    let (leave, time) = if private_access {
        let enforced = ports.enforced().await?;
        let leave = read
            .person_leave(
                person_id,
                &actor.company_id,
                actor.branch_id.as_deref(),
                enforced,
            )
            .await?;
        let time = match &engagement_id {
            Some(engagement) => read.person_time(engagement, enforced).await?,
            None => Vec::new(),
        };
        (leave, time)
    } else {
        (Vec::new(), Vec::new())
    };
    if !private_access && let Some(map) = person.as_object_mut() {
        map.insert("phone".into(), Value::Null);
    }
    let revisions = if private_access {
        match &engagement_id {
            Some(engagement) => read.person_revisions(engagement).await?,
            None => Vec::new(),
        }
    } else {
        Vec::new()
    };
    let recommended_pay = if private_access {
        match field_str(&person, "position_id").map(str::to_owned) {
            Some(position) => {
                read.person_recommended_pay(&actor.company_id, &position)
                    .await?
            }
            None => None,
        }
    } else {
        None
    };
    let recommended_leave = match field_str(&person, "level_id").map(str::to_owned) {
        Some(level) => {
            read.person_recommended_leave(&actor.company_id, &level)
                .await?
        }
        None => None,
    };
    let leave_assignment = match &engagement_id {
        Some(engagement) => {
            read.person_leave_assignment(&actor.company_id, engagement)
                .await?
        }
        None => None,
    };
    let mut merged_person = person.as_object().cloned().unwrap_or_default();
    if let Some(map) = compensation.as_ref().and_then(Value::as_object) {
        for (key, value) in map {
            merged_person.insert(key.clone(), value.clone());
        }
    }
    let mut out = Map::new();
    out.insert("person".into(), Value::Object(merged_person));
    out.insert("leave".into(), Value::Array(leave));
    out.insert("time".into(), Value::Array(time));
    out.insert("privateAccess".into(), Value::Bool(private_access));
    out.insert("revisions".into(), Value::Array(revisions));
    out.insert(
        "recommendedPay".into(),
        recommended_pay.unwrap_or(Value::Null),
    );
    out.insert(
        "recommendedLeave".into(),
        recommended_leave.unwrap_or(Value::Null),
    );
    out.insert(
        "leaveAssignment".into(),
        leave_assignment.unwrap_or(Value::Null),
    );
    if let Some(port) = &ports.workforce_purchase
        && let Some(controls) = port
            .workforce_purchase(&actor.company_id, &actor.user_id)
            .await?
    {
        out.insert("workforcePurchase".into(), controls);
    }
    Ok(Value::Object(out))
}
