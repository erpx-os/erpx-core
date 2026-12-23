//! sqlx execution for hire-handoff consume: the five owner reads
//! (talent `talent_rd_hire_source_row` /
//! `talent_rd_consume_hire_handoff_receipt` and people-payroll
//! `people_payroll_rd_hire_pay_group` / `_hire_matches` /
//! `_hire_person`, `?` renumbered to `$n`) and the one-transaction
//! staged commit (Talent boundary `before`, advisory + candidate
//! locks, guards 9-14 as condition reads, collaboration
//! `people_handoff_*` inserts, finance money capture port, talent
//! `talent_write_hire_consumption_receipt`, workflow ledger,
//! boundary `after`
//! receipt/audit/outbox like the landed overtime slice). Guard
//! failures roll the unit back and surface the domain conflict for
//! that step (see lane report caveat).

use super::application::{
    HireBoundaryPort, HireConsumeReads, HireConsumeUnit, HireFuture, HireMoneyPort,
};
use std::sync::Arc;
use super::domain::{
    ConsumePlan, ConsumeResult, HireActor, HireInput, OPERATION, PayGroupRow, PersonRow, SourceRow,
    invalid, request_hash, unavailable, valid_commit_key, valid_id,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::Row;

/// `talent_rd_hire_source_row` (binds `[handoffId, companyId]`); date
/// columns cast to text as in the landed pay-group slice.
pub const SQL_SOURCE: &str = "SELECT h.*,o.version offer_version,o.status offer_status,o.start_date::text start_date,o.currency,o.base_amount_minor,o.accepted_evidence,r.job_title,c.version candidate_version,c.status candidate_status,c.retention_until::text retention_until,c.legal_name,c.email,c.phone,c.privacy_hold,c.consent_evidence FROM talent_hire_handoffs h JOIN talent_offers o ON o.id=h.offer_id AND o.company_id=h.company_id JOIN talent_applications a ON a.id=o.application_id AND a.company_id=h.company_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=h.company_id AND r.branch_id=h.branch_id AND r.department_id IS NOT DISTINCT FROM h.department_id JOIN talent_candidates c ON c.id=h.candidate_id AND c.id=a.candidate_id AND c.company_id=h.company_id WHERE h.id=$1 AND h.company_id=$2";
/// `talent_rd_consume_hire_handoff_receipt` (binds `[handoffId, companyId]`).
pub const SQL_RECEIPT: &str =
    "SELECT id FROM talent_hire_consumption_receipts WHERE handoff_id=$1 AND company_id=$2";
/// `people_payroll_rd_hire_pay_group` (binds `[payGroupId, companyId]`).
pub const SQL_GROUP: &str = "SELECT id,currency,frequency FROM hr_pay_groups WHERE id=$1 AND company_id=$2 AND status='active'";
/// `people_payroll_rd_hire_matches` (binds `[companyId, email]`).
pub const SQL_MATCHES: &str = "SELECT id,version,status,merged_into_id FROM hr_people WHERE company_id=$1 AND lower(email)=lower($2)";
/// `people_payroll_rd_hire_person` (binds `[personId, companyId]`).
pub const SQL_PERSON: &str =
    "SELECT id,version,status,merged_into_id FROM hr_people WHERE id=$1 AND company_id=$2";
/// Workflow replay read (binds `[key]`).
pub const SQL_REPLAY: &str =
    "SELECT request_hash,result_json,operation,actor_id,record_id,authority_json FROM command_receipts WHERE command_id=$1";
/// `pp_lock_advisory` (binds `[lockKey]`).
pub const SQL_LOCK_ADVISORY: &str = "SELECT pg_advisory_xact_lock(hashtextextended($1,0))";
/// `talent_rd_consume_hire_candidate_lock` (binds `[candidateId]`).
pub const SQL_LOCK_CANDIDATE: &str = "SELECT id FROM talent_candidates WHERE id=$1 FOR SHARE";
/// Guard 9 `talent_gd_hire_source`.
pub const GUARD9_SOURCE: &str = "EXISTS(SELECT 1 FROM talent_hire_handoffs h JOIN talent_offers o ON o.id=h.offer_id JOIN talent_candidates c ON c.id=h.candidate_id WHERE h.id=$1 AND h.company_id=$2 AND o.status='accepted' AND o.version=$3 AND h.source_offer_version=o.version AND c.version=$4 AND c.status='active' AND c.retention_until>=$5)";
/// Guard 10 `talent_gd_hire_not_consumed`.
pub const GUARD10_NOT_CONSUMED: &str =
    "NOT EXISTS(SELECT 1 FROM talent_hire_consumption_receipts WHERE handoff_id=$1)";
/// Guard 11 `pp_guard_hire_email_reconcile`.
pub const GUARD11_EMAIL: &str =
    "NOT EXISTS(SELECT 1 FROM hr_people WHERE company_id=$1 AND lower(email)=lower($2) AND id<>$3)";
/// Guard 12 `pp_guard_pay_group_currency`.
pub const GUARD12_GROUP: &str = "EXISTS(SELECT 1 FROM hr_pay_groups WHERE id=$1 AND company_id=$2 AND currency=$3 AND status='active')";
/// Guard 13 `people_hire_placement_guard`.
pub const GUARD13_PLACEMENT: &str = "EXISTS(SELECT 1 FROM organization_nodes WHERE id=$1 AND company_id=$2 AND status='active') AND ($3::text IS NULL OR EXISTS(SELECT 1 FROM organization_nodes WHERE id=$4 AND company_id=$5 AND branch_id=$6 AND status='active'))";
/// Guard 14 `pp_guard_hire_person_version`.
pub const GUARD14_PERSON: &str = "EXISTS(SELECT 1 FROM hr_people WHERE id=$1 AND company_id=$2 AND version=$3 AND status='active' AND merged_into_id IS NULL)";
/// Collaboration `people_handoff_person`.
pub const SQL_INSERT_PERSON: &str = "INSERT INTO hr_people(id,company_id,legal_name,email,phone,country_code,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)";
/// Collaboration `people_handoff_engagement`.
pub const SQL_INSERT_ENGAGEMENT: &str = "INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,pay_group_id,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,'employee','salaried','onboarding',$6,$7,$8,$9,$10,$11,$12)";
/// Collaboration `people_handoff_compensation`.
pub const SQL_INSERT_COMPENSATION: &str = "INSERT INTO hr_compensation_revisions(id,engagement_id,effective_from,pay_frequency,base_amount_minor,currency,status,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,'draft',$7,$8,$9)";
/// Talent `talent_write_hire_consumption_receipt` (13 binds).
pub const SQL_RECEIPT_INSERT: &str = "INSERT INTO talent_hire_consumption_receipts(id,handoff_id,company_id,person_id,engagement_id,compensation_id,source_offer_version,source_candidate_version,source_digest,purpose,actor_id,command_id,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)";

pub const ALL_STATEMENTS: [&str; 18] = [
    SQL_SOURCE,
    SQL_RECEIPT,
    SQL_GROUP,
    SQL_MATCHES,
    SQL_PERSON,
    SQL_REPLAY,
    SQL_LOCK_ADVISORY,
    SQL_LOCK_CANDIDATE,
    GUARD9_SOURCE,
    GUARD10_NOT_CONSUMED,
    GUARD11_EMAIL,
    GUARD12_GROUP,
    GUARD13_PLACEMENT,
    GUARD14_PERSON,
    SQL_INSERT_PERSON,
    SQL_INSERT_ENGAGEMENT,
    SQL_INSERT_COMPENSATION,
    SQL_RECEIPT_INSERT,
];

fn text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    row.try_get::<String, _>(column).map_err(|_| unavailable())
}

fn optional_text(
    row: &sqlx::postgres::PgRow,
    column: &str,
) -> Result<Option<String>, BusinessError> {
    row.try_get::<Option<String>, _>(column)
        .map_err(|_| unavailable())
}

fn integer(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, BusinessError> {
    row.try_get::<i64, _>(column).map_err(|_| unavailable())
}

fn source_row(row: &sqlx::postgres::PgRow) -> Result<SourceRow, BusinessError> {
    Ok(SourceRow {
        id: text(row, "id")?,
        offer_id: text(row, "offer_id")?,
        company_id: text(row, "company_id")?,
        branch_id: text(row, "branch_id")?,
        department_id: optional_text(row, "department_id")?,
        candidate_id: text(row, "candidate_id")?,
        source_offer_version: integer(row, "source_offer_version")?,
        offer_version: integer(row, "offer_version")?,
        offer_status: text(row, "offer_status")?,
        start_date: text(row, "start_date")?,
        currency: text(row, "currency")?,
        base_amount_minor: integer(row, "base_amount_minor")?,
        job_title: text(row, "job_title")?,
        candidate_version: integer(row, "candidate_version")?,
        candidate_status: text(row, "candidate_status")?,
        retention_until: text(row, "retention_until")?,
        legal_name: text(row, "legal_name")?,
        email: text(row, "email")?,
        phone: optional_text(row, "phone")?,
        privacy_hold: row
            .try_get::<bool, _>("privacy_hold")
            .map_err(|_| unavailable())?,
        accepted_evidence: optional_text(row, "accepted_evidence")?,
        consent_evidence: text(row, "consent_evidence")?,
    })
}

fn person_row(row: &sqlx::postgres::PgRow) -> Result<PersonRow, BusinessError> {
    Ok(PersonRow {
        id: text(row, "id")?,
        version: integer(row, "version")?,
        status: text(row, "status")?,
        merged_into_id: optional_text(row, "merged_into_id")?,
    })
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

fn conflict() -> BusinessError {
    err(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

fn guard_failed(code: &'static str, message: &'static str, kind: FailureKind) -> BusinessError {
    err(kind, code, message)
}

struct StoredReceipt {
    hash: String,
    operation: String,
    actor_id: String,
    record_id: String,
    company_id: Option<String>,
}

struct ReceiptScope<'a> {
    operation: &'a str,
    actor_id: Option<&'a str>,
    company_id: Option<&'a str>,
    record_id: Option<&'a str>,
}

fn receipt_company(authority_json: Option<&str>) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(authority_json?).ok()?;
    value.get("companyId")?.as_str().map(ToOwned::to_owned)
}

fn stored_receipt(
    row: &sqlx::postgres::PgRow,
) -> Result<(StoredReceipt, Option<String>), BusinessError> {
    let authority: Option<String> = optional_text(row, "authority_json")?;
    Ok((
        StoredReceipt {
            hash: text(row, "request_hash")?,
            operation: text(row, "operation")?,
            actor_id: text(row, "actor_id")?,
            record_id: text(row, "record_id")?,
            company_id: receipt_company(authority.as_deref()),
        },
        optional_text(row, "result_json")?,
    ))
}

fn prior_result(
    stored: &StoredReceipt,
    raw: Option<String>,
    expected: &str,
    scope: &ReceiptScope<'_>,
) -> Result<ConsumeResult, BusinessError> {
    if stored.hash != expected
        || stored.operation != scope.operation
        || scope
            .actor_id
            .is_some_and(|actor| actor != stored.actor_id)
        || scope
            .company_id
            .is_some_and(|company| Some(company) != stored.company_id.as_deref())
        || scope
            .record_id
            .is_some_and(|record| record != stored.record_id)
    {
        return Err(conflict());
    }
    let raw_text = raw.ok_or_else(unavailable)?;
    serde_json::from_str(&raw_text).map_err(|_| unavailable())
}

/// One Pg store implementing the consume reads and the staged unit.
/// The finance money port and the Talent boundary port run on the
/// unit connection; a store built with `new` alone carries neither
/// and its commit fails closed (503) before any write.
pub struct PgHireConsume {
    pool: DatabasePool,
    money: Option<Arc<dyn HireMoneyPort>>,
    boundary: Option<Arc<dyn HireBoundaryPort>>,
}

impl PgHireConsume {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            pool,
            money: None,
            boundary: None,
        }
    }

    pub fn with_ports(
        pool: DatabasePool,
        money: Arc<dyn HireMoneyPort>,
        boundary: Arc<dyn HireBoundaryPort>,
    ) -> Self {
        Self {
            pool,
            money: Some(money),
            boundary: Some(boundary),
        }
    }

    fn unit(&self) -> PgUnitOfWork {
        PgUnitOfWork::new(self.pool.clone())
    }
}

impl HireConsumeReads for PgHireConsume {
    fn source<'a>(&'a self, id: &'a str, company_id: &'a str) -> HireFuture<'a, Option<SourceRow>> {
        let id = id.to_owned();
        let company_id = company_id.to_owned();
        Box::pin(async move {
            if !valid_id(&id) || !valid_id(&company_id) {
                return Err(invalid("VALIDATION_FAILED", "Use bounded identities."));
            }
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_SOURCE))
                .bind(&id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.as_ref().map(source_row).transpose()
        })
    }

    fn receipt_exists<'a>(
        &'a self,
        handoff_id: &'a str,
        company_id: &'a str,
    ) -> HireFuture<'a, bool> {
        let handoff_id = handoff_id.to_owned();
        let company_id = company_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_RECEIPT))
                .bind(&handoff_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
        })
    }

    fn group<'a>(
        &'a self,
        pay_group_id: &'a str,
        company_id: &'a str,
    ) -> HireFuture<'a, Option<PayGroupRow>> {
        let pay_group_id = pay_group_id.to_owned();
        let company_id = company_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_GROUP))
                .bind(&pay_group_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(PayGroupRow {
                    id: text(row, "id")?,
                    currency: text(row, "currency")?,
                    frequency: text(row, "frequency")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn matches<'a>(
        &'a self,
        company_id: &'a str,
        email: &'a str,
    ) -> HireFuture<'a, Vec<PersonRow>> {
        let company_id = company_id.to_owned();
        let email = email.to_owned();
        Box::pin(async move {
            let rows = sqlx::query(sqlx::AssertSqlSafe(SQL_MATCHES))
                .bind(&company_id)
                .bind(&email)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.iter().map(person_row).collect()
        })
    }

    fn person<'a>(
        &'a self,
        person_id: &'a str,
        company_id: &'a str,
    ) -> HireFuture<'a, Option<PersonRow>> {
        let person_id = person_id.to_owned();
        let company_id = company_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_PERSON))
                .bind(&person_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.as_ref().map(person_row).transpose()
        })
    }
}

type TxError = PgTransactionError<BusinessError>;

fn biz(error: BusinessError) -> TxError {
    PgTransactionError::Business(error)
}

fn map_tx(error: TxError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

impl HireConsumeUnit for PgHireConsume {
    fn replay<'a>(
        &'a self,
        key: &'a str,
        request_hash: &str,
    ) -> HireFuture<'a, Option<ConsumeResult>> {
        let key = key.to_owned();
        let hash = request_hash.to_owned();
        Box::pin(async move {
            let record = format!("hire-consumption-{key}");
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_REPLAY))
                .bind(&key)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => {
                    let (stored, raw) = stored_receipt(row)?;
                    let scope = ReceiptScope {
                        operation: OPERATION,
                        actor_id: None,
                        company_id: None,
                        record_id: Some(&record),
                    };
                    Ok(Some(prior_result(&stored, raw, &hash, &scope)?))
                }
                None => Ok(None),
            }
        })
    }

    fn commit<'a>(
        &'a self,
        actor: &'a HireActor,
        input: &'a HireInput,
        key: &'a str,
        plan: &'a ConsumePlan,
        now_ms: i64,
    ) -> HireFuture<'a, ConsumeResult> {
        let actor = actor.clone();
        let input = input.clone();
        let key = key.to_owned();
        let plan = plan.clone();
        let money = self.money.clone();
        let boundary = self.boundary.clone();
        let unit = self.unit();
        Box::pin(async move {
            if !valid_commit_key(&key) {
                return Err(err(
                    FailureKind::InvalidInput,
                    "COMMAND_KEY_REQUIRED",
                    "Use a valid Idempotency-Key for this action.",
                ));
            }
            let hash = request_hash(&actor, &input, &plan.result.id);
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let key = key.clone();
                let plan = plan.clone();
                let money = money.clone();
                let boundary = boundary.clone();
                let hash = hash.clone();
                Box::pin(async move {
                    // Replay again inside the unit (retained commit
                    // replays before staging effects).
                    let prior = sqlx::query(sqlx::AssertSqlSafe(SQL_REPLAY))
                        .bind(&key)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    if let Some(row) = &prior {
                        let (stored, raw) = stored_receipt(row).map_err(biz)?;
                        let scope = ReceiptScope {
                            operation: OPERATION,
                            actor_id: Some(&actor.user_id),
                            company_id: Some(&actor.company_id),
                            record_id: Some(&plan.result.id),
                        };
                        let result = prior_result(&stored, raw, &hash, &scope).map_err(biz)?;
                        return Ok(result);
                    }
                    let source = &plan.source;
                    let company = actor.company_id.as_str();
                    // Talent purchase boundary (`hireCommand`): fences,
                    // authority + image witnesses and the enforced
                    // `recruit.offers` decision run before the owner
                    // locks; a missing port fails closed here.
                    let boundary = boundary.as_ref().ok_or_else(|| biz(unavailable()))?;
                    let money = money.as_ref().ok_or_else(|| biz(unavailable()))?;
                    let witness = boundary
                        .before(&mut *connection, &actor, &input, &key, now_ms)
                        .await
                        .map_err(biz)?;
                    // Locks: advisory person key, then candidate row.
                    let lock_key =
                        format!("hire-person:{company}:{}", source.email.to_lowercase());
                    sqlx::query(sqlx::AssertSqlSafe(SQL_LOCK_ADVISORY))
                        .bind(&lock_key)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_LOCK_CANDIDATE))
                        .bind(&source.candidate_id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    // Guards 9-14 (retained staged order).
                    let today = super::domain::today_of(now_ms);
                    let g9: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD9_SOURCE})"
                    )))
                    .bind(&source.id)
                    .bind(company)
                    .bind(input.expected_offer_version)
                    .bind(input.expected_candidate_version)
                    .bind(&today)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !g9 {
                        return Err(biz(guard_failed(
                            "HIRE_HANDOFF_SOURCE_CHANGED",
                            "Review the current accepted offer and candidate revision before creating HR records.",
                            FailureKind::Conflict,
                        )));
                    }
                    let g10: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD10_NOT_CONSUMED})"
                    )))
                    .bind(&source.id)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !g10 {
                        return Err(biz(guard_failed(
                            "HIRE_HANDOFF_ALREADY_CONSUMED",
                            "This accepted offer already has an immutable HR consumption receipt.",
                            FailureKind::Conflict,
                        )));
                    }
                    let g11: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD11_EMAIL})"
                    )))
                    .bind(company)
                    .bind(&source.email)
                    .bind(&plan.result.person_id)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !g11 {
                        return Err(biz(guard_failed(
                            "HIRE_IDENTITY_RECONCILIATION_REQUIRED",
                            "Reconcile the existing Company person explicitly before consuming this offer.",
                            FailureKind::Conflict,
                        )));
                    }
                    let g12: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD12_GROUP})"
                    )))
                    .bind(&input.pay_group_id)
                    .bind(company)
                    .bind(&source.currency)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !g12 {
                        return Err(biz(guard_failed(
                            "HIRE_PAY_GROUP_INVALID",
                            "Choose an active same-currency Company pay group.",
                            FailureKind::InvalidInput,
                        )));
                    }
                    let g13: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD13_PLACEMENT})"
                    )))
                    .bind(&source.branch_id)
                    .bind(company)
                    .bind(&source.department_id)
                    .bind(&source.department_id)
                    .bind(company)
                    .bind(&source.branch_id)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !g13 {
                        return Err(biz(guard_failed(
                            "HIRE_PLACEMENT_INVALID",
                            "Choose an active Company placement before consuming this offer.",
                            FailureKind::Conflict,
                        )));
                    }
                    if let Some(person_id) = &input.reconcile_person_id {
                        let g14: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                            "SELECT ({GUARD14_PERSON})"
                        )))
                        .bind(person_id)
                        .bind(company)
                        .bind(input.expected_person_version)
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                        if !g14 {
                            return Err(biz(guard_failed(
                                "HIRE_PERSON_CHANGED",
                                "Review the current active unmerged HR identity revision.",
                                FailureKind::Conflict,
                            )));
                        }
                    }
                    // Writes, retained order.
                    if !plan.result.reconciled {
                        sqlx::query(sqlx::AssertSqlSafe(SQL_INSERT_PERSON))
                            .bind(&plan.result.person_id)
                            .bind(company)
                            .bind(&source.legal_name)
                            .bind(&source.email)
                            .bind(&source.phone)
                            .bind(&input.country_code)
                            .bind(&actor.user_id)
                            .bind(now_ms)
                            .bind(now_ms)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| biz(unavailable()))?;
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_INSERT_ENGAGEMENT))
                        .bind(&plan.result.engagement_id)
                        .bind(&plan.result.person_id)
                        .bind(company)
                        .bind(&source.branch_id)
                        .bind(&source.department_id)
                        .bind(&source.start_date)
                        .bind(&source.job_title)
                        .bind(&source.currency)
                        .bind(&input.pay_group_id)
                        .bind(&actor.user_id)
                        .bind(now_ms)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_INSERT_COMPENSATION))
                        .bind(&plan.result.compensation_id)
                        .bind(&plan.result.engagement_id)
                        .bind(&source.start_date)
                        .bind(&plan.group.frequency)
                        .bind(source.base_amount_minor)
                        .bind(&source.currency)
                        .bind(&actor.user_id)
                        .bind(now_ms)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    // Finance money capture in retained effect order
                    // (after compensation): source locks, prepare and
                    // persist on this connection.
                    money
                        .capture(&mut *connection, &actor, &plan)
                        .await
                        .map_err(biz)?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_RECEIPT_INSERT))
                        .bind(&plan.result.id)
                        .bind(&source.id)
                        .bind(company)
                        .bind(&plan.result.person_id)
                        .bind(&plan.result.engagement_id)
                        .bind(&plan.result.compensation_id)
                        .bind(source.offer_version)
                        .bind(source.candidate_version)
                        .bind(&plan.digest)
                        .bind(&input.evidence_ref)
                        .bind(&actor.user_id)
                        .bind(&key)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        &key,
                        &plan.result,
                        &hash,
                        now_ms,
                    )
                    .await?;
                    // Retained final boundary checks (authority re-run
                    // and source-image bind) before commit.
                    boundary
                        .after(&mut *connection, &actor, &input, &key, now_ms, &witness)
                        .await
                        .map_err(biz)?;
                    Ok(plan.result.clone())
                })
            })
            .await
            .map_err(map_tx)
        })
    }
}

async fn insert_ledger(
    connection: &mut sqlx::PgConnection,
    actor: &HireActor,
    key: &str,
    result: &ConsumeResult,
    hash: &str,
    now_ms: i64,
) -> Result<(), TxError> {
    let authority = serde_json::json!({
        "role": "",
        "assignmentId": actor.assignment_id,
        "companyId": actor.company_id,
        "branchId": serde_json::Value::Null,
        "departmentId": serde_json::Value::Null,
        "userId": actor.user_id,
    })
    .to_string();
    let changed = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key)
    .bind(OPERATION)
    .bind(&actor.user_id)
    .bind(hash)
    .bind(&result.id)
    .bind(serde_json::to_string(result).map_err(|_| biz(unavailable()))?)
    .bind(now_ms)
    .bind(&authority)
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?
    .rows_affected();
    if changed != 1 {
        return Err(biz(conflict()));
    }
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$7,$9,$10) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("people-hire-handoff-audit-{key}"))
    .bind(key)
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind(OPERATION)
    .bind("people_hire_handoff")
    .bind(&result.id)
    .bind(result.version)
    .bind(now_ms)
    .bind(&authority)
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?;
    let payload = serde_json::json!({
        "authority": serde_json::from_str::<serde_json::Value>(&authority).unwrap_or(serde_json::Value::Null),
        "id": result.id,
        "state": result.status,
        "companyId": actor.company_id,
        "version": result.version,
    })
    .to_string();
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("people-hire-handoff-outbox-{key}"))
    .bind(key)
    .bind(OPERATION)
    .bind("people_hire_handoff")
    .bind(&result.id)
    .bind(result.version)
    .bind(payload)
    .bind(now_ms)
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use sha2::{Digest, Sha256};

    #[test]
    fn statements_keep_retained_shape() {
        assert!(SQL_SOURCE.contains("FROM talent_hire_handoffs h"));
        assert!(SQL_SOURCE.ends_with("WHERE h.id=$1 AND h.company_id=$2"));
        assert!(SQL_RECEIPT_INSERT.contains("talent_hire_consumption_receipts"));
        assert!(SQL_RECEIPT_INSERT.ends_with("VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)"));
        assert!(GUARD9_SOURCE.contains("o.status='accepted'"));
        assert!(SQL_REPLAY.contains("operation,actor_id,record_id,authority_json"));
        assert_eq!(ALL_STATEMENTS.len(), 18);
    }

    #[test]
    fn statement_digests_are_pinned() {
        let digest = |sql: &str| {
            Sha256::digest(sql.as_bytes())
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        };
        assert_eq!(
            digest(SQL_SOURCE),
            "fdfe0a5e5875d535e6b62f54c05489a98fa9e7525f1209d40dac0860f3ba39db"
        );
        assert_eq!(
            digest(SQL_RECEIPT_INSERT),
            "e03991d41c74b3d911c42673d6dca089eec90f9103d4f6d37b81c2539e3fc2ab"
        );
        assert_eq!(
            digest(SQL_RECEIPT),
            digest(
                "SELECT id FROM talent_hire_consumption_receipts WHERE handoff_id=$1 AND company_id=$2"
            )
        );
        assert_eq!(
            digest(SQL_GROUP),
            digest(
                "SELECT id,currency,frequency FROM hr_pay_groups WHERE id=$1 AND company_id=$2 AND status='active'"
            )
        );
        assert_eq!(
            digest(SQL_MATCHES),
            digest(
                "SELECT id,version,status,merged_into_id FROM hr_people WHERE company_id=$1 AND lower(email)=lower($2)"
            )
        );
        // Guard text is the renumbered retained condition.
        assert!(GUARD11_EMAIL.starts_with("NOT EXISTS(SELECT 1 FROM hr_people"));
        assert!(GUARD13_PLACEMENT.contains("organization_nodes"));
        let _: Value = serde_json::json!({"ok": true});
    }

    fn stored() -> StoredReceipt {
        StoredReceipt {
            hash: "h".into(),
            operation: OPERATION.into(),
            actor_id: "user-1".into(),
            record_id: "hire-consumption-key-0001".into(),
            company_id: Some("acme-co".into()),
        }
    }

    fn result() -> ConsumeResult {
        ConsumeResult {
            id: "hire-consumption-key-0001".into(),
            handoff_id: "h-1".into(),
            person_id: "person-hire-key-0001".into(),
            engagement_id: "engagement-hire-key-0001".into(),
            compensation_id: "compensation-hire-key-0001".into(),
            status: "consumed".into(),
            version: 1,
            reconciled: false,
        }
    }

    fn full_scope() -> ReceiptScope<'static> {
        ReceiptScope {
            operation: OPERATION,
            actor_id: Some("user-1"),
            company_id: Some("acme-co"),
            record_id: Some("hire-consumption-key-0001"),
        }
    }

    #[test]
    fn replay_result_round_trips() {
        let result = result();
        let raw = serde_json::to_string(&result).unwrap();
        assert_eq!(
            prior_result(&stored(), Some(raw.clone()), "h", &full_scope()).unwrap(),
            result
        );
        let mut wrong_hash = stored();
        wrong_hash.hash = "x".into();
        assert_eq!(
            prior_result(&wrong_hash, Some(raw), "h", &full_scope())
                .unwrap_err()
                .code,
            "IDEMPOTENCY_CONFLICT"
        );
    }

    #[test]
    fn replay_rejects_cross_scope_reuse_before_decode() {
        let raw = serde_json::to_string(&result()).unwrap();
        let mut wrong_operation = stored();
        wrong_operation.operation = "people.other.consume".into();
        let mut wrong_actor = stored();
        wrong_actor.actor_id = "user-2".into();
        let mut wrong_company = stored();
        wrong_company.company_id = Some("other-co".into());
        let mut wrong_record = stored();
        wrong_record.record_id = "hire-consumption-other".into();
        for stored_row in [wrong_operation, wrong_actor, wrong_company, wrong_record] {
            assert_eq!(
                prior_result(&stored_row, Some(raw.clone()), "h", &full_scope())
                    .unwrap_err()
                    .code,
                "IDEMPOTENCY_CONFLICT"
            );
        }
        let mut wrong_actor = stored();
        wrong_actor.actor_id = "user-2".into();
        assert_eq!(
            prior_result(&wrong_actor, Some("not-json".into()), "h", &full_scope())
                .unwrap_err()
                .code,
            "IDEMPOTENCY_CONFLICT"
        );
        let partial_scope = ReceiptScope {
            operation: OPERATION,
            actor_id: None,
            company_id: None,
            record_id: Some("hire-consumption-key-0001"),
        };
        assert_eq!(
            prior_result(&stored(), Some(raw), "h", &partial_scope).unwrap(),
            result()
        );
    }
}
