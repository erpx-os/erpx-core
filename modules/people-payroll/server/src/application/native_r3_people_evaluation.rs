//! Application service for the native People evaluation route.
//!
//! Ports of `application/people-evaluation.ts` and
//! `application/people-evaluation-ai.ts` on top of three ports:
//! `EvaluationRepository` (People-owned reads, sqlx in `adapters`),
//! `EvaluationCommandPort` (idempotent replay/commit ledger) and
//! `EvaluationExternalPorts` (cross-owner facts: role-period history,
//! evidence sources, attachment files/link, identity same-person probe,
//! finance money snapshots, workflow approve effect, AI provider snapshot).
//! The TS purchase-cast wrappers (`withPerformancePurchased*`), job-authority
//! capture and AI generation/drain stay composition-side; the route-facing
//! queue/status logic is implemented here over the provider port.

use crate::domain::native_r3_people_evaluation::{
    add_days, compensation_metrics, default_policy, empty_assessment, err, evaluation_metrics,
    monthly_fte_pay, transition_next, utc_year, valid_assessment_content, valid_basis, valid_date,
    valid_definition, valid_id, valid_reason, validation, EvaluationActor, EvaluationCommandKind,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{future::Future, pin::Pin, sync::Arc};

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

type RolePair = (Option<String>, Option<String>);
type DetailedEntry = (String, RolePair, RolePair);

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

pub fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// One staged unit of a command commit, mirroring the TS effect lists.
/// Named kinds map to the retained Rust SQL in `adapters`
/// (`native_command_sql` statements, `native_guard_sql` conditions,
/// `native_lock_sql` locks); `Raw` carries owner-port statements.
#[derive(Clone, Debug)]
pub enum Effect {
    Lock {
        kind: LockKind,
        binds: Vec<Value>,
    },
    Guard {
        kind: GuardKind,
        binds: Vec<Value>,
        code: &'static str,
    },
    Statement {
        kind: StatementKind,
        binds: Vec<Value>,
    },
    Raw {
        sql: &'static str,
        binds: Vec<Value>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LockKind {
    Advisory,
    Engagement,
    Definition,
    Assessment,
    CompensationEngagement,
    CompensationDraft,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GuardKind {
    UniqueCycle,
    PeriodOverlap,
    PeriodOverlapUpdate,
    BasisVersion,
    BasisEffective,
    PolicyConfirmed,
    PreviousWage,
    ProposedSnapshot,
    NoPublishedPayroll,
    NoOtherWage,
    EngagementVersion,
    EngagementCompanyVersion,
    ActiveEngagement,
    DefOpen,
    AssessmentVersionStatus,
    DefKindVersion,
    DraftNotDraft,
    AssessmentConfirmed,
    CompensationApproved,
    DraftVersion,
    CompensationDraft,
    CompensationUnapproved,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StatementKind {
    UpdateDefinition,
    InsertDefinition,
    InsertMarketBenchmark,
    InsertAssessment,
    UpdateAssessmentContent,
    UpdateAssessmentTransition,
    InsertEvidence,
    TouchAssessmentEvidence,
    InsertPayBasis,
    InsertCompensationRevision,
    InsertCompensationDraft,
    ClosePreviousWage,
    ApproveWage,
    ApproveDraft,
    SupersedeWage,
    CancelDraft,
    InsertAiJob,
}

/// People-owned evaluation reads (retained `rd_evaluation_*` plans).
pub trait EvaluationRepository: Send + Sync {
    fn employees<'a>(
        &'a self,
        company_id: &'a str,
        user_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        role: &'a str,
    ) -> Fut<'a, Vec<Value>>;
    fn definition<'a>(
        &'a self,
        id: &'a str,
        kind: &'a str,
        company_id: &'a str,
        version: Option<i64>,
    ) -> Fut<'a, Option<Value>>;
    fn assessment<'a>(
        &'a self,
        assessment_id: &'a str,
        company_id: &'a str,
    ) -> Fut<'a, Option<Value>>;
    fn timezone<'a>(&'a self, engagement_id: &'a str) -> Fut<'a, Option<String>>;
    fn today<'a>(&'a self, engagement_id: &'a str) -> Fut<'a, String>;
    fn definitions<'a>(&'a self, company_id: &'a str) -> Fut<'a, Vec<Value>>;
    fn assessments<'a>(
        &'a self,
        company_id: &'a str,
        cycle_id: &'a str,
        date: &'a str,
    ) -> Fut<'a, Vec<Value>>;
    fn workspace_wages<'a>(
        &'a self,
        engagement_id: &'a str,
        date: &'a str,
        date2: &'a str,
    ) -> Fut<'a, Vec<Value>>;
    fn pay_basis<'a>(
        &'a self,
        engagement_id: &'a str,
        company_id: &'a str,
        date: &'a str,
    ) -> Fut<'a, Option<Value>>;
    fn positions<'a>(&'a self, company_id: &'a str) -> Fut<'a, Vec<Value>>;
    fn levels<'a>(&'a self, company_id: &'a str) -> Fut<'a, Vec<Value>>;
    fn market_levels<'a>(&'a self, company_id: &'a str) -> Fut<'a, Vec<Value>>;
    fn position_by_level<'a>(
        &'a self,
        position_id: &'a str,
        company_id: &'a str,
        level_id: &'a str,
    ) -> Fut<'a, bool>;
    fn level_active<'a>(&'a self, level_id: &'a str, company_id: &'a str) -> Fut<'a, bool>;
    fn evidence_projection<'a>(
        &'a self,
        assessment_id: &'a str,
        company_id: &'a str,
    ) -> Fut<'a, Vec<Value>>;
    fn detail_evidence<'a>(
        &'a self,
        assessment_id: &'a str,
        company_id: &'a str,
    ) -> Fut<'a, Vec<Value>>;
    fn detail_history<'a>(
        &'a self,
        assessment_id: &'a str,
        company_id: &'a str,
    ) -> Fut<'a, Vec<Value>>;
    fn detail_wages<'a>(&'a self, engagement_id: &'a str) -> Fut<'a, Vec<Value>>;
    fn detail_drafts<'a>(
        &'a self,
        assessment_id: &'a str,
        company_id: &'a str,
    ) -> Fut<'a, Vec<Value>>;
    fn evidence_by_id<'a>(
        &'a self,
        evidence_id: &'a str,
        company_id: &'a str,
    ) -> Fut<'a, Option<Value>>;
    fn engagement_pay<'a>(
        &'a self,
        engagement_id: &'a str,
        company_id: &'a str,
    ) -> Fut<'a, Option<Value>>;
    fn last_run<'a>(&'a self, company_id: &'a str, pay_group_id: &'a str)
        -> Fut<'a, Option<Value>>;
    fn draft_wages<'a>(
        &'a self,
        engagement_id: &'a str,
        effective_from: &'a str,
        effective_from2: &'a str,
    ) -> Fut<'a, Vec<Value>>;
    fn comp_draft_join<'a>(
        &'a self,
        draft_id: &'a str,
        company_id: &'a str,
    ) -> Fut<'a, Option<Value>>;
    fn comp_draft_by_id<'a>(
        &'a self,
        draft_id: &'a str,
        company_id: &'a str,
    ) -> Fut<'a, Option<Value>>;
    fn ai_job<'a>(
        &'a self,
        id: &'a str,
        company_id: &'a str,
        user_id: &'a str,
    ) -> Fut<'a, Option<Value>>;
}

pub struct CommitRequest<'a> {
    pub actor: &'a EvaluationActor,
    pub key: &'a str,
    pub operation: &'a str,
    pub record_id: &'a str,
    pub version: i64,
    pub result: Value,
    pub request_hash: &'a str,
    pub effects: Vec<Effect>,
}

pub struct ApproveWorkflowRequest<'a> {
    pub evidence_id: &'a str,
    pub key: &'a str,
    pub draft_id: &'a str,
    pub operation: &'a str,
    pub user_id: &'a str,
    pub assignment_id: &'a str,
    pub expected_version: i64,
    pub input_json: &'a str,
    pub now: i64,
}

/// Idempotent command ledger (`command_receipts`), the Rust successor of
/// TS `replayCommand` + `nativePpCommit`.
pub trait EvaluationCommandPort: Send + Sync {
    fn replay<'a>(
        &'a self,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        request_hash: &'a str,
    ) -> Fut<'a, Option<Value>>;
    fn commit<'a>(&'a self, request: CommitRequest<'a>) -> Fut<'a, Value>;
}

/// Cross-owner facts with no People-owned SQL in the TS application.
/// Composition binds the owning services (organization/operations/files/
/// projects/learning/identity-access/finance/workflow/agent ports).
pub trait EvaluationExternalPorts: Send + Sync {
    fn role_period_history<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
    ) -> Fut<'a, Vec<Value>>;
    fn evidence_sources<'a>(
        &'a self,
        actor: &'a EvaluationActor,
        employee_user_id: Option<&'a str>,
        source_id: Option<&'a str>,
    ) -> Fut<'a, Vec<Value>>;
    fn detail_files<'a>(
        &'a self,
        company_id: &'a str,
        assessment_id: &'a str,
    ) -> Fut<'a, Vec<Value>>;
    fn evidence_link<'a>(
        &'a self,
        source_id: Option<&'a str>,
        assessment_id: &'a str,
        company_id: &'a str,
    ) -> Fut<'a, Option<Value>>;
    fn attachment_link_ok<'a>(
        &'a self,
        actor: &'a EvaluationActor,
        source_id: &'a str,
    ) -> Fut<'a, ()>;
    fn same_person<'a>(
        &'a self,
        user_id: &'a str,
        other_id: &'a str,
        company_id: &'a str,
    ) -> Fut<'a, bool>;
    fn money_snapshot<'a>(
        &'a self,
        company_id: &'a str,
        source_id: &'a str,
        amount_kind: &'a str,
        transaction_date: &'a str,
        currency: &'a str,
        amount_units: &'a str,
    ) -> Fut<'a, Effect>;
    fn approve_workflow_effect<'a>(
        &'a self,
        request: ApproveWorkflowRequest<'a>,
    ) -> Fut<'a, Effect>;
    fn ai_provider_snapshot<'a>(
        &'a self,
        company_id: &'a str,
        holding_slug: &'a str,
    ) -> Fut<'a, Value>;
    fn ai_snapshot_guard<'a>(&'a self, key: &'a str, snapshot: &'a Value) -> Fut<'a, Effect>;
}

pub struct EvaluationService {
    pub repo: Arc<dyn EvaluationRepository>,
    pub commands: Arc<dyn EvaluationCommandPort>,
    pub external: Arc<dyn EvaluationExternalPorts>,
}

impl EvaluationService {
    pub fn new(
        repo: Arc<dyn EvaluationRepository>,
        commands: Arc<dyn EvaluationCommandPort>,
        external: Arc<dyn EvaluationExternalPorts>,
    ) -> Self {
        Self {
            repo,
            commands,
            external,
        }
    }
}

// -------------------------------------------------------------- helpers

fn authorize(actor: &EvaluationActor, permission: &str) -> Result<(), BusinessError> {
    if actor.has(permission) {
        Ok(())
    } else {
        Err(err(
            FailureKind::Forbidden,
            "PERMISSION_DENIED",
            "You do not have permission for this evaluation action.",
        ))
    }
}

fn full_hr(actor: &EvaluationActor) -> Result<(), BusinessError> {
    authorize(actor, "organization.manage")?;
    if !actor.is_company_hr() {
        return Err(err(
            FailureKind::Forbidden,
            "COMPANY_EVALUATION_REQUIRED",
            "Company HR manages evaluation criteria and annual cycles.",
        ));
    }
    Ok(())
}

fn confirmed(data: &Value) -> Result<(), BusinessError> {
    if data["confirmed"].as_bool() == Some(true) {
        Ok(())
    } else {
        Err(err(
            FailureKind::InvalidInput,
            "CRITERIA_NOT_CONFIRMED",
            "HR must confirm the Company's criteria before use.",
        ))
    }
}

fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, BusinessError> {
    input.get(key).ok_or_else(validation)
}

fn f_id(input: &Value, key: &str) -> Result<String, BusinessError> {
    field(input, key)?
        .as_str()
        .filter(|s| valid_id(s))
        .map(ToOwned::to_owned)
        .ok_or_else(validation)
}

fn f_date(input: &Value, key: &str) -> Result<String, BusinessError> {
    field(input, key)?
        .as_str()
        .filter(|s| valid_date(s))
        .map(ToOwned::to_owned)
        .ok_or_else(validation)
}

fn f_reason(input: &Value) -> Result<String, BusinessError> {
    field(input, "reason")?
        .as_str()
        .filter(|s| valid_reason(s))
        .map(|s| s.trim().to_owned())
        .ok_or_else(validation)
}

fn exact_input(input: &Value, keys: &[&str]) -> Result<(), BusinessError> {
    let map = input.as_object().ok_or_else(validation)?;
    if map.len() == keys.len() && keys.iter().all(|k| map.contains_key(*k)) {
        Ok(())
    } else {
        Err(validation())
    }
}

fn parse_json(text: &str) -> Result<Value, BusinessError> {
    serde_json::from_str(text).map_err(|_| validation())
}

fn request_hash(
    actor: &EvaluationActor,
    operation: &str,
    record_id: &str,
    input: &Value,
) -> String {
    let authority = json!({
        "userId": actor.user_id,
        "assignmentId": actor.assignment_id,
        "role": actor.role,
        "companyId": actor.company_id,
        "branchId": actor.branch_id,
        "departmentId": actor.department_id,
        "operation": operation,
        "recordId": record_id,
        "input": input,
    });
    sha256_hex(&authority.to_string())
}

fn employee_view(row: &Value) -> Value {
    let text = |key: &str| row[key].as_str().map(ToOwned::to_owned);
    let opt_text = |key: &str| {
        row[key]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
    };
    json!({
        "id": text("id").unwrap_or_default(),
        "personId": text("person_id").unwrap_or_default(),
        "name": text("legal_name").unwrap_or_default(),
        "userId": opt_text("user_id"),
        "positionId": opt_text("position_id"),
        "levelId": opt_text("level_id"),
        "jobTitle": text("job_title").unwrap_or_default(),
        "branchId": opt_text("branch_id"),
        "departmentId": opt_text("department_id"),
        "department": opt_text("department"),
        "currency": text("currency").unwrap_or_default(),
        "startDate": text("start_date").unwrap_or_default(),
        "endDate": opt_text("end_date"),
        "version": row["version"].as_i64().unwrap_or(0),
    })
}

// ---------------------------------------------------------- read helpers

pub struct EvaluationQuery {
    pub year: i64,
    pub date: Option<String>,
    pub cycle_id: Option<String>,
    pub department_id: Option<String>,
    pub family: Option<String>,
    pub level_id: Option<String>,
    pub location: Option<String>,
    pub engagement_id: Option<String>,
}

impl EvaluationService {
    async fn authority(
        &self,
        actor: &EvaluationActor,
        permission: &str,
    ) -> Result<(), BusinessError> {
        // TS `evaluationAuthority` additionally captures job authority and
        // stages authority guards; the gateway-resolved actor here already
        // carries the granted permissions (composition pre-step).
        authorize(actor, permission)
    }

    pub async fn employees(&self, actor: &EvaluationActor) -> Result<Vec<Value>, BusinessError> {
        let rows = self
            .repo
            .employees(
                &actor.company_id,
                &actor.user_id,
                actor.branch_id.as_deref(),
                actor.department_id.as_deref(),
                &actor.role,
            )
            .await?;
        Ok(rows.iter().map(employee_view).collect())
    }

    pub async fn employee(
        &self,
        actor: &EvaluationActor,
        engagement_id: &str,
    ) -> Result<Value, BusinessError> {
        self.employees(actor)
            .await?
            .into_iter()
            .find(|e| e["id"] == engagement_id)
            .ok_or_else(|| {
                err(
                    FailureKind::NotFound,
                    "EVALUATION_EMPLOYEE_NOT_FOUND",
                    "Employee not found in your evaluation scope.",
                )
            })
    }

    /// TS `evaluationDefinition`: current row, or the pinned history version.
    pub async fn definition(
        &self,
        actor: &EvaluationActor,
        id: &str,
        kind: &str,
        version: Option<i64>,
    ) -> Result<Value, BusinessError> {
        let row = self
            .repo
            .definition(id, kind, &actor.company_id, version)
            .await?
            .ok_or_else(|| {
                err(
                    FailureKind::NotFound,
                    "EVALUATION_DEFINITION_NOT_FOUND",
                    "Evaluation criteria are unavailable in this Company.",
                )
            })?;
        let data = parse_json(row["payload_json"].as_str().unwrap_or_default())?;
        if !valid_definition(kind, &data) {
            return Err(validation());
        }
        Ok(json!({
            "id": row["id"].as_str().unwrap_or_default(),
            "kind": row["kind"].as_str().unwrap_or(kind),
            "version": row["version"].as_i64().unwrap_or(0),
            "data": data,
            "updatedAt": row["updated_at"].as_i64().unwrap_or(0),
        }))
    }

    async fn assessment_and_employee(
        &self,
        actor: &EvaluationActor,
        assessment_id: &str,
    ) -> Result<(Value, Value), BusinessError> {
        let row = self
            .repo
            .assessment(assessment_id, &actor.company_id)
            .await?
            .ok_or_else(|| {
                err(
                    FailureKind::NotFound,
                    "ASSESSMENT_NOT_FOUND",
                    "Assessment not found.",
                )
            })?;
        let employee = self
            .employee(actor, row["engagement_id"].as_str().unwrap_or_default())
            .await?;
        Ok((row, employee))
    }

    async fn frozen_policy(
        &self,
        actor: &EvaluationActor,
        cycle_id: &str,
    ) -> Result<(Value, Value, Value, Value), BusinessError> {
        let cycle = self.definition(actor, cycle_id, "cycle", None).await?;
        let data = cycle["data"].clone();
        let policy_ref = data["policy"].clone();
        let policy = self
            .definition(
                actor,
                policy_ref["id"].as_str().unwrap_or_default(),
                "policy",
                policy_ref["version"].as_i64(),
            )
            .await?;
        let policy_data = policy["data"].clone();
        Ok((cycle, data, policy, policy_data))
    }

    pub async fn today(&self, engagement_id: &str) -> Result<String, BusinessError> {
        self.repo.today(engagement_id).await
    }

    fn parse_query(&self, raw: &Value) -> Result<EvaluationQuery, BusinessError> {
        let map = raw.as_object().ok_or_else(validation)?;
        let allowed = [
            "year",
            "date",
            "cycleId",
            "departmentId",
            "family",
            "levelId",
            "location",
            "engagementId",
        ];
        if map.keys().any(|k| !allowed.contains(&k.as_str())) {
            return Err(validation());
        }
        let year = match map.get("year") {
            None => utc_year(now_ms()),
            Some(value) => value
                .as_str()
                .and_then(|s| s.parse::<i64>().ok())
                .or_else(|| value.as_i64())
                .filter(|y| (2020..=2200).contains(y))
                .ok_or_else(validation)?,
        };
        let opt_id = |key: &str| -> Result<Option<String>, BusinessError> {
            match map.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(value) => value
                    .as_str()
                    .filter(|s| valid_id(s))
                    .map(ToOwned::to_owned)
                    .map(Some)
                    .ok_or_else(validation),
            }
        };
        let opt_text = |key: &str| -> Result<Option<String>, BusinessError> {
            match map.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(value) => value
                    .as_str()
                    .filter(|s| s.len() <= 160)
                    .map(ToOwned::to_owned)
                    .map(Some)
                    .ok_or_else(validation),
            }
        };
        let date = match map.get("date") {
            None | Some(Value::Null) => None,
            Some(value) => Some(
                value
                    .as_str()
                    .filter(|s| valid_date(s))
                    .map(ToOwned::to_owned)
                    .ok_or_else(validation)?,
            ),
        };
        Ok(EvaluationQuery {
            year,
            date,
            cycle_id: opt_id("cycleId")?,
            department_id: opt_id("departmentId")?,
            family: opt_text("family")?,
            level_id: opt_id("levelId")?,
            location: opt_text("location")?,
            engagement_id: opt_id("engagementId")?,
        })
    }
}

// ------------------------------------------------------------- workspace

impl EvaluationService {
    pub async fn workspace(
        &self,
        actor: &EvaluationActor,
        raw: &Value,
    ) -> Result<Value, BusinessError> {
        let query = self.parse_query(raw)?;
        let date = query
            .date
            .clone()
            .unwrap_or_else(|| format!("{}-12-31", query.year));
        self.authority(actor, "people.read").await?;
        let can_compensation = actor.has("people.compensation.read");
        let definitions: Vec<Value> = self
            .repo
            .definitions(&actor.company_id)
            .await?
            .into_iter()
            .map(|row| {
                let data = parse_json(row["payload_json"].as_str().unwrap_or_default())
                    .unwrap_or(Value::Null);
                json!({
                    "id": row["id"].as_str().unwrap_or_default(),
                    "kind": row["kind"].as_str().unwrap_or_default(),
                    "version": row["version"].as_i64().unwrap_or(0),
                    "data": data,
                    "updatedAt": row["updated_at"].as_i64().unwrap_or(0),
                })
            })
            .collect();
        let cycles: Vec<&Value> = definitions
            .iter()
            .filter(|d| d["kind"] == "cycle" && d["data"]["year"].as_i64() == Some(query.year))
            .collect();
        let cycle = match &query.cycle_id {
            Some(id) => cycles.iter().find(|d| d["id"] == id.as_str()).copied(),
            None => cycles.first().copied(),
        };
        if query.cycle_id.is_some() && cycle.is_none() {
            return Err(err(
                FailureKind::NotFound,
                "CYCLE_NOT_FOUND",
                "Annual cycle not found for this year.",
            ));
        }
        let policy = match cycle {
            Some(cycle) => {
                self.frozen_policy(actor, cycle["id"].as_str().unwrap_or_default())
                    .await?
                    .3
            }
            None => default_policy(),
        };
        let year_start = format!("{}-01-01", query.year);
        let employees: Vec<Value> = self
            .employees(actor)
            .await?
            .into_iter()
            .filter(|e| {
                let start = e["startDate"].as_str().unwrap_or("");
                let end = e["endDate"].as_str();
                start <= date.as_str()
                    && end.is_none_or(|end| end >= year_start.as_str())
                    && query
                        .department_id
                        .as_ref()
                        .is_none_or(|d| e["departmentId"].as_str() == Some(d.as_str()))
                    && query
                        .level_id
                        .as_ref()
                        .is_none_or(|l| e["levelId"].as_str() == Some(l.as_str()))
                    && query
                        .engagement_id
                        .as_ref()
                        .is_none_or(|id| e["id"].as_str() == Some(id.as_str()))
            })
            .collect();
        let assessments = match cycle {
            Some(cycle) => {
                self.repo
                    .assessments(
                        &actor.company_id,
                        cycle["id"].as_str().unwrap_or_default(),
                        &date,
                    )
                    .await?
            }
            None => Vec::new(),
        };
        let mut rows: Vec<Value> = Vec::new();
        for employee in &employees {
            let segments: Vec<&Value> = assessments
                .iter()
                .filter(|a| a["engagement_id"] == employee["id"])
                .collect();
            let mut segment_slots: Vec<Option<&Value>> = segments.into_iter().map(Some).collect();
            if segment_slots.is_empty() {
                segment_slots.push(None);
            }
            for assessment in segment_slots {
                let definition = match assessment {
                    Some(a) => Some(
                        self.definition(
                            actor,
                            a["role_id"].as_str().unwrap_or_default(),
                            "role",
                            a["role_version"].as_i64(),
                        )
                        .await?,
                    ),
                    None => definitions
                        .iter()
                        .find(|d| {
                            d["kind"] == "role"
                                && d["data"]["positionId"] == employee["positionId"]
                                && d["data"]["confirmed"].as_bool() == Some(true)
                        })
                        .cloned(),
                };
                let role = definition.as_ref().map(|d| d["data"].clone());
                if query.family.is_some()
                    && role
                        .as_ref()
                        .is_none_or(|r| r["family"].as_str() != query.family.as_deref())
                {
                    continue;
                }
                if query.location.is_some()
                    && role.as_ref().is_none_or(|r| {
                        r["location"].as_str() != query.location.as_deref()
                    })
                {
                    continue;
                }
                let content = match assessment {
                    Some(a) => {
                        let parsed = parse_json(a["content_json"].as_str().unwrap_or_default())
                            .map_err(|_| validation())?;
                        if !valid_assessment_content(&parsed) {
                            return Err(validation());
                        }
                        parsed
                    }
                    None => empty_assessment(),
                };
                let target = match content["targetRole"].as_object() {
                    Some(_) => Some(
                        self.definition(
                            actor,
                            content["targetRole"]["id"].as_str().unwrap_or_default(),
                            "role",
                            content["targetRole"]["version"].as_i64(),
                        )
                        .await?
                        .pointer("/data")
                        .cloned()
                        .unwrap_or(Value::Null),
                    ),
                    None => None,
                };
                let mut row = json!({
                    "key": assessment.map_or(employee["id"].clone(), |a| a["id"].clone()),
                    "employee": employee,
                    "role": role.clone().unwrap_or(Value::Null),
                    "roleRef": definition.as_ref().map(|d| json!({"id": d["id"], "version": d["version"]})).unwrap_or(Value::Null),
                    "assessment": assessment.map(|a| json!({
                        "id": a["id"].as_str().unwrap_or_default(),
                        "version": a["version"].as_i64().unwrap_or(0),
                        "cycleId": a["cycle_id"].as_str().unwrap_or_default(),
                        "status": a["status"].as_str().unwrap_or_default(),
                        "periodStart": a["period_start"].as_str().unwrap_or_default(),
                        "periodEnd": a["period_end"].as_str().unwrap_or_default(),
                        "content": content,
                        "createdBy": a["created_by"].as_str().unwrap_or_default(),
                        "reviewedBy": a["reviewed_by"].clone(),
                        "confirmedBy": a["confirmed_by"].clone(),
                    })).unwrap_or(Value::Null),
                    "metrics": evaluation_metrics(role.as_ref(), target.as_ref(), &content, &policy),
                });
                if can_compensation {
                    let wages = self
                        .repo
                        .workspace_wages(employee["id"].as_str().unwrap_or_default(), &date, &date)
                        .await?;
                    let wage = if wages.len() == 1 {
                        wages[0].clone()
                    } else {
                        Value::Null
                    };
                    let basis_row = self
                        .repo
                        .pay_basis(
                            employee["id"].as_str().unwrap_or_default(),
                            &actor.company_id,
                            &date,
                        )
                        .await?;
                    let basis = match &basis_row {
                        Some(row) => {
                            let parsed =
                                parse_json(row["payload_json"].as_str().unwrap_or_default())?;
                            if !valid_basis(&parsed) {
                                return Err(validation());
                            }
                            parsed
                        }
                        None => Value::Null,
                    };
                    let bands: Vec<&Value> = definitions
                        .iter()
                        .filter(|d| {
                            d["kind"] == "band"
                                && Some(&d["data"]["family"]) == role.as_ref().map(|r| &r["family"])
                                && Some(&d["data"]["levelId"])
                                    == role.as_ref().map(|r| &r["levelId"])
                                && Some(&d["data"]["location"])
                                    == role.as_ref().map(|r| &r["location"])
                                && d["data"]["currency"] == employee["currency"]
                                && d["data"]["confirmed"].as_bool() == Some(true)
                                && d["data"]["effectiveFrom"].as_str().unwrap_or("")
                                    <= date.as_str()
                                && d["data"]["effectiveTo"].as_str().unwrap_or("") >= date.as_str()
                        })
                        .collect();
                    let band = if bands.len() == 1 {
                        bands[0]["data"].clone()
                    } else {
                        Value::Null
                    };
                    let market = match band["benchmark"].as_object() {
                        Some(_) => self
                            .definition(
                                actor,
                                band["benchmark"]["id"].as_str().unwrap_or_default(),
                                "benchmark",
                                band["benchmark"]["version"].as_i64(),
                            )
                            .await?
                            .pointer("/data")
                            .cloned()
                            .unwrap_or(Value::Null),
                        None => Value::Null,
                    };
                    let basis_ref = if basis.is_null() { None } else { Some(&basis) };
                    let band_ref = if band.is_null() { None } else { Some(&band) };
                    let market_ref = if market.is_null() {
                        None
                    } else {
                        Some(&market)
                    };
                    let wage_ref = if wage.is_null() { None } else { Some(&wage) };
                    let mut metrics = compensation_metrics(
                        wage_ref, basis_ref, band_ref, market_ref, &date, &policy,
                    );
                    if wages.len() > 1 {
                        metrics["missing"] = json!("Overlapping approved wages require HR review");
                    }
                    if bands.len() > 1 {
                        metrics["missing"] = json!("Overlapping pay bands require HR review");
                    }
                    row["compensation"] = json!({
                        "wage": wage,
                        "band": band,
                        "basis": basis,
                        "basisVersion": basis_row.as_ref().map(|r| json!(r["version"].as_i64().unwrap_or(0))).unwrap_or(Value::Null),
                        "metrics": metrics,
                    });
                }
                rows.push(row);
            }
        }
        let mut skill_refs: Vec<Value> = Vec::new();
        let push_refs = |profile: &Value, refs: &mut Vec<Value>| {
            if let Some(reqs) = profile["requirements"].as_array() {
                for req in reqs {
                    let skill = &req["skill"];
                    if !refs.iter().any(|r| r == skill) {
                        refs.push(skill.clone());
                    }
                }
            }
        };
        for d in definitions.iter().filter(|d| d["kind"] == "role") {
            push_refs(&d["data"], &mut skill_refs);
        }
        for row in &rows {
            if !row["role"].is_null() {
                push_refs(&row["role"].clone(), &mut skill_refs);
            }
        }
        for row in &rows {
            if let Some(target_ref) = row
                .pointer("/assessment/content/targetRole")
                .filter(|v| !v.is_null())
            {
                let target = self
                    .definition(
                        actor,
                        target_ref["id"].as_str().unwrap_or_default(),
                        "role",
                        target_ref["version"].as_i64(),
                    )
                    .await?;
                push_refs(&target["data"].clone(), &mut skill_refs);
            }
        }
        let mut skill_versions = Vec::new();
        for skill_ref in &skill_refs {
            skill_versions.push(
                self.definition(
                    actor,
                    skill_ref["id"].as_str().unwrap_or_default(),
                    "skill",
                    skill_ref["version"].as_i64(),
                )
                .await?,
            );
        }
        let public_definitions: Vec<Value> = definitions
            .iter()
            .filter(|d| {
                can_compensation || !matches!(d["kind"].as_str(), Some("band" | "benchmark"))
            })
            .map(|d| {
                let mut item = d.clone();
                if !can_compensation
                    && item["kind"] == "policy"
                    && let Some(data) = item["data"].as_object_mut()
                {
                    data.remove("maxRaisePercent");
                    data.remove("compensationRule");
                }
                item
            })
            .collect();
        let positions = if actor.has("organization.manage") {
            self.repo.positions(&actor.company_id).await?
        } else {
            Vec::new()
        };
        let levels = self.repo.levels(&actor.company_id).await?;
        let query_view = json!({
            "year": query.year,
            "date": date,
            "cycleId": query.cycle_id,
            "departmentId": query.department_id,
            "family": query.family,
            "levelId": query.level_id,
            "location": query.location,
            "engagementId": query.engagement_id,
        });
        let mut policy_view = policy.clone();
        if !can_compensation && let Some(data) = policy_view.as_object_mut() {
            data.remove("maxRaisePercent");
            data.remove("compensationRule");
        }
        Ok(json!({
            "rows": rows,
            "skillVersions": skill_versions,
            "definitions": public_definitions,
            "positions": positions,
            "levels": levels,
            "query": query_view,
            "cycleId": cycle.map(|c| c["id"].clone()).unwrap_or(Value::Null),
            "policy": policy_view,
            "actorId": actor.user_id,
            "canWrite": actor.has("people.manage"),
            "canConfigure": actor.has("organization.manage") && actor.is_company_hr(),
            "canConfirm": actor.has("people.manage"),
            "canCompensation": can_compensation,
            "canEvidenceFiles": can_compensation && actor.has("people.documents.read"),
            "canApproveCompensation": actor.has("people.compensation.approve") && can_compensation,
        }))
    }
}

// ------------------------------------------------------------- commands

async fn replay_or_none(
    service: &EvaluationService,
    actor: &EvaluationActor,
    key: &str,
    kind: EvaluationCommandKind,
    record_id: &str,
    input: &Value,
) -> Result<Option<Value>, BusinessError> {
    let hash = request_hash(actor, kind.operation(), record_id, input);
    service
        .commands
        .replay(key, kind.operation(), record_id, &hash)
        .await
}

fn replay_hash(
    actor: &EvaluationActor,
    kind: EvaluationCommandKind,
    record_id: &str,
    input: &Value,
) -> String {
    request_hash(actor, kind.operation(), record_id, input)
}

impl EvaluationService {
    pub async fn save_definition(
        &self,
        actor: &EvaluationActor,
        raw: &Value,
        key: &str,
    ) -> Result<Value, BusinessError> {
        exact_input(raw, &["id", "kind", "expectedVersion", "data", "reason"]).or_else(|_| {
            // `id` is optional in TS.
            let map = raw.as_object().ok_or_else(validation)?;
            let required = ["kind", "expectedVersion", "data", "reason"];
            if required.iter().all(|k| map.contains_key(*k))
                && map
                    .keys()
                    .all(|k| required.contains(&k.as_str()) || k == "id")
            {
                Ok(())
            } else {
                Err(validation())
            }
        })?;
        let kind = field(raw, "kind")?
            .as_str()
            .filter(|k| {
                matches!(
                    *k,
                    "skill" | "role" | "policy" | "cycle" | "band" | "benchmark"
                )
            })
            .ok_or_else(validation)?
            .to_owned();
        let expected = field(raw, "expectedVersion")?
            .as_i64()
            .filter(|v| *v >= 0)
            .ok_or_else(validation)?;
        let reason = f_reason(raw)?;
        let payload = field(raw, "data")?.clone();
        if !valid_definition(&kind, &payload) {
            return Err(validation());
        }
        self.authority(actor, "people.manage").await?;
        full_hr(actor)?;
        if matches!(kind.as_str(), "band" | "benchmark" | "policy") {
            authorize(actor, "people.compensation.read")?;
        }
        let id = match raw.get("id") {
            Some(value) => value
                .as_str()
                .filter(|s| valid_id(s))
                .map(ToOwned::to_owned)
                .ok_or_else(validation)?,
            None => format!("evaluation-{kind}-{key}"),
        };
        let op = EvaluationCommandKind::SaveDefinition;
        if let Some(prior) = replay_or_none(self, actor, key, op, &id, raw).await? {
            return Ok(prior);
        }
        let old = if expected > 0 {
            Some(self.definition(actor, &id, &kind, None).await?)
        } else {
            None
        };
        if let Some(old) = &old && old["version"].as_i64() != Some(expected) {
            return Err(err(
                FailureKind::Conflict,
                "VERSION_CONFLICT",
                "Criteria changed. Reload before saving.",
            ));
        }
        let mut checks: Vec<Effect> = Vec::new();
        if kind == "role" {
            if !self
                .repo
                .position_by_level(
                    payload["positionId"].as_str().unwrap_or_default(),
                    &actor.company_id,
                    payload["levelId"].as_str().unwrap_or_default(),
                )
                .await?
            {
                return Err(err(
                    FailureKind::InvalidInput,
                    "ROLE_POSITION_MISMATCH",
                    "Choose an active Company position and its staff level.",
                ));
            }
            if payload["confirmed"].as_bool() == Some(true) {
                for req in payload["requirements"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                {
                    let skill = self
                        .definition(
                            actor,
                            req["skill"]["id"].as_str().unwrap_or_default(),
                            "skill",
                            req["skill"]["version"].as_i64(),
                        )
                        .await?;
                    confirmed(&skill["data"])?;
                }
            }
        }
        if matches!(kind.as_str(), "band" | "benchmark") {
            if !self
                .repo
                .level_active(
                    payload["levelId"].as_str().unwrap_or_default(),
                    &actor.company_id,
                )
                .await?
            {
                return Err(err(
                    FailureKind::InvalidInput,
                    "LEVEL_NOT_FOUND",
                    "Choose an active Company staff level.",
                ));
            }
            if kind == "band" && payload["benchmark"].as_object().is_some() {
                let market = self
                    .definition(
                        actor,
                        payload["benchmark"]["id"].as_str().unwrap_or_default(),
                        "benchmark",
                        payload["benchmark"]["version"].as_i64(),
                    )
                    .await?;
                let market = &market["data"];
                if market["family"] != payload["family"]
                    || market["levelId"] != payload["levelId"]
                    || market["location"] != payload["location"]
                    || market["currency"] != payload["currency"]
                {
                    return Err(err(
                        FailureKind::InvalidInput,
                        "BENCHMARK_MISMATCH",
                        "Market source must use the same job family, level, location and currency.",
                    ));
                }
                if payload["confirmed"].as_bool() == Some(true) {
                    confirmed(market)?;
                }
            }
        }
        if kind == "cycle" {
            let policy = self
                .definition(
                    actor,
                    payload["policy"]["id"].as_str().unwrap_or_default(),
                    "policy",
                    payload["policy"]["version"].as_i64(),
                )
                .await?;
            if payload["status"] != "draft" {
                confirmed(&payload)?;
                confirmed(&policy["data"])?;
            }
            if let Some(old) = &old {
                let before = &old["data"];
                if before["status"] != "draft" {
                    let mut reshaped = payload.clone();
                    reshaped["status"] = before["status"].clone();
                    if reshaped != *before || payload["status"] != "closed" {
                        return Err(err(
                            FailureKind::Conflict,
                            "CYCLE_FROZEN",
                            "An opened cycle keeps its year, criteria and policy. Only closing it is allowed.",
                        ));
                    }
                }
            }
            checks.push(Effect::Guard {
                kind: GuardKind::UniqueCycle,
                binds: vec![
                    json!(actor.company_id),
                    json!(id),
                    json!(payload["year"].as_i64().unwrap_or(0)),
                ],
                code: "VERSION_CONFLICT",
            });
        }
        let now = now_ms();
        let next = expected + 1;
        let mut effects = vec![Effect::Lock {
            kind: LockKind::Advisory,
            binds: vec![json!(format!("evaluation-criteria:{}", actor.company_id))],
        }];
        effects.extend(checks);
        if old.is_some() {
            effects.push(Effect::Guard {
                kind: GuardKind::DefKindVersion,
                binds: vec![
                    json!(id),
                    json!(actor.company_id),
                    json!(kind),
                    json!(expected),
                ],
                code: "VERSION_CONFLICT",
            });
            effects.push(Effect::Statement {
                kind: StatementKind::UpdateDefinition,
                binds: vec![
                    json!(payload.to_string()),
                    json!(actor.user_id),
                    json!(reason),
                    json!(now),
                    json!(id),
                ],
            });
        } else {
            effects.push(Effect::Statement {
                kind: StatementKind::InsertDefinition,
                binds: vec![
                    json!(id),
                    json!(actor.company_id),
                    json!(kind),
                    json!(payload.to_string()),
                    json!(actor.user_id),
                    json!(actor.user_id),
                    json!(reason),
                    json!(now),
                    json!(now),
                ],
            });
        }
        let hash = replay_hash(actor, op, &id, raw);
        self.commands
            .commit(CommitRequest {
                actor,
                key,
                operation: op.operation(),
                record_id: &id,
                version: next,
                result: json!({"id": id, "version": next}),
                request_hash: &hash,
                effects,
            })
            .await
    }

    pub async fn import_market(
        &self,
        actor: &EvaluationActor,
        raw: &Value,
        key: &str,
    ) -> Result<Value, BusinessError> {
        exact_input(raw, &["rows", "reason"])?;
        let reason = f_reason(raw)?;
        let rows = field(raw, "rows")?
            .as_array()
            .filter(|items| (1..=100).contains(&items.len()))
            .ok_or_else(validation)?;
        if rows.iter().any(|row| !valid_definition("benchmark", row)) {
            return Err(validation());
        }
        let rows = rows.clone();
        self.authority(actor, "people.manage").await?;
        full_hr(actor)?;
        authorize(actor, "people.compensation.read")?;
        let id = format!("evaluation-import-{key}");
        let op = EvaluationCommandKind::ImportMarket;
        if let Some(prior) = replay_or_none(self, actor, key, op, &id, raw).await? {
            return Ok(prior);
        }
        let levels = self.repo.market_levels(&actor.company_id).await?;
        if rows
            .iter()
            .any(|row| !levels.iter().any(|level| level["id"] == row["levelId"]))
        {
            return Err(err(
                FailureKind::InvalidInput,
                "IMPORT_LEVEL_UNAVAILABLE",
                "Every market row must refer to an active Company staff level.",
            ));
        }
        let now = now_ms();
        let effects = rows
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let mut stored = row.clone();
                stored["confirmed"] = json!(false);
                Effect::Statement {
                    kind: StatementKind::InsertMarketBenchmark,
                    binds: vec![
                        json!(format!("{id}-{index}")),
                        json!(actor.company_id),
                        json!(stored.to_string()),
                        json!(actor.user_id),
                        json!(actor.user_id),
                        json!(reason),
                        json!(now),
                        json!(now),
                    ],
                }
            })
            .collect();
        let hash = replay_hash(actor, op, &id, raw);
        self.commands
            .commit(CommitRequest {
                actor,
                key,
                operation: op.operation(),
                record_id: &id,
                version: 1,
                result: json!({"id": id, "imported": rows.len(), "confirmed": false}),
                request_hash: &hash,
                effects,
            })
            .await
    }

    async fn validate_role_period(
        &self,
        actor: &EvaluationActor,
        employee: &Value,
        role: &Value,
        period_start: &str,
        period_end: &str,
    ) -> Result<(), BusinessError> {
        let history = self
            .external
            .role_period_history(
                &actor.company_id,
                employee["id"].as_str().unwrap_or_default(),
            )
            .await?;
        let zone = self
            .repo
            .timezone(employee["id"].as_str().unwrap_or_default())
            .await?;
        let _ = zone;
        // TS formats the effective instant in the engagement timezone; the
        // operations history port returns that zoned date as
        // `effective_date`, falling back to the raw instant date part.
        // Rebuild with before-pairs for the assigned-period rule.
        let mut detailed: Vec<DetailedEntry> = Vec::new();
        for entry in &history {
            let before = parse_json(entry["before_json"].as_str().unwrap_or_default())
                .unwrap_or(Value::Null);
            let after =
                parse_json(entry["after_json"].as_str().unwrap_or_default()).unwrap_or(Value::Null);
            let pick = |row: &Value, camel: &str, snake: &str| {
                row[camel]
                    .as_str()
                    .or_else(|| row[snake].as_str())
                    .map(ToOwned::to_owned)
            };
            let before_pair = (
                pick(&before, "positionId", "position_id"),
                pick(&before, "levelId", "level_id"),
            );
            let after_pair = (
                pick(&after, "positionId", "position_id"),
                pick(&after, "levelId", "level_id"),
            );
            if before_pair == after_pair {
                continue;
            }
            let date = entry["effective_date"]
                .as_str()
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| {
                    let raw = entry["created_at"].as_str().unwrap_or_default();
                    raw[..10.min(raw.len())].to_owned()
                });
            detailed.push((date, before_pair, after_pair));
        }
        detailed.sort_by(|a, b| a.0.cmp(&b.0));
        if detailed
            .iter()
            .any(|(date, _, _)| date.as_str() > period_start && date.as_str() <= period_end)
        {
            return Err(err(
                FailureKind::InvalidInput,
                "ROLE_PERIOD_SPLIT_REQUIRED",
                "Split this assessment at each recorded position or staff-level change.",
            ));
        }
        let prior = detailed
            .iter()
            .rfind(|(date, _, _)| date.as_str() <= period_start);
        let future = detailed
            .iter()
            .find(|(date, _, _)| date.as_str() > period_start);
        let assigned = match (prior, future) {
            (Some((_, _, after)), _) => after.clone(),
            (None, Some((_, before, _))) => before.clone(),
            _ => (
                employee["positionId"].as_str().map(ToOwned::to_owned),
                employee["levelId"].as_str().map(ToOwned::to_owned),
            ),
        };
        if assigned.0.as_deref() != role["positionId"].as_str()
            || assigned.1.as_deref() != role["levelId"].as_str()
        {
            return Err(err(
                FailureKind::InvalidInput,
                "ROLE_ASSIGNMENT_UNVERIFIED",
                "Use the position and staff level recorded for this role period.",
            ));
        }
        Ok(())
    }

    pub async fn create_assessment(
        &self,
        actor: &EvaluationActor,
        raw: &Value,
        key: &str,
    ) -> Result<Value, BusinessError> {
        exact_input(
            raw,
            &[
                "engagementId",
                "cycleId",
                "role",
                "periodStart",
                "periodEnd",
                "reason",
            ],
        )?;
        let engagement_id = f_id(raw, "engagementId")?;
        let cycle_id = f_id(raw, "cycleId")?;
        let role_ref = field(raw, "role")?.clone();
        if role_ref.as_object().is_none_or(|map| {
            map.len() != 2 || !map.contains_key("id") || !map.contains_key("version")
        }) || !valid_id(role_ref["id"].as_str().unwrap_or_default())
            || role_ref["version"].as_i64().is_none_or(|v| v <= 0)
        {
            return Err(validation());
        }
        let period_start = f_date(raw, "periodStart")?;
        let period_end = f_date(raw, "periodEnd")?;
        let reason = f_reason(raw)?;
        self.authority(actor, "people.manage").await?;
        let id = format!("assessment-{key}");
        let op = EvaluationCommandKind::CreateAssessment;
        if let Some(prior) = replay_or_none(self, actor, key, op, &id, raw).await? {
            return Ok(prior);
        }
        let employee = self.employee(actor, &engagement_id).await?;
        let (cycle, cycle_data, _policy, policy_data) =
            self.frozen_policy(actor, &cycle_id).await?;
        let role = self
            .definition(
                actor,
                role_ref["id"].as_str().unwrap_or_default(),
                "role",
                role_ref["version"].as_i64(),
            )
            .await?;
        confirmed(&role["data"])?;
        if cycle_data["status"] != "open" || policy_data["confirmed"].as_bool() != Some(true) {
            return Err(err(
                FailureKind::Conflict,
                "CYCLE_NOT_OPEN",
                "Confirm the Company's policy and open the annual cycle first.",
            ));
        }
        let year = cycle_data["year"].as_i64().unwrap_or(0);
        let start_date = employee["startDate"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let end_date = employee["endDate"].as_str().map(ToOwned::to_owned);
        if period_start > period_end
            || period_start.as_str() < format!("{year}-01-01").as_str()
            || period_end.as_str() > format!("{year}-12-31").as_str()
            || period_start.as_str() < start_date.as_str()
            || end_date
                .as_ref()
                .is_some_and(|end| period_end.as_str() > end.as_str())
        {
            return Err(err(
                FailureKind::InvalidInput,
                "ASSESSMENT_PERIOD_INVALID",
                "Evaluation period must fall within the annual cycle and employment.",
            ));
        }
        self.validate_role_period(actor, &employee, &role["data"], &period_start, &period_end)
            .await?;
        let now = now_ms();
        let employee_id = employee["id"].as_str().unwrap_or_default().to_owned();
        let employee_version = employee["version"].as_i64().unwrap_or(0);
        let effects = vec![
            Effect::Lock {
                kind: LockKind::Engagement,
                binds: vec![json!(employee_id)],
            },
            Effect::Guard {
                kind: GuardKind::EngagementCompanyVersion,
                binds: vec![
                    json!(employee_id),
                    json!(actor.company_id),
                    json!(employee_version),
                ],
                code: "VERSION_CONFLICT",
            },
            Effect::Lock {
                kind: LockKind::Definition,
                binds: vec![json!(cycle_id)],
            },
            Effect::Guard {
                kind: GuardKind::DefOpen,
                binds: vec![
                    json!(cycle_id),
                    json!(cycle["version"].as_i64().unwrap_or(0)),
                ],
                code: "CYCLE_NOT_OPEN",
            },
            Effect::Guard {
                kind: GuardKind::PeriodOverlap,
                binds: vec![
                    json!(employee_id),
                    json!(cycle_id),
                    json!(period_end),
                    json!(period_start),
                ],
                code: "VERSION_CONFLICT",
            },
            Effect::Statement {
                kind: StatementKind::InsertAssessment,
                binds: vec![
                    json!(id),
                    json!(actor.company_id),
                    json!(employee_id),
                    json!(cycle_id),
                    json!(role_ref["id"].as_str().unwrap_or_default()),
                    json!(role_ref["version"].as_i64().unwrap_or(0)),
                    json!(period_start),
                    json!(period_end),
                    json!(empty_assessment().to_string()),
                    json!(actor.user_id),
                    json!(reason),
                    json!(now),
                    json!(now),
                ],
            },
        ];
        let hash = replay_hash(actor, op, &id, raw);
        self.commands
            .commit(CommitRequest {
                actor,
                key,
                operation: op.operation(),
                record_id: &id,
                version: 1,
                result: json!({"id": id, "status": "draft", "version": 1}),
                request_hash: &hash,
                effects,
            })
            .await
    }

    pub async fn save_assessment(
        &self,
        actor: &EvaluationActor,
        assessment_id: &str,
        raw: &Value,
        key: &str,
    ) -> Result<Value, BusinessError> {
        exact_input(
            raw,
            &[
                "expectedVersion",
                "content",
                "periodStart",
                "periodEnd",
                "reason",
            ],
        )
        .or_else(|_| {
            let map = raw.as_object().ok_or_else(validation)?;
            let required = ["expectedVersion", "content", "reason"];
            if required.iter().all(|k| map.contains_key(*k))
                && map.keys().all(|k| {
                    required.contains(&k.as_str())
                        || matches!(k.as_str(), "periodStart" | "periodEnd")
                })
            {
                Ok(())
            } else {
                Err(validation())
            }
        })?;
        let expected = field(raw, "expectedVersion")?
            .as_i64()
            .filter(|v| *v > 0)
            .ok_or_else(validation)?;
        let content = field(raw, "content")?.clone();
        if !valid_assessment_content(&content) {
            return Err(validation());
        }
        let reason = f_reason(raw)?;
        let period_start_in: Option<String> = match raw.get("periodStart") {
            None | Some(Value::Null) => None,
            Some(value) => Some(
                value
                    .as_str()
                    .filter(|s| valid_date(s))
                    .map(ToOwned::to_owned)
                    .ok_or_else(validation)?,
            ),
        };
        let period_end_in: Option<String> = match raw.get("periodEnd") {
            None | Some(Value::Null) => None,
            Some(value) => Some(
                value
                    .as_str()
                    .filter(|s| valid_date(s))
                    .map(ToOwned::to_owned)
                    .ok_or_else(validation)?,
            ),
        };
        self.authority(actor, "people.manage").await?;
        let op = EvaluationCommandKind::SaveAssessment;
        if let Some(prior) = replay_or_none(self, actor, key, op, assessment_id, raw).await? {
            return Ok(prior);
        }
        let (row, employee) = self.assessment_and_employee(actor, assessment_id).await?;
        let (cycle, cycle_data, _policy, _policy_data) = self
            .frozen_policy(actor, row["cycle_id"].as_str().unwrap_or_default())
            .await?;
        let status = row["status"].as_str().unwrap_or_default().to_owned();
        if !matches!(status.as_str(), "draft" | "calibrating") || cycle_data["status"] != "open" {
            return Err(err(
                FailureKind::Conflict,
                "ASSESSMENT_LOCKED",
                "Reopen the assessment before changing scores; closed cycles retain their results.",
            ));
        }
        let role = self
            .definition(
                actor,
                row["role_id"].as_str().unwrap_or_default(),
                "role",
                row["role_version"].as_i64(),
            )
            .await?;
        let period_start = period_start_in
            .unwrap_or_else(|| row["period_start"].as_str().unwrap_or_default().to_owned());
        let period_end = period_end_in
            .unwrap_or_else(|| row["period_end"].as_str().unwrap_or_default().to_owned());
        let year = cycle_data["year"].as_i64().unwrap_or(0);
        if period_start > period_end
            || period_start.as_str() < format!("{year}-01-01").as_str()
            || period_end.as_str() > format!("{year}-12-31").as_str()
            || period_start.as_str() < employee["startDate"].as_str().unwrap_or_default()
            || employee["endDate"]
                .as_str()
                .is_some_and(|end| period_end.as_str() > end)
        {
            return Err(err(
                FailureKind::InvalidInput,
                "ASSESSMENT_PERIOD_INVALID",
                "The revised period must remain within the cycle and employment.",
            ));
        }
        self.validate_role_period(actor, &employee, &role["data"], &period_start, &period_end)
            .await?;
        let target = match content["targetRole"].as_object() {
            Some(_) => Some(
                self.definition(
                    actor,
                    content["targetRole"]["id"].as_str().unwrap_or_default(),
                    "role",
                    content["targetRole"]["version"].as_i64(),
                )
                .await?,
            ),
            None => None,
        };
        if let Some(target) = &target {
            confirmed(&target["data"])?;
            if target["data"]["positionId"] == role["data"]["positionId"] {
                return Err(err(
                    FailureKind::InvalidInput,
                    "TARGET_ROLE_REQUIRED",
                    "Select a distinct target role for readiness.",
                ));
            }
        }
        let mut allowed: Vec<String> = Vec::new();
        if let Some(reqs) = role["data"]["requirements"].as_array() {
            for req in reqs {
                allowed.push(format!(
                    "{}:{}",
                    req["skill"]["id"].as_str().unwrap_or_default(),
                    req["skill"]["version"].as_i64().unwrap_or(0)
                ));
            }
        }
        if let Some(target) = &target
            && let Some(reqs) = target["data"]["requirements"].as_array()
        {
            for req in reqs {
                allowed.push(format!(
                    "{}:{}",
                    req["skill"]["id"].as_str().unwrap_or_default(),
                    req["skill"]["version"].as_i64().unwrap_or(0)
                ));
            }
        }
        if content["skills"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .any(|s| {
                !allowed.contains(&format!(
                    "{}:{}",
                    s["skillId"].as_str().unwrap_or_default(),
                    s["skillVersion"].as_i64().unwrap_or(0)
                ))
            })
        {
            return Err(err(
                FailureKind::InvalidInput,
                "SKILL_NOT_IN_ROLE",
                "Rate only skills in the current or selected target profile.",
            ));
        }
        let evidence = self
            .repo
            .evidence_projection(assessment_id, &actor.company_id)
            .await?;
        let mut cited: Vec<String> = Vec::new();
        for skill in content["skills"].as_array().cloned().unwrap_or_default() {
            for id in skill["evidenceIds"].as_array().cloned().unwrap_or_default() {
                if let Some(id) = id.as_str() {
                    cited.push(id.to_owned());
                }
            }
        }
        for part in ["results", "quality", "collaboration"] {
            if let Some(ids) = content
                .pointer(&format!("/performance/{part}/evidenceIds"))
                .and_then(Value::as_array)
            {
                for id in ids {
                    if let Some(id) = id.as_str() {
                        cited.push(id.to_owned());
                    }
                }
            }
        }
        if let Some(ids) = content
            .pointer("/actualWork/evidenceIds")
            .and_then(Value::as_array)
        {
            for id in ids {
                if let Some(id) = id.as_str() {
                    cited.push(id.to_owned());
                }
            }
        }
        if cited.iter().any(|id| {
            !evidence.iter().any(|e| {
                e["id"].as_str() == Some(id.as_str())
                    && e["observed_on"].as_str().is_some_and(|d| {
                        d >= period_start.as_str() && d <= period_end.as_str()
                    })
            })
        }) {
            return Err(err(
                FailureKind::InvalidInput,
                "EVIDENCE_REFERENCE_INVALID",
                "Every score must cite evidence from this assessment.",
            ));
        }
        let employee_id = employee["id"].as_str().unwrap_or_default().to_owned();
        let cycle_id = row["cycle_id"].as_str().unwrap_or_default().to_owned();
        let now = now_ms();
        let effects = vec![
            Effect::Lock {
                kind: LockKind::Engagement,
                binds: vec![json!(employee_id)],
            },
            Effect::Guard {
                kind: GuardKind::EngagementVersion,
                binds: vec![
                    json!(employee_id),
                    json!(employee["version"].as_i64().unwrap_or(0)),
                ],
                code: "VERSION_CONFLICT",
            },
            Effect::Guard {
                kind: GuardKind::PeriodOverlapUpdate,
                binds: vec![
                    json!(employee_id),
                    json!(cycle_id),
                    json!(assessment_id),
                    json!(period_end),
                    json!(period_start),
                ],
                code: "VERSION_CONFLICT",
            },
            Effect::Lock {
                kind: LockKind::Assessment,
                binds: vec![json!(assessment_id)],
            },
            Effect::Lock {
                kind: LockKind::Definition,
                binds: vec![json!(cycle_id)],
            },
            Effect::Guard {
                kind: GuardKind::DefOpen,
                binds: vec![
                    json!(cycle_id),
                    json!(cycle["version"].as_i64().unwrap_or(0)),
                ],
                code: "ASSESSMENT_LOCKED",
            },
            Effect::Guard {
                kind: GuardKind::AssessmentVersionStatus,
                binds: vec![json!(assessment_id), json!(expected), json!(status)],
                code: "VERSION_CONFLICT",
            },
            Effect::Statement {
                kind: StatementKind::UpdateAssessmentContent,
                binds: vec![
                    json!(period_start),
                    json!(period_end),
                    json!(content.to_string()),
                    json!(actor.user_id),
                    json!(actor.user_id),
                    json!(reason),
                    json!(now),
                    json!(assessment_id),
                ],
            },
        ];
        let hash = replay_hash(actor, op, assessment_id, raw);
        self.commands
            .commit(CommitRequest {
                actor,
                key,
                operation: op.operation(),
                record_id: assessment_id,
                version: expected + 1,
                result: json!({"id": assessment_id, "version": expected + 1, "status": status}),
                request_hash: &hash,
                effects,
            })
            .await
    }

    pub async fn transition_assessment(
        &self,
        actor: &EvaluationActor,
        assessment_id: &str,
        raw: &Value,
        key: &str,
    ) -> Result<Value, BusinessError> {
        exact_input(raw, &["action", "expectedVersion", "reason"])?;
        let action = field(raw, "action")?
            .as_str()
            .filter(|a| matches!(*a, "submit" | "calibrate" | "confirm" | "reopen"))
            .ok_or_else(validation)?
            .to_owned();
        let expected = field(raw, "expectedVersion")?
            .as_i64()
            .filter(|v| *v > 0)
            .ok_or_else(validation)?;
        let reason = f_reason(raw)?;
        self.authority(actor, "people.manage").await?;
        let op = EvaluationCommandKind::TransitionAssessment;
        if let Some(prior) = replay_or_none(self, actor, key, op, assessment_id, raw).await? {
            return Ok(prior);
        }
        let (row, employee) = self.assessment_and_employee(actor, assessment_id).await?;
        let (cycle, cycle_data, _policy, _policy_data) = self
            .frozen_policy(actor, row["cycle_id"].as_str().unwrap_or_default())
            .await?;
        let status = row["status"].as_str().unwrap_or_default().to_owned();
        let next = transition_next(&action, &status);
        if next.is_none() || cycle_data["status"] != "open" {
            return Err(err(
                FailureKind::Conflict,
                "INVALID_EVALUATION_TRANSITION",
                "The assessment cannot take this step in the current annual cycle.",
            ));
        }
        let next = next.unwrap();
        if matches!(action.as_str(), "submit" | "confirm") {
            let role = self
                .definition(
                    actor,
                    row["role_id"].as_str().unwrap_or_default(),
                    "role",
                    row["role_version"].as_i64(),
                )
                .await?;
            self.validate_role_period(
                actor,
                &employee,
                &role["data"],
                row["period_start"].as_str().unwrap_or_default(),
                row["period_end"].as_str().unwrap_or_default(),
            )
            .await?;
        }
        if action == "confirm" {
            let created_by = row["created_by"].as_str().unwrap_or_default();
            let same_creator = self
                .external
                .same_person(&actor.user_id, created_by, &actor.company_id)
                .await?;
            let same_reviewer = match row["reviewed_by"].as_str() {
                Some(reviewer) if !reviewer.is_empty() => {
                    self.external
                        .same_person(&actor.user_id, reviewer, &actor.company_id)
                        .await?
                }
                _ => false,
            };
            if same_creator || same_reviewer {
                return Err(err(
                    FailureKind::Conflict,
                    "SELF_REVIEW_FORBIDDEN",
                    "A different person must confirm the scores after calibration.",
                ));
            }
        }
        let employee_id = employee["id"].as_str().unwrap_or_default().to_owned();
        let cycle_id = row["cycle_id"].as_str().unwrap_or_default().to_owned();
        let now = now_ms();
        let confirmed_by: Value = if action == "confirm" {
            json!(actor.user_id)
        } else {
            Value::Null
        };
        let effects = vec![
            Effect::Lock {
                kind: LockKind::Engagement,
                binds: vec![json!(employee_id)],
            },
            Effect::Guard {
                kind: GuardKind::EngagementVersion,
                binds: vec![
                    json!(employee_id),
                    json!(employee["version"].as_i64().unwrap_or(0)),
                ],
                code: "VERSION_CONFLICT",
            },
            Effect::Lock {
                kind: LockKind::Assessment,
                binds: vec![json!(assessment_id)],
            },
            Effect::Guard {
                kind: GuardKind::AssessmentVersionStatus,
                binds: vec![json!(assessment_id), json!(expected), json!(status)],
                code: "VERSION_CONFLICT",
            },
            Effect::Lock {
                kind: LockKind::Definition,
                binds: vec![json!(cycle_id)],
            },
            Effect::Guard {
                kind: GuardKind::DefOpen,
                binds: vec![
                    json!(cycle_id),
                    json!(cycle["version"].as_i64().unwrap_or(0)),
                ],
                code: "INVALID_EVALUATION_TRANSITION",
            },
            Effect::Guard {
                kind: GuardKind::DraftNotDraft,
                binds: vec![json!(assessment_id)],
                code: "INVALID_EVALUATION_TRANSITION",
            },
            Effect::Statement {
                kind: StatementKind::UpdateAssessmentTransition,
                binds: vec![
                    json!(next),
                    json!(actor.user_id),
                    confirmed_by,
                    json!(next),
                    json!(reason),
                    json!(now),
                    json!(assessment_id),
                ],
            },
        ];
        let hash = replay_hash(actor, op, assessment_id, raw);
        self.commands
            .commit(CommitRequest {
                actor,
                key,
                operation: op.operation(),
                record_id: assessment_id,
                version: expected + 1,
                result: json!({"id": assessment_id, "status": next, "version": expected + 1}),
                request_hash: &hash,
                effects,
            })
            .await
    }

    pub async fn evidence_sources(
        &self,
        actor: &EvaluationActor,
        employee: &Value,
        source_id: Option<&str>,
    ) -> Result<Vec<Value>, BusinessError> {
        self.external
            .evidence_sources(actor, employee["userId"].as_str(), source_id)
            .await
    }

    pub async fn detail(
        &self,
        actor: &EvaluationActor,
        assessment_id: &str,
    ) -> Result<Value, BusinessError> {
        self.authority(actor, "people.read").await?;
        let (_row, employee) = self.assessment_and_employee(actor, assessment_id).await?;
        let can_compensation = actor.has("people.compensation.read");
        let can_files = can_compensation && actor.has("people.documents.read");
        let mut evidence = self
            .repo
            .detail_evidence(assessment_id, &actor.company_id)
            .await?;
        if !can_files {
            evidence.retain(|e| e["source_type"] != "file");
        }
        let history = self
            .repo
            .detail_history(assessment_id, &actor.company_id)
            .await?;
        let sources = self.evidence_sources(actor, &employee, None).await?;
        evidence.retain(|item| {
            let source_type = item["source_type"].as_str().unwrap_or_default();
            !matches!(source_type, "task" | "project" | "learning")
                || sources.iter().any(|source| {
                    source["type"].as_str() == Some(source_type)
                        && source["id"] == item["source_id"]
                })
        });
        let salary = if can_compensation {
            Some(json!({
                "wages": self.repo.detail_wages(employee["id"].as_str().unwrap_or_default()).await?,
                "drafts": self.repo.detail_drafts(assessment_id, &actor.company_id).await?,
            }))
        } else {
            None
        };
        let files = if can_files {
            self.external
                .detail_files(&actor.company_id, assessment_id)
                .await?
        } else {
            Vec::new()
        };
        Ok(json!({
            "evidence": evidence,
            "history": history,
            "sources": sources,
            "salary": salary.unwrap_or(Value::Null),
            "files": files,
        }))
    }

    pub async fn add_evidence(
        &self,
        actor: &EvaluationActor,
        assessment_id: &str,
        raw: &Value,
        key: &str,
    ) -> Result<Value, BusinessError> {
        exact_input(
            raw,
            &[
                "expectedVersion",
                "sourceType",
                "sourceId",
                "description",
                "observedOn",
                "reason",
            ],
        )
        .or_else(|_| {
            let map = raw.as_object().ok_or_else(validation)?;
            let required = [
                "expectedVersion",
                "sourceType",
                "description",
                "observedOn",
                "reason",
            ];
            if required.iter().all(|k| map.contains_key(*k))
                && map
                    .keys()
                    .all(|k| required.contains(&k.as_str()) || k == "sourceId")
            {
                Ok(())
            } else {
                Err(validation())
            }
        })?;
        let expected = field(raw, "expectedVersion")?
            .as_i64()
            .filter(|v| *v > 0)
            .ok_or_else(validation)?;
        let source_type = field(raw, "sourceType")?
            .as_str()
            .filter(|t| matches!(*t, "kpi" | "task" | "project" | "learning" | "file"))
            .ok_or_else(validation)?
            .to_owned();
        let source_id: Option<String> = match raw.get("sourceId") {
            None | Some(Value::Null) => None,
            Some(value) => Some(
                value
                    .as_str()
                    .filter(|s| valid_id(s))
                    .map(ToOwned::to_owned)
                    .ok_or_else(validation)?,
            ),
        };
        let description = field(raw, "description")?
            .as_str()
            .filter(|s| valid_reason(s))
            .map(|s| s.trim().to_owned())
            .ok_or_else(validation)?;
        let observed_on = f_date(raw, "observedOn")?;
        // TS validates `reason` but binds no reason column for evidence.
        let _reason = f_reason(raw)?;
        self.authority(actor, "people.manage").await?;
        let id = format!("evaluation-evidence-{key}");
        let op = EvaluationCommandKind::AddEvidence;
        if let Some(prior) = replay_or_none(self, actor, key, op, &id, raw).await? {
            return Ok(prior);
        }
        let (row, employee) = self.assessment_and_employee(actor, assessment_id).await?;
        let (cycle, cycle_data, _policy, _policy_data) = self
            .frozen_policy(actor, row["cycle_id"].as_str().unwrap_or_default())
            .await?;
        let status = row["status"].as_str().unwrap_or_default().to_owned();
        if !matches!(status.as_str(), "draft" | "calibrating") || cycle_data["status"] != "open" {
            return Err(err(
                FailureKind::Conflict,
                "ASSESSMENT_LOCKED",
                "Add evidence to a draft or calibration in an open cycle.",
            ));
        }
        let period_start = row["period_start"].as_str().unwrap_or_default().to_owned();
        let period_end = row["period_end"].as_str().unwrap_or_default().to_owned();
        if observed_on.as_str() < period_start.as_str()
            || observed_on.as_str() > period_end.as_str()
        {
            return Err(err(
                FailureKind::InvalidInput,
                "EVIDENCE_DATE_INVALID",
                "Evidence date must be within this role period.",
            ));
        }
        let mut source = json!({"description": description});
        if matches!(source_type.as_str(), "task" | "project" | "learning") {
            let sources = self
                .evidence_sources(actor, &employee, source_id.as_deref())
                .await?;
            match sources.iter().find(|s| {
                s["type"].as_str() == Some(source_type.as_str())
                    && s["id"].as_str() == source_id.as_deref()
            }) {
                Some(found) => source = found.clone(),
                None => {
                    return Err(err(
                        FailureKind::NotFound,
                        "EVIDENCE_SOURCE_UNAVAILABLE",
                        "Source must belong to this employee and current team scope.",
                    ));
                }
            }
        }
        if source_type == "file" {
            authorize(actor, "people.compensation.read")?;
            authorize(actor, "people.documents.read")?;
            self.external
                .attachment_link_ok(actor, source_id.as_deref().unwrap_or_default())
                .await?;
            let link = self
                .external
                .evidence_link(source_id.as_deref(), assessment_id, &actor.company_id)
                .await?;
            if link.is_none() {
                return Err(err(
                    FailureKind::NotFound,
                    "EVIDENCE_FILE_UNAVAILABLE",
                    "Choose a scanned file attached to this assessment.",
                ));
            }
            source = json!({"linkId": source_id});
        }
        let employee_id = employee["id"].as_str().unwrap_or_default().to_owned();
        let cycle_id = row["cycle_id"].as_str().unwrap_or_default().to_owned();
        let now = now_ms();
        let effects = vec![
            Effect::Lock {
                kind: LockKind::Engagement,
                binds: vec![json!(employee_id)],
            },
            Effect::Guard {
                kind: GuardKind::EngagementVersion,
                binds: vec![
                    json!(employee_id),
                    json!(employee["version"].as_i64().unwrap_or(0)),
                ],
                code: "VERSION_CONFLICT",
            },
            Effect::Lock {
                kind: LockKind::Assessment,
                binds: vec![json!(assessment_id)],
            },
            Effect::Guard {
                kind: GuardKind::AssessmentVersionStatus,
                binds: vec![json!(assessment_id), json!(expected), json!(status)],
                code: "VERSION_CONFLICT",
            },
            Effect::Lock {
                kind: LockKind::Definition,
                binds: vec![json!(cycle_id)],
            },
            Effect::Guard {
                kind: GuardKind::DefOpen,
                binds: vec![
                    json!(cycle_id),
                    json!(cycle["version"].as_i64().unwrap_or(0)),
                ],
                code: "ASSESSMENT_LOCKED",
            },
            Effect::Statement {
                kind: StatementKind::InsertEvidence,
                binds: vec![
                    json!(id),
                    json!(actor.company_id),
                    json!(assessment_id),
                    json!(source_type),
                    source_id.as_ref().map(|s| json!(s)).unwrap_or(Value::Null),
                    json!(description),
                    json!(observed_on),
                    json!(source.to_string()),
                    json!(actor.user_id),
                    json!(now),
                ],
            },
            Effect::Statement {
                kind: StatementKind::TouchAssessmentEvidence,
                binds: vec![
                    json!(actor.user_id),
                    json!(actor.user_id),
                    json!(now),
                    json!(assessment_id),
                ],
            },
        ];
        let hash = replay_hash(actor, op, &id, raw);
        self.commands
            .commit(CommitRequest {
                actor,
                key,
                operation: op.operation(),
                record_id: &id,
                version: 1,
                result: json!({"id": id, "assessmentVersion": expected + 1}),
                request_hash: &hash,
                effects,
            })
            .await
    }

    pub async fn read_evidence(
        &self,
        actor: &EvaluationActor,
        evidence_id: &str,
    ) -> Result<Value, BusinessError> {
        self.authority(actor, "people.read").await?;
        let evidence = self
            .repo
            .evidence_by_id(evidence_id, &actor.company_id)
            .await?
            .ok_or_else(|| {
                err(
                    FailureKind::NotFound,
                    "EVIDENCE_NOT_FOUND",
                    "Evidence unavailable.",
                )
            })?;
        let (_row, employee) = self
            .assessment_and_employee(
                actor,
                evidence["assessment_id"].as_str().unwrap_or_default(),
            )
            .await?;
        let source_type = evidence["source_type"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        if source_type == "file" {
            authorize(actor, "people.compensation.read")?;
            authorize(actor, "people.documents.read")?;
        }
        if matches!(source_type.as_str(), "task" | "project" | "learning") {
            let source_id = evidence["source_id"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            let sources = self
                .evidence_sources(actor, &employee, Some(&source_id))
                .await?;
            if !sources.iter().any(|s| {
                s["type"].as_str() == Some(source_type.as_str())
                    && s["id"].as_str() == Some(source_id.as_str())
            }) {
                return Err(err(
                    FailureKind::NotFound,
                    "EVIDENCE_SOURCE_UNAVAILABLE",
                    "The current source is unavailable in your scope.",
                ));
            }
        }
        Ok(evidence)
    }

    pub async fn confirm_basis(
        &self,
        actor: &EvaluationActor,
        engagement_id: &str,
        raw: &Value,
        key: &str,
    ) -> Result<Value, BusinessError> {
        exact_input(raw, &["expectedVersion", "effectiveFrom", "basis"])?;
        let expected = field(raw, "expectedVersion")?
            .as_i64()
            .filter(|v| *v >= 0)
            .ok_or_else(validation)?;
        let effective_from = f_date(raw, "effectiveFrom")?;
        let basis = field(raw, "basis")?.clone();
        if !valid_basis(&basis) {
            return Err(validation());
        }
        self.authority(actor, "people.manage").await?;
        authorize(actor, "people.compensation.read")?;
        let op = EvaluationCommandKind::ConfirmPayBasis;
        if let Some(prior) = replay_or_none(self, actor, key, op, engagement_id, raw).await? {
            return Ok(prior);
        }
        let employee = self.employee(actor, engagement_id).await?;
        if effective_from.as_str() < employee["startDate"].as_str().unwrap_or_default() {
            return Err(err(
                FailureKind::InvalidInput,
                "BASIS_DATE_INVALID",
                "Basis date must be within employment.",
            ));
        }
        let now = now_ms();
        let effects = vec![
            Effect::Lock {
                kind: LockKind::Engagement,
                binds: vec![json!(engagement_id)],
            },
            Effect::Guard {
                kind: GuardKind::EngagementVersion,
                binds: vec![
                    json!(engagement_id),
                    json!(employee["version"].as_i64().unwrap_or(0)),
                ],
                code: "VERSION_CONFLICT",
            },
            Effect::Guard {
                kind: GuardKind::BasisVersion,
                binds: vec![json!(engagement_id), json!(expected)],
                code: "VERSION_CONFLICT",
            },
            Effect::Statement {
                kind: StatementKind::InsertPayBasis,
                binds: vec![
                    json!(engagement_id),
                    json!(actor.company_id),
                    json!(expected + 1),
                    json!(effective_from),
                    json!(basis.to_string()),
                    json!(actor.user_id),
                    json!(now),
                ],
            },
        ];
        let hash = replay_hash(actor, op, engagement_id, raw);
        self.commands
            .commit(CommitRequest {
                actor,
                key,
                operation: op.operation(),
                record_id: engagement_id,
                version: expected + 1,
                result: json!({"id": engagement_id, "version": expected + 1}),
                request_hash: &hash,
                effects,
            })
            .await
    }

    pub async fn create_compensation_draft(
        &self,
        actor: &EvaluationActor,
        assessment_id: &str,
        raw: &Value,
        key: &str,
    ) -> Result<Value, BusinessError> {
        exact_input(
            raw,
            &["expectedVersion", "effectiveFrom", "amountMinor", "reason"],
        )?;
        let expected = field(raw, "expectedVersion")?
            .as_i64()
            .filter(|v| *v > 0)
            .ok_or_else(validation)?;
        let effective_from = f_date(raw, "effectiveFrom")?;
        let amount_minor = field(raw, "amountMinor")?
            .as_i64()
            .filter(|v| *v > 0)
            .ok_or_else(validation)?;
        let reason = f_reason(raw)?;
        self.authority(actor, "people.manage").await?;
        authorize(actor, "people.compensation.read")?;
        let draft_id = format!("evaluation-pay-{key}");
        let comp_id = format!("evaluation-comp-{key}");
        let op = EvaluationCommandKind::CreateCompensationDraft;
        if let Some(prior) = replay_or_none(self, actor, key, op, assessment_id, raw).await? {
            return Ok(prior);
        }
        let (row, employee) = self.assessment_and_employee(actor, assessment_id).await?;
        let (cycle, _cycle_data, policy, policy_data) = self
            .frozen_policy(actor, row["cycle_id"].as_str().unwrap_or_default())
            .await?;
        let _ = cycle;
        if row["status"].as_str() != Some("confirmed") || row["version"].as_i64() != Some(expected)
        {
            return Err(err(
                FailureKind::Conflict,
                "CONFIRMED_ASSESSMENT_REQUIRED",
                "Use the current independently confirmed assessment.",
            ));
        }
        let max_raise = policy_data["maxRaisePercent"].as_f64().unwrap_or(0.0);
        if policy_data["confirmed"].as_bool() != Some(true) || max_raise <= 0.0 {
            return Err(err(
                FailureKind::InvalidInput,
                "PAY_POLICY_REQUIRED",
                "HR must confirm a policy that permits salary drafts.",
            ));
        }
        let employee_id = employee["id"].as_str().unwrap_or_default().to_owned();
        let today = self.today(&employee_id).await?;
        let engagement = self
            .repo
            .engagement_pay(&employee_id, &actor.company_id)
            .await?;
        let pay_group = engagement
            .as_ref()
            .filter(|e| e["status"].as_str() == Some("active"))
            .and_then(|e| e["pay_group_id"].as_str().filter(|s| !s.is_empty()))
            .map(ToOwned::to_owned);
        let Some(pay_group) = pay_group else {
            return Err(err(
                FailureKind::InvalidInput,
                "PAY_GROUP_REQUIRED",
                "An active engagement and pay group are required.",
            ));
        };
        let last_run = self.repo.last_run(&actor.company_id, &pay_group).await?;
        let Some(last_run) = last_run else {
            return Err(err(
                FailureKind::InvalidInput,
                "NEXT_PAY_PERIOD_REQUIRED",
                "Confirm the next payroll period after an existing payroll run first.",
            ));
        };
        let next_date =
            add_days(last_run["period_end"].as_str().unwrap_or_default(), 1).unwrap_or_default();
        if effective_from != next_date || effective_from.as_str() <= today.as_str() {
            return Err(err(
                FailureKind::InvalidInput,
                "NEXT_PAY_PERIOD_REQUIRED",
                "New pay must start at the next future payroll period boundary.",
            ));
        }
        let wages = self
            .repo
            .draft_wages(&employee_id, &effective_from, &effective_from)
            .await?;
        let previous = if wages.len() == 1 {
            Some(wages[0].clone())
        } else {
            None
        };
        let basis_row = self
            .repo
            .pay_basis(&employee_id, &actor.company_id, &effective_from)
            .await?;
        let (Some(previous), Some(basis_row)) = (previous, basis_row) else {
            return Err(err(
                FailureKind::InvalidInput,
                "PAY_BASELINE_REQUIRED",
                "Review one approved wage and an HR-confirmed comparison basis.",
            ));
        };
        if previous["effective_from"].as_str().unwrap_or_default() >= effective_from.as_str() {
            return Err(err(
                FailureKind::InvalidInput,
                "PAY_BASELINE_REQUIRED",
                "Review one approved wage and an HR-confirmed comparison basis.",
            ));
        }
        let basis = parse_json(basis_row["payload_json"].as_str().unwrap_or_default())?;
        if !valid_basis(&basis) {
            return Err(validation());
        }
        if monthly_fte_pay(Some(&previous), Some(&basis)).0.is_none() {
            return Err(err(
                FailureKind::InvalidInput,
                "PAY_BASIS_MISMATCH",
                "The confirmed basis must match the approved wage frequency and hours.",
            ));
        }
        let basis_type = basis["type"].as_str().unwrap_or_default().to_owned();
        let field_name = match basis_type.as_str() {
            "monthly" => "base_amount_minor",
            "daily" => "daily_rate_minor",
            _ => "hourly_rate_minor",
        };
        let old_amount = previous[field_name].as_i64().unwrap_or(0);
        if old_amount <= 0
            || amount_minor < old_amount
            || (amount_minor as f64) > old_amount as f64 * (1.0 + max_raise / 100.0)
        {
            return Err(err(
                FailureKind::InvalidInput,
                "PAY_POLICY_LIMIT",
                "Proposed pay must be within the confirmed Company increase limit.",
            ));
        }
        let mut amounts = json!({
            "base": previous["base_amount_minor"],
            "hourly_rate": previous["hourly_rate_minor"],
            "daily_rate": previous["daily_rate_minor"],
        });
        amounts[match basis_type.as_str() {
            "monthly" => "base",
            "daily" => "daily_rate",
            _ => "hourly_rate",
        }] = json!(amount_minor);
        let components: Vec<Value> =
            parse_json(previous["components_json"].as_str().unwrap_or("[]"))
                .ok()
                .and_then(|v| v.as_array().cloned())
                .unwrap_or_default();
        let currency = employee["currency"].as_str().unwrap_or_default().to_owned();
        let mut money_effects = Vec::new();
        for (amount_kind, amount) in [
            ("base", amounts["base"].clone()),
            ("hourly_rate", amounts["hourly_rate"].clone()),
            ("daily_rate", amounts["daily_rate"].clone()),
        ] {
            money_effects.push(
                self.external
                    .money_snapshot(
                        &actor.company_id,
                        &comp_id,
                        amount_kind,
                        &effective_from,
                        &currency,
                        &amount.to_string(),
                    )
                    .await?,
            );
        }
        for component in &components {
            let units = decimal_to_minor(component["amount"].as_str().unwrap_or_default());
            money_effects.push(
                self.external
                    .money_snapshot(
                        &actor.company_id,
                        &comp_id,
                        &format!(
                            "component:{}",
                            component["code"].as_str().unwrap_or_default()
                        ),
                        &effective_from,
                        &currency,
                        &units.to_string(),
                    )
                    .await?,
            );
        }
        let now = now_ms();
        let mut proposed = previous.clone();
        if let Some(map) = proposed.as_object_mut() {
            map.insert("id".to_owned(), json!(comp_id));
            map.insert("status".to_owned(), json!("draft"));
            map.insert("approved_by".to_owned(), Value::Null);
            map.insert("created_by".to_owned(), json!(actor.user_id));
            map.insert("created_at".to_owned(), json!(now));
            map.insert("updated_at".to_owned(), json!(now));
            map.insert("effective_from".to_owned(), json!(effective_from));
            map.insert("base_amount_minor".to_owned(), amounts["base"].clone());
            map.insert(
                "hourly_rate_minor".to_owned(),
                amounts["hourly_rate"].clone(),
            );
            map.insert("daily_rate_minor".to_owned(), amounts["daily_rate"].clone());
            map.insert("version".to_owned(), json!(1));
        }
        let cycle_policy_id = policy["id"].clone();
        let cycle_policy_version = policy["version"].as_i64().unwrap_or(0);
        let mut effects = vec![
            Effect::Lock {
                kind: LockKind::Engagement,
                binds: vec![json!(employee_id)],
            },
            Effect::Guard {
                kind: GuardKind::AssessmentConfirmed,
                binds: vec![json!(assessment_id), json!(expected)],
                code: "CONFIRMED_ASSESSMENT_REQUIRED",
            },
            Effect::Guard {
                kind: GuardKind::CompensationApproved,
                binds: vec![
                    json!(previous["id"].as_str().unwrap_or_default()),
                    json!(previous["version"].as_i64().unwrap_or(0)),
                ],
                code: "VERSION_CONFLICT",
            },
            Effect::Guard {
                kind: GuardKind::ActiveEngagement,
                binds: vec![
                    json!(employee_id),
                    json!(employee["version"].as_i64().unwrap_or(0)),
                ],
                code: "VERSION_CONFLICT",
            },
            Effect::Statement {
                kind: StatementKind::InsertCompensationRevision,
                binds: vec![
                    json!(comp_id),
                    json!(employee_id),
                    json!(effective_from),
                    previous["effective_to"].clone(),
                    json!(previous["pay_frequency"].as_str().unwrap_or_default()),
                    amounts["base"].clone(),
                    amounts["hourly_rate"].clone(),
                    amounts["daily_rate"].clone(),
                    previous["standard_daily_hours"].clone(),
                    previous["expected_hours"].clone(),
                    json!(employee["currency"].as_str().unwrap_or_default()),
                    previous["components_json"].clone(),
                    json!(actor.user_id),
                    json!(now),
                    json!(now),
                ],
            },
        ];
        effects.extend(money_effects);
        effects.push(Effect::Statement {
            kind: StatementKind::InsertCompensationDraft,
            binds: vec![
                json!(draft_id),
                json!(actor.company_id),
                json!(assessment_id),
                json!(expected),
                json!(comp_id),
                json!(previous["id"].as_str().unwrap_or_default()),
                json!(previous["version"].as_i64().unwrap_or(0)),
                json!(employee["version"].as_i64().unwrap_or(0)),
                cycle_policy_id,
                json!(cycle_policy_version),
                json!(basis_row["version"].as_i64().unwrap_or(0)),
                json!(reason),
                json!(actor.user_id),
                json!(now),
                json!(now),
                json!(previous.to_string()),
                json!(proposed.to_string()),
            ],
        });
        let hash = replay_hash(actor, op, assessment_id, raw);
        self.commands
            .commit(CommitRequest {
                actor,
                key,
                operation: op.operation(),
                record_id: assessment_id,
                version: 1,
                result: json!({"id": draft_id, "compensationId": comp_id, "status": "draft", "version": 1}),
                request_hash: &hash,
                effects,
            })
            .await
    }

    pub async fn approve_compensation(
        &self,
        actor: &EvaluationActor,
        draft_id: &str,
        raw: &Value,
        key: &str,
    ) -> Result<Value, BusinessError> {
        exact_input(raw, &["expectedVersion", "reason"])?;
        let expected = field(raw, "expectedVersion")?
            .as_i64()
            .filter(|v| *v > 0)
            .ok_or_else(validation)?;
        let reason = f_reason(raw)?;
        self.authority(actor, "people.compensation.approve").await?;
        authorize(actor, "people.compensation.read")?;
        let op = EvaluationCommandKind::ApproveCompensation;
        if let Some(prior) = replay_or_none(self, actor, key, op, draft_id, raw).await? {
            return Ok(prior);
        }
        let draft = self
            .repo
            .comp_draft_join(draft_id, &actor.company_id)
            .await?
            .ok_or_else(|| {
                err(
                    FailureKind::NotFound,
                    "PAY_DRAFT_NOT_FOUND",
                    "Compensation draft not found.",
                )
            })?;
        let (row, employee) = self
            .assessment_and_employee(actor, draft["assessment_id"].as_str().unwrap_or_default())
            .await?;
        if self
            .external
            .same_person(
                &actor.user_id,
                draft["created_by"].as_str().unwrap_or_default(),
                &actor.company_id,
            )
            .await?
        {
            return Err(err(
                FailureKind::Conflict,
                "SELF_REVIEW_FORBIDDEN",
                "A different person must approve the pay change.",
            ));
        }
        let effective = draft["effective_from"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let employee_id = employee["id"].as_str().unwrap_or_default().to_owned();
        if effective.as_str() <= self.today(&employee_id).await?.as_str() {
            return Err(err(
                FailureKind::Conflict,
                "PAY_EFFECTIVE_DATE_PASSED",
                "Review a future period before approving.",
            ));
        }
        let end = add_days(&effective, -1).unwrap_or_default();
        let now = now_ms();
        let evidence_id = uuid::Uuid::new_v4().to_string();
        let workflow_effect = self
            .external
            .approve_workflow_effect(ApproveWorkflowRequest {
                evidence_id: &evidence_id,
                key,
                draft_id,
                operation: op.operation(),
                user_id: &actor.user_id,
                assignment_id: &actor.assignment_id,
                expected_version: expected,
                input_json: &raw.to_string(),
                now,
            })
            .await?;
        let compensation_id = draft["compensation_id"].clone();
        let previous_id = draft["previous_id"].clone();
        let effects = vec![
            Effect::Lock {
                kind: LockKind::Engagement,
                binds: vec![json!(employee_id)],
            },
            Effect::Lock {
                kind: LockKind::CompensationEngagement,
                binds: vec![json!(employee_id)],
            },
            Effect::Guard {
                kind: GuardKind::DraftVersion,
                binds: vec![json!(draft_id), json!(expected)],
                code: "VERSION_CONFLICT",
            },
            Effect::Guard {
                kind: GuardKind::AssessmentConfirmed,
                binds: vec![
                    json!(row["id"].as_str().unwrap_or_default()),
                    json!(draft["assessment_version"].as_i64().unwrap_or(0)),
                ],
                code: "VERSION_CONFLICT",
            },
            Effect::Guard {
                kind: GuardKind::ActiveEngagement,
                binds: vec![
                    json!(employee_id),
                    json!(draft["engagement_version"].as_i64().unwrap_or(0)),
                ],
                code: "VERSION_CONFLICT",
            },
            Effect::Guard {
                kind: GuardKind::BasisEffective,
                binds: vec![
                    json!(employee_id),
                    json!(effective),
                    json!(draft["basis_version"].as_i64().unwrap_or(0)),
                ],
                code: "VERSION_CONFLICT",
            },
            Effect::Guard {
                kind: GuardKind::PolicyConfirmed,
                binds: vec![
                    json!(draft["policy_id"].as_str().unwrap_or_default()),
                    json!(actor.company_id),
                    json!(draft["policy_version"].as_i64().unwrap_or(0)),
                ],
                code: "VERSION_CONFLICT",
            },
            Effect::Guard {
                kind: GuardKind::PreviousWage,
                binds: vec![
                    previous_id.clone(),
                    json!(draft["previous_version"].as_i64().unwrap_or(0)),
                    json!(effective),
                    json!(effective),
                ],
                code: "VERSION_CONFLICT",
            },
            Effect::Guard {
                kind: GuardKind::CompensationDraft,
                binds: vec![compensation_id.clone(), json!(1)],
                code: "VERSION_CONFLICT",
            },
            Effect::Guard {
                kind: GuardKind::ProposedSnapshot,
                binds: vec![json!(draft_id)],
                code: "VERSION_CONFLICT",
            },
            Effect::Guard {
                kind: GuardKind::NoPublishedPayroll,
                binds: vec![json!(employee_id), json!(effective)],
                code: "VERSION_CONFLICT",
            },
            Effect::Guard {
                kind: GuardKind::NoOtherWage,
                binds: vec![
                    json!(employee_id),
                    previous_id.clone(),
                    compensation_id.clone(),
                    json!(effective),
                ],
                code: "VERSION_CONFLICT",
            },
            Effect::Statement {
                kind: StatementKind::ClosePreviousWage,
                binds: vec![json!(end), json!(now), previous_id],
            },
            Effect::Statement {
                kind: StatementKind::ApproveWage,
                binds: vec![json!(actor.user_id), json!(now), compensation_id],
            },
            Effect::Statement {
                kind: StatementKind::ApproveDraft,
                binds: vec![
                    json!(actor.user_id),
                    json!(reason),
                    json!(now),
                    json!(draft_id),
                ],
            },
            workflow_effect,
        ];
        let hash = replay_hash(actor, op, draft_id, raw);
        self.commands
            .commit(CommitRequest {
                actor,
                key,
                operation: op.operation(),
                record_id: draft_id,
                version: expected + 1,
                result: json!({"id": draft_id, "status": "approved", "version": expected + 1}),
                request_hash: &hash,
                effects,
            })
            .await
    }

    pub async fn cancel_compensation(
        &self,
        actor: &EvaluationActor,
        draft_id: &str,
        raw: &Value,
        key: &str,
    ) -> Result<Value, BusinessError> {
        exact_input(raw, &["expectedVersion", "reason"])?;
        let expected = field(raw, "expectedVersion")?
            .as_i64()
            .filter(|v| *v > 0)
            .ok_or_else(validation)?;
        let reason = f_reason(raw)?;
        self.authority(actor, "people.manage").await?;
        authorize(actor, "people.compensation.read")?;
        let op = EvaluationCommandKind::CancelCompensation;
        if let Some(prior) = replay_or_none(self, actor, key, op, draft_id, raw).await? {
            return Ok(prior);
        }
        let draft = self
            .repo
            .comp_draft_by_id(draft_id, &actor.company_id)
            .await?
            .ok_or_else(|| {
                err(
                    FailureKind::NotFound,
                    "PAY_DRAFT_NOT_FOUND",
                    "Compensation draft not found.",
                )
            })?;
        let (_row, employee) = self
            .assessment_and_employee(actor, draft["assessment_id"].as_str().unwrap_or_default())
            .await?;
        let employee_id = employee["id"].as_str().unwrap_or_default().to_owned();
        let now = now_ms();
        let effects = vec![
            Effect::Lock {
                kind: LockKind::Engagement,
                binds: vec![json!(employee_id)],
            },
            Effect::Guard {
                kind: GuardKind::EngagementVersion,
                binds: vec![
                    json!(employee_id),
                    json!(employee["version"].as_i64().unwrap_or(0)),
                ],
                code: "VERSION_CONFLICT",
            },
            Effect::Lock {
                kind: LockKind::CompensationDraft,
                binds: vec![json!(draft_id)],
            },
            Effect::Guard {
                kind: GuardKind::DraftVersion,
                binds: vec![json!(draft_id), json!(expected)],
                code: "VERSION_CONFLICT",
            },
            Effect::Guard {
                kind: GuardKind::CompensationUnapproved,
                binds: vec![json!(draft["compensation_id"].as_str().unwrap_or_default())],
                code: "VERSION_CONFLICT",
            },
            Effect::Statement {
                kind: StatementKind::SupersedeWage,
                binds: vec![json!(now), draft["compensation_id"].clone()],
            },
            Effect::Statement {
                kind: StatementKind::CancelDraft,
                binds: vec![json!(reason), json!(now), json!(draft_id)],
            },
        ];
        let hash = replay_hash(actor, op, draft_id, raw);
        self.commands
            .commit(CommitRequest {
                actor,
                key,
                operation: op.operation(),
                record_id: draft_id,
                version: expected + 1,
                result: json!({"id": draft_id, "status": "cancelled", "version": expected + 1}),
                request_hash: &hash,
                effects,
            })
            .await
    }
}

/// TS `decimalToMinor` successor: decimal string to minor units (scale 2).
fn decimal_to_minor(amount: &str) -> i64 {
    let trimmed = amount.trim();
    let (sign, body) = match trimmed.strip_prefix('-') {
        Some(rest) => (-1i64, rest),
        None => (1i64, trimmed.strip_prefix('+').unwrap_or(trimmed)),
    };
    let (whole, fraction) = match body.split_once('.') {
        Some((w, f)) => (w, f),
        None => (body, ""),
    };
    let whole_value: i64 = whole.parse().unwrap_or(0);
    let mut digits: Vec<u8> = fraction.bytes().collect();
    while digits.len() < 2 {
        digits.push(b'0');
    }
    let cents: i64 = std::str::from_utf8(&digits[..2])
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let round_up = fraction.as_bytes().get(2).is_some_and(|b| *b >= b'5');
    sign * (whole_value * 100 + cents + if round_up { 1 } else { 0 })
}

// ------------------------------------------------------------------ AI

struct AiInput {
    query: Value,
    engagement_ids: Vec<String>,
}

fn parse_ai_input(raw: &Value) -> Result<AiInput, BusinessError> {
    exact_input(raw, &["query", "engagementIds"])?;
    let query = field(raw, "query")?.clone();
    if query.as_object().is_none() {
        return Err(validation());
    }
    let engagement_ids = field(raw, "engagementIds")?
        .as_array()
        .filter(|items| (1..=30).contains(&items.len()))
        .ok_or_else(validation)?
        .iter()
        .map(|item| {
            item.as_str()
                .filter(|s| valid_id(s))
                .map(ToOwned::to_owned)
                .ok_or_else(validation)
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(AiInput {
        query,
        engagement_ids,
    })
}

fn actor_view(actor: &EvaluationActor) -> Value {
    json!({
        "userId": actor.user_id,
        "assignmentId": actor.assignment_id,
        "companyId": actor.company_id,
        "branchId": actor.branch_id,
        "departmentId": actor.department_id,
        "role": actor.role,
        "permissions": actor.permissions,
    })
}

fn actor_from_view(view: &Value) -> EvaluationActor {
    EvaluationActor {
        company_id: view["companyId"].as_str().unwrap_or_default().to_owned(),
        user_id: view["userId"].as_str().unwrap_or_default().to_owned(),
        assignment_id: view["assignmentId"].as_str().unwrap_or_default().to_owned(),
        branch_id: view["branchId"].as_str().map(ToOwned::to_owned),
        department_id: view["departmentId"].as_str().map(ToOwned::to_owned),
        role: view["role"].as_str().unwrap_or_default().to_owned(),
        permissions: view["permissions"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|i| i.as_str().map(ToOwned::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
    }
}

impl EvaluationService {
    /// TS `source()`: workspace snapshot + non-file evidence citations.
    async fn ai_source(
        &self,
        actor: &EvaluationActor,
        input: &AiInput,
    ) -> Result<(Value, String), BusinessError> {
        let workspace = self.workspace(actor, &input.query).await?;
        let policy = &workspace["policy"];
        if policy["confirmed"].as_bool() != Some(true)
            || policy["aiEnabled"].as_bool() != Some(true)
        {
            return Err(err(
                FailureKind::Conflict,
                "EVALUATION_AI_DISABLED",
                "HR must enable AI in the confirmed annual policy. Continue manually.",
            ));
        }
        let selected: Vec<Value> = workspace["rows"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|row| {
                input.engagement_ids.contains(
                    &row["employee"]["id"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                )
            })
            .collect();
        let mut distinct: Vec<String> = selected
            .iter()
            .map(|row| {
                row["employee"]["id"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned()
            })
            .collect();
        distinct.sort();
        distinct.dedup();
        let mut wanted = input.engagement_ids.clone();
        wanted.sort();
        wanted.dedup();
        if distinct != wanted {
            return Err(err(
                FailureKind::NotFound,
                "EVALUATION_AI_SCOPE",
                "Every selected employee must remain in your filtered team scope.",
            ));
        }
        let mut evidence = Vec::new();
        for row in &selected {
            if let Some(assessment_id) = row["assessment"]["id"].as_str() {
                let detail = self.detail(actor, assessment_id).await?;
                for item in detail["evidence"].as_array().cloned().unwrap_or_default() {
                    if item["source_type"].as_str() != Some("file") {
                        let evidence_id = item["id"].as_str().unwrap_or_default().to_owned();
                        let authorized = self.read_evidence(actor, &evidence_id).await?;
                        evidence.push(json!({
                            "id": evidence_id,
                            "engagementId": row["employee"]["id"].as_str().unwrap_or_default(),
                            "description": item["description"].as_str().unwrap_or_default(),
                            "sourceType": item["source_type"].as_str().unwrap_or_default(),
                            "observedOn": item["observed_on"].as_str().unwrap_or_default(),
                            "evaluator": item["created_by"].as_str().unwrap_or_default(),
                            "recordedSource": parse_json(authorized["source_json"].as_str().unwrap_or_default()).unwrap_or(Value::Null),
                        }));
                    }
                }
            }
        }
        let facts = json!({
            "query": workspace["query"],
            "policy": workspace["policy"],
            "rows": selected,
            "skillCriteria": workspace["skillVersions"],
            "evidence": evidence,
            "canCompensation": workspace["canCompensation"],
        });
        if facts.to_string().len() > 100_000 {
            return Err(err(
                FailureKind::InvalidInput,
                "EVALUATION_AI_SOURCE_TOO_LARGE",
                "Select fewer employees or review manually.",
            ));
        }
        let hash = sha256_hex(&facts.to_string());
        Ok((facts, hash))
    }

    pub async fn queue_ai(
        &self,
        actor: &EvaluationActor,
        holding_slug: &str,
        raw: &Value,
        key: &str,
    ) -> Result<Value, BusinessError> {
        let input = parse_ai_input(raw)?;
        self.authority(actor, "people.manage").await?;
        let id = format!("evaluation-ai-{key}");
        let op = EvaluationCommandKind::QueueAi;
        if let Some(prior) = replay_or_none(self, actor, key, op, &id, raw).await? {
            return Ok(prior);
        }
        let (_facts, hash) = self.ai_source(actor, &input).await?;
        let provider = self
            .external
            .ai_provider_snapshot(&actor.company_id, holding_slug)
            .await?;
        let guard = self.external.ai_snapshot_guard(key, &provider).await?;
        let now = now_ms();
        let input_view = json!({
            "query": input.query,
            "engagementIds": input.engagement_ids,
        });
        let effects = vec![
            guard,
            Effect::Statement {
                kind: StatementKind::InsertAiJob,
                binds: vec![
                    json!(id),
                    json!(actor.company_id),
                    json!(actor_view(actor).to_string()),
                    json!(input_view.to_string()),
                    json!(hash),
                    json!(provider.to_string()),
                    json!(actor.user_id),
                    json!(now),
                    json!(now),
                ],
            },
        ];
        let hash_request = replay_hash(actor, op, &id, raw);
        self.commands
            .commit(CommitRequest {
                actor,
                key,
                operation: op.operation(),
                record_id: &id,
                version: 1,
                result: json!({"id": id, "state": "queued"}),
                request_hash: &hash_request,
                effects,
            })
            .await
    }

    pub async fn ai_status(
        &self,
        actor: &EvaluationActor,
        job_id: &str,
    ) -> Result<Value, BusinessError> {
        self.authority(actor, "people.manage").await?;
        let job = self
            .repo
            .ai_job(job_id, &actor.company_id, &actor.user_id)
            .await?
            .ok_or_else(|| {
                err(
                    FailureKind::NotFound,
                    "EVALUATION_AI_NOT_FOUND",
                    "AI proposal unavailable.",
                )
            })?;
        let original = actor_from_view(
            &parse_json(job["actor_json"].as_str().unwrap_or_default()).unwrap_or(Value::Null),
        );
        self.authority(&original, "people.manage").await?;
        let stored_input = parse_json(job["query_json"].as_str().unwrap_or_default())?;
        let input = parse_ai_input(&stored_input)?;
        let (_facts, current_hash) = self.ai_source(actor, &input).await?;
        let stale = current_hash != job["source_hash"].as_str().unwrap_or_default();
        let state = if stale {
            "stale"
        } else {
            job["state"].as_str().unwrap_or_default()
        };
        let error = if stale {
            json!("Evidence or permissions changed. Request a new proposal.")
        } else {
            job["error"].clone()
        };
        let result =
            if !stale && job["state"].as_str() == Some("ready") && !job["result_json"].is_null() {
                let parsed = parse_json(job["result_json"].as_str().unwrap_or_default())?;
                if parsed["people"]
                    .as_array()
                    .is_none_or(|items| !(1..=30).contains(&items.len()))
                    || parsed.as_object().is_none_or(|map| map.len() != 1)
                {
                    return Err(validation());
                }
                parsed
            } else {
                Value::Null
            };
        Ok(json!({
            "id": job_id,
            "state": state,
            "error": error,
            "result": result,
        }))
    }
}
