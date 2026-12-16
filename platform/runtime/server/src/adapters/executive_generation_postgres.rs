//! Executive report and job persistence on the caller's Holding transaction.

use crate::{
    domain::executive_generation::{
        CANCEL_SQL, ExecutiveGenerationCancel, ExecutiveGenerationCancelOutcome, invalid,
    },
    domain::feature_predicate::{
        FeaturePredicateConfig, native_generation_job, native_interruption_sql,
        native_lease_claim_sql, scheduled_predicate,
    },
    public::{
        executive_generation::ExecutiveGenerationInput,
        postgres::{PersistenceError, PgTransactionError},
    },
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, RecordId};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgRow};
use std::{future::Future, pin::Pin};

type Error = PgTransactionError<BusinessError>;

pub struct ExecutiveGenerationReport {
    pub version: i64,
    pub definition: Value,
    pub filters: Value,
}

impl ExecutiveGenerationReport {
    pub fn generation_snapshot(
        &self,
        input: &ExecutiveGenerationInput,
    ) -> Result<String, BusinessError> {
        if let Some(id) = &input.selected_widget {
            let has_widget = self
                .definition
                .get("widgets")
                .and_then(Value::as_array)
                .is_some_and(|widgets| {
                    widgets
                        .iter()
                        .any(|widget| widget.get("id").and_then(Value::as_str) == Some(id))
                });
            if !has_widget {
                return Err(BusinessError::invalid(
                    "WIDGET_INVALID",
                    "Select a widget in this report.",
                ));
            }
        }
        Ok(json!({
            "question": input.question,
            "selectedWidget": input.selected_widget,
            "definition": self.definition,
            "filters": self.filters,
            "version": self.version,
        })
        .to_string())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueuedExecutiveGeneration {
    pub report_id: String,
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub scope_key: String,
    pub question: String,
    pub input_json: String,
    pub actor_json: String,
    pub provider_json: String,
}

/// One row of the generation-history read, in the retained `Generation`
/// shape's storage form (proposal still serialized for the caller to parse).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveGenerationHistoryJob {
    pub id: String,
    pub question: String,
    pub state: String,
    pub proposal_json: Option<String>,
    pub error: Option<String>,
    pub created_at: i64,
}

fn read_job(row: &PgRow) -> Result<QueuedExecutiveGeneration, Error> {
    Ok(QueuedExecutiveGeneration {
        report_id: row.try_get("report_id")?,
        company_id: row.try_get("company_id")?,
        user_id: row.try_get("user_id")?,
        assignment_id: row.try_get("assignment_id")?,
        scope_key: row.try_get("scope_key")?,
        question: row.try_get("question")?,
        input_json: row.try_get("input_json")?,
        actor_json: row.try_get("actor_json")?,
        provider_json: row.try_get("provider_json")?,
    })
}

/// The worker's queue lookup. The token alone carries no permission.
#[derive(Clone)]
pub struct ExecutiveGenerationLease {
    pub job_id: RecordId,
    pub company_id: CompanyId,
    pub token: RecordId,
}

type Transaction = (String, i32, String, String);

pub struct CurrentExecutiveGenerationSource {
    request: ExecutiveGenerationLease,
    transaction: Transaction,
    job: QueuedExecutiveGeneration,
    lease_until: i64,
    attempts: i64,
    was_settled: bool,
    expected: Option<ExecutiveGenerationTerminal>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExecutiveGenerationTerminal {
    Ready { proposal_json: String },
    Failed { message: &'static str },
}

impl ExecutiveGenerationTerminal {
    fn columns(&self) -> (&'static str, Option<&str>, Option<&str>) {
        match self {
            Self::Ready { proposal_json } => ("ready", Some(proposal_json), None),
            Self::Failed { message } => ("failed", None, Some(message)),
        }
    }
}

fn source_changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "EXECUTIVE_GENERATION_LEASE_CHANGED",
        "The Executive generation job or its worker lease changed.",
    )
    .into()
}

async fn transaction(c: &mut PgConnection) -> Result<Transaction, Error> {
    if !c.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *c)
            .await?
            != "serializable"
    {
        return Err(PersistenceError::new("EXECUTIVE_GENERATION_SERIALIZABLE_REQUIRED").into());
    }
    Ok(sqlx::query_as(
        "SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text",
    ).fetch_one(c).await?)
}

impl CurrentExecutiveGenerationSource {
    pub fn job(&self) -> &QueuedExecutiveGeneration {
        &self.job
    }

    pub fn lease_version(&self) -> (i64, i64) {
        (self.lease_until, self.attempts)
    }

    pub async fn require_current(&self, c: &mut PgConnection, now: i64) -> Result<(), Error> {
        self.inspect(c, now).await.map(|_| ())
    }

    pub fn was_settled(&self) -> bool {
        self.was_settled
    }

    async fn inspect(&self, c: &mut PgConnection, now: i64) -> Result<bool, Error> {
        if transaction(c).await? != self.transaction {
            return Err(source_changed());
        }
        let (job, lease_until, attempts, settled) =
            current_job(c, &self.request, self.expected.as_ref(), now).await?;
        if job != self.job
            || lease_until != self.lease_until
            || attempts != self.attempts
            || self.was_settled && !settled
        {
            return Err(source_changed());
        }
        Ok(settled)
    }

    pub async fn require_settled(&self, c: &mut PgConnection, now: i64) -> Result<(), Error> {
        if self.inspect(c, now).await? {
            return Ok(());
        }
        Err(source_changed())
    }

    pub async fn settle(&self, c: &mut PgConnection, now: i64) -> Result<(), Error> {
        let expected = self.expected.as_ref().ok_or_else(source_changed)?;
        if self.inspect(c, now).await? {
            return Err(source_changed());
        }
        let (state, proposal, failure) = expected.columns();
        let updated = sqlx::query(
            "UPDATE executive_generation_jobs SET state=$1,proposal_json=$2,error=$3,updated_at=$4 \
             WHERE id=$5 AND company_id=$6 AND lease_token=$7 AND state='running' AND lease_until>$4",
        ).bind(state).bind(proposal).bind(failure).bind(now).bind(self.request.job_id.as_str())
            .bind(self.request.company_id.as_str()).bind(self.request.token.as_str()).execute(c).await?;
        if updated.rows_affected() != 1 {
            return Err(source_changed());
        }
        Ok(())
    }
}

pub async fn load_current_executive_generation_source(
    c: &mut PgConnection,
    request: ExecutiveGenerationLease,
    now: i64,
) -> Result<CurrentExecutiveGenerationSource, Error> {
    load_generation_source(c, request, None, now).await
}

pub async fn load_executive_generation_settlement(
    c: &mut PgConnection,
    request: ExecutiveGenerationLease,
    expected: ExecutiveGenerationTerminal,
    now: i64,
) -> Result<CurrentExecutiveGenerationSource, Error> {
    load_generation_source(c, request, Some(expected), now).await
}

async fn load_generation_source(
    c: &mut PgConnection,
    request: ExecutiveGenerationLease,
    expected: Option<ExecutiveGenerationTerminal>,
    now: i64,
) -> Result<CurrentExecutiveGenerationSource, Error> {
    let transaction = transaction(c).await?;
    // Report ownership changes can cancel outstanding jobs. Retain the report
    // before the queue row, matching the existing owner edit/transfer order.
    let report: Option<String> = sqlx::query_scalar(
        "SELECT r.id FROM executive_reports r JOIN executive_generation_jobs j \
         ON j.report_id=r.id AND j.company_id=r.company_id \
         WHERE j.id=$1 AND j.company_id=$2 AND j.lease_token=$3 FOR SHARE OF r",
    )
    .bind(request.job_id.as_str())
    .bind(request.company_id.as_str())
    .bind(request.token.as_str())
    .fetch_optional(&mut *c)
    .await?;
    let (job, lease_until, attempts, was_settled) =
        current_job(c, &request, expected.as_ref(), now).await?;
    if report.as_ref() != Some(&job.report_id) {
        return Err(source_changed());
    }
    Ok(CurrentExecutiveGenerationSource {
        request,
        transaction,
        job,
        lease_until,
        attempts,
        was_settled,
        expected,
    })
}

async fn current_job(
    c: &mut PgConnection,
    request: &ExecutiveGenerationLease,
    expected: Option<&ExecutiveGenerationTerminal>,
    now: i64,
) -> Result<(QueuedExecutiveGeneration, i64, i64, bool), Error> {
    let owned = native_generation_job("actor_json");
    let row = sqlx::query(AssertSqlSafe(format!(
        "SELECT report_id,company_id,user_id,assignment_id,scope_key,question,input_json, \
         actor_json,provider_json,lease_until,attempts,state,proposal_json,error FROM executive_generation_jobs \
         WHERE id=$1 AND company_id=$2 AND lease_token=$3 AND {owned} FOR SHARE",
    )))
    .bind(request.job_id.as_str())
    .bind(request.company_id.as_str())
    .bind(request.token.as_str())
    .fetch_optional(c)
    .await?
    .ok_or_else(source_changed)?;
    let state: &str = row.try_get("state")?;
    let proposal: Option<&str> = row.try_get("proposal_json")?;
    let failure: Option<&str> = row.try_get("error")?;
    let deadline = row
        .try_get::<Option<i64>, _>("lease_until")?
        .ok_or_else(source_changed)?;
    let terminal =
        if state == "running" && deadline > now && proposal.is_none() && failure.is_none() {
            false
        } else if let Some(expected) = expected {
            if (state, proposal, failure) != expected.columns() {
                return Err(source_changed());
            }
            true
        } else {
            return Err(source_changed());
        };
    Ok((
        read_job(&row)?,
        deadline,
        row.try_get("attempts")?,
        terminal,
    ))
}

pub struct PgExecutiveGeneration<'c>(&'c mut PgConnection);

impl<'c> PgExecutiveGeneration<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self(connection)
    }

    pub async fn require_worker_features(
        &mut self,
        policy: &FeaturePredicateConfig,
        company: &CompanyId,
    ) -> Result<(), Error> {
        if !policy.production {
            return Ok(());
        }
        let operations = scheduled_predicate(policy, "$1::text", "operations")?;
        let agent = scheduled_predicate(policy, "$1::text", "agent")?;
        let enabled: bool = sqlx::query_scalar(AssertSqlSafe(format!(
            "SELECT ({operations}) AND ({agent}) FROM (SELECT $1::text) company",
        )))
        .bind(company.as_str())
        .fetch_one(&mut *self.0)
        .await?;
        if !enabled {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "EXECUTIVE_GENERATION_UNAVAILABLE",
                "Report generation is unavailable in this Company.",
            )
            .into());
        }
        Ok(())
    }

    /// An active editor share uses its immutable definition and date filters,
    /// while the report's current version anchors the queued generation.
    pub async fn report(
        &mut self,
        company: &str,
        user: &str,
        report: &str,
        now: i64,
        active_engagement: bool,
    ) -> Result<ExecutiveGenerationReport, Error> {
        let missing = || {
            BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "This report is unavailable.",
            )
        };
        let row = sqlx::query(
            "SELECT owner_id,version,definition_json,filters_json FROM executive_reports \
             WHERE company_id=$1 AND id=$2 FOR SHARE",
        )
        .bind(company)
        .bind(report)
        .fetch_optional(&mut *self.0)
        .await?
        .ok_or_else(missing)?;
        let version = row.try_get("version")?;
        let contents = if row.try_get::<String, _>("owner_id")? == user {
            row
        } else {
            if !active_engagement {
                return Err(missing().into());
            }
            let share = sqlx::query(
                "SELECT role,definition_json,filters_json FROM executive_report_shares \
                 WHERE report_id=$1 AND company_id=$2 AND recipient_id=$3 AND revoked_at IS NULL \
                 AND (expires_at IS NULL OR expires_at>$4) FOR SHARE",
            )
            .bind(report)
            .bind(company)
            .bind(user)
            .bind(now)
            .fetch_optional(&mut *self.0)
            .await?
            .ok_or_else(missing)?;
            if share.try_get::<String, _>("role")? != "editor" {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "REPORT_READ_ONLY",
                    "Only report editors can generate widgets.",
                )
                .into());
            }
            share
        };
        let parse = |field| -> Result<Value, Error> {
            serde_json::from_str(contents.try_get(field)?).map_err(|_| {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "EXECUTIVE_UNAVAILABLE",
                    "The saved report is unavailable.",
                )
                .into()
            })
        };
        Ok(ExecutiveGenerationReport {
            version,
            definition: parse("definition_json")?,
            filters: parse("filters_json")?,
        })
    }

    pub async fn job(&mut self, id: &str) -> Result<Option<QueuedExecutiveGeneration>, Error> {
        let row = sqlx::query(
            "SELECT report_id,company_id,user_id,assignment_id,scope_key,question,input_json, \
             actor_json,provider_json FROM executive_generation_jobs WHERE id=$1 FOR SHARE",
        )
        .bind(id)
        .fetch_optional(&mut *self.0)
        .await?;
        row.as_ref().map(read_job).transpose()
    }

    /// The retained history read (`source2` in
    /// `adapters/executive/generation.ts`): this actor's newest 30 jobs for
    /// one report, bound by user, assignment and scope key. The caller
    /// reverses the result, mirroring the TypeScript `.results.reverse()`.
    pub async fn history(
        &mut self,
        report_id: &str,
        user_id: &str,
        assignment_id: &str,
        scope_key: &str,
    ) -> Result<Vec<ExecutiveGenerationHistoryJob>, Error> {
        let rows = sqlx::query(
            "SELECT id,question,state,proposal_json,error,created_at \
             FROM executive_generation_jobs \
             WHERE report_id=$1 AND user_id=$2 AND assignment_id=$3 AND scope_key=$4 \
             ORDER BY created_at DESC LIMIT 30",
        )
        .bind(report_id)
        .bind(user_id)
        .bind(assignment_id)
        .bind(scope_key)
        .fetch_all(&mut *self.0)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(ExecutiveGenerationHistoryJob {
                    id: row.try_get("id")?,
                    question: row.try_get("question")?,
                    state: row.try_get("state")?,
                    proposal_json: row.try_get("proposal_json")?,
                    error: row.try_get("error")?,
                    created_at: row.try_get("created_at")?,
                })
            })
            .collect()
    }

    /// Claim and recover only jobs from the native producer in this Company.
    pub async fn claim_native(
        &mut self,
        policy: &FeaturePredicateConfig,
        company_id: CompanyId,
        token: RecordId,
        now: i64,
    ) -> Result<Option<ExecutiveGenerationLease>, Error> {
        if !self.0.is_in_transaction() {
            return Err(PersistenceError::new("EXECUTIVE_GENERATION_TRANSACTION_REQUIRED").into());
        }
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(format!(
                "executive-generation-claim:{}:{}",
                company_id.as_str(),
                token.as_str()
            ))
            .execute(&mut *self.0)
            .await?;
        sqlx::query(AssertSqlSafe(native_interruption_sql(policy)?))
            .bind(now)
            .bind(now)
            .bind(company_id.as_str())
            .execute(&mut *self.0)
            .await?;
        let owned = native_generation_job("actor_json");
        let existing: Vec<(String, bool)> = sqlx::query_as(AssertSqlSafe(format!(
            "SELECT id,COALESCE(state='running' AND lease_until>$3,false) \
             FROM executive_generation_jobs WHERE company_id=$1 AND lease_token=$2 AND {owned} \
             LIMIT 2 FOR SHARE",
        )))
        .bind(company_id.as_str())
        .bind(token.as_str())
        .bind(now)
        .fetch_all(&mut *self.0)
        .await?;
        let job_id: Option<String> = match existing.as_slice() {
            [(id, true)] => Some(id.clone()),
            [(_, false)] => None,
            [] => {
                sqlx::query_scalar(AssertSqlSafe(native_lease_claim_sql(policy)?))
                    .bind(token.as_str())
                    .bind(now.saturating_add(120_000))
                    .bind(now)
                    .bind(company_id.as_str())
                    .fetch_optional(&mut *self.0)
                    .await?
            }
            _ => return Err(source_changed()),
        };
        let Some(job_id) = job_id else {
            return Ok(None);
        };
        Ok(Some(ExecutiveGenerationLease {
            job_id: RecordId::new(job_id)?,
            company_id,
            token,
        }))
    }

    /// Call with the same shared AI budget lock as all request producers.
    pub async fn require_available(&mut self, company: &str, now: i64) -> Result<(), Error> {
        let (recent, active) = sqlx::query_as::<_, (i64, i64)>(
            "SELECT count(*) FILTER(WHERE created_at>$2), \
             count(*) FILTER(WHERE state IN ('queued','running')) \
             FROM executive_generation_jobs WHERE company_id=$1",
        )
        .bind(company)
        .bind(now - 60_000)
        .fetch_one(&mut *self.0)
        .await?;
        if recent >= 10 || active >= 3 {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "EXECUTIVE_GENERATION_LIMIT",
                "Wait for the current report generation requests before retrying.",
            )
            .into());
        }
        Ok(())
    }

    pub async fn enqueue(
        &mut self,
        id: &str,
        job: &QueuedExecutiveGeneration,
        now: i64,
    ) -> Result<(), Error> {
        if !self.0.is_in_transaction() {
            return Err(PersistenceError::new("EXECUTIVE_GENERATION_TRANSACTION_REQUIRED").into());
        }
        let written = sqlx::query(
            "INSERT INTO executive_generation_jobs(id,report_id,company_id,user_id,assignment_id, \
             scope_key,question,input_json,actor_json,provider_json,state,created_at,updated_at) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,'queued',$11,$11) ON CONFLICT(id) DO NOTHING",
        )
        .bind(id)
        .bind(&job.report_id)
        .bind(&job.company_id)
        .bind(&job.user_id)
        .bind(&job.assignment_id)
        .bind(&job.scope_key)
        .bind(&job.question)
        .bind(&job.input_json)
        .bind(&job.actor_json)
        .bind(&job.provider_json)
        .bind(now)
        .execute(&mut *self.0)
        .await?
        .rows_affected();
        if written != 1 {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "IDEMPOTENCY_CONFLICT",
                "This request key belongs to another generation.",
            )
            .into());
        }
        Ok(())
    }

    /// Cancel one owned active job: the retained command's single effect
    /// (`runtime_stmt_13`), additionally bound to the actor's company.
    /// Zero affected rows is the retained success-no-op (`NotActive`):
    /// terminal, foreign or missing jobs are left untouched and the
    /// caller's receipt still commits. Runs on the caller's transaction.
    pub async fn cancel(
        &mut self,
        request: &ExecutiveGenerationCancel,
        now: i64,
    ) -> Result<ExecutiveGenerationCancelOutcome, Error> {
        request.validate()?;
        if now < 0 {
            return Err(invalid().into());
        }
        if !self.0.is_in_transaction() {
            return Err(PersistenceError::new("EXECUTIVE_GENERATION_TRANSACTION_REQUIRED").into());
        }
        let rows = sqlx::query(CANCEL_SQL)
            .bind(now)
            .bind(&request.job_id)
            .bind(&request.report_id)
            .bind(&request.company_id)
            .bind(&request.user_id)
            .bind(&request.assignment_id)
            .execute(&mut *self.0)
            .await?
            .rows_affected();
        Ok(ExecutiveGenerationCancelOutcome::from_rows(rows))
    }
}

/// Free-function form for command effects that already hold the connection.
pub async fn cancel_executive_generation(
    connection: &mut PgConnection,
    request: &ExecutiveGenerationCancel,
    now: i64,
) -> Result<ExecutiveGenerationCancelOutcome, Error> {
    PgExecutiveGeneration::new(connection)
        .cancel(request, now)
        .await
}

/// The retained TypeScript drain's injected prepare step
/// (`application/executive/generation.ts` `drainExecutiveGeneration`):
/// revalidate report/provider authority, read the authorized metric context
/// through the caller's callback, run the provider, and validate the
/// proposal. Composition implements this port; the owner drain only owns
/// claim, lease and settlement.
///
/// The port runs on the caller's connection inside the caller's transaction:
/// it must not open a second transaction, commit, or settle the job itself.
/// It returns the terminal the drain then settles under the lease guard, or
/// a business error whose message the drain records verbatim (the retained
/// `BusinessRuleError` pass-through). Non-business provider failures must be
/// mapped by the port to the retained generic failure message before they
/// reach this port, exactly as composition maps
/// `InvalidProposal`/`ProviderUnavailable`.
pub trait ExecutiveGenerationDrainPort: Send + Sync {
    fn prepare<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        lease: &'a ExecutiveGenerationLease,
        job: &'a QueuedExecutiveGeneration,
    ) -> ExecutiveGenerationPrepareFuture<'a>;
}

pub type ExecutiveGenerationPrepareFuture<'a> =
    Pin<Box<dyn Future<Output = Result<ExecutiveGenerationTerminal, BusinessError>> + Send + 'a>>;

/// Outcome of one bounded drain of a single Company's native queue. Mirrors
/// the retained boolean: `Empty` is `false`; every claimed job is `true`
/// (`worked`), whether it settled ready, settled failed, or lost its lease.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExecutiveGenerationDrainOutcome {
    /// The interruption sweep ran, but no due native job was claimed for this
    /// Company (empty queue, another worker's live lease, or only legacy /
    /// foreign-company rows).
    Empty,
    Ready {
        job_id: RecordId,
    },
    Failed {
        job_id: RecordId,
        message: &'static str,
    },
    /// A job was claimed but its lease, report ownership or job row changed
    /// before settlement, so nothing was settled. The claim and sweep commit;
    /// the job stays `running` under whatever lease remains until expiry,
    /// then the next drain's sweep fails it as interrupted.
    LeaseLost {
        job_id: RecordId,
    },
}

impl ExecutiveGenerationDrainOutcome {
    pub fn worked(&self) -> bool {
        !matches!(self, Self::Empty)
    }

    pub fn job_id(&self) -> Option<&RecordId> {
        match self {
            Self::Empty => None,
            Self::Ready { job_id } | Self::Failed { job_id, .. } | Self::LeaseLost { job_id } => {
                Some(job_id)
            }
        }
    }
}

fn failure_terminal(error: &BusinessError) -> ExecutiveGenerationTerminal {
    ExecutiveGenerationTerminal::Failed {
        message: error.message,
    }
}

fn is_lease_changed(error: &Error) -> bool {
    matches!(error, Error::Business(error) if error.code == "EXECUTIVE_GENERATION_LEASE_CHANGED")
}

/// Drain one due native Executive generation job for one Company on the
/// caller's connection, inside the caller's transaction. `token` is the
/// caller's fresh lease identity for this pass (the retained worker's
/// `identifiers.next()`): settled rows retain their token, so reusing a
/// settled pass's token claims nothing further.
///
/// The transaction must be serializable (`PgUnitOfWork`): the claim runs
/// `claim_native`, which first sweeps this Company's expired native
/// `running` jobs to `failed` with the retained interruption message, then
/// claims the oldest `queued` native job under `token` with a 120s lease
/// (`FOR UPDATE SKIP LOCKED`). No due job returns `Empty` after the sweep.
///
/// On a claim, the current source is reloaded (report `FOR SHARE` + leased
/// job), the injected port prepares a terminal on this connection, and the
/// settlement source settles exactly that terminal under
/// `id + company + lease_token + state='running' + lease_until > now`.
/// A port business error settles `failed` with the error's message
/// verbatim. A lease/report change before settlement returns `LeaseLost`
/// instead of an error, matching the retained drain returning `true` when
/// its failure update matched no row; persistence errors abort the caller's
/// transaction.
pub async fn drain_executive_generation<P: ExecutiveGenerationDrainPort>(
    connection: &mut PgConnection,
    policy: &FeaturePredicateConfig,
    company_id: CompanyId,
    token: RecordId,
    now: i64,
    port: &P,
) -> Result<ExecutiveGenerationDrainOutcome, Error> {
    if now < 0 {
        return Err(BusinessError::invalid(
            "EXECUTIVE_GENERATION_DRAIN_INVALID",
            "Provide a valid Executive generation drain clock.",
        )
        .into());
    }
    let lease = match PgExecutiveGeneration::new(&mut *connection)
        .claim_native(policy, company_id, token, now)
        .await?
    {
        Some(lease) => lease,
        None => return Ok(ExecutiveGenerationDrainOutcome::Empty),
    };
    let job_id = lease.job_id.clone();
    let source =
        match load_current_executive_generation_source(connection, lease.clone(), now).await {
            Ok(source) => source,
            Err(error) if is_lease_changed(&error) => {
                return Ok(ExecutiveGenerationDrainOutcome::LeaseLost { job_id });
            }
            Err(error) => return Err(error),
        };
    let terminal = match port.prepare(connection, &lease, source.job()).await {
        Ok(terminal) => terminal,
        Err(error) => failure_terminal(&error),
    };
    drop(source);
    let settlement = match load_executive_generation_settlement(
        connection,
        lease,
        terminal.clone(),
        now,
    )
    .await
    {
        Ok(settlement) => settlement,
        Err(error) if is_lease_changed(&error) => {
            return Ok(ExecutiveGenerationDrainOutcome::LeaseLost { job_id });
        }
        Err(error) => return Err(error),
    };
    match settlement.settle(connection, now).await {
        Ok(()) => Ok(match terminal {
            ExecutiveGenerationTerminal::Ready { .. } => {
                ExecutiveGenerationDrainOutcome::Ready { job_id }
            }
            ExecutiveGenerationTerminal::Failed { message } => {
                ExecutiveGenerationDrainOutcome::Failed { job_id, message }
            }
        }),
        Err(error) if is_lease_changed(&error) => {
            Ok(ExecutiveGenerationDrainOutcome::LeaseLost { job_id })
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod drain_tests {
    use super::*;

    #[test]
    fn outcome_worked_and_job_id_mirror_the_retained_boolean() {
        let job = RecordId::new("job-1").unwrap();
        for outcome in [
            ExecutiveGenerationDrainOutcome::Ready {
                job_id: job.clone(),
            },
            ExecutiveGenerationDrainOutcome::Failed {
                job_id: job.clone(),
                message: "failed",
            },
            ExecutiveGenerationDrainOutcome::LeaseLost {
                job_id: job.clone(),
            },
        ] {
            assert!(outcome.worked(), "{outcome:?}");
            assert_eq!(outcome.job_id(), Some(&job));
        }
        assert!(!ExecutiveGenerationDrainOutcome::Empty.worked());
        assert_eq!(ExecutiveGenerationDrainOutcome::Empty.job_id(), None);
    }

    #[test]
    fn port_business_error_message_is_recorded_verbatim() {
        let error = BusinessError::new(
            FailureKind::Conflict,
            "REPORT_CHANGED",
            "The report changed. Retry with its current design.",
        );
        assert_eq!(
            failure_terminal(&error),
            ExecutiveGenerationTerminal::Failed {
                message: "The report changed. Retry with its current design.",
            }
        );
    }

    #[test]
    fn only_the_lease_changed_business_error_is_a_lost_lease() {
        let lost: Error = source_changed();
        assert!(is_lease_changed(&lost));
        let other: Error = BusinessError::invalid("AI_METRIC_INVALID", "metric").into();
        assert!(!is_lease_changed(&other));
        let persistence: Error =
            PersistenceError::new("EXECUTIVE_GENERATION_SERIALIZABLE_REQUIRED").into();
        assert!(!is_lease_changed(&persistence));
    }
}
