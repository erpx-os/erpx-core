//! Ports and orchestration for the lifecycle case family
//! (`previewLifecycle` / `saveLifecycle`, placement batch,
//! preparation-task completion). Owner Pg reads and the
//! one-transaction staged commits live in `postgres`; the
//! Organization graph snapshot, staff-organization validation,
//! Collaboration notification planning and the Calendar task
//! command stay composition ports (see the lane report). This
//! slice fails closed without its ports and never falls back
//! to TS. The retained people-purchase boundary
//! (`withPeoplePurchasedCommand` / `withPeoplePurchasedRead`)
//! remains composition-owned, as in the landed writes slice.

use super::domain::{
    BatchInput, BatchItemPreview, BatchPreview, BatchResult, Binding, CurrentCase, CurrentEmployee,
    EngagementRow, LegacyCaseRow, LifecycleInput, OP_BATCH_SUBMIT, OP_DRAFT, OP_SUBMIT, OldGrant,
    PlannedStatement, PreviewFacts, PreviewPositionRow, PreviewResult, RecommendedLeave,
    RecommendedPay, SaveFacts, SavePlan, SavePosition, SaveResult, SettingsDef, SupersedeRef,
    TaskResult, assemble_preview, batch_key_gate, batch_token, clearance_permission, err,
    evaluate_engagement, evaluate_legacy, evaluate_save, parse_package_def, prepare_batch_items,
    require_batch_authority, require_people_manage, require_readable, save_payload_json,
};
use super::domain::{sha256_hex, visible};
use crate::adapters::native_r3_people_lifecycle_writes::{
    LifecycleActor, request_hash, unavailable,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{future::Future, pin::Pin, sync::Arc};

pub type CaseFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Staffing facts for the Organization validation port
/// (retained `validateStaffOrganization(companyId, person, true)`).
#[derive(Clone, Debug, PartialEq)]
pub struct StaffOrgFacts {
    pub person_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub position_id: Option<String>,
    pub level_id: String,
    pub manager_person_id: Option<String>,
}

/// Port rejection classes: a validation message becomes a preview
/// blocker (retained catches BusinessRuleError only); anything
/// else is unavailable here and fails the preview closed.
#[derive(Clone, Debug, PartialEq)]
pub enum StaffOrgError {
    Blocker(String),
    Unavailable,
}

/// Owner reads on the holding pool (people-payroll lifecycle read
/// plans plus Organization/Identity-Access fact statements
/// renumbered owner-side, as in the landed writes slice).
#[allow(clippy::too_many_arguments)]
pub trait CaseReads: Send + Sync {
    fn engagement_row<'a>(
        &'a self,
        company_id: &'a str,
        person_id: &'a str,
        engagement_id: &'a str,
    ) -> CaseFuture<'a, Option<EngagementRow>>;
    fn preview_position<'a>(
        &'a self,
        company_id: &'a str,
        position_id: &'a str,
    ) -> CaseFuture<'a, Option<PreviewPositionRow>>;
    fn recommended_pay<'a>(
        &'a self,
        company_id: &'a str,
        position_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CaseFuture<'a, Option<RecommendedPay>>;
    fn recommended_leave<'a>(
        &'a self,
        company_id: &'a str,
        level_id: &'a str,
    ) -> CaseFuture<'a, Option<RecommendedLeave>>;
    fn revision_definition<'a>(
        &'a self,
        company_id: &'a str,
        package_id: &'a str,
        revision: Option<i64>,
    ) -> CaseFuture<'a, Option<String>>;
    fn position_task_done<'a>(
        &'a self,
        company_id: &'a str,
        position_id: &'a str,
    ) -> CaseFuture<'a, bool>;
    fn linked_accounts<'a>(
        &'a self,
        company_id: &'a str,
        person_id: &'a str,
        active_only: bool,
        account: Option<&'a str>,
        connection_id: Option<&'a str>,
    ) -> CaseFuture<'a, Vec<String>>;
    fn old_assignments<'a>(
        &'a self,
        company_id: &'a str,
        person_id: &'a str,
    ) -> CaseFuture<'a, Vec<OldGrant>>;
    fn legacy_case<'a>(
        &'a self,
        company_id: &'a str,
        person_id: &'a str,
    ) -> CaseFuture<'a, Option<LegacyCaseRow>>;
    fn current_case<'a>(
        &'a self,
        company_id: &'a str,
        case_id: &'a str,
    ) -> CaseFuture<'a, Option<CurrentCase>>;
    fn active_case<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
        exclude_id: &'a str,
    ) -> CaseFuture<'a, bool>;
    fn protected_owner<'a>(
        &'a self,
        company_id: &'a str,
        person_id: &'a str,
    ) -> CaseFuture<'a, bool>;
    fn binding<'a>(
        &'a self,
        company_id: &'a str,
        position_id: &'a str,
    ) -> CaseFuture<'a, Option<Binding>>;
    fn save_position<'a>(
        &'a self,
        company_id: &'a str,
        position_id: &'a str,
    ) -> CaseFuture<'a, Option<SavePosition>>;
    fn settings_def<'a>(&'a self, company_id: &'a str) -> CaseFuture<'a, Option<SettingsDef>>;
    fn manager_user<'a>(
        &'a self,
        engagement_id: &'a str,
        company_id: &'a str,
    ) -> CaseFuture<'a, Option<String>>;
    fn clearance_eligible<'a>(
        &'a self,
        company_id: &'a str,
        user_id: &'a str,
        kind: &'a str,
        permission: Option<&'a str>,
        now_ms: i64,
    ) -> CaseFuture<'a, bool>;
    fn batch_people<'a>(&'a self, company_id: &'a str) -> CaseFuture<'a, Vec<CurrentEmployee>>;
    fn batch_positions<'a>(&'a self, company_id: &'a str) -> CaseFuture<'a, Vec<String>>;
}

/// Organization graph snapshot port (composition binds the
/// retained `organizationGuard` read; the frozen snapshot is
/// re-checked inside the save transaction).
pub trait OrgGraphGuardPort: Send + Sync {
    fn snapshot<'a>(&'a self, company_id: &'a str) -> CaseFuture<'a, String>;
}

/// Organization staffing validation port (composition binds
/// `validateStaffOrganization`).
pub trait StaffOrganizationPort: Send + Sync {
    fn validate<'a>(
        &'a self,
        company_id: &'a str,
        facts: &'a StaffOrgFacts,
    ) -> Pin<Box<dyn Future<Output = Result<(), StaffOrgError>> + Send + 'a>>;
}

pub struct RetirementNotifyRequest<'a> {
    pub actor: &'a LifecycleActor,
    pub key: &'a str,
    pub company_id: &'a str,
    pub owner: &'a str,
    pub task_id: &'a str,
    pub message: &'a str,
    pub now_ms: i64,
}

/// Collaboration notification planner port (composition binds
/// the native notification-statement planner; retained retirement
/// staging awaits it before commit, failures abort the save).
pub trait NotificationPort: Send + Sync {
    fn plan_retirement<'a>(
        &'a self,
        request: &'a RetirementNotifyRequest<'a>,
    ) -> CaseFuture<'a, PlannedStatement>;
}

/// Native Calendar `task.complete` command port (composition
/// binds the Calendar forwarder; retained completion has no
/// people-side gate beyond the route preamble).
pub trait CalendarTaskPort: Send + Sync {
    fn complete<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        task_id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> CaseFuture<'a, TaskResult>;
}

/// One evaluated placement inside a batch submit transaction.
#[derive(Clone, Debug, PartialEq)]
pub struct BatchChildPlan {
    pub plan: SavePlan,
    pub key: String,
    pub org_snapshot: String,
    pub hash: String,
}

/// Replay reads + one-transaction staged commits. Implemented by
/// `postgres::PgCaseWrites`; a batch commit applies every child
/// plan plus the batch ledger in a single transaction.
pub trait CaseUnit: Send + Sync {
    fn replay_case<'a>(&'a self, key: &'a str, hash: &str) -> CaseFuture<'a, Option<SaveResult>>;
    fn commit_case<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        plan: &'a SavePlan,
        org_snapshot: &'a str,
        key: &'a str,
        hash: &str,
        now_ms: i64,
    ) -> CaseFuture<'a, SaveResult>;
    fn replay_batch<'a>(&'a self, key: &'a str, hash: &str) -> CaseFuture<'a, Option<BatchResult>>;
    fn commit_batch<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        children: Vec<BatchChildPlan>,
        key: &'a str,
        record_id: &'a str,
        hash: &str,
        now_ms: i64,
    ) -> CaseFuture<'a, BatchResult>;
}

pub struct CasePorts {
    pub reads: Arc<dyn CaseReads>,
    pub org: Arc<dyn OrgGraphGuardPort>,
    pub staff: Arc<dyn StaffOrganizationPort>,
    pub notify: Arc<dyn NotificationPort>,
    pub calendar: Arc<dyn CalendarTaskPort>,
    pub unit: Arc<dyn CaseUnit>,
}

fn batch_changed() -> BusinessError {
    err(
        FailureKind::Conflict,
        "BATCH_CHANGED",
        "The batch could not be submitted. No placements were saved. Refresh and review again.",
    )
}

fn batch_preview_changed() -> BusinessError {
    err(
        FailureKind::Conflict,
        "BATCH_PREVIEW_CHANGED",
        "An employee or destination changed. Review the entire batch again.",
    )
}

fn save_record_id(input: &LifecycleInput, key: &str) -> String {
    input
        .id
        .clone()
        .unwrap_or_else(|| format!("lifecycle-{key}"))
}

fn save_hash(
    actor: &LifecycleActor,
    input: &LifecycleInput,
    submit: bool,
    token: Option<&Value>,
    placement_only: bool,
    supersede: Option<&SupersedeRef>,
    record_id: &str,
) -> String {
    let operation = if submit { OP_SUBMIT } else { OP_DRAFT };
    request_hash(
        actor,
        operation,
        record_id,
        &save_payload_json(input, submit, token, placement_only, supersede),
    )
}

/// Retained `previewLifecycle` in retained order. Facts are read
/// up front, so a Pg fault can surface before an earlier domain
/// rejection (hire-slice caveat class).
async fn preview_internal(
    ports: &CasePorts,
    actor: &LifecycleActor,
    input: &LifecycleInput,
    placement_only: bool,
    now_ms: i64,
) -> Result<(PreviewResult, EngagementRow), BusinessError> {
    require_readable(actor)?;
    if input.departure_reason == "retirement" && input.kind != "offboarding" {
        return Err(err(
            FailureKind::InvalidInput,
            "RETIREMENT_KIND",
            "Retirement uses offboarding.",
        ));
    }
    let engagement_row = ports
        .reads
        .engagement_row(&actor.company_id, &input.person_id, &input.engagement_id)
        .await?;
    let engagement = evaluate_engagement(actor, engagement_row)?;
    let position = match &input.position_id {
        Some(position_id) => {
            ports
                .reads
                .preview_position(&actor.company_id, position_id)
                .await?
        }
        None => None,
    };
    if input.accept_recommended_pay && !actor.has("people.compensation.read") {
        return Err(err(
            FailureKind::Forbidden,
            "PAY_ACCESS_REQUIRED",
            "Compensation access is required.",
        ));
    }
    let incoming = input.incoming();
    let recommended_pay = if incoming
        && let Some(position) = &position
        && actor.has("people.compensation.read")
    {
        ports
            .reads
            .recommended_pay(
                &actor.company_id,
                &position.id,
                actor.branch_id.as_deref(),
                actor.department_id.as_deref(),
            )
            .await?
    } else {
        None
    };
    let recommended_leave = if incoming && let Some(position) = &position {
        ports
            .reads
            .recommended_leave(&actor.company_id, &position.level_id)
            .await?
    } else {
        None
    };
    if incoming {
        let in_workspace = position.as_ref().is_some_and(|row| {
            visible(
                actor,
                row.branch_id.as_deref().or(engagement.branch_id.as_deref()),
                row.department_id
                    .as_deref()
                    .or(engagement.department_id.as_deref()),
            )
        });
        if !in_workspace {
            return Err(err(
                FailureKind::InvalidInput,
                "POSITION_REQUIRED",
                "Choose a position in your workspace.",
            ));
        }
    }
    let revision_raw = match &position {
        Some(row) => match &row.package_id {
            Some(package_id) => {
                ports
                    .reads
                    .revision_definition(&actor.company_id, package_id, row.revision)
                    .await?
            }
            None => None,
        },
        None => None,
    };
    let revision_def = match &revision_raw {
        Some(raw) => Some(parse_package_def(raw)?),
        None => None,
    };
    let position_task_done = if incoming && !placement_only && revision_raw.is_some() {
        ports
            .reads
            .position_task_done(
                &actor.company_id,
                input.position_id.as_deref().unwrap_or_default(),
            )
            .await?
    } else {
        false
    };
    let staff_blocker = if incoming {
        // Position-required passed above, so position is present.
        let row = position.as_ref().unwrap();
        let facts = StaffOrgFacts {
            person_id: input.person_id.clone(),
            branch_id: row
                .branch_id
                .clone()
                .or_else(|| engagement.branch_id.clone()),
            department_id: row
                .department_id
                .clone()
                .or_else(|| engagement.department_id.clone()),
            position_id: input.position_id.clone(),
            level_id: row.level_id.clone(),
            manager_person_id: input.manager_person_id.clone(),
        };
        match ports.staff.validate(&actor.company_id, &facts).await {
            Ok(()) => None,
            Err(StaffOrgError::Blocker(message)) => Some(message),
            Err(StaffOrgError::Unavailable) => return Err(unavailable()),
        }
    } else {
        None
    };
    let (account, connection) = if incoming {
        match &revision_def {
            Some(def) => (def.account.clone(), def.connection_id.clone()),
            None => (None, None),
        }
    } else {
        (None, None)
    };
    let accounts = ports
        .reads
        .linked_accounts(
            &actor.company_id,
            &input.person_id,
            incoming,
            account.as_deref(),
            connection.as_deref(),
        )
        .await?;
    let old = ports
        .reads
        .old_assignments(&actor.company_id, &input.person_id)
        .await?;
    let legacy = if placement_only && incoming {
        let row = ports
            .reads
            .legacy_case(&actor.company_id, &input.person_id)
            .await?;
        evaluate_legacy(actor, row, now_ms)?
    } else {
        None
    };
    let result = assemble_preview(
        input,
        &engagement,
        PreviewFacts {
            position,
            recommended_pay,
            recommended_leave,
            revision_raw,
            revision_def,
            position_task_done,
            staff_blocker,
            accounts,
            old,
            legacy,
        },
        placement_only,
    );
    Ok((result, engagement))
}

/// Retained `previewLifecycle` entry (placements pass
/// `placement_only = true`).
pub async fn preview_case(
    ports: &CasePorts,
    actor: &LifecycleActor,
    input: &LifecycleInput,
    placement_only: bool,
    now_ms: i64,
) -> Result<PreviewResult, BusinessError> {
    Ok(
        preview_internal(ports, actor, input, placement_only, now_ms)
            .await?
            .0,
    )
}

/// Retained `saveLifecycle` plan shaping (after gate + replay):
/// org snapshot, fresh preview, current/active/protected/binding/
/// position reads, settings + clearance eligibility, evaluate,
/// then retirement notification planning in retained step order.
#[allow(clippy::too_many_arguments)]
async fn prepare_save_plan(
    ports: &CasePorts,
    actor: &LifecycleActor,
    input: &LifecycleInput,
    submit: bool,
    token: Option<&Value>,
    placement_only: bool,
    supersede: Option<&SupersedeRef>,
    key: &str,
    now_ms: i64,
) -> Result<(SavePlan, String), BusinessError> {
    let record_id = save_record_id(input, key);
    let snapshot = ports.org.snapshot(&actor.company_id).await?;
    let (preview, engagement) =
        preview_internal(ports, actor, input, placement_only, now_ms).await?;
    let current = if input.id.is_some() {
        ports
            .reads
            .current_case(&actor.company_id, &record_id)
            .await?
    } else {
        None
    };
    let legacy_exclude = if placement_only && submit && input.incoming() {
        preview
            .legacy_case_to_supersede
            .as_ref()
            .map(|l| l.id.clone())
            .unwrap_or_default()
    } else {
        String::new()
    };
    let active_case = if input.kind == "onboarding" {
        ports
            .reads
            .active_case(&actor.company_id, &input.engagement_id, &legacy_exclude)
            .await?
    } else {
        false
    };
    let protected_owner = if input.outgoing() {
        ports
            .reads
            .protected_owner(&actor.company_id, &input.person_id)
            .await?
    } else {
        false
    };
    let binding = match (&input.position_id, placement_only) {
        (Some(position_id), false) => ports.reads.binding(&actor.company_id, position_id).await?,
        _ => None,
    };
    let save_position = match &input.position_id {
        Some(position_id) => {
            ports
                .reads
                .save_position(&actor.company_id, position_id)
                .await?
        }
        None => None,
    };
    let settings = if submit {
        ports.reads.settings_def(&actor.company_id).await?
    } else {
        None
    };
    let retirement = submit && input.departure_reason == "retirement";
    let manager_user = if retirement {
        ports
            .reads
            .manager_user(&input.engagement_id, &actor.company_id)
            .await?
    } else {
        None
    };
    let mut eligible = [false; 6];
    if retirement {
        let owners: [Option<String>; 6] = [
            Some(actor.user_id.clone()),
            manager_user.clone(),
            input.clearance_owners.equipment.clone(),
            settings.as_ref().and_then(|s| s.it_assignee_id.clone()),
            input.clearance_owners.payroll.clone(),
            input.clearance_owners.finance.clone(),
        ];
        for (index, kind) in super::domain::CLEARANCE_KINDS.iter().enumerate() {
            if let Some(owner) = &owners[index] {
                eligible[index] = ports
                    .reads
                    .clearance_eligible(
                        &actor.company_id,
                        owner,
                        kind,
                        clearance_permission(kind),
                        now_ms,
                    )
                    .await?;
            }
        }
    }
    let mut plan = evaluate_save(
        actor,
        input,
        submit,
        placement_only,
        supersede,
        token,
        &record_id,
        SaveFacts {
            engagement: engagement.clone(),
            preview,
            current,
            active_case,
            protected_owner,
            binding,
            save_position,
            settings,
            manager_user,
            eligible,
        },
    )?;
    if retirement {
        for task in plan.clearance_tasks.iter_mut() {
            if let Some(owner) = task.owner.clone() {
                let notify_key = format!("{}-notification", task.task_id);
                let message = format!("{} · {}", task.label, engagement.legal_name);
                let planned = ports
                    .notify
                    .plan_retirement(&RetirementNotifyRequest {
                        actor,
                        key: &notify_key,
                        company_id: &actor.company_id,
                        owner: &owner,
                        task_id: &task.task_id,
                        message: &message,
                        now_ms,
                    })
                    .await?;
                task.notify = Some(planned);
            }
        }
    }
    Ok((plan, snapshot))
}

/// Retained `saveLifecycle` entry: gate, replay, prepare, commit.
#[allow(clippy::too_many_arguments)]
pub async fn save_case(
    ports: &CasePorts,
    actor: &LifecycleActor,
    input: &LifecycleInput,
    key: &str,
    submit: bool,
    token: Option<&Value>,
    placement_only: bool,
    supersede: Option<&SupersedeRef>,
    now_ms: i64,
) -> Result<SaveResult, BusinessError> {
    require_people_manage(actor)?;
    let record_id = save_record_id(input, key);
    let hash = save_hash(
        actor,
        input,
        submit,
        token,
        placement_only,
        supersede,
        &record_id,
    );
    if let Some(prior) = ports.unit.replay_case(key, &hash).await? {
        return Ok(prior);
    }
    let (plan, snapshot) = prepare_save_plan(
        ports,
        actor,
        input,
        submit,
        token,
        placement_only,
        supersede,
        key,
        now_ms,
    )
    .await?;
    ports
        .unit
        .commit_case(actor, &plan, &snapshot, key, &hash, now_ms)
        .await
}

/// Retained `previewPrepared` row mapping; domain failures become
/// blocker rows, unavailable faults propagate (retained rethrows
/// non-BusinessRuleError).
async fn preview_prepared_rows(
    ports: &CasePorts,
    actor: &LifecycleActor,
    prepared: &[super::domain::PreparedItem],
    now_ms: i64,
) -> Result<Vec<BatchItemPreview>, BusinessError> {
    let mut rows = Vec::with_capacity(prepared.len());
    for item in prepared {
        match item {
            super::domain::PreparedItem::Error {
                engagement_id,
                error,
            } => rows.push(BatchItemPreview {
                engagement_id: engagement_id.clone(),
                ready: false,
                blockers: vec![error.clone()],
                token: None,
                legacy_case_to_supersede: None,
                affected_people: None,
            }),
            super::domain::PreparedItem::Ready {
                engagement_id,
                input,
            } => match preview_internal(ports, actor, input, true, now_ms).await {
                Ok((preview, _)) => rows.push(BatchItemPreview {
                    engagement_id: engagement_id.clone(),
                    ready: preview.ready,
                    blockers: preview.blockers,
                    token: Some(preview.token),
                    legacy_case_to_supersede: Some(preview.legacy_case_to_supersede),
                    affected_people: Some(preview.affected_people.len()),
                }),
                Err(error) if error.kind == FailureKind::Unavailable => {
                    return Err(error);
                }
                Err(error) => rows.push(BatchItemPreview {
                    engagement_id: engagement_id.clone(),
                    ready: false,
                    blockers: vec![error.message.to_owned()],
                    token: None,
                    legacy_case_to_supersede: None,
                    affected_people: None,
                }),
            },
        }
    }
    Ok(rows)
}

fn row_tokens(rows: &[BatchItemPreview]) -> Vec<Option<String>> {
    rows.iter().map(|r| r.token.clone()).collect()
}

/// Retained `previewPlacementBatch`.
pub async fn preview_batch(
    ports: &CasePorts,
    actor: &LifecycleActor,
    input: &BatchInput,
    now_ms: i64,
) -> Result<BatchPreview, BusinessError> {
    require_batch_authority(actor)?;
    let people = ports.reads.batch_people(&actor.company_id).await?;
    let positions = ports.reads.batch_positions(&actor.company_id).await?;
    let prepared = prepare_batch_items(input, &people, &positions);
    let mut rows = preview_prepared_rows(ports, actor, &prepared, now_ms).await?;
    for (item, row) in input.items.iter().zip(rows.iter_mut()) {
        if let Some(Some(legacy)) = &row.legacy_case_to_supersede {
            let acknowledged = &item.supersede;
            let confirmed = acknowledged
                .as_ref()
                .is_some_and(|s| s.id == legacy.id && s.expected_version == legacy.version);
            if !confirmed {
                row.ready = false;
                row.blockers
                    .push("Confirm the older request before scheduling this employee.".into());
            }
        }
    }
    let ready = rows.iter().all(|r| r.ready);
    let token = if ready {
        Some(batch_token(input, &row_tokens(&rows)))
    } else {
        None
    };
    Ok(BatchPreview {
        ready,
        items: rows,
        token,
    })
}

async fn submit_batch_inner(
    ports: &CasePorts,
    actor: &LifecycleActor,
    input: &BatchInput,
    token: &str,
    key: &str,
    now_ms: i64,
) -> Result<BatchResult, BusinessError> {
    let people = ports.reads.batch_people(&actor.company_id).await?;
    let positions = ports.reads.batch_positions(&actor.company_id).await?;
    let prepared = prepare_batch_items(input, &people, &positions);
    let rows = preview_prepared_rows(ports, actor, &prepared, now_ms).await?;
    let legacy_mismatch = rows.iter().zip(input.items.iter()).any(|(row, item)| {
        match &row.legacy_case_to_supersede {
            Some(Some(legacy)) => !item
                .supersede
                .as_ref()
                .is_some_and(|s| s.id == legacy.id && s.expected_version == legacy.version),
            _ => false,
        }
    });
    if rows.iter().any(|r| !r.ready)
        || legacy_mismatch
        || token != batch_token(input, &row_tokens(&rows))
    {
        return Err(batch_preview_changed());
    }
    let mut children: Vec<BatchChildPlan> = Vec::with_capacity(prepared.len());
    for (index, (prepared_item, row)) in prepared.iter().zip(rows.iter()).enumerate() {
        let (prepared_input, _engagement_id) = match prepared_item {
            super::domain::PreparedItem::Ready {
                engagement_id,
                input,
            } => (input, engagement_id),
            super::domain::PreparedItem::Error { .. } => {
                return Err(batch_preview_changed());
            }
        };
        let Some(row_token) = &row.token else {
            return Err(batch_preview_changed());
        };
        let child_key = format!("placement-batch:{}:{}", &sha256_hex(key)[..32], index);
        let token_value = Value::String(row_token.clone());
        let supersede = input.items[index].supersede.as_ref();
        let child_record_id = save_record_id(prepared_input, &child_key);
        let child_hash = save_hash(
            actor,
            prepared_input,
            true,
            Some(&token_value),
            true,
            supersede,
            &child_record_id,
        );
        let (plan, snapshot) = prepare_save_plan(
            ports,
            actor,
            prepared_input,
            true,
            Some(&token_value),
            true,
            supersede,
            &child_key,
            now_ms,
        )
        .await?;
        children.push(BatchChildPlan {
            plan,
            key: child_key,
            org_snapshot: snapshot,
            hash: child_hash,
        });
    }
    let record_id = format!("placement-batch-{key}");
    let payload = format!(
        "{{\"input\":{},\"token\":{}}}",
        super::domain::batch_input_json(input),
        serde_json::to_string(token).unwrap_or_else(|_| "\"\"".into()),
    );
    let hash = request_hash(actor, OP_BATCH_SUBMIT, &record_id, &payload);
    ports
        .unit
        .commit_batch(actor, children, key, &record_id, &hash, now_ms)
        .await
}

/// Retained `submitPlacementBatch`: authority, key gate, replay,
/// then one transaction (prepared in `submit_batch_inner`, mapped
/// here: unavailable faults become `BATCH_CHANGED`).
pub async fn submit_batch(
    ports: &CasePorts,
    actor: &LifecycleActor,
    input: &BatchInput,
    token: &str,
    key: &str,
    now_ms: i64,
) -> Result<BatchResult, BusinessError> {
    require_batch_authority(actor)?;
    batch_key_gate(key)?;
    let record_id = format!("placement-batch-{key}");
    let payload = format!(
        "{{\"input\":{},\"token\":{}}}",
        super::domain::batch_input_json(input),
        serde_json::to_string(token).unwrap_or_else(|_| "\"\"".into()),
    );
    let hash = request_hash(actor, OP_BATCH_SUBMIT, &record_id, &payload);
    if let Some(prior) = ports.unit.replay_batch(key, &hash).await? {
        return Ok(prior);
    }
    match submit_batch_inner(ports, actor, input, token, key, now_ms).await {
        Ok(result) => Ok(result),
        Err(error) if error.kind == FailureKind::Unavailable => Err(batch_changed()),
        Err(error) => Err(error),
    }
}

/// Retained `completePreparationTask`: pure delegation to the
/// native Calendar `task.complete` command port.
pub async fn complete_task(
    ports: &CasePorts,
    actor: &LifecycleActor,
    task_id: &str,
    expected_version: i64,
    key: &str,
) -> Result<TaskResult, BusinessError> {
    ports
        .calendar
        .complete(actor, task_id, expected_version, key)
        .await
}
