//! Purchase/authority read scopes and deferred recheck for the scheduled
//! Staff Work alert sweep. Composition layer of the retired TS
//! `work-task-alert-purchases` / Projects `scheduled-tasks` adapters: the
//! Operations owner still owns task rows and notification inserts
//! ([`PgStaffTasks`]); this wrapper adds the enforced-mode recipient scope
//! before the owner's bounded read and the per-recipient source/authority
//! recheck after each staged notice, on the same serializable unit.
//!
//! Ports used: Commercial `PgCapabilityDecisionReader` (settle-existing),
//! Collaboration `work_task_requires_paid_social`. Retained TS-only policy
//! fragments with no Rust public surface (`sourceAccessSql`,
//! `projectSocialSourceReadPolicy`, Workflow `participantSql`) are
//! approximated by the assignment/person/conversation predicates below;
//! pending-instance approver recipients beyond the row's named approvers
//! are not widened.
use erpx_collaboration_server::public::work_task_social_classifier::work_task_requires_paid_social;
use erpx_commercial_server::public::{
    capability_decision::PgCapabilityDecisionReader,
    purchases::{CommercialCatalogue, PackageEnforcementMode, current_package_catalogue},
};
use erpx_operations_server::public::staff_tasks::{
    AlertPlan, AlertTask, DelegateTaskPlan, DelegationFact, DelegationHistoryRow, PgStaffTasks,
    RevokeDelegationPlan, SaveTaskPlan, StaffTaskActor, StaffTaskFuture, StaffTaskRepository,
    StoredTaskReceipt, TaskReceipt, TaskRow, TransitionTaskPlan,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, TimestampMillis,
};
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;

pub(crate) type Error = PgTransactionError<BusinessError>;

const PROJECT_CAPS: [&str; 2] = ["projects.wbs", "projects.tasks"];
const PAGE: i64 = 501;

/// Development-rollout package switch mirroring the TS boundary, including
/// the runtime-env default: unset `ERPX_ENVIRONMENT` is local outside
/// production and production otherwise.
pub(crate) fn alert_package_mode(
    key: &str,
    production: bool,
) -> Result<PackageEnforcementMode, BusinessError> {
    let raw = std::env::var(key).unwrap_or_else(|_| "disabled".to_owned());
    let mode = match raw.as_str() {
        "disabled" => PackageEnforcementMode::Disabled,
        "shadow" => PackageEnforcementMode::Shadow,
        "enforced" => PackageEnforcementMode::Enforced,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != PackageEnforcementMode::Disabled {
        let environment = std::env::var("ERPX_ENVIRONMENT")
            .unwrap_or_else(|_| if production { "production" } else { "local" }.to_owned());
        if environment != "local" {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_ENVIRONMENT",
                "Package enforcement is unavailable in this environment.",
            ));
        }
    }
    Ok(mode)
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "STAFF_TASK_ALERTS_UNAVAILABLE",
        "The scheduled Staff Work alert sweep is unavailable.",
    )
    .into()
}

fn source_changed(project: bool) -> Error {
    if project {
        BusinessError::new(
            FailureKind::Conflict,
            "PROJECT_ALERT_SOURCE_CHANGED",
            "The queued Project task source changed before alert commit.",
        )
    } else {
        BusinessError::new(
            FailureKind::Conflict,
            "WORK_ALERT_SOURCE_CHANGED",
            "The original queued Work task source changed before alert commit.",
        )
    }
    .into()
}

fn authority_changed(project: bool) -> Error {
    if project {
        BusinessError::new(
            FailureKind::Forbidden,
            "PROJECT_ALERT_AUTHORITY_CHANGED",
            "The current Project alert recipient authority changed.",
        )
    } else {
        BusinessError::new(
            FailureKind::Forbidden,
            "WORK_ALERT_AUTHORITY_CHANGED",
            "The current original Work alert recipient authority changed.",
        )
    }
    .into()
}

/// A deferred owner effect (or its audit guard) rejected during flush: keep
/// the database code/message (e.g. the 23514 purchase-history guard) verbatim
/// in the static BusinessError contract.
fn flush_error(error: sqlx::Error) -> Error {
    if let sqlx::Error::Database(database) = &error
        && database.code().as_deref() == Some("23514")
    {
        let message = if database
            .message()
            .contains("PACKAGE_HISTORY_CURRENT_AUDIT_REQUIRED")
        {
            "PACKAGE_HISTORY_CURRENT_AUDIT_REQUIRED"
        } else {
            "A deferred purchase-history guard rejected the alert sweep."
        };
        return BusinessError::new(FailureKind::Conflict, "23514", message).into();
    }
    unavailable()
}

// Owner base read plus template/owner columns the scopes need; the scope
// filter itself runs in Rust per row before the 501-row return cap, paging
// the owner query so unpurchased rows never consume the bounded cohort.
const ALERT_ROWS_SQL: &str = "SELECT t.id,t.company_id,t.title,t.due_at,t.version,t.assignee_user_id,\
 t.creator_user_id,t.project_id,t.template_id,p.owner_user_id project_owner_id,d.delegate_user_id,\
 (SELECT coalesce(jsonb_agg(DISTINCT user_id),'[]'::jsonb) \
   FROM (SELECT jsonb_array_elements_text(t.start_approvers_json::jsonb) user_id \
         UNION SELECT jsonb_array_elements_text(t.completion_approvers_json::jsonb) user_id) u)::text approvers \
 FROM staff_tasks t \
 LEFT JOIN staff_projects p ON p.id=t.project_id AND p.company_id=t.company_id \
 LEFT JOIN LATERAL (SELECT sd.delegate_user_id FROM staff_task_delegations sd \
   WHERE sd.task_id=t.id AND sd.company_id=t.company_id AND sd.status='active' \
     AND sd.starts_at<=$3 AND sd.expires_at>$3 \
   ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1) d ON TRUE \
 WHERE t.state NOT IN ('completed','cancelled') AND t.due_at IS NOT NULL \
   AND t.due_at<=$2 ORDER BY t.due_at,t.id LIMIT $4 OFFSET $5";

// Exact retired TS image literals (native read plans), placeholders bound.
const WORK_IMAGE_SQL: &str = "SELECT jsonb_build_object('task',to_jsonb(t),'template',(SELECT to_jsonb(template) FROM routine_templates template WHERE template.id=t.template_id AND template.company_id=t.company_id),'schedule',(SELECT to_jsonb(schedule) FROM routine_schedules schedule WHERE schedule.id=t.schedule_id AND schedule.company_id=t.company_id),'delegations',(SELECT jsonb_agg(to_jsonb(delegation) ORDER BY delegation.id) FROM staff_task_delegations delegation WHERE delegation.task_id=t.id AND delegation.company_id=t.company_id),'approval',(SELECT jsonb_agg(jsonb_build_object('instance',to_jsonb(instance),'steps',(SELECT jsonb_agg(to_jsonb(step) ORDER BY step.id) FROM (SELECT * FROM approval_steps) step WHERE step.instance_id=instance.id),'decisions',(SELECT jsonb_agg(to_jsonb(decision) ORDER BY decision.id) FROM (SELECT * FROM approval_decisions) decision WHERE decision.instance_id=instance.id)) ORDER BY instance.id) FROM (SELECT * FROM approval_instances WHERE record_type='task') instance WHERE instance.record_id=t.id AND instance.company_id=t.company_id))::text image FROM staff_tasks t WHERE t.id=$1 AND t.company_id=$2";
const PROJECT_IMAGE_SQL: &str = "SELECT jsonb_build_object('task',to_jsonb(t),'project',(SELECT to_jsonb(p) FROM staff_projects p WHERE p.id=t.project_id AND p.company_id=t.company_id),'delegations',(SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM staff_task_delegations d WHERE d.task_id=t.id AND d.company_id=t.company_id),'approval',(SELECT jsonb_agg(jsonb_build_object('instance',to_jsonb(i),'steps',(SELECT jsonb_agg(to_jsonb(s) ORDER BY s.id) FROM approval_steps s WHERE s.instance_id=i.id)) ORDER BY i.id) FROM approval_instances i WHERE i.record_type='task' AND i.record_id=t.id AND i.company_id=t.company_id),'origin',(SELECT jsonb_agg(jsonb_build_object('origin',to_jsonb(o),'post',to_jsonb(p)) ORDER BY o.post_id) FROM social_task_origins o LEFT JOIN social_posts p ON p.id=o.post_id WHERE o.task_id=t.id))::text image FROM staff_tasks t WHERE t.id=$1 AND t.company_id=$2";
const SOCIAL_IMAGE_SQL: &str = "SELECT concat_ws('|',\
 (SELECT coalesce(jsonb_agg(to_jsonb(p) ORDER BY p.id),'null'::jsonb)::text FROM social_posts p JOIN social_task_origins o ON o.post_id=p.id WHERE o.task_id=$1),\
 (SELECT coalesce(jsonb_agg(to_jsonb(o) ORDER BY o.post_id),'null'::jsonb)::text FROM social_task_origins o WHERE o.task_id=$1),\
 (SELECT coalesce(jsonb_agg(to_jsonb(s) ORDER BY s.post_id,s.ordinal),'null'::jsonb)::text FROM social_post_sources s JOIN social_task_origins o ON o.post_id=s.post_id WHERE o.task_id=$1))";

const PROJECT_AUTHORITY_SQL: &str = "SELECT a.id,a.version::bigint FROM assignments a \
 WHERE a.company_id=$1 AND iam_same_person(a.user_id,$2,$1) \
   AND iam_assignment_active(a.id,$3) AND iam_principal_active(a.user_id,a.company_id,$3) \
   AND iam_role_allows(a.role,$1,'records.read') ORDER BY a.id";

const WORK_AUTHORITY_SQL: &str = "SELECT a.id,a.version::bigint FROM assignments a \
 WHERE a.company_id=$1 AND iam_same_person(a.user_id,$2,$1) \
   AND iam_assignment_active(a.id,$3) AND iam_principal_active(a.user_id,a.company_id,$3) \
   AND (to_regclass('public.iam_roles') IS NULL OR EXISTS(SELECT 1 FROM iam_roles r \
     WHERE r.id=a.role AND r.company_id IN ('*',$1) AND r.status='active')) \
   AND EXISTS(SELECT 1 FROM hr_people pe JOIN hr_engagements en \
        ON en.person_id=pe.id AND en.company_id=pe.company_id \
     WHERE pe.company_id=$1 AND pe.status='active' AND pe.merged_into_id IS NULL \
       AND iam_same_person(pe.user_id,a.user_id,$1) AND en.status='active' \
       AND en.start_date<=to_char(to_timestamp($3/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD') \
       AND (en.end_date IS NULL OR en.end_date>=to_char(to_timestamp($3/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD')) \
       AND (a.scope_kind='holding' \
         OR a.scope_kind='branch' AND a.scope_node_id=en.branch_id \
         OR a.scope_kind='department' AND a.scope_node_id=en.department_id)) \
   AND (NOT EXISTS(SELECT 1 FROM social_task_origins o WHERE o.task_id=$4) \
     OR EXISTS(SELECT 1 FROM social_task_origins o JOIN social_posts p ON p.id=o.post_id \
       WHERE o.task_id=$4 AND p.company_id=$1 AND p.state='published' AND ( \
         iam_same_person(p.author_id,$2,$1) \
         OR EXISTS(SELECT 1 FROM social_post_sources s \
             JOIN staff_project_members m ON m.project_id=s.source_id \
           WHERE s.post_id=p.id AND s.source_kind='staff_project' \
             AND iam_same_person(m.user_id,$2,$1))))) \
 ORDER BY a.id";

/// Enforced-mode scope state, split from the connection field so helpers can
/// borrow the unit and this state independently.
struct ScopeState {
    projects_mode: PackageEnforcementMode,
    apps_mode: PackageEnforcementMode,
    catalogue: Option<CommercialCatalogue>,
    production: bool,
    now: i64,
    settle: BTreeMap<(String, String), bool>,
    social: BTreeMap<String, bool>,
}

impl ScopeState {
    fn enforced(&self) -> bool {
        self.projects_mode == PackageEnforcementMode::Enforced
            || self.apps_mode == PackageEnforcementMode::Enforced
    }

    async fn settle_existing(
        &mut self,
        connection: &mut PgConnection,
        company_id: &str,
        capability: &str,
        mode: PackageEnforcementMode,
    ) -> Result<bool, Error> {
        let key = (company_id.to_owned(), capability.to_owned());
        if let Some(value) = self.settle.get(&key) {
            return Ok(*value);
        }
        let Some(catalogue) = self.catalogue.as_ref() else {
            return Err(unavailable());
        };
        let now = self.now;
        let company = CompanyId::new(company_id.to_owned()).map_err(|_| unavailable())?;
        let access = PgCapabilityDecisionReader::new(company, connection, catalogue)
            .access(capability, mode, TimestampMillis::new(now))
            .await?;
        self.settle.insert(key, access.settle_existing);
        Ok(access.settle_existing)
    }

    async fn purchased(
        &mut self,
        connection: &mut PgConnection,
        company_id: &str,
        capabilities: &[&str],
        mode: PackageEnforcementMode,
    ) -> Result<bool, Error> {
        for capability in capabilities {
            if !self
                .settle_existing(connection, company_id, capability, mode)
                .await?
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    async fn paid_social(
        &mut self,
        connection: &mut PgConnection,
        company_id: &str,
        task_id: &str,
    ) -> Result<bool, Error> {
        if let Some(value) = self.social.get(task_id) {
            return Ok(*value);
        }
        let company = CompanyId::new(company_id.to_owned()).map_err(|_| unavailable())?;
        let task = RecordId::new(task_id.to_owned()).map_err(|_| unavailable())?;
        let value = work_task_requires_paid_social(connection, &company, &task).await?;
        self.social.insert(task_id.to_owned(), value);
        Ok(value)
    }

    async fn project_feature_released(
        &self,
        connection: &mut PgConnection,
        company_id: &str,
    ) -> Result<bool, Error> {
        if !self.production {
            return Ok(true);
        }
        Ok(sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM company_feature_rollouts \
             WHERE company_id=$1 AND module_id='projects' AND rollout_state='pilot')",
        )
        .bind(company_id)
        .fetch_one(connection)
        .await?)
    }

    async fn row_allows(
        &mut self,
        connection: &mut PgConnection,
        task: &AlertTask,
        template_id: &Option<String>,
    ) -> Result<bool, Error> {
        let overdue = task.due_at < self.now;
        if task.project_id.is_some() {
            if self.projects_mode != PackageEnforcementMode::Enforced {
                return Ok(true);
            }
            if !self
                .project_feature_released(connection, &task.company_id)
                .await?
            {
                return Ok(false);
            }
            if !self
                .purchased(connection, &task.company_id, &PROJECT_CAPS, self.projects_mode)
                .await?
            {
                return Ok(false);
            }
            for user in recipients(task, overdue) {
                if !authority_candidates(
                    connection,
                    true,
                    &task.company_id,
                    &user,
                    &task.id,
                    self.now,
                )
                .await?
                .is_empty()
                {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        if self.apps_mode != PackageEnforcementMode::Enforced {
            return Ok(true);
        }
        let mut capabilities: Vec<&str> = vec!["work.actions"];
        if template_id.as_deref().is_some_and(|id| !id.is_empty()) {
            capabilities.push("work.advanced-routines");
        }
        if self
            .paid_social(connection, &task.company_id, &task.id)
            .await?
        {
            capabilities.push("work.social");
        }
        if !self
            .purchased(connection, &task.company_id, &capabilities, self.apps_mode)
            .await?
        {
            return Ok(false);
        }
        for user in recipients(task, overdue) {
            if !authority_candidates(
                connection,
                false,
                &task.company_id,
                &user,
                &task.id,
                self.now,
            )
            .await?
            .is_empty()
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

async fn authority_candidates(
    connection: &mut PgConnection,
    project: bool,
    company_id: &str,
    user_id: &str,
    task_id: &str,
    now: i64,
) -> Result<Vec<(String, i64)>, Error> {
    if project {
        Ok(sqlx::query_as(PROJECT_AUTHORITY_SQL)
            .bind(company_id)
            .bind(user_id)
            .bind(now)
            .fetch_all(connection)
            .await?)
    } else {
        Ok(sqlx::query_as(WORK_AUTHORITY_SQL)
            .bind(company_id)
            .bind(user_id)
            .bind(now)
            .bind(task_id)
            .fetch_all(connection)
            .await?)
    }
}

fn recipients(task: &AlertTask, overdue: bool) -> Vec<String> {
    let mut recipients = vec![task.assignee_user_id.clone()];
    if let Some(delegate) = &task.delegate_user_id {
        recipients.push(delegate.clone());
    }
    if overdue {
        recipients.push(task.creator_user_id.clone());
        if let Some(owner) = &task.project_owner_id {
            recipients.push(owner.clone());
        }
    }
    recipients.extend(task.approvers.iter().cloned());
    recipients.retain(|user| !user.is_empty());
    recipients.sort();
    recipients.dedup();
    recipients
}

async fn image(
    connection: &mut PgConnection,
    project: bool,
    task_id: &str,
    company_id: &str,
) -> Result<Option<String>, Error> {
    Ok(sqlx::query_scalar(if project {
        PROJECT_IMAGE_SQL
    } else {
        WORK_IMAGE_SQL
    })
    .bind(task_id)
    .bind(company_id)
    .fetch_optional(connection)
    .await?)
}

async fn flush(connection: &mut PgConnection) -> Result<(), Error> {
    sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
        .execute(connection)
        .await
        .map_err(flush_error)?;
    Ok(())
}

/// Owner repository plus the composition-owned alert scopes. In disabled
/// mode every call delegates untouched, preserving the owner sweep exactly.
pub(crate) struct AlertRepository<'c> {
    connection: &'c mut PgConnection,
    scope: ScopeState,
    selected: BTreeMap<String, AlertTask>,
    templates: BTreeMap<String, Option<String>>,
}

impl<'c> AlertRepository<'c> {
    pub(crate) fn new(
        connection: &'c mut PgConnection,
        projects_mode: PackageEnforcementMode,
        apps_mode: PackageEnforcementMode,
        now: i64,
        production: bool,
    ) -> Self {
        let catalogue = if projects_mode == PackageEnforcementMode::Disabled
            && apps_mode == PackageEnforcementMode::Disabled
        {
            None
        } else {
            current_package_catalogue().ok()
        };
        Self {
            connection,
            scope: ScopeState {
                projects_mode,
                apps_mode,
                catalogue,
                production,
                now,
                settle: BTreeMap::new(),
                social: BTreeMap::new(),
            },
            selected: BTreeMap::new(),
            templates: BTreeMap::new(),
        }
    }

    async fn stage_project(
        &mut self,
        plan: &AlertPlan,
        selected: &AlertTask,
    ) -> Result<bool, Error> {
        let (project_id, before) = {
            let row = sqlx::query(
                "SELECT t.project_id,t.version,t.title,t.due_at,t.assignee_user_id,\
                 t.creator_user_id,t.state,p.owner_user_id project_owner_id \
                 FROM staff_tasks t LEFT JOIN staff_projects p \
                   ON p.id=t.project_id AND p.company_id=t.company_id \
                 WHERE t.id=$1 AND t.company_id=$2",
            )
            .bind(&plan.task_id)
            .bind(&plan.company_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            let Some(row) = row else {
                return Ok(false);
            };
            let project_id: Option<String> = row.try_get("project_id")?;
            if row.try_get::<i64, _>("version")? != plan.version
                || matches!(
                    row.try_get::<String, _>("state")?.as_str(),
                    "completed" | "cancelled"
                )
                || project_id != selected.project_id
                || row.try_get::<Option<String>, _>("project_owner_id")?
                    != selected.project_owner_id
                || row.try_get::<String, _>("title")? != selected.title
                || row.try_get::<i64, _>("due_at")? != selected.due_at
                || row.try_get::<String, _>("assignee_user_id")? != selected.assignee_user_id
                || row.try_get::<String, _>("creator_user_id")? != selected.creator_user_id
            {
                return Ok(false);
            }
            let before = image(
                &mut *self.connection,
                true,
                &plan.task_id,
                &plan.company_id,
            )
            .await?;
            (project_id, before)
        };
        let mut assignment: Option<(String, i64)> = None;
        if project_id.is_some() {
            if !self
                .scope
                .purchased(
                    &mut *self.connection,
                    &plan.company_id,
                    &PROJECT_CAPS,
                    self.scope.projects_mode,
                )
                .await?
            {
                return Ok(false);
            }
            let candidates = authority_candidates(
                &mut *self.connection,
                true,
                &plan.company_id,
                &plan.user_id,
                &plan.task_id,
                self.scope.now,
            )
            .await?;
            assignment = candidates.into_iter().next();
            if assignment.is_none() {
                return Ok(false);
            }
        }
        let inserted = PgStaffTasks::new(&mut *self.connection)
            .stage_alert(plan.clone())
            .await?;
        flush(&mut *self.connection).await?;
        let after = image(
            &mut *self.connection,
            true,
            &plan.task_id,
            &plan.company_id,
        )
        .await?;
        if before.is_none() || before != after {
            return Err(source_changed(true));
        }
        if let Some(pin) = assignment {
            let candidates = authority_candidates(
                &mut *self.connection,
                true,
                &plan.company_id,
                &plan.user_id,
                &plan.task_id,
                self.scope.now,
            )
            .await?;
            if !candidates.contains(&pin) {
                return Err(authority_changed(true));
            }
        }
        Ok(inserted)
    }

    async fn stage_work(&mut self, plan: &AlertPlan, selected: &AlertTask) -> Result<bool, Error> {
        let (project_id, template_id, before, social_before) = {
            let row = sqlx::query(
                "SELECT t.project_id,t.template_id,t.version,t.title,t.due_at,t.assignee_user_id,\
                 t.creator_user_id,t.state,(SELECT sd.delegate_user_id FROM staff_task_delegations sd \
                   WHERE sd.task_id=t.id AND sd.company_id=t.company_id AND sd.status='active' \
                     AND sd.starts_at<=$3 AND sd.expires_at>$3 \
                   ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1) delegate_user_id \
                 FROM staff_tasks t WHERE t.id=$1 AND t.company_id=$2",
            )
            .bind(&plan.task_id)
            .bind(&plan.company_id)
            .bind(self.scope.now)
            .fetch_optional(&mut *self.connection)
            .await?;
            let Some(row) = row else {
                return Ok(false);
            };
            if row.try_get::<i64, _>("version")? != plan.version
                || matches!(
                    row.try_get::<String, _>("state")?.as_str(),
                    "completed" | "cancelled"
                )
                || row.try_get::<Option<String>, _>("project_id")? != selected.project_id
                || row.try_get::<String, _>("title")? != selected.title
                || row.try_get::<i64, _>("due_at")? != selected.due_at
                || row.try_get::<String, _>("assignee_user_id")? != selected.assignee_user_id
                || row.try_get::<String, _>("creator_user_id")? != selected.creator_user_id
                || row.try_get::<Option<String>, _>("delegate_user_id")?
                    != selected.delegate_user_id
            {
                return Ok(false);
            }
            let project_id: Option<String> = row.try_get("project_id")?;
            let template_id: Option<String> = row.try_get("template_id")?;
            let before =
                image(&mut *self.connection, false, &plan.task_id, &plan.company_id).await?;
            let social_before: Option<String> = sqlx::query_scalar(SOCIAL_IMAGE_SQL)
                .bind(&plan.task_id)
                .fetch_optional(&mut *self.connection)
                .await?;
            (project_id, template_id, before, social_before)
        };
        let mut assignment: Option<(String, i64)> = None;
        if project_id.is_none() {
            let mut capabilities: Vec<&str> = vec!["work.actions"];
            if template_id.as_deref().is_some_and(|id| !id.is_empty()) {
                capabilities.push("work.advanced-routines");
            }
            if self
                .scope
                .paid_social(
                    &mut *self.connection,
                    &plan.company_id,
                    &plan.task_id,
                )
                .await?
            {
                capabilities.push("work.social");
            }
            if !self
                .scope
                .purchased(
                    &mut *self.connection,
                    &plan.company_id,
                    &capabilities,
                    self.scope.apps_mode,
                )
                .await?
            {
                return Ok(false);
            }
            let candidates = authority_candidates(
                &mut *self.connection,
                false,
                &plan.company_id,
                &plan.user_id,
                &plan.task_id,
                self.scope.now,
            )
            .await?;
            assignment = candidates.into_iter().next();
            if assignment.is_none() {
                return Ok(false);
            }
        }
        let inserted = PgStaffTasks::new(&mut *self.connection)
            .stage_alert(plan.clone())
            .await?;
        flush(&mut *self.connection).await?;
        let after = image(
            &mut *self.connection,
            false,
            &plan.task_id,
            &plan.company_id,
        )
        .await?;
        let social_after: Option<String> = sqlx::query_scalar(SOCIAL_IMAGE_SQL)
            .bind(&plan.task_id)
            .fetch_optional(&mut *self.connection)
            .await?;
        if before.is_none() || before != after || social_before != social_after {
            return Err(source_changed(false));
        }
        if let Some(pin) = assignment {
            let candidates = authority_candidates(
                &mut *self.connection,
                false,
                &plan.company_id,
                &plan.user_id,
                &plan.task_id,
                self.scope.now,
            )
            .await?;
            if !candidates.contains(&pin) {
                return Err(authority_changed(false));
            }
        }
        Ok(inserted)
    }
}

impl StaffTaskRepository for AlertRepository<'_> {
    type Error = Error;

    fn connection(&mut self) -> Option<&mut PgConnection> {
        Some(&mut *self.connection)
    }

    fn stored_receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> StaffTaskFuture<'a, Option<StoredTaskReceipt>, Self::Error> {
        Box::pin(async move {
            PgStaffTasks::new(&mut *self.connection)
                .stored_receipt(key)
                .await
        })
    }

    fn task<'a>(
        &'a mut self,
        actor: &'a StaffTaskActor,
        id: &'a str,
        now: i64,
    ) -> StaffTaskFuture<'a, Option<TaskRow>, Self::Error> {
        Box::pin(async move {
            PgStaffTasks::new(&mut *self.connection)
                .task(actor, id, now)
                .await
        })
    }

    fn list<'a>(
        &'a mut self,
        actor: &'a StaffTaskActor,
        project_id: Option<&'a str>,
    ) -> StaffTaskFuture<'a, Vec<TaskRow>, Self::Error> {
        Box::pin(async move {
            PgStaffTasks::new(&mut *self.connection)
                .list(actor, project_id)
                .await
        })
    }

    fn delegation<'a>(
        &'a mut self,
        company_id: &'a str,
        task_id: &'a str,
        delegation_id: &'a str,
        now: i64,
    ) -> StaffTaskFuture<'a, Option<DelegationFact>, Self::Error> {
        Box::pin(async move {
            PgStaffTasks::new(&mut *self.connection)
                .delegation(company_id, task_id, delegation_id, now)
                .await
        })
    }

    fn delegation_history<'a>(
        &'a mut self,
        company_id: &'a str,
        task_id: &'a str,
    ) -> StaffTaskFuture<'a, Vec<DelegationHistoryRow>, Self::Error> {
        Box::pin(async move {
            PgStaffTasks::new(&mut *self.connection)
                .delegation_history(company_id, task_id)
                .await
        })
    }

    fn save<'a>(&'a mut self, plan: SaveTaskPlan) -> StaffTaskFuture<'a, TaskReceipt, Self::Error> {
        Box::pin(async move {
            PgStaffTasks::new(&mut *self.connection)
                .save(plan)
                .await
        })
    }

    fn transition<'a>(
        &'a mut self,
        plan: TransitionTaskPlan,
    ) -> StaffTaskFuture<'a, TaskReceipt, Self::Error> {
        Box::pin(async move {
            PgStaffTasks::new(&mut *self.connection)
                .transition(plan)
                .await
        })
    }

    fn delegate<'a>(
        &'a mut self,
        plan: DelegateTaskPlan,
    ) -> StaffTaskFuture<'a, TaskReceipt, Self::Error> {
        Box::pin(async move {
            PgStaffTasks::new(&mut *self.connection)
                .delegate(plan)
                .await
        })
    }

    fn revoke<'a>(
        &'a mut self,
        plan: RevokeDelegationPlan,
    ) -> StaffTaskFuture<'a, TaskReceipt, Self::Error> {
        Box::pin(async move {
            PgStaffTasks::new(&mut *self.connection)
                .revoke(plan)
                .await
        })
    }

    fn alert_rows<'a>(
        &'a mut self,
        now: i64,
        warning_window_ms: i64,
    ) -> StaffTaskFuture<'a, Vec<AlertTask>, Self::Error> {
        Box::pin(async move {
            self.scope.now = now;
            if !self.scope.enforced() {
                return PgStaffTasks::new(&mut *self.connection)
                    .alert_rows(now, warning_window_ms)
                    .await;
            }
            let mut kept: Vec<AlertTask> = Vec::new();
            let mut offset: i64 = 0;
            loop {
                let rows = sqlx::query(ALERT_ROWS_SQL)
                    .bind(now)
                    .bind(now + warning_window_ms)
                    .bind(now)
                    .bind(PAGE)
                    .bind(offset)
                    .fetch_all(&mut *self.connection)
                    .await?;
                let fetched = rows.len() as i64;
                for row in rows {
                    let raw: Option<String> = row.try_get("approvers")?;
                    let approvers = raw
                        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
                        .unwrap_or_default();
                    let task = AlertTask {
                        id: row.try_get("id")?,
                        company_id: row.try_get("company_id")?,
                        title: row.try_get("title")?,
                        due_at: row.try_get("due_at")?,
                        version: row.try_get("version")?,
                        assignee_user_id: row.try_get("assignee_user_id")?,
                        creator_user_id: row.try_get("creator_user_id")?,
                        project_id: row.try_get("project_id")?,
                        project_owner_id: row.try_get("project_owner_id")?,
                        delegate_user_id: row.try_get("delegate_user_id")?,
                        approvers,
                    };
                    let template_id: Option<String> = row.try_get("template_id")?;
                    self.templates.insert(task.id.clone(), template_id.clone());
                    if self
                        .scope
                        .row_allows(&mut *self.connection, &task, &template_id)
                        .await?
                    {
                        self.selected.insert(task.id.clone(), task.clone());
                        kept.push(task);
                        if kept.len() as i64 > PAGE - 1 {
                            return Ok(kept);
                        }
                    }
                }
                if fetched < PAGE {
                    return Ok(kept);
                }
                offset += fetched;
            }
        })
    }

    fn stage_alert<'a>(&'a mut self, plan: AlertPlan) -> StaffTaskFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            let Some(selected) = self.selected.get(&plan.task_id).cloned() else {
                return PgStaffTasks::new(&mut *self.connection)
                    .stage_alert(plan)
                    .await;
            };
            if selected.project_id.is_some()
                && self.scope.projects_mode == PackageEnforcementMode::Enforced
            {
                return self.stage_project(&plan, &selected).await;
            }
            if self.scope.apps_mode == PackageEnforcementMode::Enforced {
                return self.stage_work(&plan, &selected).await;
            }
            if self.scope.projects_mode == PackageEnforcementMode::Enforced {
                return self.stage_project(&plan, &selected).await;
            }
            PgStaffTasks::new(&mut *self.connection)
                .stage_alert(plan)
                .await
        })
    }
}
