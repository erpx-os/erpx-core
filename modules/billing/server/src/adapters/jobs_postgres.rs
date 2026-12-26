use crate::application::BillingFuture;
use crate::application::jobs::{
    ATTENTION_ATTEMPTS, BillingEventFacts, BillingJobEvidencePort, BillingJobFacts, BillingJobRepository,
    CurrentCardFacts, JobAccountFacts, JobInvoiceFacts, JobInvoiceLine, MirrorInvoiceFacts,
    parse_progress,
};
use crate::domain::approve_target::{
    ADVANCE_MAX_ITERATIONS, AdvanceEnrollment, AdvancePlan, billing_plan_missing,
    prorated_support, scheduled_change_details, scheduled_change_kind,
};
use crate::domain::forecast_read::billing_month;
use crate::domain::invoice::{INVOICE_LINE_AMOUNT_LIMIT, InvoiceLine};
use crate::domain::target_pricing::month_bounds;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PersistenceError, PgTransactionError,
};
use erpx_platform_shared_server::public::{
    BusinessError, FailureKind, HoldingId, TimestampMillis,
};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

pub const TRY_LOCK_SQL: &str = "SELECT pg_try_advisory_lock(hashtextextended($1,0))";
pub const UNLOCK_SQL: &str = "SELECT pg_advisory_unlock(hashtextextended($1,0))";
pub const CLAIM_SQL: &str = "WITH claimed AS (SELECT j.id FROM billing_jobs j \
     WHERE j.holding_id=$1 AND j.state='pending' AND j.next_at<=$2 \
     ORDER BY j.created_at,j.id FOR UPDATE SKIP LOCKED LIMIT $3), \
     updated AS (UPDATE billing_jobs j SET attempts=j.attempts FROM claimed c WHERE j.id=c.id \
     RETURNING j.id,j.holding_id,j.invoice_id,j.kind,j.progress_json,j.attempts,j.created_at) \
     SELECT u.id,u.holding_id,u.invoice_id,u.kind,u.progress_json,u.attempts FROM updated u \
     ORDER BY u.created_at,u.id";
pub const RETAIN_PROGRESS_SQL: &str = "UPDATE billing_jobs SET progress_json=$1 \
     WHERE id=$2 AND holding_id=$3 AND attempts=$4 AND state='pending'";
pub const COMPLETE_JOB_SQL: &str = "UPDATE billing_jobs SET state='done',last_error=NULL \
     WHERE id=$1 AND holding_id=$2 AND attempts=$3 AND state='pending'";
pub const RESCHEDULE_JOB_SQL: &str = "UPDATE billing_jobs SET attempts=attempts+1,state=$1,next_at=$2,last_error=$3 \
     WHERE id=$4 AND holding_id=$5 AND attempts=$6 AND state='pending'";
pub const TX_BEGIN_SQL: &str = "BEGIN";
pub const TX_COMMIT_SQL: &str = "COMMIT";
pub const TX_ROLLBACK_SQL: &str = "ROLLBACK";
pub const ADVANCE_ENROLLMENT_SQL: &str = "SELECT id,plan_id,started_at,pending_plan,pending_end,effective_at \
     FROM billing_enrollments WHERE holding_id=$1 AND ended_at IS NULL FOR UPDATE";
pub const LATEST_PERIOD_END_SQL: &str = "SELECT end_at FROM billing_periods \
     WHERE enrollment_id=$1 ORDER BY month DESC LIMIT 1";
pub const RECORD_SCHEDULED_CHANGE_SQL: &str = "INSERT INTO billing_audit(id,holding_id,actor,action,reason,details_json,created_at) \
     VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6)";
pub const END_ENROLLMENT_SQL: &str = "UPDATE billing_enrollments \
     SET ended_at=effective_at,pending_end=FALSE,effective_at=NULL WHERE id=$1";
pub const ACTIVATE_PENDING_PLAN_SQL: &str = "UPDATE billing_enrollments \
     SET plan_id=$2,pending_plan=NULL,effective_at=NULL WHERE id=$1";
pub const EFFECTIVE_PLAN_SQL: &str = "SELECT id,revision,support_satang FROM billing_plans \
     WHERE id=$1 AND effective_month<=$2 ORDER BY revision DESC LIMIT 1";
pub const CREATE_PERIOD_SQL: &str = "INSERT INTO billing_periods(id,holding_id,enrollment_id,month,start_at,end_at,plan_id,plan_revision,support_satang) \
     VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT DO NOTHING";
pub const CLOSE_ELAPSED_PERIODS_SQL: &str = "UPDATE billing_periods SET closed_at=$2 \
     WHERE holding_id=$1 AND end_at<=$2 AND closed_at IS NULL";
pub const PENDING_EVENTS_SQL: &str = "SELECT id,payload_json,attempts FROM stripe_inbox \
     WHERE state='pending' AND next_at<=$1 \
     AND (attempts<$3 OR last_error IS NULL) \
     AND payload_json::jsonb #>> '{data,object,customer}'=(SELECT customer_id FROM billing_accounts WHERE holding_id=$2) \
     ORDER BY created_at,id LIMIT 50";
pub const EVENT_INVOICES_SQL: &str = "SELECT id FROM billing_invoices WHERE holding_id=$1 AND stripe_id=$2";
pub const APPLY_EVENT_SQL: &str = "UPDATE stripe_inbox SET state='applied',applied_at=$2,last_error=NULL \
     WHERE id=$1 AND state='pending'";
pub const RESCHEDULE_EVENT_SQL: &str = "UPDATE stripe_inbox SET attempts=attempts+1,next_at=$2,last_error=$3 \
     WHERE id=$1 AND state='pending'";
pub const STALE_INVOICES_SQL: &str = "SELECT id FROM billing_invoices \
     WHERE holding_id=$1 AND status IN ('open','draft') AND stripe_id IS NOT NULL AND updated_at<$2 LIMIT 10";
pub const PAID_TARGET_INVOICES_SQL: &str = "SELECT i.id FROM billing_invoices i \
     LEFT JOIN billing_test_finance_projection f ON f.billing_invoice_id=i.id \
     WHERE i.holding_id=$1 AND i.rating_model='target' AND i.status='paid' \
     AND (f.synced_at IS NULL OR f.synced_at<$2) ORDER BY i.updated_at DESC LIMIT 10";
pub const EVIDENCE_INVOICE_SQL: &str = "SELECT id,holding_id,period_id,status,stripe_id,payment_mode,rating_model,total_satang,lines_json \
     FROM billing_invoices WHERE id=$1 AND holding_id=$2";
pub const EVIDENCE_ACCOUNT_SQL: &str = "SELECT holding_id,customer_id,payment_mode,consent_at,card_json \
     FROM billing_accounts WHERE holding_id=$1";
pub const EVIDENCE_RETAIN_STRIPE_SQL: &str = "UPDATE billing_invoices SET stripe_id=$3,status='draft' \
     WHERE id=$1 AND holding_id=$2 AND stripe_id IS NULL";
pub const EVIDENCE_STRIPE_STATE_SQL: &str = "SELECT stripe_id FROM billing_invoices WHERE id=$1 AND holding_id=$2";
pub const EVIDENCE_RETAIN_MODE_SQL: &str = "UPDATE billing_invoices SET payment_mode=$3 WHERE id=$1 AND holding_id=$2";
pub const EVIDENCE_RETAIN_PROGRESS_SQL: &str = "UPDATE billing_jobs SET progress_json=$1 \
     WHERE id=$2 AND holding_id=$3 AND state='pending'";
pub const EVIDENCE_CUSTOMER_SQL: &str = "SELECT customer_id FROM billing_accounts WHERE holding_id=$1";
pub const EVIDENCE_CARD_FACTS_SQL: &str = "SELECT customer_id,card_json FROM billing_accounts WHERE holding_id=$1";
pub const EVIDENCE_RETAIN_CARD_SQL: &str = "UPDATE billing_accounts SET card_json=$2 WHERE holding_id=$1";
pub const EVIDENCE_RETAIN_SETUP_STATE_SQL: &str = "UPDATE billing_accounts SET setup_state=$2 WHERE holding_id=$1";
pub const EVIDENCE_MIRROR_SELECT_SQL: &str = "SELECT status,period_id,rating_model FROM billing_invoices \
     WHERE id=$1 AND holding_id=$2 AND stripe_id=$3 FOR UPDATE";
pub const EVIDENCE_MIRROR_UPDATE_SQL: &str = "UPDATE billing_invoices SET status=$2,hosted_url=$3,pdf_url=$4,due_at=$5,payment_state=$6,updated_at=$7 \
     WHERE id=$1 AND holding_id=$8 AND stripe_id=$9 AND status=$10";
pub const EVIDENCE_RELEASE_VOIDED_SQL: &str = "UPDATE billing_costs SET invoice_id=NULL WHERE invoice_id=$1 AND holding_id=$2";
pub const EVIDENCE_MARK_PERIOD_SQL: &str = "UPDATE billing_periods SET costs_complete=FALSE WHERE id=$1 AND holding_id=$2";
pub const EVIDENCE_FINANCE_READY_SQL: &str =
    "SELECT to_regclass('billing_test_finance_documents') IS NOT NULL";

#[derive(Clone, Debug, Eq, PartialEq)]
struct ClaimedJob {
    job_id: String,
    holding_id: String,
    attempts: i64,
}

fn stale() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "BILLING_JOB_LEASE_STALE",
        "Billing job lease is stale.",
    )
    .into()
}

fn lock_required() -> Error {
    PersistenceError::new("BILLING_JOB_TENANT_LOCK_REQUIRED").into()
}

fn tenant_key(holding_id: &str) -> String {
    format!("billing:{holding_id}")
}

fn valid_lock_key(key: &str) -> bool {
    key.strip_prefix("billing:")
        .is_some_and(|holding| !holding.is_empty())
}

fn find_claim<'a>(claimed: &'a [ClaimedJob], job_id: &str) -> Option<&'a ClaimedJob> {
    claimed.iter().find(|claim| claim.job_id == job_id)
}

fn register(claimed: &mut Vec<ClaimedJob>, claim: ClaimedJob) {
    if find_claim(claimed, &claim.job_id).is_none() {
        claimed.push(claim);
    }
}

fn applied(rows: u64) -> Result<(), Error> {
    if rows == 1 {
        Ok(())
    } else {
        Err(stale())
    }
}

fn locked_for(locked_key: Option<&str>, holding_id: &str) -> bool {
    locked_key == Some(tenant_key(holding_id).as_str())
}

fn has_event(events: &[String], event_id: &str) -> bool {
    events.iter().any(|id| id == event_id)
}

fn register_event(events: &mut Vec<String>, event_id: &str) {
    if !has_event(events, event_id) {
        events.push(event_id.to_owned());
    }
}

fn release_event(events: &mut Vec<String>, event_id: &str) {
    events.retain(|id| id != event_id);
}

async fn advance_loop(
    connection: &mut PgConnection,
    holding_id: &str,
    now: TimestampMillis,
) -> Result<(), Error> {
    let row = sqlx::query(ADVANCE_ENROLLMENT_SQL)
        .bind(holding_id)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Ok(());
    };
    let mut enrollment = AdvanceEnrollment {
        id: row.try_get("id")?,
        plan_id: row.try_get("plan_id")?,
        started_at: row.try_get("started_at")?,
        pending_plan: row.try_get("pending_plan")?,
        pending_end: row.try_get("pending_end")?,
        effective_at: row.try_get("effective_at")?,
    };
    let mut start = match sqlx::query_scalar::<_, i64>(LATEST_PERIOD_END_SQL)
        .bind(&enrollment.id)
        .fetch_optional(&mut *connection)
        .await?
    {
        Some(end) => end,
        None => enrollment.started_at,
    };
    for safety in 0..ADVANCE_MAX_ITERATIONS {
        if start > now.get() {
            break;
        }
        if enrollment
            .effective_at
            .is_some_and(|effective| start >= effective)
        {
            let details = scheduled_change_details(&enrollment);
            sqlx::query(RECORD_SCHEDULED_CHANGE_SQL)
                .bind(holding_id)
                .bind("system")
                .bind(scheduled_change_kind(enrollment.pending_end))
                .bind("Scheduled month-end change applied")
                .bind(details)
                .bind(now.get())
                .execute(&mut *connection)
                .await?;
            if enrollment.pending_end {
                sqlx::query(END_ENROLLMENT_SQL)
                    .bind(&enrollment.id)
                    .execute(&mut *connection)
                    .await?;
                break;
            }
            if let Some(pending) = &enrollment.pending_plan {
                enrollment.plan_id = pending.clone();
            }
            sqlx::query(ACTIVATE_PENDING_PLAN_SQL)
                .bind(&enrollment.id)
                .bind(&enrollment.plan_id)
                .execute(&mut *connection)
                .await?;
            enrollment.effective_at = None;
        }
        let month = billing_month(start)?;
        let bounds = month_bounds(&month)?;
        let plan_row = sqlx::query(EFFECTIVE_PLAN_SQL)
            .bind(&enrollment.plan_id)
            .bind(&month)
            .fetch_optional(&mut *connection)
            .await?;
        let Some(plan_row) = plan_row else {
            return Err(billing_plan_missing().into());
        };
        let plan = AdvancePlan {
            id: plan_row.try_get("id")?,
            revision: i64::from(plan_row.try_get::<i32, _>("revision")?),
            support_satang: plan_row.try_get("support_satang")?,
        };
        let support = prorated_support(plan.support_satang, start, &month)?;
        sqlx::query(CREATE_PERIOD_SQL)
            .bind(holding_id)
            .bind(&enrollment.id)
            .bind(&month)
            .bind(start)
            .bind(bounds.1)
            .bind(&plan.id)
            .bind(
                i32::try_from(plan.revision)
                    .map_err(|_| PersistenceError::new("BILLING_JOB_PLAN_REVISION_INVALID"))?,
            )
            .bind(support)
            .execute(&mut *connection)
            .await?;
        start = bounds.1;
    }
    sqlx::query(CLOSE_ELAPSED_PERIODS_SQL)
        .bind(holding_id)
        .bind(now.get())
        .execute(&mut *connection)
        .await?;
    Ok(())
}

async fn advance_tx(
    connection: &mut PgConnection,
    holding_id: &str,
    now: TimestampMillis,
) -> Result<(), Error> {
    if connection.is_in_transaction() {
        return Err(PersistenceError::new("BILLING_JOB_TRANSACTION_ACTIVE").into());
    }
    sqlx::query(TX_BEGIN_SQL)
        .execute(&mut *connection)
        .await?;
    match advance_loop(connection, holding_id, now).await {
        Ok(()) => match sqlx::query(TX_COMMIT_SQL).execute(&mut *connection).await {
            Ok(_) => Ok(()),
            Err(error) => {
                let _ = sqlx::query(TX_ROLLBACK_SQL)
                    .execute(&mut *connection)
                    .await;
                Err(error.into())
            }
        },
        Err(error) => {
            let _ = sqlx::query(TX_ROLLBACK_SQL)
                .execute(&mut *connection)
                .await;
            Err(error)
        }
    }
}

pub struct PgBillingJobRepository {
    pool: DatabasePool,
    connection: Option<sqlx::pool::PoolConnection<sqlx::Postgres>>,
    locked_key: Option<String>,
    claimed: Vec<ClaimedJob>,
    claimed_events: Vec<String>,
}

impl PgBillingJobRepository {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            pool,
            connection: None,
            locked_key: None,
            claimed: Vec::new(),
            claimed_events: Vec::new(),
        }
    }

    fn connection(&mut self) -> Result<&mut PgConnection, Error> {
        self.connection.as_deref_mut().ok_or_else(lock_required)
    }

    fn require_tenant(&self, holding_id: &str) -> Result<(), Error> {
        if locked_for(self.locked_key.as_deref(), holding_id) {
            Ok(())
        } else {
            Err(lock_required())
        }
    }

    fn claimed_event(&self, event_id: &str) -> Result<(), Error> {
        if has_event(&self.claimed_events, event_id) {
            Ok(())
        } else {
            Err(stale())
        }
    }

    fn release_claimed_event(&mut self, event_id: &str) {
        release_event(&mut self.claimed_events, event_id);
    }

    fn claim(&self, job_id: &str) -> Result<ClaimedJob, Error> {
        find_claim(&self.claimed, job_id).cloned().ok_or_else(stale)
    }

    fn release_claim(&mut self, job_id: &str) {
        self.claimed.retain(|claim| claim.job_id != job_id);
    }
}

impl Drop for PgBillingJobRepository {
    fn drop(&mut self) {
        if self.locked_key.is_some()
            && let Some(connection) = self.connection.as_mut()
        {
            connection.close_on_drop();
        }
    }
}

impl BillingJobRepository for PgBillingJobRepository {
    type Error = Error;

    fn try_lock<'a>(&'a mut self, key: &'a str) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            if !valid_lock_key(key) {
                return Err(PersistenceError::new("BILLING_JOB_LOCK_KEY_INVALID").into());
            }
            if self.locked_key.as_deref() == Some(key) {
                return Ok(true);
            }
            if self.locked_key.is_some() {
                return Ok(false);
            }
            let mut connection = self.pool.raw().acquire().await?;
            let locked: bool = sqlx::query_scalar::<_, bool>(TRY_LOCK_SQL)
                .bind(key)
                .fetch_one(&mut *connection)
                .await?;
            if locked {
                self.connection = Some(connection);
                self.locked_key = Some(key.to_owned());
            }
            Ok(locked)
        })
    }

    fn unlock<'a>(&'a mut self, key: &'a str) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            if self.locked_key.as_deref() != Some(key) {
                return Err(PersistenceError::new("BILLING_JOB_LOCK_NOT_HELD").into());
            }
            self.locked_key = None;
            self.claimed.clear();
            self.claimed_events.clear();
            let Some(mut connection) = self.connection.take() else {
                return Err(lock_required());
            };
            let result = sqlx::query(UNLOCK_SQL)
                .bind(key)
                .execute(&mut *connection)
                .await;
            match result {
                Ok(_) => Ok(()),
                Err(error) => {
                    connection.close_on_drop();
                    Err(error.into())
                }
            }
        })
    }

    fn pending_jobs<'a>(
        &'a mut self,
        holding_id: &'a str,
        now: TimestampMillis,
        limit: u32,
    ) -> BillingFuture<'a, Vec<BillingJobFacts>, Self::Error> {
        Box::pin(async move {
            self.require_tenant(holding_id)?;
            let limit = i32::try_from(limit)
                .map_err(|_| PersistenceError::new("BILLING_JOB_LIMIT_INVALID"))?;
            let rows = sqlx::query(CLAIM_SQL)
                .bind(holding_id)
                .bind(now.get())
                .bind(limit)
                .fetch_all(&mut *self.connection()?)
                .await?;
            let mut jobs = Vec::with_capacity(rows.len());
            for row in &rows {
                let job = BillingJobFacts {
                    id: row.try_get("id")?,
                    holding_id: row.try_get("holding_id")?,
                    invoice_id: row.try_get("invoice_id")?,
                    kind: row.try_get("kind")?,
                    progress_json: row.try_get("progress_json")?,
                    attempts: i64::from(row.try_get::<i32, _>("attempts")?),
                };
                register(
                    &mut self.claimed,
                    ClaimedJob {
                        job_id: job.id.clone(),
                        holding_id: job.holding_id.clone(),
                        attempts: job.attempts,
                    },
                );
                jobs.push(job);
            }
            Ok(jobs)
        })
    }

    fn retain_progress<'a>(
        &'a mut self,
        job_id: &'a str,
        progress_json: &'a str,
    ) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            let claim = self.claim(job_id)?;
            let rows = sqlx::query(RETAIN_PROGRESS_SQL)
                .bind(progress_json)
                .bind(job_id)
                .bind(&claim.holding_id)
                .bind(claim.attempts)
                .execute(&mut *self.connection()?)
                .await?
                .rows_affected();
            applied(rows)
        })
    }

    fn complete_job<'a>(
        &'a mut self,
        job_id: &'a str,
    ) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            let claim = self.claim(job_id)?;
            let rows = sqlx::query(COMPLETE_JOB_SQL)
                .bind(job_id)
                .bind(&claim.holding_id)
                .bind(claim.attempts)
                .execute(&mut *self.connection()?)
                .await?
                .rows_affected();
            applied(rows)?;
            self.release_claim(job_id);
            Ok(())
        })
    }

    fn reschedule_job<'a>(
        &'a mut self,
        job_id: &'a str,
        state: &'a str,
        next_at: TimestampMillis,
        code: &'a str,
    ) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            if state != "pending" && state != "attention" {
                return Err(PersistenceError::new("BILLING_JOB_STATE_INVALID").into());
            }
            let claim = self.claim(job_id)?;
            let rows = sqlx::query(RESCHEDULE_JOB_SQL)
                .bind(state)
                .bind(next_at.get())
                .bind(code)
                .bind(job_id)
                .bind(&claim.holding_id)
                .bind(claim.attempts)
                .execute(&mut *self.connection()?)
                .await?
                .rows_affected();
            applied(rows)?;
            self.release_claim(job_id);
            Ok(())
        })
    }

    fn advance<'a>(
        &'a mut self,
        holding_id: &'a str,
        now: TimestampMillis,
    ) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.require_tenant(holding_id)?;
            let connection = self.connection()?;
            advance_tx(connection, holding_id, now).await
        })
    }

    fn pending_events<'a>(
        &'a mut self,
        holding_id: &'a str,
        now: TimestampMillis,
    ) -> BillingFuture<'a, Vec<BillingEventFacts>, Self::Error> {
        Box::pin(async move {
            self.require_tenant(holding_id)?;
            let rows = sqlx::query(PENDING_EVENTS_SQL)
                .bind(now.get())
                .bind(holding_id)
                .bind(ATTENTION_ATTEMPTS)
                .fetch_all(&mut *self.connection()?)
                .await?;
            let mut events = Vec::with_capacity(rows.len());
            for row in &rows {
                let event = BillingEventFacts {
                    id: row.try_get("id")?,
                    payload_json: row.try_get("payload_json")?,
                    attempts: i64::from(row.try_get::<i32, _>("attempts")?),
                };
                register_event(&mut self.claimed_events, &event.id);
                events.push(event);
            }
            Ok(events)
        })
    }

    fn event_invoice_ids<'a>(
        &'a mut self,
        holding_id: &'a str,
        stripe_invoice_id: Option<&'a str>,
    ) -> BillingFuture<'a, Vec<String>, Self::Error> {
        Box::pin(async move {
            self.require_tenant(holding_id)?;
            Ok(
                sqlx::query_scalar::<_, String>(EVENT_INVOICES_SQL)
                    .bind(holding_id)
                    .bind(stripe_invoice_id)
                    .fetch_all(&mut *self.connection()?)
                    .await?,
            )
        })
    }

    fn apply_event<'a>(
        &'a mut self,
        event_id: &'a str,
        now: TimestampMillis,
    ) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.claimed_event(event_id)?;
            let rows = sqlx::query(APPLY_EVENT_SQL)
                .bind(event_id)
                .bind(now.get())
                .execute(&mut *self.connection()?)
                .await?
                .rows_affected();
            applied(rows)?;
            self.release_claimed_event(event_id);
            Ok(())
        })
    }

    fn reschedule_event<'a>(
        &'a mut self,
        event_id: &'a str,
        next_at: TimestampMillis,
        code: &'a str,
    ) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.claimed_event(event_id)?;
            let rows = sqlx::query(RESCHEDULE_EVENT_SQL)
                .bind(event_id)
                .bind(next_at.get())
                .bind(code)
                .execute(&mut *self.connection()?)
                .await?
                .rows_affected();
            applied(rows)?;
            self.release_claimed_event(event_id);
            Ok(())
        })
    }

    fn stale_invoice_ids<'a>(
        &'a mut self,
        holding_id: &'a str,
        before: TimestampMillis,
    ) -> BillingFuture<'a, Vec<String>, Self::Error> {
        Box::pin(async move {
            self.require_tenant(holding_id)?;
            Ok(
                sqlx::query_scalar::<_, String>(STALE_INVOICES_SQL)
                    .bind(holding_id)
                    .bind(before.get())
                    .fetch_all(&mut *self.connection()?)
                    .await?,
            )
        })
    }

    fn paid_target_invoice_ids<'a>(
        &'a mut self,
        holding_id: &'a str,
        before: TimestampMillis,
    ) -> BillingFuture<'a, Vec<String>, Self::Error> {
        Box::pin(async move {
            self.require_tenant(holding_id)?;
            Ok(
                sqlx::query_scalar::<_, String>(PAID_TARGET_INVOICES_SQL)
                    .bind(holding_id)
                    .bind(before.get())
                    .fetch_all(&mut *self.connection()?)
                    .await?,
            )
        })
    }
}

fn evidence_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BILLING_JOB_EVIDENCE_UNAVAILABLE",
        "Billing job evidence is unavailable.",
    )
}

fn evidence_facts_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BILLING_JOB_FACTS_INVALID",
        "Billing job invoice or account facts are missing or mismatched.",
    )
}

fn evidence_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "BILLING_JOB_EVIDENCE_STALE",
        "Billing job evidence is stale.",
    )
}

fn stripe_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "BILLING_JOB_STRIPE_INVOICE_CONFLICT",
        "Billing invoice already retains a different provider invoice.",
    )
}

fn finance_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "TEST_FINANCE_LEDGER_UNAVAILABLE",
        "Test finance ledger is unavailable.",
    )
}

fn finance_blocked(facts: &MirrorInvoiceFacts) -> bool {
    facts.projection_enabled && facts.rating_model == "target"
}

async fn finance_ledger_ready(finance: &Option<sqlx::PgPool>) -> bool {
    let Some(pool) = finance else {
        return false;
    };
    matches!(
        sqlx::query_scalar::<_, bool>(EVIDENCE_FINANCE_READY_SQL)
            .fetch_one(pool)
            .await,
        Ok(true)
    )
}

fn avail<T>(result: Result<T, sqlx::Error>) -> Result<T, BusinessError> {
    result.map_err(|_| evidence_unavailable())
}

fn same_holding(holding: &HoldingId, requested: &str) -> bool {
    !requested.is_empty() && holding.as_str() == requested
}

fn parse_job_lines(raw: &str, total: i64) -> Result<Vec<JobInvoiceLine>, BusinessError> {
    let parsed: Vec<InvoiceLine> =
        serde_json::from_str(raw).map_err(|_| evidence_facts_invalid())?;
    let mut sum = 0_i64;
    let mut lines = Vec::with_capacity(parsed.len());
    for line in &parsed {
        if line.service_end <= line.service_start
            || !(-INVOICE_LINE_AMOUNT_LIMIT..=INVOICE_LINE_AMOUNT_LIMIT)
                .contains(&line.amount_satang)
        {
            return Err(evidence_facts_invalid());
        }
        sum = sum
            .checked_add(line.amount_satang)
            .ok_or_else(evidence_facts_invalid)?;
        lines.push(JobInvoiceLine {
            description: line.description.clone(),
            amount_satang: line.amount_satang,
            service_start: line.service_start,
            service_end: line.service_end,
        });
    }
    if sum != total {
        return Err(evidence_facts_invalid());
    }
    Ok(lines)
}

fn retained_stripe(
    existing: Option<Option<String>>,
    requested: &str,
) -> Result<bool, BusinessError> {
    match existing {
        None => Err(evidence_facts_invalid()),
        Some(None) => Err(evidence_stale()),
        Some(Some(id)) if id == requested => Ok(true),
        Some(Some(_)) => Err(stripe_conflict()),
    }
}

fn invoice_facts_row(
    row: &sqlx::postgres::PgRow,
) -> Result<JobInvoiceFacts, BusinessError> {
    let total: i64 = row.try_get("total_satang").map_err(|_| evidence_unavailable())?;
    let raw: String = row.try_get("lines_json").map_err(|_| evidence_unavailable())?;
    let stripe_id: Option<String> =
        row.try_get("stripe_id").map_err(|_| evidence_unavailable())?;
    Ok(JobInvoiceFacts {
        id: row.try_get("id").map_err(|_| evidence_unavailable())?,
        holding_id: row.try_get("holding_id").map_err(|_| evidence_unavailable())?,
        period_id: row.try_get("period_id").map_err(|_| evidence_unavailable())?,
        local_status: row.try_get("status").map_err(|_| evidence_unavailable())?,
        stripe_id,
        payment_mode: row
            .try_get("payment_mode")
            .map_err(|_| evidence_unavailable())?,
        rating_model: row
            .try_get("rating_model")
            .map_err(|_| evidence_unavailable())?,
        total_satang: total,
        lines: parse_job_lines(&raw, total)?,
    })
}

async fn evidence_invoice(
    pool: &sqlx::PgPool,
    holding: &HoldingId,
    invoice_id: &str,
) -> Result<JobInvoiceFacts, BusinessError> {
    if invoice_id.is_empty() {
        return Err(evidence_facts_invalid());
    }
    let row = avail(
        sqlx::query(EVIDENCE_INVOICE_SQL)
            .bind(invoice_id)
            .bind(holding.as_str())
            .fetch_optional(pool)
            .await,
    )?;
    let Some(row) = row else {
        return Err(evidence_facts_invalid());
    };
    invoice_facts_row(&row)
}

#[derive(Clone)]
pub struct PgBillingJobEvidence {
    pool: DatabasePool,
    finance: Option<DatabasePool>,
    holding: HoldingId,
}

impl PgBillingJobEvidence {
    pub fn new(pool: DatabasePool, holding: HoldingId) -> Self {
        Self {
            pool,
            finance: None,
            holding,
        }
    }

    pub fn with_finance(
        pool: DatabasePool,
        holding: HoldingId,
        finance: DatabasePool,
    ) -> Self {
        Self {
            pool,
            finance: Some(finance),
            holding,
        }
    }
}

impl BillingJobEvidencePort for PgBillingJobEvidence {
    fn invoice_facts<'a>(
        &'a self,
        job: &'a BillingJobFacts,
    ) -> BillingFuture<'a, JobInvoiceFacts, BusinessError> {
        let pool = self.pool.raw().clone();
        let holding = self.holding.clone();
        Box::pin(async move {
            if !same_holding(&holding, &job.holding_id) {
                return Err(evidence_facts_invalid());
            }
            let facts = evidence_invoice(&pool, &holding, &job.invoice_id).await?;
            if facts.id != job.invoice_id || facts.holding_id != job.holding_id {
                return Err(evidence_facts_invalid());
            }
            Ok(facts)
        })
    }

    fn account_facts<'a>(
        &'a self,
        holding_id: &'a str,
    ) -> BillingFuture<'a, JobAccountFacts, BusinessError> {
        let pool = self.pool.raw().clone();
        let holding = self.holding.clone();
        Box::pin(async move {
            if !same_holding(&holding, holding_id) {
                return Err(evidence_facts_invalid());
            }
            let row = avail(
                sqlx::query(EVIDENCE_ACCOUNT_SQL)
                    .bind(holding.as_str())
                    .fetch_optional(&pool)
                    .await,
            )?;
            let Some(row) = row else {
                return Err(evidence_facts_invalid());
            };
            let payment_mode: String =
                row.try_get("payment_mode").map_err(|_| evidence_unavailable())?;
            if payment_mode != "manual" && payment_mode != "auto" {
                return Err(evidence_facts_invalid());
            }
            let card_json: Option<String> =
                row.try_get("card_json").map_err(|_| evidence_unavailable())?;
            Ok(JobAccountFacts {
                holding_id: row
                    .try_get("holding_id")
                    .map_err(|_| evidence_unavailable())?,
                customer_id: row
                    .try_get("customer_id")
                    .map_err(|_| evidence_unavailable())?,
                payment_mode,
                consent_at: row.try_get("consent_at").map_err(|_| evidence_unavailable())?,
                has_card: card_json.as_deref().is_some_and(|card| !card.is_empty()),
            })
        })
    }

    fn retain_stripe_invoice<'a>(
        &'a self,
        invoice_id: &'a str,
        stripe_id: &'a str,
    ) -> BillingFuture<'a, (), BusinessError> {
        let pool = self.pool.raw().clone();
        let holding = self.holding.clone();
        Box::pin(async move {
            if invoice_id.is_empty() || stripe_id.is_empty() {
                return Err(evidence_facts_invalid());
            }
            let rows = avail(
                sqlx::query(EVIDENCE_RETAIN_STRIPE_SQL)
                    .bind(invoice_id)
                    .bind(holding.as_str())
                    .bind(stripe_id)
                    .execute(&pool)
                    .await,
            )?
            .rows_affected();
            if rows == 1 {
                return Ok(());
            }
            if rows != 0 {
                return Err(evidence_stale());
            }
            let existing: Option<Option<String>> = avail(
                sqlx::query_scalar::<_, Option<String>>(EVIDENCE_STRIPE_STATE_SQL)
                    .bind(invoice_id)
                    .bind(holding.as_str())
                    .fetch_optional(&pool)
                    .await,
            )?;
            retained_stripe(existing, stripe_id)?;
            Ok(())
        })
    }

    fn retain_invoice_mode<'a>(
        &'a self,
        invoice_id: &'a str,
        mode: &'a str,
    ) -> BillingFuture<'a, (), BusinessError> {
        let pool = self.pool.raw().clone();
        let holding = self.holding.clone();
        Box::pin(async move {
            if mode != "manual" && mode != "auto" {
                return Err(BusinessError::new(
                    FailureKind::InvalidInput,
                    "BILLING_JOB_INVOICE_MODE_INVALID",
                    "Billing invoice mode is invalid.",
                ));
            }
            let rows = avail(
                sqlx::query(EVIDENCE_RETAIN_MODE_SQL)
                    .bind(invoice_id)
                    .bind(holding.as_str())
                    .bind(mode)
                    .execute(&pool)
                    .await,
            )?
            .rows_affected();
            if rows == 1 {
                Ok(())
            } else {
                Err(evidence_facts_invalid())
            }
        })
    }

    fn retain_progress<'a>(
        &'a self,
        job_id: &'a str,
        progress_json: &'a str,
    ) -> BillingFuture<'a, (), BusinessError> {
        let pool = self.pool.raw().clone();
        let holding = self.holding.clone();
        Box::pin(async move {
            parse_progress(progress_json)?;
            if job_id.is_empty() {
                return Err(evidence_stale());
            }
            let rows = avail(
                sqlx::query(EVIDENCE_RETAIN_PROGRESS_SQL)
                    .bind(progress_json)
                    .bind(job_id)
                    .bind(holding.as_str())
                    .execute(&pool)
                    .await,
            )?
            .rows_affected();
            if rows == 1 {
                Ok(())
            } else {
                Err(evidence_stale())
            }
        })
    }

    fn finance_ready<'a>(&'a self) -> BillingFuture<'a, bool, BusinessError> {
        let finance = self.finance.as_ref().map(|pool| pool.raw().clone());
        Box::pin(async move { Ok(finance_ledger_ready(&finance).await) })
    }

    fn mirror_invoice<'a>(
        &'a self,
        facts: &'a MirrorInvoiceFacts,
    ) -> BillingFuture<'a, (), BusinessError> {
        let pool = self.pool.raw().clone();
        let finance = self.finance.as_ref().map(|pool| pool.raw().clone());
        let holding = self.holding.clone();
        Box::pin(async move {
            if facts.invoice_id.is_empty()
                || facts.stripe_id.is_empty()
                || !matches!(
                    facts.status.as_str(),
                    "draft" | "open" | "paid" | "void" | "uncollectible"
                )
            {
                return Err(evidence_facts_invalid());
            }
            let ready = if facts.projection_enabled {
                finance_ledger_ready(&finance).await
            } else {
                false
            };
            if finance_blocked(facts) && !ready {
                return Err(finance_unavailable());
            }
            let mut tx = avail(pool.begin().await)?;
            let row = avail(
                sqlx::query(EVIDENCE_MIRROR_SELECT_SQL)
                    .bind(&facts.invoice_id)
                    .bind(holding.as_str())
                    .bind(&facts.stripe_id)
                    .fetch_optional(&mut *tx)
                    .await,
            )?;
            let Some(row) = row else {
                return Err(evidence_facts_invalid());
            };
            let current: String =
                row.try_get("status").map_err(|_| evidence_unavailable())?;
            let period_id: String =
                row.try_get("period_id").map_err(|_| evidence_unavailable())?;
            let rating_model: String =
                row.try_get("rating_model").map_err(|_| evidence_unavailable())?;
            if facts.projection_enabled && rating_model == "target" && !ready {
                let _ = tx.rollback().await;
                return Err(finance_unavailable());
            }
            if current != facts.previous_status {
                return Err(evidence_stale());
            }
            let rows = avail(
                sqlx::query(EVIDENCE_MIRROR_UPDATE_SQL)
                    .bind(&facts.invoice_id)
                    .bind(&facts.status)
                    .bind(facts.hosted_invoice_url.as_deref())
                    .bind(facts.invoice_pdf.as_deref())
                    .bind(facts.due_at)
                    .bind(facts.payment_intent_status.as_deref())
                    .bind(facts.now.get())
                    .bind(holding.as_str())
                    .bind(&facts.stripe_id)
                    .bind(&facts.previous_status)
                    .execute(&mut *tx)
                    .await,
            )?
            .rows_affected();
            if rows != 1 {
                return Err(evidence_stale());
            }
            if facts.status == "void" && facts.previous_status != "void" {
                avail(
                    sqlx::query(EVIDENCE_RELEASE_VOIDED_SQL)
                        .bind(&facts.invoice_id)
                        .bind(holding.as_str())
                        .execute(&mut *tx)
                        .await,
                )?;
                let period_rows = avail(
                    sqlx::query(EVIDENCE_MARK_PERIOD_SQL)
                        .bind(&period_id)
                        .bind(holding.as_str())
                        .execute(&mut *tx)
                        .await,
                )?
                .rows_affected();
                if period_rows != 1 {
                    return Err(evidence_stale());
                }
            }
            avail(tx.commit().await)?;
            Ok(())
        })
    }

    fn invoice_facts_by_id<'a>(
        &'a self,
        holding_id: &'a str,
        invoice_id: &'a str,
    ) -> BillingFuture<'a, JobInvoiceFacts, BusinessError> {
        let pool = self.pool.raw().clone();
        let holding = self.holding.clone();
        Box::pin(async move {
            if !same_holding(&holding, holding_id) {
                return Err(evidence_facts_invalid());
            }
            let facts = evidence_invoice(&pool, &holding, invoice_id).await?;
            if facts.id != invoice_id || facts.holding_id != holding_id {
                return Err(evidence_facts_invalid());
            }
            Ok(facts)
        })
    }

    fn current_card_facts<'a>(
        &'a self,
        holding_id: &'a str,
    ) -> BillingFuture<'a, CurrentCardFacts, BusinessError> {
        let pool = self.pool.raw().clone();
        let holding = self.holding.clone();
        Box::pin(async move {
            if !same_holding(&holding, holding_id) {
                return Err(evidence_facts_invalid());
            }
            let row = avail(
                sqlx::query(EVIDENCE_CARD_FACTS_SQL)
                    .bind(holding.as_str())
                    .fetch_optional(&pool)
                    .await,
            )?;
            let Some(row) = row else {
                return Err(evidence_facts_invalid());
            };
            Ok(CurrentCardFacts {
                customer_id: row
                    .try_get("customer_id")
                    .map_err(|_| evidence_unavailable())?,
                card_json: row.try_get("card_json").map_err(|_| evidence_unavailable())?,
            })
        })
    }

    fn retain_current_card<'a>(
        &'a self,
        holding_id: &'a str,
        card_json: Option<&'a str>,
    ) -> BillingFuture<'a, (), BusinessError> {
        let pool = self.pool.raw().clone();
        let holding = self.holding.clone();
        Box::pin(async move {
            if !same_holding(&holding, holding_id) {
                return Err(evidence_facts_invalid());
            }
            let rows = avail(
                sqlx::query(EVIDENCE_RETAIN_CARD_SQL)
                    .bind(holding.as_str())
                    .bind(card_json)
                    .execute(&pool)
                    .await,
            )?
            .rows_affected();
            if rows == 1 {
                Ok(())
            } else {
                Err(evidence_facts_invalid())
            }
        })
    }

    fn setup_customer<'a>(
        &'a self,
        holding_id: &'a str,
    ) -> BillingFuture<'a, Option<String>, BusinessError> {
        let pool = self.pool.raw().clone();
        let holding = self.holding.clone();
        Box::pin(async move {
            if !same_holding(&holding, holding_id) {
                return Err(evidence_facts_invalid());
            }
            let customer: Option<Option<String>> = avail(
                sqlx::query_scalar::<_, Option<String>>(EVIDENCE_CUSTOMER_SQL)
                    .bind(holding.as_str())
                    .fetch_optional(&pool)
                    .await,
            )?;
            Ok(customer.flatten())
        })
    }

    fn verified_setup_customer<'a>(
        &'a self,
        holding_id: &'a str,
    ) -> BillingFuture<'a, Option<String>, BusinessError> {
        let pool = self.pool.raw().clone();
        let holding = self.holding.clone();
        Box::pin(async move {
            if !same_holding(&holding, holding_id) {
                return Err(evidence_facts_invalid());
            }
            let customer: Option<Option<String>> = avail(
                sqlx::query_scalar::<_, Option<String>>(EVIDENCE_CUSTOMER_SQL)
                    .bind(holding.as_str())
                    .fetch_optional(&pool)
                    .await,
            )?;
            Ok(customer.flatten())
        })
    }

    fn retain_setup_state<'a>(
        &'a self,
        holding_id: &'a str,
        status: &'a str,
    ) -> BillingFuture<'a, (), BusinessError> {
        let pool = self.pool.raw().clone();
        let holding = self.holding.clone();
        Box::pin(async move {
            if !same_holding(&holding, holding_id) || status.is_empty() {
                return Err(evidence_facts_invalid());
            }
            let rows = avail(
                sqlx::query(EVIDENCE_RETAIN_SETUP_STATE_SQL)
                    .bind(holding.as_str())
                    .bind(status)
                    .execute(&pool)
                    .await,
            )?
            .rows_affected();
            if rows == 1 {
                Ok(())
            } else {
                Err(evidence_facts_invalid())
            }
        })
    }

    fn retain_setup_card<'a>(
        &'a self,
        holding_id: &'a str,
        card_json: &'a str,
    ) -> BillingFuture<'a, (), BusinessError> {
        let pool = self.pool.raw().clone();
        let holding = self.holding.clone();
        Box::pin(async move {
            if !same_holding(&holding, holding_id) || card_json.is_empty() {
                return Err(evidence_facts_invalid());
            }
            serde_json::from_str::<serde_json::Value>(card_json)
                .map_err(|_| evidence_facts_invalid())?;
            let rows = avail(
                sqlx::query(EVIDENCE_RETAIN_CARD_SQL)
                    .bind(holding.as_str())
                    .bind(card_json)
                    .execute(&pool)
                    .await,
            )?
            .rows_affected();
            if rows == 1 {
                Ok(())
            } else {
                Err(evidence_facts_invalid())
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_repository<R: BillingJobRepository<Error = Error>>() {}

    #[test]
    fn signature_matches_composition_port() {
        assert_repository::<PgBillingJobRepository>();
    }

    #[test]
    fn tenant_lock_key_is_holding_scoped() {
        assert_eq!(tenant_key("h001"), "billing:h001");
        assert!(valid_lock_key("billing:h001"));
        assert!(!valid_lock_key("billing:"));
        assert!(!valid_lock_key("h001"));
    }

    #[test]
    fn claim_lookup_is_exact_and_deduped() {
        let mut claimed = Vec::new();
        register(
            &mut claimed,
            ClaimedJob {
                job_id: "job-1".into(),
                holding_id: "h001".into(),
                attempts: 2,
            },
        );
        register(
            &mut claimed,
            ClaimedJob {
                job_id: "job-1".into(),
                holding_id: "h001".into(),
                attempts: 9,
            },
        );
        register(
            &mut claimed,
            ClaimedJob {
                job_id: "job-2".into(),
                holding_id: "h001".into(),
                attempts: 0,
            },
        );
        assert_eq!(claimed.len(), 2);
        assert_eq!(find_claim(&claimed, "job-1").unwrap().attempts, 2);
        assert_eq!(find_claim(&claimed, "job-1").unwrap().holding_id, "h001");
        assert!(find_claim(&claimed, "job-9").is_none());
    }

    #[test]
    fn lock_sql_is_non_blocking_session_lock() {
        assert!(TRY_LOCK_SQL.contains("pg_try_advisory_lock(hashtextextended($1,0))"));
        assert!(!TRY_LOCK_SQL.contains("xact"));
        assert!(UNLOCK_SQL.contains("pg_advisory_unlock(hashtextextended($1,0))"));
    }

    #[test]
    fn claim_sql_scopes_holding_state_and_due_at_atomically() {
        assert!(CLAIM_SQL.contains("j.holding_id=$1"));
        assert!(CLAIM_SQL.contains("j.state='pending'"));
        assert!(CLAIM_SQL.contains("j.next_at<=$2"));
        assert!(CLAIM_SQL.contains("ORDER BY j.created_at,j.id FOR UPDATE SKIP LOCKED LIMIT $3"));
        assert!(CLAIM_SQL.contains("updated AS (UPDATE billing_jobs j SET attempts=j.attempts FROM claimed c WHERE j.id=c.id"));
        assert!(CLAIM_SQL.contains("RETURNING j.id,j.holding_id,j.invoice_id,j.kind,j.progress_json,j.attempts,j.created_at"));
        assert!(CLAIM_SQL.contains("SELECT u.id,u.holding_id,u.invoice_id,u.kind,u.progress_json,u.attempts FROM updated u ORDER BY u.created_at,u.id"));
    }

    #[test]
    fn write_sql_fences_holding_exact_attempt_and_pending_state() {
        assert!(RETAIN_PROGRESS_SQL.contains("holding_id=$3 AND attempts=$4 AND state='pending'"));
        assert!(COMPLETE_JOB_SQL.contains("state='done',last_error=NULL"));
        assert!(COMPLETE_JOB_SQL.contains("holding_id=$2 AND attempts=$3 AND state='pending'"));
        assert!(RESCHEDULE_JOB_SQL.contains("attempts=attempts+1,state=$1,next_at=$2,last_error=$3"));
        assert!(RESCHEDULE_JOB_SQL.contains("holding_id=$5 AND attempts=$6 AND state='pending'"));
    }

    #[test]
    fn applied_rejects_stale_lease_writes() {
        assert!(applied(1).is_ok());
        assert!(applied(0).is_err());
        assert!(applied(2).is_err());
    }

    #[test]
    fn tenant_lock_matches_only_the_held_holding() {
        assert!(locked_for(Some("billing:h001"), "h001"));
        assert!(!locked_for(Some("billing:h001"), "h002"));
        assert!(!locked_for(Some("billing:h001"), ""));
        assert!(!locked_for(None, "h001"));
        assert!(!locked_for(Some("h001"), "h001"));
    }

    #[test]
    fn claimed_events_are_exact_deduped_and_released() {
        let mut events = Vec::new();
        register_event(&mut events, "evt-1");
        register_event(&mut events, "evt-1");
        register_event(&mut events, "evt-2");
        assert_eq!(events.len(), 2);
        assert!(has_event(&events, "evt-1"));
        assert!(!has_event(&events, "evt-9"));
        release_event(&mut events, "evt-1");
        assert!(!has_event(&events, "evt-1"));
        assert!(has_event(&events, "evt-2"));
    }

    #[test]
    fn advance_sql_locks_enrollment_and_uses_owner_period_steps() {
        assert_eq!(TX_BEGIN_SQL, "BEGIN");
        assert_eq!(TX_COMMIT_SQL, "COMMIT");
        assert_eq!(TX_ROLLBACK_SQL, "ROLLBACK");
        assert!(ADVANCE_ENROLLMENT_SQL.contains("holding_id=$1 AND ended_at IS NULL FOR UPDATE"));
        assert!(LATEST_PERIOD_END_SQL.contains("enrollment_id=$1 ORDER BY month DESC LIMIT 1"));
        assert!(RECORD_SCHEDULED_CHANGE_SQL.contains("INSERT INTO billing_audit"));
        assert!(RECORD_SCHEDULED_CHANGE_SQL.contains("gen_random_uuid()::text,$1,$2,$3,$4,$5,$6)"));
        assert!(END_ENROLLMENT_SQL.contains("ended_at=effective_at,pending_end=FALSE,effective_at=NULL WHERE id=$1"));
        assert!(ACTIVATE_PENDING_PLAN_SQL.contains("plan_id=$2,pending_plan=NULL,effective_at=NULL WHERE id=$1"));
        assert!(EFFECTIVE_PLAN_SQL.contains("id=$1 AND effective_month<=$2 ORDER BY revision DESC LIMIT 1"));
        assert!(CREATE_PERIOD_SQL.contains("ON CONFLICT DO NOTHING"));
        assert!(CREATE_PERIOD_SQL.contains("gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7,$8)"));
        assert!(CLOSE_ELAPSED_PERIODS_SQL.contains("holding_id=$1 AND end_at<=$2 AND closed_at IS NULL"));
    }

    #[test]
    fn drain_read_sql_matches_retained_owner_scopes() {
        assert!(PENDING_EVENTS_SQL.contains("SELECT id,payload_json,attempts FROM stripe_inbox"));
        assert!(PENDING_EVENTS_SQL.contains("(attempts<$3 OR last_error IS NULL)"));
        assert_eq!(ATTENTION_ATTEMPTS, 5);
        assert!(PENDING_EVENTS_SQL.contains("state='pending' AND next_at<=$1"));
        assert!(PENDING_EVENTS_SQL.contains("payload_json::jsonb #>> '{data,object,customer}'=(SELECT customer_id FROM billing_accounts WHERE holding_id=$2)"));
        assert!(PENDING_EVENTS_SQL.contains("ORDER BY created_at,id LIMIT 50"));
        assert_eq!(EVENT_INVOICES_SQL, "SELECT id FROM billing_invoices WHERE holding_id=$1 AND stripe_id=$2");
        assert!(STALE_INVOICES_SQL.contains("holding_id=$1 AND status IN ('open','draft') AND stripe_id IS NOT NULL AND updated_at<$2 LIMIT 10"));
        assert!(PAID_TARGET_INVOICES_SQL.contains("i.holding_id=$1 AND i.rating_model='target' AND i.status='paid'"));
        assert!(PAID_TARGET_INVOICES_SQL.contains("(f.synced_at IS NULL OR f.synced_at<$2) ORDER BY i.updated_at DESC LIMIT 10"));
    }

    #[test]
    fn event_write_sql_fences_pending_state() {
        assert!(APPLY_EVENT_SQL.contains("state='applied',applied_at=$2,last_error=NULL"));
        assert!(APPLY_EVENT_SQL.contains("WHERE id=$1 AND state='pending'"));
        assert!(RESCHEDULE_EVENT_SQL.contains("attempts=attempts+1,next_at=$2,last_error=$3"));
        assert!(RESCHEDULE_EVENT_SQL.contains("WHERE id=$1 AND state='pending'"));
    }

    fn assert_evidence<E: BillingJobEvidencePort>() {}

    fn lazy_evidence() -> PgBillingJobEvidence {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        let config =
            DatabaseConfig::from_url("postgres://user@localhost/erpx_billing_jobs_evidence_test")
                .unwrap();
        let pool = connect_pool_lazy(&config, PoolLimits::default()).unwrap();
        PgBillingJobEvidence::new(pool, HoldingId::new("h001").unwrap())
    }

    #[test]
    fn evidence_signature_matches_composition_port() {
        assert_evidence::<PgBillingJobEvidence>();
    }

    #[test]
    fn evidence_holding_scope_is_exact() {
        let holding = HoldingId::new("h001").unwrap();
        assert!(same_holding(&holding, "h001"));
        assert!(!same_holding(&holding, "h002"));
        assert!(!same_holding(&holding, ""));
    }

    #[test]
    fn evidence_lines_reject_total_mismatch_and_bad_ranges() {
        let raw = "[{\"description\":\"a\",\"amount\":100,\"start\":10,\"end\":20},{\"description\":\"b\",\"amount\":200,\"start\":20,\"end\":30}]";
        let lines = parse_job_lines(raw, 300).unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1].amount_satang, 200);
        assert_eq!(parse_job_lines(raw, 301).unwrap_err().code, "BILLING_JOB_FACTS_INVALID");
        let bad_range = "[{\"description\":\"a\",\"amount\":100,\"start\":20,\"end\":20}]";
        assert!(parse_job_lines(bad_range, 100).is_err());
        let overflow = "[{\"description\":\"a\",\"amount\":100000000,\"start\":10,\"end\":20},{\"description\":\"b\",\"amount\":100000000,\"start\":20,\"end\":30}]";
        assert!(parse_job_lines(overflow, 200_000_000).is_ok());
        assert!(parse_job_lines("not-json", 0).is_err());
    }

    #[test]
    fn evidence_duplicate_stripe_receipt_is_idempotent_or_conflict() {
        assert_eq!(
            retained_stripe(Some(Some("in_test_1".into())), "in_test_1").unwrap(),
            true
        );
        assert_eq!(
            retained_stripe(Some(Some("in_test_2".into())), "in_test_1")
                .unwrap_err()
                .code,
            "BILLING_JOB_STRIPE_INVOICE_CONFLICT"
        );
        assert!(retained_stripe(None, "in_test_1").is_err());
        assert_eq!(
            retained_stripe(Some(None), "in_test_1").unwrap_err().code,
            "BILLING_JOB_EVIDENCE_STALE"
        );
    }

    #[test]
    fn evidence_sql_fences_holding_invoice_and_pending_state() {
        assert!(EVIDENCE_INVOICE_SQL.contains("WHERE id=$1 AND holding_id=$2"));
        assert!(EVIDENCE_ACCOUNT_SQL.contains("WHERE holding_id=$1"));
        assert!(EVIDENCE_RETAIN_STRIPE_SQL.contains("holding_id=$2 AND stripe_id IS NULL"));
        assert!(EVIDENCE_RETAIN_MODE_SQL.contains("WHERE id=$1 AND holding_id=$2"));
        assert!(EVIDENCE_RETAIN_PROGRESS_SQL.contains("holding_id=$3 AND state='pending'"));
        assert!(EVIDENCE_MIRROR_SELECT_SQL.contains("SELECT status,period_id,rating_model FROM billing_invoices"));
        assert!(EVIDENCE_MIRROR_SELECT_SQL.contains("holding_id=$2 AND stripe_id=$3 FOR UPDATE"));
        assert!(EVIDENCE_MIRROR_UPDATE_SQL.contains("holding_id=$8 AND stripe_id=$9 AND status=$10"));
        assert!(EVIDENCE_RELEASE_VOIDED_SQL.contains("invoice_id=$1 AND holding_id=$2"));
        assert!(EVIDENCE_MARK_PERIOD_SQL.contains("costs_complete=FALSE WHERE id=$1 AND holding_id=$2"));
        assert_eq!(
            EVIDENCE_FINANCE_READY_SQL,
            "SELECT to_regclass('billing_test_finance_documents') IS NOT NULL"
        );
        assert!(!EVIDENCE_FINANCE_READY_SQL.contains("billing_test_finance_projection"));
    }

    #[test]
    fn finance_blocked_only_for_target_with_projection() {
        let facts = |rating_model: &str, projection_enabled: bool| MirrorInvoiceFacts {
            invoice_id: "inv-1".into(),
            stripe_id: "in_test_1".into(),
            previous_status: "draft".into(),
            status: "open".into(),
            rating_model: rating_model.into(),
            hosted_invoice_url: None,
            invoice_pdf: None,
            due_at: None,
            payment_intent_status: None,
            now: TimestampMillis::new(1),
            projection_enabled,
        };
        assert!(finance_blocked(&facts("target", true)));
        assert!(!finance_blocked(&facts("target", false)));
        assert!(!finance_blocked(&facts("actual", true)));
        assert!(!finance_blocked(&facts("actual", false)));
    }

    fn mirror_facts(rating_model: &str, projection_enabled: bool) -> MirrorInvoiceFacts {
        MirrorInvoiceFacts {
            invoice_id: "inv-1".into(),
            stripe_id: "in_test_1".into(),
            previous_status: "draft".into(),
            status: "void".into(),
            rating_model: rating_model.into(),
            hosted_invoice_url: None,
            invoice_pdf: None,
            due_at: None,
            payment_intent_status: None,
            now: TimestampMillis::new(1),
            projection_enabled,
        }
    }

    #[tokio::test]
    async fn mirror_target_projection_without_finance_pool_fails_before_writes() {
        let evidence = lazy_evidence();
        let error = evidence
            .mirror_invoice(&mirror_facts("target", true))
            .await
            .unwrap_err();
        assert_eq!(error.code, "TEST_FINANCE_LEDGER_UNAVAILABLE");
    }

    #[tokio::test]
    async fn mirror_gate_skips_proof_when_projection_disabled_or_not_target() {
        let evidence = lazy_evidence();
        assert_eq!(
            evidence
                .mirror_invoice(&mirror_facts("target", false))
                .await
                .unwrap_err()
                .code,
            "BILLING_JOB_EVIDENCE_UNAVAILABLE"
        );
        assert_eq!(
            evidence
                .mirror_invoice(&mirror_facts("actual", true))
                .await
                .unwrap_err()
                .code,
            "BILLING_JOB_EVIDENCE_UNAVAILABLE"
        );
    }

    #[tokio::test]
    async fn evidence_finance_probe_fails_closed_on_unreachable_holding_pool() {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        let holding = HoldingId::new("h001").unwrap();
        let config =
            DatabaseConfig::from_url("postgres://user@localhost/erpx_billing_jobs_evidence_test")
                .unwrap();
        let pool = connect_pool_lazy(&config, PoolLimits::default()).unwrap();
        let evidence = PgBillingJobEvidence::with_finance(pool.clone(), holding, pool);
        assert!(!evidence.finance_ready().await.unwrap());
    }

    #[tokio::test]
    #[ignore = "requires isolated ERPX_BILLING_JOBS_TEST_DATABASE_URL"]
    async fn mirror_finance_gate_rolls_back_void_mirror() {
        let url = std::env::var("ERPX_BILLING_JOBS_TEST_DATABASE_URL")
            .ok()
            .filter(|url| !url.is_empty())
            .expect("ERPX_BILLING_JOBS_TEST_DATABASE_URL must be set for explicit run");
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        let holding_id = "h001";
        let enrollment_id = "enroll-mirror-gate";
        let period_id = "period-mirror-gate";
        let invoice_id = "inv-mirror-gate";
        let cost_id = "cost-mirror-gate";
        let config = DatabaseConfig::from_url(&url).unwrap();
        let pool = connect_pool_lazy(&config, PoolLimits::default()).unwrap();
        let raw = pool.raw().clone();
        for (statement, key) in [
            ("DELETE FROM billing_costs WHERE id=$1", cost_id),
            ("DELETE FROM billing_invoices WHERE id=$1", invoice_id),
            ("DELETE FROM billing_periods WHERE id=$1", period_id),
            (
                "DELETE FROM billing_enrollments WHERE id=$1",
                enrollment_id,
            ),
            (
                "DELETE FROM billing_accounts WHERE holding_id=$1",
                holding_id,
            ),
            (
                "DELETE FROM holding_bindings WHERE holding_id=$1",
                holding_id,
            ),
        ] {
            sqlx::query(statement).bind(key).execute(&raw).await.unwrap();
        }
        sqlx::query(
            "INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding) \
             VALUES($1,'mirror-gate','Mirror Gate','mirror-gate-w','mirror-gate-r','mirror-gate-f')",
        )
        .bind(holding_id)
        .execute(&raw)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO billing_accounts(holding_id,created_at) VALUES($1,1)",
        )
        .bind(holding_id)
        .execute(&raw)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO billing_enrollments(id,holding_id,plan_id,started_at) \
             VALUES($1,$2,'standard',1)",
        )
        .bind(enrollment_id)
        .bind(holding_id)
        .execute(&raw)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO billing_periods(id,holding_id,enrollment_id,month,start_at,end_at,plan_id,plan_revision,support_satang,costs_complete) \
             VALUES($1,$2,$3,'2026-01',1,2,'standard',1,0,TRUE)",
        )
        .bind(period_id)
        .bind(holding_id)
        .bind(enrollment_id)
        .execute(&raw)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO billing_invoices(id,holding_id,period_id,kind,status,total_satang,lines_json,payment_mode,stripe_id,rating_model,created_at,approved_by,updated_at) \
             VALUES($1,$2,$3,'main','draft',0,'[]','manual','in_test_mirror_gate','target',1,'test',1)",
        )
        .bind(invoice_id)
        .bind(holding_id)
        .bind(period_id)
        .execute(&raw)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO billing_costs(id,holding_id,period_id,category,amount_satang,service_start,service_end,note,invoice_id,created_at) \
             VALUES($1,$2,$3,'hosting',100,1,2,'test',$4,1)",
        )
        .bind(cost_id)
        .bind(holding_id)
        .bind(period_id)
        .bind(invoice_id)
        .execute(&raw)
        .await
        .unwrap();
        let evidence =
            PgBillingJobEvidence::new(pool, HoldingId::new(holding_id).unwrap());
        let facts = MirrorInvoiceFacts {
            invoice_id: invoice_id.into(),
            stripe_id: "in_test_mirror_gate".into(),
            previous_status: "draft".into(),
            status: "void".into(),
            rating_model: "target".into(),
            hosted_invoice_url: None,
            invoice_pdf: None,
            due_at: None,
            payment_intent_status: None,
            now: TimestampMillis::new(2),
            projection_enabled: true,
        };
        let error = evidence.mirror_invoice(&facts).await.unwrap_err();
        assert_eq!(error.code, "TEST_FINANCE_LEDGER_UNAVAILABLE");
        let status: String = sqlx::query_scalar("SELECT status FROM billing_invoices WHERE id=$1")
            .bind(invoice_id)
            .fetch_one(&raw)
            .await
            .unwrap();
        assert_eq!(status, "draft");
        let retained: Option<String> =
            sqlx::query_scalar("SELECT invoice_id FROM billing_costs WHERE id=$1")
                .bind(cost_id)
                .fetch_one(&raw)
                .await
                .unwrap();
        assert_eq!(retained.as_deref(), Some(invoice_id));
        let complete: bool =
            sqlx::query_scalar("SELECT costs_complete FROM billing_periods WHERE id=$1")
                .bind(period_id)
                .fetch_one(&raw)
                .await
                .unwrap();
        assert!(complete);
        let mut lying = facts.clone();
        lying.rating_model = "actual".into();
        let error = evidence.mirror_invoice(&lying).await.unwrap_err();
        assert_eq!(error.code, "TEST_FINANCE_LEDGER_UNAVAILABLE");
        let status: String = sqlx::query_scalar("SELECT status FROM billing_invoices WHERE id=$1")
            .bind(invoice_id)
            .fetch_one(&raw)
            .await
            .unwrap();
        assert_eq!(status, "draft");
    }

    #[tokio::test]
    async fn evidence_fails_closed_without_downstream_or_matching_holding() {
        let evidence = lazy_evidence();
        assert!(!evidence.finance_ready().await.unwrap());
        assert_eq!(
            evidence.account_facts("h002").await.unwrap_err().code,
            "BILLING_JOB_FACTS_INVALID"
        );
        assert_eq!(
            evidence.retain_progress("job-1", "not-json").await.unwrap_err().code,
            "BILLING_JOB_PROGRESS_INVALID"
        );
        assert_eq!(
            evidence
                .retain_invoice_mode("inv-1", "weekly")
                .await
                .unwrap_err()
                .code,
            "BILLING_JOB_INVOICE_MODE_INVALID"
        );
        assert_eq!(
            evidence.setup_customer("h002").await.unwrap_err().code,
            "BILLING_JOB_FACTS_INVALID"
        );
    }

    #[tokio::test]
    #[ignore = "requires isolated ERPX_BILLING_JOBS_TEST_DATABASE_URL"]
    async fn unlock_failure_discards_locked_connection() {
        let url = std::env::var("ERPX_BILLING_JOBS_TEST_DATABASE_URL")
            .ok()
            .filter(|url| !url.is_empty())
            .expect("ERPX_BILLING_JOBS_TEST_DATABASE_URL must be set for explicit run");
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        let config = DatabaseConfig::from_url(&url).unwrap();
        let pool = connect_pool_lazy(
            &config,
            PoolLimits {
                max_connections: 2,
                acquire_timeout: std::time::Duration::from_secs(5),
            },
        )
        .unwrap();
        let key = "billing:unlock-regression";
        let mut repo = PgBillingJobRepository::new(pool.clone());
        assert!(repo.try_lock(key).await.unwrap());
        let pid: i32 = sqlx::query_scalar::<_, i32>("SELECT pg_backend_pid()")
            .fetch_one(&mut **repo.connection.as_mut().unwrap())
            .await
            .unwrap();
        let mut killer = pool.raw().acquire().await.unwrap();
        let killer_pid: i32 = sqlx::query_scalar::<_, i32>("SELECT pg_backend_pid()")
            .fetch_one(&mut *killer)
            .await
            .unwrap();
        assert_ne!(killer_pid, pid);
        let current_pid: i32 = sqlx::query_scalar::<_, i32>("SELECT pg_backend_pid()")
            .fetch_one(&mut **repo.connection.as_mut().unwrap())
            .await
            .unwrap();
        assert_eq!(current_pid, pid);
        let terminated: bool = sqlx::query_scalar::<_, bool>(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE pid=$1 AND datname=current_database() AND backend_type='client backend' AND pid<>pg_backend_pid()",
        )
        .bind(pid)
        .fetch_one(&mut *killer)
        .await
        .unwrap();
        assert!(terminated);
        drop(killer);
        for _ in 0..50 {
            let alive = sqlx::query_scalar::<_, i32>("SELECT 1")
                .fetch_one(&mut **repo.connection.as_mut().unwrap())
                .await;
            if alive.is_err() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        assert!(repo.unlock(key).await.is_err());
        assert!(repo.connection.is_none());
        assert!(repo.locked_key.is_none());
        assert!(repo.claimed.is_empty());
        assert!(repo.claimed_events.is_empty());
        let mut next = PgBillingJobRepository::new(pool);
        let mut locked = false;
        for _ in 0..50 {
            if next.try_lock(key).await.unwrap() {
                locked = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        assert!(locked);
        next.unlock(key).await.unwrap();
    }
}
