#[path = "handover_acknowledgement.rs"]
pub mod handover_acknowledgement;

use crate::business_http::BusinessScopeSlugs;
use erpx_assets_server::public::record_source as asset_source;
use erpx_collaboration_server::public::social_source_policy::{
    PostRead, SourceGuard, SourceItem, into_business as social_source_error, read_published_post,
    source_guard, source_hash,
};
use erpx_collaboration_server::public::staff_facts::readable_post;
use erpx_collaboration_server::public::task_source_origin::{
    TaskOriginBinding, bind_task_origin, into_business as task_origin_error,
};
use erpx_field_service_server::public::source_record::read_source_record;
use erpx_files_server::public::staff_task_attachments::{
    StaffTaskEvidenceBindingInput, bind_staff_task_evidence, task_attachments,
};
use erpx_identity_access_server::public::command_metadata::project_command_iam;
use erpx_identity_access_server::public::routine_owner::company_owner;
use erpx_identity_access_server::public::selected_command_authority::require_selected_actor_current;
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{CapturedHoldingMutation, parse_inbound_account_request, unique_request_header},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    operations_recipients::operations_recipient_allowed,
    staff_facts::same_person as identity_same_person,
    work_context::{
        ExpectedWorkSelection, HoldingWorkspaceRequest, WorkAssignmentFact, WorkScopeKind,
        WorkspaceLineageFact,
    },
};
use erpx_operations_server::public::field_exceptions::Exception;
use erpx_operations_server::public::field_policy::{
    OpenException as FieldOpenException, QueuePolicy,
};
use erpx_operations_server::public::operations_commands::{
    ChangePlan, CommandActor, CommandReceipt, OpenPlan, OperationsCommandFuture,
    OperationsCommandRepository, OperationsCommandSources, PolicyDraftPlan, PolicyReviewPlan,
    StoredReceipt, change_operations_exception, draft_operations_policy, open_operations_exception,
    review_operations_policy,
};
use erpx_operations_server::public::operations_http::{
    OperationsHttpBackend, OperationsHttpCommand, OperationsHttpCommandRequest,
    OperationsHttpFuture, OperationsHttpReadKind, OperationsHttpReadRequest,
    OperationsHttpResponse, OperationsHttpTarget,
};
use erpx_operations_server::public::queue_read::{
    OperationsPeopleDirectory, OperationsReadActor, PersonOption, operations_detail, operations_workspace,
};
use erpx_operations_server::public::staff_tasks::{
    ApprovalView, AttachmentRow, DecisionFact, NotifyStaffTaskApproval, PgStaffTaskSources,
    PgStaffTasks, PostFact, ProjectFact, RouteFact, StaffFact, StaffTaskActor,
    StaffTaskFactDelegates, StaffTaskFuture, StaffTaskRepository, StoredTaskReceipt, TaskAction,
    TaskDetail,
    TaskReceipt, TaskRow, TaskScope, assigned_tasks, delegate_task, list_tasks,
    lock_staff_task_sources, notify_staff_task_approval, reassign_task, reopen_task, reschedule_task,
    revoke_task_delegation, save_task, set_project_task, staff_task_work_rows, task_detail,
    task_record_id, task_timeline,
    transition_task, unblock_task,
};
use erpx_operations_server::public::staff_work_http::{
    StaffWorkHttpBackend, StaffWorkHttpCommand, StaffWorkHttpCommandRequest, StaffWorkHttpFuture,
    StaffWorkHttpReadKind, StaffWorkHttpReadRequest, StaffWorkHttpResponse,
};
use erpx_organization_server::public::sql_for as organization_sql_for;
use erpx_organization_server::public::staff_department_route::{
    DepartmentPersonFact, DepartmentRouteCheckFact, staff_department_route,
};
use erpx_people_payroll_server::public::staff_facts as people_staff_facts;
use erpx_pos_server::public::record_source as pos_source;
use erpx_projects_server::public::staff_facts::{
    SocialProjectAccess, social_project_reference, staff_project,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::record_source_contract::{
    SourceKind, SourceRecord, SourceReference,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId,
    IdentifierSource, RecordId, TimestampMillis,
};
use erpx_workflow_server::public::commands::{
    CommandActor as WorkflowCommandActor, CommandDisposition, CommandField,
    CommandJson as WorkflowCommandJson, PgCommandAuthority, WorkAuthority, WorkflowRequest,
};
use erpx_workflow_server::public::approval_decision_guards::ApprovalDecisionGuardFacts;
#[cfg(any(feature = "existing-business", feature = "field-service"))]
use erpx_workflow_server::public::approval_decision_guards::stage_and_execute_decision_guards;
use erpx_workflow_server::public::approval_open_guards::{ApprovalOpenGuardFacts, RouteGuardCheck};
#[cfg(any(feature = "existing-business", feature = "field-service"))]
use erpx_workflow_server::public::approval_open_guards::stage_and_execute_open_guards;
use erpx_workflow_server::public::approval_planning::current_approval;
use erpx_workflow_server::public::staff_approval::{
    CloseStaffApprovals, OpenStaffApproval, PrepareStaffDecision, StaffApprovalStep,
    ViewStaffApproval, close_staff_approvals, open_staff_approval, prepare_staff_decision,
    staff_approval_view,
};
use erpx_workflow_server::public::task_reroute::{
    TaskRerouteEligibility, TaskRerouteTaskRow, execute_task_reroute,
};
use serde_json::Value;
use sqlx::{Connection, PgConnection};
use std::collections::HashMap;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;
type ReceiptRow = (String, String, String, Option<String>, String, Option<String>);

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "OPERATIONS_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "OPERATIONS_UNAVAILABLE",
        "The Operations workspace is unavailable.",
    )
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "OPERATIONS_STATE_CHANGED",
        "Review the current exception state.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

async fn serializable_checked(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("OPERATIONS_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("OPERATIONS_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub(crate) struct OperationsSources;

impl HoldingWorkSourcePreparation for OperationsSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

/// Collaboration readable-post witness for Operations source
/// visibility (social-origin staff tasks), mirroring the existing
/// `StaffWorkFactDelegates::readable_post` body.
pub(crate) struct OperationsReadablePostAdapter;

impl erpx_operations_server::public::queue_read::OperationsReadablePost
    for OperationsReadablePostAdapter
{
    fn readable_post<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a erpx_operations_server::public::staff_tasks::StaffTaskActor,
        post_id: &'a str,
    ) -> erpx_operations_server::public::queue_read::OperationsReadFuture<
        'a,
        Option<()>,
        BusinessError,
    > {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(crate::operations::staff_source_required(
                    "TASK_COLLABORATION_POST_SOURCE_REQUIRED",
                    "Staff Work requires the current Collaboration post-read port, which composition has not mounted.",
                ));
            };
            Ok(readable_post(connection, &actor.company_id, &actor.user_id, post_id)
                .await?
                .map(|_| ()))
        })
    }
}

fn operations_renumber(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

fn operations_now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// DB-current assignment-grant re-proof for staff tasks: executes the
/// registered Records assignment-grant plan verbatim on the caller's
/// connection (binds `[assignment, company, user, role, now, now]`).
pub(crate) struct OperationsAssignmentGrantAdapter;

impl erpx_operations_server::public::queue_read::OperationsAssignmentGrant
    for OperationsAssignmentGrantAdapter
{
    fn assignment_grant<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        assignment_id: &'a str,
        company_id: &'a str,
        user_id: &'a str,
        role: &'a str,
        now: i64,
    ) -> erpx_operations_server::public::queue_read::OperationsReadFuture<
        'a,
        bool,
        BusinessError,
    > {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "OPERATIONS_ASSIGNMENT_GRANT_SOURCE_REQUIRED",
                    "Operations source visibility requires the current assignment-grant port, which composition has not mounted.",
                ));
            };
            let statement =
                erpx_records_server::public::native_records_read_sql::read_statement(
                    erpx_records_server::public::native_records_read_sql::RD_SOURCE_POLICY_ASSIGNMENT_GRANT,
                )
                .ok_or_else(|| {
                    BusinessError::new(
                        FailureKind::Unavailable,
                        "OPERATIONS_ASSIGNMENT_GRANT_SOURCE_REQUIRED",
                        "Operations source visibility requires the current assignment-grant port, which composition has not mounted.",
                    )
                })?;
            let row = sqlx::query(sqlx::AssertSqlSafe(operations_renumber(statement.sql)))
                .bind(assignment_id)
                .bind(company_id)
                .bind(user_id)
                .bind(role)
                .bind(now)
                .bind(now)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|error| business(PgTransactionError::from(error)))?;
            Ok(row.is_some())
        })
    }
}

/// Commercial purchase-history gates for Operations source visibility.
/// Each capability resolves through the Commercial catalogue reader in
/// the caller's unit; disabled mode grants without a read, shadow
/// observes (grants), enforced requires the history axis.
pub(crate) struct OperationsPurchaseHistoryAdapter {
    pub(crate) holding: HoldingId,
}

impl OperationsPurchaseHistoryAdapter {
    async fn axes_for(
        connection: &mut PgConnection,
        holding: &HoldingId,
        company_id: &str,
        capabilities: &[&str],
        env_key: &str,
        now: i64,
    ) -> Result<Option<std::collections::BTreeMap<String, (bool, bool, bool)>>, BusinessError> {
        use erpx_commercial_server::public::purchases::CompanyPurchaseReadPort as _;
        let mode = crate::work_probe::package_mode(env_key)?;
        if mode == erpx_commercial_server::public::purchases::PackageEnforcementMode::Disabled {
            return Ok(None);
        }
        let catalogue = erpx_commercial_server::public::purchases::current_package_catalogue()?;
        let company = CompanyId::new(company_id.to_owned()).map_err(|_| {
            BusinessError::new(
                FailureKind::Unavailable,
                "OPERATIONS_PURCHASE_SOURCE_REQUIRED",
                "Operations source visibility requires the current purchase-history port, which composition has not mounted.",
            )
        })?;
        let facts = erpx_commercial_server::public::purchases::PgCompanyPurchaseReader::new(
            holding.clone(),
            company.clone(),
            connection,
            &catalogue,
        )
        .read(&company)
        .await
        .map_err(crate::operations::business)?;
        let owned: Vec<String> = capabilities
            .iter()
            .map(|capability| capability.to_string())
            .collect();
        let accesses = erpx_commercial_server::public::capability_decision::purchased_accesses(
            &catalogue,
            &facts,
            company_id,
            &owned,
            mode,
            TimestampMillis::new(now),
        )?;
        Ok(Some(
            accesses
                .into_iter()
                .map(|(capability, access)| {
                    (capability, (access.history, access.new_work, access.settle_existing))
                })
                .collect(),
        ))
    }

    async fn axes(
        connection: &mut PgConnection,
        holding: &HoldingId,
        company_id: &str,
        capability: &str,
        env_key: &str,
        now: i64,
    ) -> Result<Option<(bool, bool, bool)>, BusinessError> {
        Ok(
            Self::axes_for(connection, holding, company_id, &[capability], env_key, now)
                .await?
                .map(|map| map.get(capability).copied().unwrap_or((false, false, false))),
        )
    }

    async fn history(
        connection: &mut PgConnection,
        holding: &HoldingId,
        company_id: &str,
        capability: &str,
        env_key: &str,
        now: i64,
    ) -> Result<bool, BusinessError> {
        Ok(
            match Self::axes(connection, holding, company_id, capability, env_key, now).await? {
                None => true,
                Some((history, _, _)) => history,
            },
        )
    }

    pub(crate) async fn project_task_axes(
        connection: &mut PgConnection,
        holding: &HoldingId,
        company_id: &str,
        now: i64,
    ) -> Result<Option<(bool, bool, bool)>, BusinessError> {
        Self::axes(
            connection,
            holding,
            company_id,
            erpx_operations_server::public::queue_read::PROJECT_TASK_CAPABILITY,
            "ERPX_PROJECTS_PACKAGE_ENFORCEMENT",
            now,
        )
        .await
    }

    pub(crate) async fn project_command_axes(
        connection: &mut PgConnection,
        holding: &HoldingId,
        company_id: &str,
        now: i64,
    ) -> Result<Option<((bool, bool, bool), (bool, bool, bool))>, BusinessError> {
        let Some(map) = Self::axes_for(
            connection,
            holding,
            company_id,
            &[
                erpx_operations_server::public::queue_read::PROJECT_TASK_CAPABILITY,
                "projects.wbs",
            ],
            "ERPX_PROJECTS_PACKAGE_ENFORCEMENT",
            now,
        )
        .await?
        else {
            return Ok(None);
        };
        let zero = (false, false, false);
        Ok(Some((
            map.get(erpx_operations_server::public::queue_read::PROJECT_TASK_CAPABILITY)
                .copied()
                .unwrap_or(zero),
            map.get("projects.wbs").copied().unwrap_or(zero),
        )))
    }
}

impl erpx_operations_server::public::queue_read::OperationsPurchaseHistory
    for OperationsPurchaseHistoryAdapter
{
    fn support_ticket_history<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
    ) -> erpx_operations_server::public::queue_read::OperationsReadFuture<'a, bool, BusinessError>
    {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(BusinessError::new(FailureKind::Unavailable, "OPERATIONS_SUPPORT_PURCHASE_SOURCE_REQUIRED", "Operations source visibility requires the current support.tickets purchase-history port, which composition has not mounted."));
            };
            Self::history(connection, &self.holding, company_id, erpx_operations_server::public::queue_read::SUPPORT_TICKET_CAPABILITY, "ERPX_SUPPORT_PACKAGE_ENFORCEMENT", operations_now_millis()).await
        })
    }

    fn pos_sale_history<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
    ) -> erpx_operations_server::public::queue_read::OperationsReadFuture<'a, bool, BusinessError>
    {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(BusinessError::new(FailureKind::Unavailable, "OPERATIONS_POS_PURCHASE_SOURCE_REQUIRED", "Operations source visibility requires the current pos.sales purchase-history port, which composition has not mounted."));
            };
            Self::history(connection, &self.holding, company_id, erpx_operations_server::public::queue_read::POS_SALE_CAPABILITY, "ERPX_POS_PACKAGE_ENFORCEMENT", operations_now_millis()).await
        })
    }

    fn pms_record_history<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
    ) -> erpx_operations_server::public::queue_read::OperationsReadFuture<'a, bool, BusinessError>
    {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(BusinessError::new(FailureKind::Unavailable, "OPERATIONS_PMS_PURCHASE_SOURCE_REQUIRED", "Operations source visibility requires the current pms.front-desk purchase-history port, which composition has not mounted."));
            };
            Self::history(connection, &self.holding, company_id, erpx_operations_server::public::queue_read::PMS_RECORD_CAPABILITY, "ERPX_PMS_PACKAGE_ENFORCEMENT", operations_now_millis()).await
        })
    }

    fn project_task_history<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a erpx_operations_server::public::staff_tasks::StaffTaskActor,
        _task: &'a erpx_operations_server::public::staff_tasks::TaskRow,
    ) -> erpx_operations_server::public::queue_read::OperationsReadFuture<'a, bool, BusinessError>
    {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(BusinessError::new(FailureKind::Unavailable, "OPERATIONS_PROJECT_TASK_PURCHASE_SOURCE_REQUIRED", "Operations source visibility requires the current projects.tasks purchase-history port, which composition has not mounted."));
            };
            Self::history(connection, &self.holding, &actor.company_id, erpx_operations_server::public::queue_read::PROJECT_TASK_CAPABILITY, "ERPX_PROJECTS_PACKAGE_ENFORCEMENT", operations_now_millis()).await
        })
    }

    fn work_task_history<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a erpx_operations_server::public::staff_tasks::StaffTaskActor,
        task: &'a erpx_operations_server::public::staff_tasks::TaskRow,
    ) -> erpx_operations_server::public::queue_read::OperationsReadFuture<'a, bool, BusinessError>
    {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(BusinessError::new(FailureKind::Unavailable, "OPERATIONS_WORK_TASK_PURCHASE_SOURCE_REQUIRED", "Operations source visibility requires the current work task purchase-history port, which composition has not mounted."));
            };
            let now = operations_now_millis();
            if !Self::history(connection, &self.holding, &actor.company_id, erpx_operations_server::public::queue_read::WORK_TASK_CAPABILITY, "ERPX_APPS_PACKAGE_ENFORCEMENT", now).await? {
                return Ok(false);
            }
            if task.template_id.is_some()
                && !Self::history(connection, &self.holding, &actor.company_id, erpx_operations_server::public::queue_read::WORK_TASK_ADVANCED_CAPABILITY, "ERPX_APPS_PACKAGE_ENFORCEMENT", now).await?
            {
                return Ok(false);
            }
            if task.source_post_id.is_some()
                && !Self::history(connection, &self.holding, &actor.company_id, erpx_operations_server::public::queue_read::WORK_TASK_SOCIAL_CAPABILITY, "ERPX_APPS_PACKAGE_ENFORCEMENT", now).await?
            {
                return Ok(false);
            }
            Ok(true)
        })
    }
}

pub(crate) struct OperationsPeopleSnapshot(pub(crate) Vec<PersonOption>);

impl OperationsPeopleDirectory for OperationsPeopleSnapshot {
    type Error = BusinessError;
    fn people(
        &mut self,
    ) -> erpx_operations_server::public::queue_read::OperationsReadFuture<
        '_,
        Vec<PersonOption>,
        Self::Error,
    > {
        Box::pin(async move { Ok(self.0.clone()) })
    }
}

#[derive(Default)]
struct OperationsCommandSnapshot {
    source: Option<SourceRecord>,
    recipients: HashMap<(String, bool), bool>,
    same_people: HashMap<String, bool>,
}

impl OperationsCommandSources for OperationsCommandSnapshot {
    type Error = BusinessError;
    fn source<'a>(
        &'a mut self,
        _actor: &'a CommandActor,
        reference: &'a SourceReference,
    ) -> OperationsCommandFuture<'a, SourceRecord, Self::Error> {
        Box::pin(async move {
            let source = self.source.as_ref().ok_or_else(source_unavailable)?;
            if source.kind != reference.kind
                || source.id != reference.id
                || reference
                    .expected_version
                    .is_some_and(|version| version != source.version)
            {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "SOURCE_RECORD_CHANGED",
                    "The source record changed. Reload its owning workspace.",
                ));
            }
            Ok(source.clone())
        })
    }
    fn recipient<'a>(
        &'a mut self,
        _actor: &'a CommandActor,
        _scope: &'a erpx_operations_server::public::operations_commands::CommandScope,
        user_id: &'a str,
        review: bool,
    ) -> OperationsCommandFuture<'a, (), Self::Error> {
        Box::pin(async move {
            if self.recipients.get(&(user_id.to_owned(), review)).copied() == Some(true) {
                return Ok(());
            }
            Err(BusinessError::new(
                FailureKind::Forbidden,
                "OPERATIONS_RECIPIENT_INVALID",
                "Choose a current responsible person in this scope.",
            ))
        })
    }
    fn same_person<'a>(
        &'a mut self,
        _actor: &'a CommandActor,
        user_id: &'a str,
    ) -> OperationsCommandFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.same_people.get(user_id).copied().ok_or_else(|| {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "OPERATIONS_SAME_PERSON_UNAVAILABLE",
                    "Operations same-person check is not wired.",
                )
            })
        })
    }
}

fn source_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "OPERATIONS_SOURCE_UNAVAILABLE",
        "Operations source records are not wired.",
    )
}

fn source_not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "SOURCE_RECORD_NOT_FOUND",
        "Source record is unavailable in this work scope.",
    )
    .into()
}

async fn operations_source(
    connection: &mut PgConnection,
    actor: &CommandActor,
    kind: SourceKind,
    id: &str,
) -> Result<SourceRecord, Error> {
    match kind {
        SourceKind::FieldServiceOrder => {
            let current = read_source_record(
                connection,
                &CompanyId::new(actor.company_id.clone())?,
                actor.branch_id.as_deref(),
                actor.department_id.as_deref(),
                id,
            )
            .await?;
            let data = current.data();
            Ok(SourceRecord {
                kind,
                id: data.id.clone(),
                company_id: data.company_id.clone(),
                branch_id: Some(data.branch_id.clone()),
                department_id: data.department_id.clone(),
                version: data.version,
                title: data.title.clone(),
                status: data.status.clone(),
            })
        }
        SourceKind::PosSale => {
            let current = pos_source::read_record_source(
                connection,
                &CompanyId::new(actor.company_id.clone())?,
                id,
            )
            .await?
            .ok_or_else(source_not_found)?;
            Ok(current.data().clone())
        }
        SourceKind::Asset => {
            let current = asset_source::read_record_source(
                connection,
                &CompanyId::new(actor.company_id.clone())?,
                id,
            )
            .await?
            .ok_or_else(source_not_found)?;
            Ok(current.data().clone())
        }
        _ => Err(source_unavailable().into()),
    }
}

async fn recipient_allowed(
    connection: &mut PgConnection,
    company: &str,
    branch: Option<&str>,
    department: Option<&str>,
    user_id: &str,
    review: bool,
    now: i64,
) -> Result<bool, Error> {
    operations_recipient_allowed(
        connection, company, branch, department, user_id, review, now,
    )
    .await
}

#[derive(Clone)]
pub struct OperationsConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl OperationsConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
    }
}

pub(crate) fn read_actor(current: &AuthorizedWorkContext) -> Result<OperationsReadActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    Ok(OperationsReadActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        permissions: current.command_iam_metadata().permissions.clone(),
        modules: current.modules().to_vec(),
        expires_at: current.expires_at(),
    })
}

fn command_actor(current: &AuthorizedWorkContext) -> Result<CommandActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    Ok(CommandActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        assignment_scope: match assignment.scope_kind {
            WorkScopeKind::Holding => "holding".into(),
            WorkScopeKind::Branch => "branch".into(),
            WorkScopeKind::Department => "department".into(),
        },
        permissions: current.command_iam_metadata().permissions.clone(),
        modules: current.modules().to_vec(),
        expires_at: current.expires_at(),
    })
}

fn context_value(current: &AuthorizedWorkContext) -> Value {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    serde_json::json!({
        "userId": current.user_id().as_str(),
        "holdingId": current.holding_id().as_str(),
        "companyId": workspace.company_id.as_str(),
        "branchId": workspace.branch_id.as_ref().map(|value| value.as_str()),
        "departmentId": workspace.department_id.as_ref().map(|value| value.as_str()),
        "branchSlug": workspace.branch_slug,
        "departmentSlug": workspace.department_slug,
        "assignmentId": assignment.id.as_str(),
        "assignmentVersion": assignment.version,
        "revision": selected.revision(),
        "role": assignment.role,
        "assignmentScopeKind": match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        },
        "modules": current.modules(),
        "permissions": current.command_iam_metadata().permissions,
        "expiresAt": current.expires_at(),
    })
}

pub struct OperationsService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: OperationsConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> OperationsService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: OperationsConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    pub fn company(&self) -> &CompanyId {
        self.configuration.company()
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "module.operations.read".into(),
            module: Some("operations".into()),
            destination: "operations".into(),
            api: true,
        }
    }

    fn command_access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "records.write".into(),
            module: Some("operations".into()),
            destination: "operations".into(),
            api: true,
        }
    }

    fn input<Input>(
        &self,
        input: Input,
    ) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let company = self.configuration.company.clone();
        move || {
            let mut request = input()?;
            if request.company_id != company {
                return Err(scope());
            }
            request.mutation = false;
            Ok(request)
        }
    }

    pub async fn workspace<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<OperationsHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                OperationsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("module.operations.read")?;
                        let actor = read_actor(current)?;
                        let now = clock.now().get();
                        let directory = erpx_operations_server::public::queue_read::read_operations_queue_people(connection, company.as_str(), now)
                            .await
                            .map_err(business)?;
                        let mut repository =
                            erpx_operations_server::public::queue_read::PgOperationsRead::new(
                                connection,
                            );
                        let mut sources = erpx_operations_server::public::queue_read::PgOperationsSourceVisibility::new(
                            &actor,
                            current.selection().assignment().id.as_str(),
                            current.selection().assignment().role.clone(),
                            now,
                        )
                        .with_readable_post(crate::operations::OperationsReadablePostAdapter)
                        .with_purchase_history(crate::operations::OperationsPurchaseHistoryAdapter {
                            holding: current.holding_id().clone(),
                        })
                        .with_assignment_grant(crate::operations::OperationsAssignmentGrantAdapter);
                        let mut people = OperationsPeopleSnapshot(
                            directory
                                .into_iter()
                                .map(|person| PersonOption {
                                    id: person.id,
                                    name: person.name,
                                })
                                .collect(),
                        );
                        let data = operations_workspace(
                            &actor,
                            &mut repository,
                            &mut sources,
                            &mut people,
                            now,
                        )
                        .await?;
                        Ok(OperationsHttpResponse {
                            data: serde_json::to_value(data).map_err(|_| unavailable())?,
                            context: context_value(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn detail<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        id: String,
    ) -> Result<OperationsHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                OperationsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let id = id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("module.operations.read")?;
                        let actor = read_actor(current)?;
                        let now = clock.now().get();
                        let directory = erpx_operations_server::public::queue_read::read_operations_queue_people(connection, company.as_str(), now)
                            .await
                            .map_err(business)?;
                        let mut repository =
                            erpx_operations_server::public::queue_read::PgOperationsRead::new(
                                connection,
                            );
                        let mut sources = erpx_operations_server::public::queue_read::PgOperationsSourceVisibility::new(
                            &actor,
                            current.selection().assignment().id.as_str(),
                            current.selection().assignment().role.clone(),
                            now,
                        )
                        .with_readable_post(crate::operations::OperationsReadablePostAdapter)
                        .with_purchase_history(crate::operations::OperationsPurchaseHistoryAdapter {
                            holding: current.holding_id().clone(),
                        })
                        .with_assignment_grant(crate::operations::OperationsAssignmentGrantAdapter);
                        let mut people = OperationsPeopleSnapshot(
                            directory
                                .into_iter()
                                .map(|person| PersonOption {
                                    id: person.id,
                                    name: person.name,
                                })
                                .collect(),
                        );
                        let data = operations_detail(
                            &actor,
                            &mut repository,
                            &mut sources,
                            &mut people,
                            &id,
                            now,
                        )
                        .await?;
                        Ok(OperationsHttpResponse {
                            data: serde_json::to_value(data).map_err(|_| unavailable())?,
                            context: context_value(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: OperationsHttpCommand,
        key: CommandKey,
    ) -> Result<OperationsHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                {
                    let company = company.clone();
                    move || {
                        let mut request = input()?;
                        if request.company_id != company {
                            return Err(scope());
                        }
                        request.mutation = true;
                        Ok(request)
                    }
                },
                Self::command_access(),
                OperationsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        let actor = command_actor(current)?;
                        let now = clock.now().get();
                        let mut snapshot = OperationsCommandSnapshot::default();
                        match &command {
                            OperationsHttpCommand::OpenException(input) => {
                                let reference = input.reference();
                                let source = operations_source(
                                    connection,
                                    &actor,
                                    reference.kind,
                                    &reference.id,
                                )
                                .await?;
                                let allowed = recipient_allowed(
                                    connection,
                                    company.as_str(),
                                    source.branch_id.as_deref(),
                                    source.department_id.as_deref(),
                                    &input.owner_id,
                                    false,
                                    now,
                                )
                                .await?;
                                snapshot
                                    .recipients
                                    .insert((input.owner_id.clone(), false), allowed);
                                snapshot.source = Some(source);
                            }
                            OperationsHttpCommand::ChangeException(input) => {
                                let row = {
                                    let mut repository = PgOperationsCommandRepository {
                                        connection: &mut *connection,
                                    };
                                    repository
                                        .exception(
                                            company.as_str(),
                                            actor.branch_id.as_deref(),
                                            actor.department_id.as_deref(),
                                            &input.id,
                                        )
                                        .await?
                                }
                                .ok_or_else(|| {
                                    BusinessError::new(
                                        FailureKind::NotFound,
                                        "OPERATIONS_NOT_FOUND",
                                        "Not found.",
                                    )
                                })?;
                                let kind = SourceKind::parse(&row.source_kind)?;
                                let source = operations_source(
                                    connection,
                                    &actor,
                                    kind,
                                    &row.source_id,
                                )
                                .await?;
                                let action = input.transition_input()?.action;
                                let review = action.manages();
                                let actor_allowed = recipient_allowed(
                                    connection,
                                    &row.company_id,
                                    row.branch_id.as_deref(),
                                    row.department_id.as_deref(),
                                    &actor.user_id,
                                    review,
                                    now,
                                )
                                .await?;
                                snapshot
                                    .recipients
                                    .insert((actor.user_id.clone(), review), actor_allowed);
                                if let Some(owner) = input.owner_id.as_deref() {
                                    let allowed = recipient_allowed(
                                        connection,
                                        &row.company_id,
                                        row.branch_id.as_deref(),
                                        row.department_id.as_deref(),
                                        owner,
                                        false,
                                        now,
                                    )
                                    .await?;
                                    snapshot
                                        .recipients
                                        .insert((owner.to_owned(), false), allowed);
                                }
                                if let Some(owner) = input.escalation_owner_id.as_deref() {
                                    let allowed = recipient_allowed(
                                        connection,
                                        &row.company_id,
                                        row.branch_id.as_deref(),
                                        row.department_id.as_deref(),
                                        owner,
                                        true,
                                        now,
                                    )
                                    .await?;
                                    snapshot
                                        .recipients
                                        .insert((owner.to_owned(), true), allowed);
                                }
                                for user in [
                                    Some(row.owner_id.as_str()),
                                    row.resolved_by.as_deref(),
                                    Some(row.created_by.as_str()),
                                ]
                                .into_iter()
                                .flatten()
                                {
                                    let same = sqlx::query_scalar::<_, bool>(
                                        "SELECT iam_same_person($1,$2,$3)",
                                    )
                                    .bind(actor.user_id.as_str())
                                    .bind(user)
                                    .bind(company.as_str())
                                    .fetch_one(&mut *connection)
                                    .await?;
                                    snapshot.same_people.insert(user.to_owned(), same);
                                }
                                snapshot.source = Some(source);
                            }
                            OperationsHttpCommand::ReviewPolicy(input) => {
                                let creator = sqlx::query_scalar::<_, String>(
                                    "SELECT created_by FROM operations_queue_policies WHERE id=$1 AND company_id=$2",
                                )
                                .bind(&input.id)
                                .bind(company.as_str())
                                .fetch_optional(&mut *connection)
                                .await?;
                                if let Some(creator) = creator {
                                    let same = sqlx::query_scalar::<_, bool>(
                                        "SELECT iam_same_person($1,$2,$3)",
                                    )
                                    .bind(actor.user_id.as_str())
                                    .bind(&creator)
                                    .bind(company.as_str())
                                    .fetch_one(&mut *connection)
                                    .await?;
                                    snapshot.same_people.insert(creator, same);
                                }
                            }
                            OperationsHttpCommand::DraftPolicy(_) => {}
                        }
                        let mut repository = PgOperationsCommandRepository { connection };
                        let mut sources = snapshot;
                        let receipt = match command {
                            OperationsHttpCommand::OpenException(input) => {
                                open_operations_exception(
                                    &actor,
                                    &mut repository,
                                    &mut sources,
                                    &input,
                                    key.as_str(),
                                    now,
                                )
                                .await?
                            }
                            OperationsHttpCommand::ChangeException(input) => {
                                change_operations_exception(
                                    &actor,
                                    &mut repository,
                                    &mut sources,
                                    &input,
                                    key.as_str(),
                                    now,
                                )
                                .await?
                            }
                            OperationsHttpCommand::DraftPolicy(input) => {
                                draft_operations_policy(
                                    &actor,
                                    &mut repository,
                                    &mut sources,
                                    &input,
                                    key.as_str(),
                                    now,
                                )
                                .await?
                            }
                            OperationsHttpCommand::ReviewPolicy(input) => {
                                review_operations_policy(
                                    &actor,
                                    &mut repository,
                                    &mut sources,
                                    &input,
                                    key.as_str(),
                                    now,
                                )
                                .await?
                            }
                        };
                        Ok(OperationsHttpResponse {
                            data: serde_json::to_value(receipt).map_err(|_| unavailable())?,
                            context: context_value(current),
                        })
                    })
                },
            )
            .await
    }
}

pub struct OperationsBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<OperationsService<C>>,
}

impl<C: Clock + Send + Sync + 'static> OperationsBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<OperationsService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: self.service.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            },
        ))
    }

    fn command_context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let (proof, mut selection) = self.context(headers)?;
        let revision = unique_request_header(headers, "x-erpx-context-revision")?
            .ok_or_else(|| {
                BusinessError::invalid(
                    "OPERATIONS_CONTEXT_REQUIRED",
                    "Use the current work revision.",
                )
            })?
            .parse()
            .map_err(|_| {
                BusinessError::invalid(
                    "OPERATIONS_CONTEXT_REQUIRED",
                    "Use the current work revision.",
                )
            })?;
        let assignment = unique_request_header(headers, "x-erpx-context-assignment")?
            .ok_or_else(|| {
                BusinessError::invalid(
                    "OPERATIONS_CONTEXT_REQUIRED",
                    "Choose the current assignment.",
                )
            })?
            .to_owned();
        let assignment_version =
            unique_request_header(headers, "x-erpx-context-assignment-version")?
                .ok_or_else(|| {
                    BusinessError::invalid(
                        "OPERATIONS_CONTEXT_REQUIRED",
                        "Use the current assignment version.",
                    )
                })?
                .parse()
                .map_err(|_| {
                    BusinessError::invalid(
                        "OPERATIONS_CONTEXT_REQUIRED",
                        "Use the current assignment version.",
                    )
                })?;
        selection.mutation = true;
        selection.expected = Some(ExpectedWorkSelection {
            revision,
            assignment_id: AssignmentId::new(assignment)?,
            assignment_version,
        });
        Ok((proof, selection))
    }
}

impl<C: Clock + Send + Sync + 'static> OperationsHttpBackend for OperationsBackend<C> {
    fn read<'a>(
        &'a self,
        request: OperationsHttpReadRequest<'a>,
    ) -> OperationsHttpFuture<'a, OperationsHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            match request.kind {
                OperationsHttpReadKind::Workspace => self
                    .service
                    .workspace(request.host, proof, move || Ok(selection))
                    .await
                    .map_err(business),
                OperationsHttpReadKind::Detail(id) => self
                    .service
                    .detail(request.host, proof, move || Ok(selection), id)
                    .await
                    .map_err(business),
            }
        })
    }

    fn command<'a>(
        &'a self,
        request: OperationsHttpCommandRequest<'a>,
    ) -> OperationsHttpFuture<'a, OperationsHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            self.service
                .command(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.command,
                    request.key,
                )
                .await
                .map_err(business)
        })
    }
}

struct PgOperationsCommandRepository<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> OperationsCommandRepository for PgOperationsCommandRepository<'a> {
    type Error = Error;

    fn stored_receipt<'b>(
        &'b mut self,
        key: &'b str,
    ) -> OperationsCommandFuture<'b, Option<StoredReceipt>, Self::Error> {
        let connection = &mut *self.connection;
        Box::pin(async move {
            serializable_checked(connection).await?;
            erpx_operations_server::public::queue_read::lock_operations_read_sources(connection)
                .await
                .map_err(|_| unavailable())?;
            let row: Option<ReceiptRow> = sqlx::query_as(
                "SELECT operation, record_id, request_hash, result_json, actor_id, authority_json FROM command_receipts WHERE command_id=$1",
            )
            .bind(key)
            .fetch_optional(&mut *connection)
            .await?;
            Ok(row.map(
                |(operation, record_id, request_hash, result_json, actor_id, authority_json)| {
                    let (company_id, branch_id, department_id) = authority_json
                        .as_deref()
                        .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
                        .map(|value| {
                            (
                                value
                                    .get("companyId")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                                value
                                    .get("branchId")
                                    .and_then(|v| v.as_str())
                                    .map(str::to_string),
                                value
                                    .get("departmentId")
                                    .and_then(|v| v.as_str())
                                    .map(str::to_string),
                            )
                        })
                        .unwrap_or_else(|| (String::new(), None, None));
                    StoredReceipt {
                        operation,
                        record_id,
                        request_fingerprint: request_hash,
                        result_json,
                        company_id,
                        branch_id,
                        department_id,
                        actor_id,
                    }
                },
            ))
        })
    }

    fn exception<'b>(
        &'b mut self,
        company_id: &'b str,
        branch_id: Option<&'b str>,
        department_id: Option<&'b str>,
        exception_id: &'b str,
    ) -> OperationsCommandFuture<'b, Option<Exception>, Self::Error> {
        let connection = &mut *self.connection;
        Box::pin(async move {
            serializable_checked(connection).await?;
            let row = sqlx::query(
                "SELECT id, company_id, branch_id, department_id, area, source_kind, source_id, source_version, source_reference_json, policy_id, policy_snapshot_json, title, issue, priority, status, owner_id, escalation_owner_id, resolution, resolved_by, reviewed_by, version, created_by, created_at, updated_at, due_at FROM operations_exceptions WHERE company_id=$1 AND ($2::text IS NULL OR branch_id=$2) AND ($3::text IS NULL OR department_id=$3) AND id=$4",
            )
            .bind(company_id)
            .bind(branch_id)
            .bind(department_id)
            .bind(exception_id)
            .fetch_optional(&mut *connection)
            .await?;
            Ok(row.map(|row| {
                use sqlx::Row;
                Exception {
                    id: row.get("id"),
                    company_id: row.get("company_id"),
                    branch_id: row.get("branch_id"),
                    department_id: row.get("department_id"),
                    area: row.get("area"),
                    source_kind: row.get("source_kind"),
                    source_id: row.get("source_id"),
                    source_version: row.get("source_version"),
                    source_reference_json: row.get("source_reference_json"),
                    policy_id: row.get("policy_id"),
                    policy_snapshot_json: row.get("policy_snapshot_json"),
                    title: row.get("title"),
                    issue: row.get("issue"),
                    priority: row.get("priority"),
                    status: row.get("status"),
                    owner_id: row.get("owner_id"),
                    escalation_owner_id: row.get("escalation_owner_id"),
                    resolution: row.get("resolution"),
                    resolved_by: row.get("resolved_by"),
                    reviewed_by: row.get("reviewed_by"),
                    version: row.get("version"),
                    created_by: row.get("created_by"),
                    created_at: row.get("created_at"),
                    updated_at: row.get("updated_at"),
                    due_at: row.get("due_at"),
                }
            }))
        })
    }

    fn policy<'b>(
        &'b mut self,
        company_id: &'b str,
        policy_id: &'b str,
    ) -> OperationsCommandFuture<'b, Option<QueuePolicy>, Self::Error> {
        let connection = &mut *self.connection;
        Box::pin(async move {
            serializable_checked(connection).await?;
            let row = sqlx::query_as::<
                _,
                (
                    String,
                    String,
                    String,
                    String,
                    i64,
                    String,
                    i64,
                    String,
                    String,
                    Option<String>,
                    i64,
                    i64,
                    i64,
                ),
            >(
                "SELECT id, company_id, area, name, revision, source_kinds_json, target_minutes, status, created_by, reviewed_by, version, created_at, updated_at FROM operations_queue_policies WHERE company_id=$1 AND id=$2",
            )
            .bind(company_id)
            .bind(policy_id)
            .fetch_optional(&mut *connection)
            .await?;
            Ok(row.map(
                |(
                    id,
                    company_id,
                    area,
                    name,
                    revision,
                    source_kinds_json,
                    target_minutes,
                    status,
                    created_by,
                    reviewed_by,
                    version,
                    created_at,
                    updated_at,
                )| QueuePolicy {
                    id,
                    company_id,
                    area,
                    name,
                    revision,
                    source_kinds_json,
                    target_minutes,
                    status,
                    created_by,
                    reviewed_by,
                    version,
                    created_at,
                    updated_at,
                },
            ))
        })
    }

    fn open<'b>(
        &'b mut self,
        plan: OpenPlan,
    ) -> OperationsCommandFuture<'b, CommandReceipt, Self::Error> {
        let connection = &mut *self.connection;
        Box::pin(async move {
            serializable_checked(connection).await?;
            erpx_operations_server::public::field_exceptions::lock_field_exception_sources(
                connection,
            )
            .await
            .map_err(|_| unavailable())?;
            let company = CompanyId::new(&plan.company_id).map_err(|_| {
                BusinessError::invalid("OPERATIONS_INPUT_INVALID", "Invalid company.")
            })?;
            let input = FieldOpenException {
                source_id: plan.input.source.id.clone(),
                source_version: plan.input.source.version,
                policy_id: plan.input.policy_id.clone(),
                policy_version: plan.input.policy_version,
                title: plan.input.title.clone(),
                issue: plan.input.issue.clone(),
                priority: plan.input.priority.clone(),
                owner_id: plan.input.owner_id.clone(),
            };
            let source_json: Value =
                serde_json::from_str(&plan.source_reference_json).unwrap_or(Value::Null);
            let _retained =
                erpx_operations_server::public::field_exceptions::open_operations_exception(
                    connection,
                    &company,
                    &plan.key,
                    &plan.actor_id,
                    &input,
                    &plan.source,
                    &source_json,
                    &plan.policy,
                    plan.now,
                )
                .await?;
            let receipt = CommandReceipt::new(&plan.record_id, "open", 1);
            let authority_json = serde_json::json!({
                "companyId": plan.company_id,
                "branchId": plan.branch_id,
                "departmentId": plan.department_id,
            })
            .to_string();
            sqlx::query(
                "INSERT INTO command_receipts(command_id, operation, actor_id, request_hash, record_id, result_json, created_at, authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
            )
            .bind(plan.key.as_str())
            .bind("operations.exception.open")
            .bind(&plan.actor_id)
            .bind(&plan.request_fingerprint)
            .bind(&plan.record_id)
            .bind(serde_json::to_string(&receipt).map_err(|_| unavailable())?)
            .bind(plan.now)
            .bind(&authority_json)
            .execute(&mut *connection)
            .await?;
            Ok(receipt)
        })
    }

    fn change<'b>(
        &'b mut self,
        plan: ChangePlan,
    ) -> OperationsCommandFuture<'b, CommandReceipt, Self::Error> {
        let connection = &mut *self.connection;
        Box::pin(async move {
            serializable_checked(connection).await?;
            erpx_operations_server::public::field_exceptions::lock_field_exception_sources(
                connection,
            )
            .await
            .map_err(|_| unavailable())?;
            let n = sqlx::query(
                "UPDATE operations_exceptions SET status=$1, owner_id=$2, priority=$3, escalation_owner_id=$4, resolution=$5, resolved_by=$6, reviewed_by=$7, version=$8, updated_at=$9 WHERE id=$10 AND company_id=$11 AND version=$12 AND status=$13",
            )
            .bind(&plan.transition.status)
            .bind(&plan.transition.owner)
            .bind(&plan.transition.priority)
            .bind(&plan.transition.escalation_owner)
            .bind(&plan.transition.resolution)
            .bind(&plan.transition.resolved_by)
            .bind(&plan.transition.reviewed_by)
            .bind(plan.transition.version)
            .bind(plan.now)
            .bind(&plan.row.id)
            .bind(&plan.company_id)
            .bind(plan.row.version)
            .bind(&plan.row.status)
            .execute(&mut *connection)
            .await?
            .rows_affected();
            if n != 1 {
                return Err(changed().into());
            }
            let event_id = format!("operations-event-{}", plan.key.as_str());
            let details = serde_json::json!({
                "action": plan.input.action,
                "expectedVersion": plan.input.expected_version,
                "reason": plan.input.reason.trim(),
            })
            .to_string();
            sqlx::query(
                "INSERT INTO operations_exception_events(id, exception_id, version, action, actor_id, reason, status, details_json, created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
            )
            .bind(&event_id)
            .bind(&plan.row.id)
            .bind(plan.transition.version)
            .bind(&plan.input.action)
            .bind(&plan.actor_id)
            .bind(plan.input.reason.trim())
            .bind(&plan.transition.status)
            .bind(&details)
            .bind(plan.now)
            .execute(&mut *connection)
            .await?;
            let receipt = CommandReceipt::new(
                &plan.row.id,
                &plan.transition.status,
                plan.transition.version,
            );
            let authority_json = serde_json::json!({
                "companyId": plan.company_id,
                "branchId": plan.row.branch_id,
                "departmentId": plan.row.department_id,
            })
            .to_string();
            sqlx::query(
                "INSERT INTO command_receipts(command_id, operation, actor_id, request_hash, record_id, result_json, created_at, authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
            )
            .bind(plan.key.as_str())
            .bind(format!("operations.exception.{}", plan.input.action))
            .bind(&plan.actor_id)
            .bind(&plan.request_fingerprint)
            .bind(&plan.row.id)
            .bind(serde_json::to_string(&receipt).map_err(|_| unavailable())?)
            .bind(plan.now)
            .bind(&authority_json)
            .execute(&mut *connection)
            .await?;
            Ok(receipt)
        })
    }

    fn draft_policy<'b>(
        &'b mut self,
        plan: PolicyDraftPlan,
    ) -> OperationsCommandFuture<'b, CommandReceipt, Self::Error> {
        let connection = &mut *self.connection;
        Box::pin(async move {
            serializable_checked(connection).await?;
            erpx_operations_server::public::field_exceptions::lock_field_exception_sources(
                connection,
            )
            .await
            .map_err(|_| unavailable())?;
            let revision: i64 = sqlx::query_scalar(
                "SELECT COALESCE(MAX(revision), 0) + 1 FROM operations_queue_policies WHERE company_id=$1 AND area=$2",
            )
            .bind(&plan.company_id)
            .bind(&plan.input.area)
            .fetch_one(&mut *connection)
            .await?;
            let source_kinds_json =
                serde_json::to_string(&plan.input.source_kinds).map_err(|_| unavailable())?;
            let id = plan.record_id.clone();
            sqlx::query(
                "INSERT INTO operations_queue_policies(id, company_id, area, name, revision, source_kinds_json, target_minutes, status, created_by, version, created_at, updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,'draft',$8,1,$9,$9)",
            )
            .bind(&id)
            .bind(&plan.company_id)
            .bind(&plan.input.area)
            .bind(&plan.input.name)
            .bind(revision)
            .bind(&source_kinds_json)
            .bind(plan.input.target_minutes)
            .bind(&plan.actor_id)
            .bind(plan.now)
            .execute(&mut *connection)
            .await?;
            let receipt = CommandReceipt::new(&id, "draft", 1);
            let authority_json = serde_json::json!({
                "companyId": plan.company_id,
                "branchId": serde_json::Value::Null,
                "departmentId": serde_json::Value::Null,
            })
            .to_string();
            sqlx::query(
                "INSERT INTO command_receipts(command_id, operation, actor_id, request_hash, record_id, result_json, created_at, authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
            )
            .bind(plan.key.as_str())
            .bind("operations.policy.draft")
            .bind(&plan.actor_id)
            .bind(&plan.request_fingerprint)
            .bind(&id)
            .bind(serde_json::to_string(&receipt).map_err(|_| unavailable())?)
            .bind(plan.now)
            .bind(&authority_json)
            .execute(&mut *connection)
            .await?;
            Ok(receipt)
        })
    }

    fn review_policy<'b>(
        &'b mut self,
        plan: PolicyReviewPlan,
    ) -> OperationsCommandFuture<'b, CommandReceipt, Self::Error> {
        let connection = &mut *self.connection;
        Box::pin(async move {
            serializable_checked(connection).await?;
            erpx_operations_server::public::field_exceptions::lock_field_exception_sources(
                connection,
            )
            .await
            .map_err(|_| unavailable())?;
            let status = plan.action.status();
            let n = sqlx::query(
                "UPDATE operations_queue_policies SET status=$1, reviewed_by=$2, version=$3, updated_at=$4 WHERE id=$5 AND company_id=$6 AND version=$7",
            )
            .bind(status)
            .bind(&plan.actor_id)
            .bind(plan.next_version)
            .bind(plan.now)
            .bind(&plan.record_id)
            .bind(&plan.company_id)
            .bind(plan.expected_version)
            .execute(&mut *connection)
            .await?
            .rows_affected();
            if n != 1 {
                return Err(changed().into());
            }
            let receipt = CommandReceipt::new(&plan.record_id, status, plan.next_version);
            let authority_json = serde_json::json!({
                "companyId": plan.company_id,
                "branchId": serde_json::Value::Null,
                "departmentId": serde_json::Value::Null,
            })
            .to_string();
            sqlx::query(
                "INSERT INTO command_receipts(command_id, operation, actor_id, request_hash, record_id, result_json, created_at, authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
            )
            .bind(plan.key.as_str())
            .bind(format!("operations.policy.{}", plan.action.as_str()))
            .bind(&plan.actor_id)
            .bind(&plan.request_fingerprint)
            .bind(&plan.record_id)
            .bind(serde_json::to_string(&receipt).map_err(|_| unavailable())?)
            .bind(plan.now)
            .bind(&authority_json)
            .execute(&mut *connection)
            .await?;
            Ok(receipt)
        })
    }
}

#[allow(dead_code)]
fn _router(targets: Vec<OperationsHttpTarget>) -> Result<axum::Router, BusinessError> {
    erpx_operations_server::public::operations_http::operations_router(targets)
}

// ---------------------------------------------------------------------------
// Native Staff Work mounting.
//
// Only the five mounted owner read ports are served: People (active staff and
// display name), Identity (same person), Projects (owner/title), Collaboration
// (readable post) and Files (task attachments). The Workflow approval route/
// view/open/decision/close ports and the PMS feature fact remain fail-closed so
// a reviewed task or approval decision refuses with its named source-required
// code instead of a fabricated approval. The workplace `staff-tasks` route is
// still retained TypeScript; this mount alone changes no consumer behaviour.
// ---------------------------------------------------------------------------

fn staff_source_required(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

/// Composition binding for the Staff Work cross-owner facts.
///
/// Each read runs on the owner's retained serializable unit. Without a unit the
/// delegate refuses with the same named source-required code as the trait
/// default, so a fact is never fabricated.
#[derive(Clone, Debug, Default)]
pub(crate) struct StaffWorkFactDelegates {
    pub(crate) now: i64,
    pub(crate) actor_user_id: String,
    pub(crate) actor_company_id: String,
    pub(crate) actor_assignment_id: String,
    pub(crate) actor_role: String,
}

fn decision_step_candidates(pool_json: &Option<String>, approver_user_id: &str) -> Vec<String> {
    pool_json
        .as_deref()
        .and_then(|text| serde_json::from_str::<Vec<String>>(text).ok())
        .filter(|candidates| !candidates.is_empty())
        .unwrap_or_else(|| vec![approver_user_id.to_owned()])
}

fn decision_guard_facts_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "TASK_WORKFLOW_DECISION_GUARD_FACTS_UNAVAILABLE",
        "Staff Work requires the current Workflow decision guards, which are unavailable for this actor.",
    )
}

#[cfg(any(feature = "existing-business", feature = "field-service"))]
async fn run_decision_guards(
    connection: &mut PgConnection,
    facts: &ApprovalDecisionGuardFacts<'_>,
) -> Result<(), BusinessError> {
    stage_and_execute_decision_guards(
        connection,
        &crate::approval_open_policy::OwnerPolicy,
        &crate::approval_decision_policy::OwnerPolicy,
        facts,
    )
    .await?;
    Ok(())
}

#[cfg(not(any(feature = "existing-business", feature = "field-service")))]
async fn run_decision_guards(
    _connection: &mut PgConnection,
    _facts: &ApprovalDecisionGuardFacts<'_>,
) -> Result<(), BusinessError> {
    Err(decision_guard_facts_unavailable())
}

fn open_guard_facts_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "TASK_WORKFLOW_OPEN_GUARD_FACTS_UNAVAILABLE",
        "Staff Work requires the current Workflow open guards, which are unavailable for this actor.",
    )
}

#[cfg(any(feature = "existing-business", feature = "field-service"))]
async fn run_open_guards(
    connection: &mut PgConnection,
    facts: &ApprovalOpenGuardFacts<'_>,
) -> Result<(), BusinessError> {
    stage_and_execute_open_guards(
        connection,
        &crate::approval_open_policy::OwnerPolicy,
        facts,
    )
    .await?;
    Ok(())
}

#[cfg(not(any(feature = "existing-business", feature = "field-service")))]
async fn run_open_guards(
    _connection: &mut PgConnection,
    _facts: &ApprovalOpenGuardFacts<'_>,
) -> Result<(), BusinessError> {
    Err(open_guard_facts_unavailable())
}

fn route_guard_checks(
    facts: &[DepartmentRouteCheckFact],
) -> Result<Vec<RouteGuardCheck>, BusinessError> {
    facts
        .iter()
        .map(|fact| {
            let kind = match fact.kind.as_str() {
                "department-policy" => "dept_auth_read_policy_check",
                "staff-engagement" => "dept_auth_read_engagement_check",
                _ => return Err(open_guard_facts_unavailable()),
            };
            let query =
                organization_sql_for(kind, &[]).ok_or_else(open_guard_facts_unavailable)?;
            Ok(RouteGuardCheck {
                query,
                args: vec![
                    Value::String(fact.id.clone()),
                    Value::String(fact.company_id.clone()),
                    Value::Number(fact.version.into()),
                ],
            })
        })
        .collect()
}

struct ComputedRoute {
    steps: Vec<StaffApprovalStep>,
    checks: Vec<RouteGuardCheck>,
    blocked_reason: Option<String>,
}

fn blocked_route(reason: impl Into<String>) -> ComputedRoute {
    ComputedRoute {
        steps: Vec::new(),
        checks: Vec::new(),
        blocked_reason: Some(reason.into()),
    }
}

/// Named-only route validation plus the Organization department route that the
/// retained TS `taskRoute` computes for a self-submitted task. Every fact is
/// read on the caller's retained unit; nothing is inferred.
async fn compute_staff_route(
    connection: &mut PgConnection,
    scope: &TaskScope,
    creator_user_id: &str,
    assignee_user_id: &str,
    phase: &str,
    approvers: &[String],
    service_task: bool,
) -> Result<ComputedRoute, BusinessError> {
    use std::collections::BTreeSet;
    if approvers.len() > 20 || approvers.iter().collect::<BTreeSet<_>>().len() != approvers.len() {
        return Ok(blocked_route(
            "Choose up to twenty different ordered approvers per phase.",
        ));
    }
    if people_staff_facts::active_staff(connection, &scope.company_id, assignee_user_id)
        .await?
        .is_none()
    {
        return Ok(blocked_route("The assignee is not current active staff."));
    }
    for user in approvers {
        if people_staff_facts::active_staff(connection, &scope.company_id, user)
            .await?
            .is_none()
        {
            return Ok(blocked_route(
                "Every approver must be current active staff.",
            ));
        }
        if user == assignee_user_id || (phase == "start" && user == creator_user_id) {
            return Ok(blocked_route(
                "Assignees cannot approve their work; creators cannot approve their own start request.",
            ));
        }
    }
    let mut steps = Vec::new();
    let mut checks = Vec::new();
    if !approvers.is_empty()
        && creator_user_id == assignee_user_id
        && scope.department_id.is_some()
        && !service_task
    {
        let people = people_staff_facts::staff_people(connection, &scope.company_id).await?;
        let facts: Vec<DepartmentPersonFact> = people
            .into_iter()
            .map(|person| DepartmentPersonFact {
                user_id: person.user_id,
                person_id: person.person_id,
                department_id: person.department_id,
                position_id: person.position_id,
                level_number: person.level_number,
                manager_person_id: person.manager_person_id,
                engagement_id: person.engagement_id,
                engagement_version: person.engagement_version,
            })
            .collect();
        let route =
            staff_department_route(connection, &scope.company_id, assignee_user_id, &facts).await?;
        if let Some(reason) = route.blocked_reason {
            return Ok(blocked_route(reason));
        }
        checks = route_guard_checks(&route.checks)?;
        steps.extend(route.steps.into_iter().map(|step| StaffApprovalStep {
            user_id: step.user_id,
            authority: step.authority,
            candidate_user_ids: step.candidate_user_ids,
            required_role: None,
            stage: step.stage,
            snapshot_json: step.snapshot_json,
        }));
    }
    steps.extend(approvers.iter().map(|user| StaffApprovalStep {
        user_id: user.clone(),
        authority: "named".into(),
        candidate_user_ids: vec![user.clone()],
        required_role: None,
        stage: None,
        snapshot_json: None,
    }));
    Ok(ComputedRoute {
        steps,
        checks,
        blocked_reason: None,
    })
}

fn route_scope(task: &TaskRow) -> TaskScope {
    TaskScope {
        company_id: task.company_id.clone(),
        branch_id: task.branch_id.clone(),
        department_id: task.department_id.clone(),
    }
}

fn phase_approvers(task: &TaskRow, phase: &str) -> Result<Vec<String>, BusinessError> {
    match phase {
        "start" => task.start_approvers(),
        "completion" => task.completion_approvers(),
        _ => Err(BusinessError::invalid(
            "TASK_APPROVAL_PHASE_INVALID",
            "Use a start or completion task approval phase.",
        )),
    }
}

impl StaffTaskFactDelegates for StaffWorkFactDelegates {
    fn active_staff<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
        user_id: &'a str,
    ) -> StaffTaskFuture<'a, Option<StaffFact>, BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(staff_source_required(
                    "TASK_PEOPLE_ACTIVE_STAFF_SOURCE_REQUIRED",
                    "Staff Work requires the current People active-staff port, which composition has not mounted.",
                ));
            };
            let fact = people_staff_facts::active_staff(connection, company_id, user_id).await?;
            Ok(fact.map(|fact| StaffFact {
                branch_id: fact.branch_id,
                department_id: fact.department_id,
            }))
        })
    }

    fn project<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
        project_id: &'a str,
    ) -> StaffTaskFuture<'a, Option<ProjectFact>, BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(staff_source_required(
                    "TASK_PROJECT_SOURCE_REQUIRED",
                    "Staff Work requires the current Projects port, which composition has not mounted.",
                ));
            };
            let fact = staff_project(connection, company_id, project_id).await?;
            Ok(fact.map(|fact| ProjectFact {
                owner_user_id: fact.owner_user_id,
                title: fact.title,
            }))
        })
    }

    fn same_person<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a StaffTaskActor,
        user_id: &'a str,
    ) -> StaffTaskFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(staff_source_required(
                    "TASK_IDENTITY_SAME_PERSON_SOURCE_REQUIRED",
                    "Staff Work requires the current Identity same-person port, which composition has not mounted.",
                ));
            };
            identity_same_person(connection, &actor.company_id, &actor.user_id, user_id).await
        })
    }

    fn bind_task_source<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a StaffTaskActor,
        task_id: &'a str,
        key: &'a str,
        witness: &'a erpx_operations_server::public::staff_tasks::TaskSourceWitness,
    ) -> StaffTaskFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(staff_source_required(
                    "TASK_SOURCE_BINDING_REQUIRED",
                    "Staff Work requires the Collaboration task-source binding port, which composition has not mounted.",
                ));
            };
            let post = read_published_post(
                connection,
                PostRead {
                    company_id: &actor.company_id,
                    user_id: &actor.user_id,
                    branch_id: actor.branch_id.as_deref(),
                    department_id: actor.department_id.as_deref(),
                    assignment_id: Some(&actor.assignment_id),
                    post_id: &witness.post_id,
                    now: self.now,
                },
            )
            .await
            .map_err(social_source_error)?;
            if post.version != witness.source_version {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "SOURCE_CHANGED",
                    "The conversation changed. Review it and prepare the task again.",
                ));
            }
            let item = SourceItem {
                id: &post.id,
                body: &post.body,
                author: &post.author_name,
                version: post.version,
            };
            if source_hash(&item, &[]) != witness.source_hash {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "SOURCE_CHANGED",
                    "The conversation changed. Review it and prepare the task again.",
                ));
            }
            source_guard(
                connection,
                SourceGuard {
                    key,
                    step: "source-participant-0",
                    post_id: &post.id,
                    company_id: &actor.company_id,
                    version: post.version,
                    user_id: &actor.user_id,
                    assignment_id: Some(&actor.assignment_id),
                    now: self.now,
                },
            )
            .await
            .map_err(social_source_error)?;
            bind_task_origin(
                connection,
                &TaskOriginBinding {
                    post_id: &witness.post_id,
                    task_id,
                    source_version: post.version,
                    source_hash: &witness.source_hash,
                    ai_draft_id: witness.ai_draft_id.as_deref(),
                    actor_id: &actor.user_id,
                    now: self.now,
                },
            )
            .await
            .map_err(task_origin_error)
        })
    }

    fn readable_post<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a StaffTaskActor,
        post_id: &'a str,
    ) -> StaffTaskFuture<'a, Option<PostFact>, BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(staff_source_required(
                    "TASK_COLLABORATION_POST_SOURCE_REQUIRED",
                    "Staff Work requires the current Collaboration post-read port, which composition has not mounted.",
                ));
            };
            let fact =
                readable_post(connection, &actor.company_id, &actor.user_id, post_id).await?;
            Ok(fact.map(|fact| PostFact {
                id: fact.id,
                author_id: fact.author_id,
            }))
        })
    }

    fn attachments<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a StaffTaskActor,
        task_id: &'a str,
    ) -> StaffTaskFuture<'a, Vec<AttachmentRow>, BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(staff_source_required(
                    "TASK_FILES_ATTACHMENT_SOURCE_REQUIRED",
                    "Staff Work requires the current Files attachment port, which composition has not mounted.",
                ));
            };
            let facts = task_attachments(connection, &actor.company_id, task_id).await?;
            Ok(facts
                .into_iter()
                .map(|fact| AttachmentRow {
                    id: fact.id,
                    original_name: fact.original_name,
                    bytes: fact.bytes,
                    media_type: fact.media_type,
                })
                .collect())
        })
    }

    fn bind_task_evidence<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a StaffTaskActor,
        task: &'a TaskRow,
        key: &'a str,
        attachment_set_ids: &'a [String],
        now: i64,
    ) -> StaffTaskFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(staff_source_required(
                    "TASK_FILES_EVIDENCE_BINDING_REQUIRED",
                    "Staff Work requires the current Files evidence-binding port, which composition has not mounted.",
                ));
            };
            bind_staff_task_evidence(
                connection,
                &StaffTaskEvidenceBindingInput {
                    company_id: actor.company_id.clone(),
                    actor_id: actor.user_id.clone(),
                    task_id: task.id.clone(),
                    task_state: task.state.clone(),
                    expected_version: task.version,
                    command_id: key.to_owned(),
                    attachment_set_ids: attachment_set_ids.to_vec(),
                    now,
                },
            )
            .await
            .map_err(business)
        })
    }

    fn person_name<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
        user_id: &'a str,
    ) -> StaffTaskFuture<'a, Option<String>, BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(staff_source_required(
                    "TASK_PEOPLE_NAME_SOURCE_REQUIRED",
                    "Staff Work requires the current People display-name port, which composition has not mounted.",
                ));
            };
            people_staff_facts::person_name(connection, company_id, user_id).await
        })
    }

    fn task_route<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        scope: &'a TaskScope,
        creator_user_id: &'a str,
        assignee_user_id: &'a str,
        phase: &'a str,
        approvers: &'a [String],
        service_task: bool,
    ) -> StaffTaskFuture<'a, RouteFact, BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(staff_source_required(
                    "TASK_WORKFLOW_ROUTE_SOURCE_REQUIRED",
                    "Staff Work requires the current Workflow route port, which composition has not mounted.",
                ));
            };
            let route = compute_staff_route(
                connection,
                scope,
                creator_user_id,
                assignee_user_id,
                phase,
                approvers,
                service_task,
            )
            .await?;
            Ok(RouteFact {
                blocked_reason: route.blocked_reason,
            })
        })
    }

    fn approval_view<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a StaffTaskActor,
        task: &'a TaskRow,
    ) -> StaffTaskFuture<'a, ApprovalView, BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(staff_source_required(
                    "TASK_WORKFLOW_APPROVAL_VIEW_SOURCE_REQUIRED",
                    "Staff Work requires the current Workflow approval-view port, which composition has not mounted.",
                ));
            };
            let view = staff_approval_view(
                connection,
                ViewStaffApproval {
                    company_id: &actor.company_id,
                    user_id: &actor.user_id,
                    role: "",
                    task_id: &task.id,
                },
            )
            .await?;
            Ok(ApprovalView {
                state: view.state,
                phase: view.phase,
                can_decide: view.can_decide,
                blocked_reason: view.blocked_reason,
                steps: view.steps,
            })
        })
    }

    fn open_approval<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        key: &'a str,
        task: &'a TaskRow,
        phase: &'a str,
        route: &'a RouteFact,
        version: i64,
    ) -> StaffTaskFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(staff_source_required(
                    "TASK_WORKFLOW_ROUTE_SOURCE_REQUIRED",
                    "Staff Work requires the current Workflow approval route, which composition has not mounted.",
                ));
            };
            if route.blocked_reason.is_some() {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "TASK_ROUTE_INVALID",
                    "The approval route is invalid for the selected scope.",
                ));
            }
            let approvers = phase_approvers(task, phase)?;
            let computed = compute_staff_route(
                connection,
                &route_scope(task),
                &task.creator_user_id,
                &task.assignee_user_id,
                phase,
                &approvers,
                false,
            )
            .await?;
            if computed.blocked_reason.is_some() {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "TASK_ROUTE_INVALID",
                    "The approval route is invalid for the selected scope.",
                ));
            }
            if !computed.steps.is_empty() {
                let replayed = current_approval(connection, &task.company_id, "task", &task.id)
                    .await?
                    .is_some_and(|instance| instance.id == format!("approval-{key}"));
                if !replayed {
                    let facts = ApprovalOpenGuardFacts {
                        key,
                        company_id: &task.company_id,
                        branch_id: task.branch_id.as_deref(),
                        department_id: task.department_id.as_deref(),
                        kind: "task",
                        record_id: &task.id,
                        phase,
                        record_version: version,
                        now: self.now,
                        checks: &computed.checks,
                        steps: &computed.steps,
                    };
                    run_open_guards(connection, &facts).await?;
                }
            }
            open_staff_approval(
                connection,
                OpenStaffApproval {
                    key,
                    company_id: &task.company_id,
                    branch_id: task.branch_id.as_deref(),
                    department_id: task.department_id.as_deref(),
                    task_id: task.id.as_str(),
                    phase,
                    requester_user_id: &task.creator_user_id,
                    assignee_user_id: Some(task.assignee_user_id.as_str()),
                    record_version: version,
                    steps: &computed.steps,
                    blocked_reason: None,
                    now: self.now,
                },
            )
            .await?;
            if let Some(first) = computed.steps.first() {
                let users = if first.candidate_user_ids.is_empty() {
                    vec![first.user_id.clone()]
                } else {
                    first.candidate_user_ids.clone()
                };
                for user in users {
                    notify_staff_task_approval(
                        connection,
                        NotifyStaffTaskApproval {
                            key,
                            company_id: &task.company_id,
                            user_id: &user,
                            task_id: &task.id,
                            version,
                            phase,
                            now: self.now,
                        },
                    )
                    .await?;
                }
            }
            Ok(())
        })
    }

    fn prepare_decision<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        key: &'a str,
        task: &'a TaskRow,
        approve: bool,
        note: &'a str,
        expected_version: i64,
    ) -> StaffTaskFuture<'a, DecisionFact, BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(staff_source_required(
                    "TASK_WORKFLOW_DECISION_SOURCE_REQUIRED",
                    "Staff Work requires the current Workflow decision port, which composition has not mounted.",
                ));
            };
            let replayed: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM approval_decisions d JOIN approval_instances i ON i.id=d.instance_id WHERE d.command_id=$1 AND i.company_id=$2 AND i.record_type='task' AND i.record_id=$3)",
            )
            .bind(key)
            .bind(&task.company_id)
            .bind(&task.id)
            .fetch_one(&mut *connection)
            .await
            .map_err(|error| business(PgTransactionError::from(error)))?;
            if !replayed
                && let Some(instance) =
                    current_approval(connection, &task.company_id, "task", &task.id)
                        .await?
                        .filter(|instance| instance.state == "pending")
            {
                let rows: Vec<(
                    String,
                    i64,
                    String,
                    String,
                    String,
                    Option<String>,
                    Option<String>,
                    Option<String>,
                    Option<String>,
                )> = sqlx::query_as(
                    "SELECT id,ordinal,approver_user_id,authority,state,approver_pool_json,required_role,stage,route_snapshot_json FROM approval_steps WHERE instance_id=$1 ORDER BY ordinal LIMIT 100",
                )
                .bind(&instance.id)
                .fetch_all(&mut *connection)
                .await
                .map_err(|error| business(PgTransactionError::from(error)))?;
                if let Some(current) = rows
                    .iter()
                    .find(|row| row.1 == instance.current_step && row.4 == "pending")
                {
                    if self.actor_assignment_id.is_empty() || self.actor_role.is_empty() {
                        return Err(decision_guard_facts_unavailable());
                    }
                    let step = StaffApprovalStep {
                        user_id: current.2.clone(),
                        authority: current.3.clone(),
                        candidate_user_ids: decision_step_candidates(&current.5, &current.2),
                        required_role: current.6.clone(),
                        stage: current.7.clone(),
                        snapshot_json: current.8.clone(),
                    };
                    let next = rows
                        .iter()
                        .filter(|row| row.1 > current.1 && row.4 == "pending")
                        .min_by_key(|row| row.1);
                    let next_recipients: Vec<String> = next
                        .map(|row| decision_step_candidates(&row.5, &row.2))
                        .unwrap_or_default();
                    let facts = ApprovalDecisionGuardFacts {
                        key,
                        company_id: &task.company_id,
                        kind: "task",
                        record_id: &task.id,
                        actor_user_id: &self.actor_user_id,
                        actor_assignment_id: &self.actor_assignment_id,
                        actor_role: &self.actor_role,
                        approve,
                        is_override: false,
                        instance_id: &instance.id,
                        instance_version: instance.version,
                        instance_requester_user_id: &instance.requester_user_id,
                        instance_assignee_user_id: instance.assignee_user_id.as_deref(),
                        instance_branch_id: instance.branch_id.as_deref(),
                        instance_department_id: instance.department_id.as_deref(),
                        step: &step,
                        step_id: &current.0,
                        step_ordinal: current.1,
                        step_pool_present: current.5.is_some(),
                        record_version: expected_version,
                        now: self.now,
                        authority_snapshot_guard: None,
                        has_next: next.is_some(),
                        next_recipients: &next_recipients,
                    };
                    run_decision_guards(connection, &facts).await?;
                }
            }
            let decision = prepare_staff_decision(
                connection,
                PrepareStaffDecision {
                    company_id: &task.company_id,
                    user_id: &self.actor_user_id,
                    role: &self.actor_role,
                    key,
                    task_id: &task.id,
                    approve,
                    note,
                    expected_version,
                    now: self.now,
                },
            )
            .await?;
            Ok(DecisionFact {
                phase: decision.phase,
                final_decision: decision.final_decision,
            })
        })
    }

    fn close_approvals<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        key: &'a str,
        task_id: &'a str,
        reason: &'a str,
        expected_version: i64,
    ) -> StaffTaskFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(staff_source_required(
                    "TASK_WORKFLOW_DECISION_SOURCE_REQUIRED",
                    "Staff Work requires the current Workflow decision port, which composition has not mounted.",
                ));
            };
            close_staff_approvals(
                connection,
                CloseStaffApprovals {
                    company_id: &self.actor_company_id,
                    key,
                    task_id,
                    user_id: &self.actor_user_id,
                    reason,
                    expected_version,
                    now: self.now,
                },
            )
            .await
        })
    }
}

/// Take the Staff Work owner locks as the attempt-local source preparation, so
/// every fact read and owner ledger write shares the same serializable unit the
/// owner expects.
#[derive(Clone, Copy)]
struct StaffWorkSources;

impl HoldingWorkSourcePreparation for StaffWorkSources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { lock_staff_task_sources(connection).await })
    }
}

fn staff_work_actor(
    user_id: &str,
    workspace: &WorkspaceLineageFact,
    assignment: &WorkAssignmentFact,
    permissions: Vec<String>,
    modules: Vec<String>,
    expires_at: i64,
) -> StaffTaskActor {
    StaffTaskActor {
        user_id: user_id.to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        permissions,
        modules,
        expires_at,
    }
}

pub(crate) fn current_staff_actor(current: &AuthorizedWorkContext) -> StaffTaskActor {
    let selected = current.selection();
    staff_work_actor(
        current.user_id().as_str(),
        selected.workspace(),
        selected.assignment(),
        current.command_iam_metadata().permissions.clone(),
        current.modules().to_vec(),
        current.expires_at(),
    )
}

fn apply_project_task_detail(
    detail: &mut TaskDetail,
    axes: Option<(bool, bool, bool)>,
) -> Result<(), BusinessError> {
    if detail.task.project_id.is_none() {
        return Ok(());
    }
    let Some((history, new_work, settle_existing)) = axes else {
        return Ok(());
    };
    if !history {
        return Err(crate::project_read::package_required());
    }
    let before = detail.permitted_actions.len();
    detail
        .permitted_actions
        .retain(|action| project_action_qualifies(action, new_work, settle_existing));
    if detail.blocked_reason.is_none() && detail.permitted_actions.is_empty() && before > 0 {
        detail.blocked_reason =
            Some("This retained Project task is available for history.".to_owned());
    }
    Ok(())
}

pub(crate) fn project_list_include(axes: Option<(bool, bool, bool)>) -> bool {
    axes.map(|(history, _, _)| history).unwrap_or(true)
}

pub(crate) fn project_action_qualifies(
    action: &str,
    new_work: bool,
    settle_existing: bool,
) -> bool {
    if matches!(action, "edit" | "revise" | "submit") {
        new_work
    } else {
        settle_existing
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProjectPurpose {
    NewWork,
    SettleExisting,
    History,
}

fn project_axis(axes: (bool, bool, bool), purpose: ProjectPurpose) -> bool {
    match purpose {
        ProjectPurpose::History => axes.0,
        ProjectPurpose::NewWork => axes.1,
        ProjectPurpose::SettleExisting => axes.2,
    }
}

fn project_purchase_denied(
    tasks: (bool, bool, bool),
    wbs: (bool, bool, bool),
    purpose: ProjectPurpose,
) -> bool {
    !project_axis(tasks, purpose) || !project_axis(wbs, purpose)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct StoredTaskSource {
    id: String,
    company_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    creator_user_id: String,
    assignee_user_id: String,
    project_id: Option<String>,
    template_id: Option<String>,
    schedule_id: Option<String>,
    state: String,
    version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ProjectSnapshot {
    id: String,
    company_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    owner_user_id: String,
}

fn project_snapshot_changed(before: &ProjectSnapshot, after: Option<&ProjectSnapshot>) -> bool {
    let Some(after) = after else {
        return true;
    };
    before.id != after.id
        || before.company_id != after.company_id
        || before.branch_id != after.branch_id
        || before.department_id != after.department_id
        || before.owner_user_id != after.owner_user_id
}

fn revoke_record_id(id: &str, delegation_id: &str) -> String {
    format!("{}:{}", id, delegation_id)
}

fn project_replay(
    stored: Option<&StoredTaskReceipt>,
    operations: &[&str],
    actor_id: &str,
    company_id: &str,
    record_id: &str,
) -> bool {
    let Some(stored) = stored else {
        return false;
    };
    operations.contains(&stored.operation.as_str())
        && stored.actor_id == actor_id
        && stored.company_id == company_id
        && stored.record_id == record_id
}

struct ProjectGate {
    task_id: String,
    before: Option<StoredTaskSource>,
    expected_project: Option<String>,
    expected_assignee: Option<String>,
    projects: Vec<ProjectSnapshot>,
    purpose: ProjectPurpose,
    replay: bool,
    ack_state: bool,
}

fn project_gate_plan(
    before: &Option<StoredTaskSource>,
    replay: bool,
    requested: Option<(Option<String>, String)>,
    purpose: ProjectPurpose,
) -> (Option<String>, Option<String>, Vec<String>, ProjectPurpose) {
    let before_project = before.as_ref().and_then(|row| row.project_id.clone());
    let before_assignee = before.as_ref().map(|row| row.assignee_user_id.clone());
    let (expected_project, expected_assignee) = if replay {
        (before_project.clone(), before_assignee)
    } else if let Some((project, assignee)) = requested {
        (project, Some(assignee))
    } else {
        (before_project.clone(), before_assignee)
    };
    let mut projects = Vec::new();
    for project in [before_project, expected_project.clone()]
        .into_iter()
        .flatten()
    {
        if !projects.contains(&project) {
            projects.push(project);
        }
    }
    (
        expected_project,
        expected_assignee,
        projects,
        if replay {
            ProjectPurpose::History
        } else {
            purpose
        },
    )
}

fn project_source_changed(
    before: &Option<StoredTaskSource>,
    after: &Option<StoredTaskSource>,
    expected_project: &Option<String>,
    expected_assignee: Option<&str>,
    actor_user_id: &str,
) -> bool {
    let Some(after) = after else {
        return true;
    };
    if after.project_id != *expected_project {
        return true;
    }
    if let Some(expected) = expected_assignee && after.assignee_user_id != expected {
        return true;
    }
    match before {
        Some(before) => {
            before.id != after.id
                || before.company_id != after.company_id
                || before.branch_id != after.branch_id
                || before.department_id != after.department_id
                || before.creator_user_id != after.creator_user_id
                || before.template_id != after.template_id
                || before.schedule_id != after.schedule_id
        }
        None => after.creator_user_id != actor_user_id,
    }
}

fn project_ack_changed(
    after: &StoredTaskSource,
    receipt: &TaskReceipt,
    task_id: &str,
    replay: bool,
    check_state: bool,
) -> bool {
    if replay || receipt.id != task_id {
        return false;
    }
    after.version != receipt.version || (check_state && after.state != receipt.state)
}

fn project_source_error() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PROJECT_TASK_SOURCE_CHANGED",
        "The original Project task workspace or owner changed.",
    )
}

async fn stored_task_source(
    connection: &mut PgConnection,
    company_id: &str,
    task_id: &str,
) -> Result<Option<StoredTaskSource>, BusinessError> {
    let row = sqlx::query_as::<
        _,
        (
            String,
            String,
            Option<String>,
            Option<String>,
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            String,
            i64,
        ),
    >(
        "SELECT id,company_id,branch_id,department_id,creator_user_id,assignee_user_id,project_id,template_id,schedule_id,state,version FROM staff_tasks WHERE id=$1 AND company_id=$2",
    )
    .bind(task_id)
    .bind(company_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|error| business(PgTransactionError::from(error)))?;
    Ok(row.map(
        |(
            id,
            company_id,
            branch_id,
            department_id,
            creator_user_id,
            assignee_user_id,
            project_id,
            template_id,
            schedule_id,
            state,
            version,
        )| StoredTaskSource {
            id,
            company_id,
            branch_id,
            department_id,
            creator_user_id,
            assignee_user_id,
            project_id,
            template_id,
            schedule_id,
            state,
            version,
        },
    ))
}

async fn project_snapshot(
    connection: &mut PgConnection,
    company_id: &str,
    project_id: &str,
) -> Result<Option<ProjectSnapshot>, BusinessError> {
    let row = sqlx::query_as::<
        _,
        (
            String,
            String,
            Option<String>,
            Option<String>,
            String,
        ),
    >(
        "SELECT id,company_id,branch_id,department_id,owner_user_id FROM staff_projects WHERE id=$1 AND company_id=$2",
    )
    .bind(project_id)
    .bind(company_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|error| business(PgTransactionError::from(error)))?;
    Ok(row.map(
        |(id, company_id, branch_id, department_id, owner_user_id)| ProjectSnapshot {
            id,
            company_id,
            branch_id,
            department_id,
            owner_user_id,
        },
    ))
}

#[allow(clippy::too_many_arguments)]
async fn project_gate_pre(
    repository: &mut PgStaffTasks<'_>,
    current: &AuthorizedWorkContext,
    actor: &StaffTaskActor,
    holding: &HoldingId,
    key: &str,
    task_id: &str,
    record_id: &str,
    operations: &[&str],
    requested: Option<(Option<String>, String)>,
    purpose: ProjectPurpose,
    ack_state: bool,
    now: i64,
) -> Result<Option<ProjectGate>, BusinessError> {
    let axes = {
        let connection = repository.connection().ok_or_else(unavailable)?;
        OperationsPurchaseHistoryAdapter::project_command_axes(
            connection,
            holding,
            &actor.company_id,
            now,
        )
        .await?
    };
    let Some((tasks, wbs)) = axes else {
        return Ok(None);
    };
    let stored = repository
        .stored_receipt(key)
        .await
        .map_err(business)?;
    let replay = project_replay(
        stored.as_ref(),
        operations,
        &actor.user_id,
        &actor.company_id,
        record_id,
    );
    let before = {
        let connection = repository.connection().ok_or_else(unavailable)?;
        stored_task_source(connection, &actor.company_id, task_id).await?
    };
    let (expected_project, expected_assignee, projects, effective) =
        project_gate_plan(&before, replay, requested, purpose);
    if projects.is_empty() {
        return Ok(None);
    }
    let mut snapshots = Vec::with_capacity(projects.len());
    for project in &projects {
        let found = {
            let connection = repository.connection().ok_or_else(unavailable)?;
            project_snapshot(connection, &actor.company_id, project).await?
        };
        let Some(found) = found else {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "PROJECT_NOT_FOUND",
                "Project not found in the current workspace.",
            ));
        };
        snapshots.push(found);
    }
    if project_purchase_denied(tasks, wbs, effective) {
        return Err(crate::project_read::package_required());
    }
    {
        let connection = repository.connection().ok_or_else(unavailable)?;
        require_selected_actor_current(connection, current, now)
            .await
            .map_err(business)?;
    }
    Ok(Some(ProjectGate {
        task_id: task_id.to_owned(),
        before,
        expected_project,
        expected_assignee,
        projects: snapshots,
        purpose: effective,
        replay,
        ack_state,
    }))
}

async fn project_gate_post(
    repository: &mut PgStaffTasks<'_>,
    current: &AuthorizedWorkContext,
    actor: &StaffTaskActor,
    holding: &HoldingId,
    gate: &ProjectGate,
    receipt: &TaskReceipt,
    now: i64,
) -> Result<(), BusinessError> {
    let after = {
        let connection = repository.connection().ok_or_else(unavailable)?;
        stored_task_source(connection, &actor.company_id, &gate.task_id).await?
    };
    if project_source_changed(
        &gate.before,
        &after,
        &gate.expected_project,
        gate.expected_assignee.as_deref(),
        &actor.user_id,
    ) {
        return Err(project_source_error());
    }
    for before in &gate.projects {
        let current = {
            let connection = repository.connection().ok_or_else(unavailable)?;
            project_snapshot(connection, &before.company_id, &before.id).await?
        };
        if project_snapshot_changed(before, current.as_ref()) {
            return Err(project_source_error());
        }
    }
    if let Some(after) = after.as_ref()
        && project_ack_changed(after, receipt, &gate.task_id, gate.replay, gate.ack_state)
    {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "PROJECT_TASK_SOURCE_CHANGED",
            "The completed Project task changed after its owner receipt.",
        ));
    }
    {
        let connection = repository.connection().ok_or_else(unavailable)?;
        require_selected_actor_current(connection, current, now)
            .await
            .map_err(business)?;
    }
    let axes = {
        let connection = repository.connection().ok_or_else(unavailable)?;
        OperationsPurchaseHistoryAdapter::project_command_axes(
            connection,
            holding,
            &actor.company_id,
            now,
        )
        .await?
    };
    if let Some((tasks, wbs)) = axes && project_purchase_denied(tasks, wbs, gate.purpose) {
        return Err(crate::project_read::package_required());
    }
    Ok(())
}

async fn reroute_task_id(
    connection: &mut PgConnection,
    company_id: &str,
    instance_id: &str,
) -> Result<Option<String>, BusinessError> {
    sqlx::query_scalar(
        "SELECT record_id FROM approval_instances WHERE id=$1 AND company_id=$2 AND record_type='task'",
    )
    .bind(instance_id)
    .bind(company_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|error| business(PgTransactionError::from(error)))
}

async fn reroute_gate_pre(
    repository: &mut PgStaffTasks<'_>,
    current: &AuthorizedWorkContext,
    actor: &StaffTaskActor,
    holding: &HoldingId,
    key: &str,
    instance_id: &str,
    now: i64,
) -> Result<Option<ProjectGate>, BusinessError> {
    let task_id = {
        let connection = repository.connection().ok_or_else(unavailable)?;
        reroute_task_id(connection, &actor.company_id, instance_id).await?
    };
    let Some(task_id) = task_id else {
        return Ok(None);
    };
    project_gate_pre(
        repository,
        current,
        actor,
        holding,
        key,
        &task_id,
        instance_id,
        &["task.approval.reroute"],
        None,
        ProjectPurpose::SettleExisting,
        false,
        now,
    )
    .await
}

async fn reroute_gate_post(
    repository: &mut PgStaffTasks<'_>,
    current: &AuthorizedWorkContext,
    actor: &StaffTaskActor,
    holding: &HoldingId,
    gate: &ProjectGate,
    instance_id: &str,
    now: i64,
) -> Result<(), BusinessError> {
    let resolved = {
        let connection = repository.connection().ok_or_else(unavailable)?;
        reroute_task_id(connection, &actor.company_id, instance_id).await?
    };
    if resolved.as_deref() != Some(gate.task_id.as_str()) {
        return Err(project_source_error());
    }
    let after = {
        let connection = repository.connection().ok_or_else(unavailable)?;
        stored_task_source(connection, &actor.company_id, &gate.task_id).await?
    };
    if project_source_changed(
        &gate.before,
        &after,
        &gate.expected_project,
        gate.expected_assignee.as_deref(),
        &actor.user_id,
    ) {
        return Err(project_source_error());
    }
    for before in &gate.projects {
        let current_snapshot = {
            let connection = repository.connection().ok_or_else(unavailable)?;
            project_snapshot(connection, &before.company_id, &before.id).await?
        };
        if project_snapshot_changed(before, current_snapshot.as_ref()) {
            return Err(project_source_error());
        }
    }
    {
        let connection = repository.connection().ok_or_else(unavailable)?;
        require_selected_actor_current(connection, current, now)
            .await
            .map_err(business)?;
    }
    let axes = {
        let connection = repository.connection().ok_or_else(unavailable)?;
        OperationsPurchaseHistoryAdapter::project_command_axes(
            connection,
            holding,
            &actor.company_id,
            now,
        )
        .await?
    };
    if let Some((tasks, wbs)) = axes && project_purchase_denied(tasks, wbs, gate.purpose) {
        return Err(crate::project_read::package_required());
    }
    Ok(())
}

async fn detail_options(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    actor: &StaffTaskActor,
    detail: &TaskDetail,
    now: i64,
) -> Result<Value, BusinessError> {
    let empty = crate::project_task_creation::empty_options_value;
    let Some(project_id) = detail.task.project_id.as_deref() else {
        return Ok(empty());
    };
    let can_manage = actor.has("records.write");
    if !can_manage
        || !detail
            .permitted_actions
            .iter()
            .any(|action| action == "edit" || action == "revise")
    {
        return Ok(empty());
    }
    let visible = social_project_reference(
        connection,
        &actor.company_id,
        &actor.user_id,
        project_id,
        SocialProjectAccess::Handover,
    )
    .await?
    .is_some();
    let linked = crate::project_task_creation::linked_active_staff(
        connection,
        &actor.company_id,
        &actor.user_id,
        now,
    )
    .await?;
    let current_context = require_selected_actor_current(connection, current, now)
        .await
        .is_ok();
    if !crate::project_task_creation::detail_options_eligible(
        visible,
        &detail.permitted_actions,
        linked,
        can_manage,
        current_context,
    ) {
        return Ok(empty());
    }
    let options = crate::project_task_creation::picker_result_or_empty(
        crate::project_task_creation::picker_options(connection, &actor.company_id).await,
    );
    Ok(
        crate::project_task_creation::options_value(&options)
            .unwrap_or_else(|_| empty()),
    )
}

#[derive(Clone)]
pub struct StaffWorkConfiguration {
    holding: HoldingId,
    default_company: CompanyId,
}

impl StaffWorkConfiguration {
    pub fn new(holding: HoldingId, default_company: CompanyId) -> Self {
        Self { holding, default_company }
    }
}

/// Native `task.approval.reroute` command authority on the selected work context.
struct RerouteAuthority<'a, C> {
    current: &'a AuthorizedWorkContext,
    clock: &'a C,
    expected: &'a WorkflowRequest,
}

fn reroute_changed() -> PgTransactionError<BusinessError> {
    BusinessError::new(
        FailureKind::Conflict,
        "TASK_VERSION_CHANGED",
        "The task or approval changed; reload before rerouting.",
    )
    .into()
}

fn reroute_actor(
    current: &AuthorizedWorkContext,
) -> Result<WorkflowCommandActor, PgTransactionError<BusinessError>> {
    let selection = current.selection();
    let assignment = selection.assignment();
    let workspace = selection.workspace();
    let field = |value: Option<&str>| {
        value
            .map(|v| CommandField::Value(v.into()))
            .unwrap_or(CommandField::Null)
    };
    Ok(WorkflowCommandActor {
        user_id: current.user_id().clone(),
        assignment_id: assignment.id.clone(),
        role: assignment.role.clone(),
        company_id: workspace.company_id.clone(),
        branch_id: field(workspace.branch_id.as_ref().map(|v| v.as_str())),
        department_id: field(workspace.department_id.as_ref().map(|v| v.as_str())),
        authority: CommandField::Value(WorkAuthority {
            session_id: current.session_id().as_str().into(),
            revision: selection.revision(),
            assignment_version: assignment.version,
        }),
        iam: CommandField::Value(WorkflowCommandJson::from_serializable(
            &project_command_iam(current)?,
        )?),
        assignment_scope_kind: match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        }
        .into(),
        assignment_scope_node_id: assignment.scope_node_id.as_ref().map(|v| v.as_str().into()),
    })
}

impl<C: Clock + Sync> PgCommandAuthority for RerouteAuthority<'_, C> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        if !connection.is_in_transaction() {
            return Err(PersistenceError::new("TASK_REROUTE_TRANSACTION_REQUIRED").into());
        }
        Ok(())
    }

    async fn authorize(
        &mut self,
        connection: &mut PgConnection,
        request: &WorkflowRequest,
    ) -> Result<WorkflowCommandActor, PgTransactionError<BusinessError>> {
        if request.key != self.expected.key
            || request.operation != self.expected.operation
            || request.record_id != self.expected.record_id
            || request.input != self.expected.input
        {
            return Err(reroute_changed());
        }
        require_selected_actor_current(connection, self.current, self.clock.now().get()).await?;
        reroute_actor(self.current)
    }

    async fn verify_command(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowCommandActor,
        request: &WorkflowRequest,
        _: CommandDisposition,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        self.authorize(connection, request).await.map(|_| ())
    }
}

/// Eligibility mirrors the retained reroute guards: the actor holds current
/// Company authority and the replacement is a current staff member. The native
/// command still rejects the requester/assignee and stale-route cases itself.
struct RerouteEligibility;

impl TaskRerouteEligibility for RerouteEligibility {
    async fn can_reroute(
        &mut self,
        connection: &mut PgConnection,
        actor: &WorkflowCommandActor,
        _: &TaskRerouteTaskRow,
    ) -> Result<bool, PgTransactionError<BusinessError>> {
        company_owner(
            connection,
            actor.company_id.as_str(),
            actor.user_id.as_str(),
        )
        .await
        .map_err(Into::into)
    }

    async fn approver_eligible(
        &mut self,
        connection: &mut PgConnection,
        actor: &WorkflowCommandActor,
        approver_user_id: &str,
    ) -> Result<bool, PgTransactionError<BusinessError>> {
        if approver_user_id == actor.user_id.as_str() {
            return Ok(false);
        }
        Ok(people_staff_facts::active_staff(
            connection,
            actor.company_id.as_str(),
            approver_user_id,
        )
        .await?
        .is_some())
    }
}

struct RerouteIds;
impl IdentifierSource for RerouteIds {
    fn next(&mut self) -> RecordId {
        RecordId::new(uuid::Uuid::new_v4().to_string()).expect("generated UUID")
    }
}

pub struct StaffWorkService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: StaffWorkConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> StaffWorkService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: StaffWorkConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "module.operations.read".into(),
            module: Some("operations".into()),
            destination: "operations".into(),
            api: true,
        }
    }

    fn command_access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "records.write".into(),
            module: Some("operations".into()),
            destination: "operations".into(),
            api: true,
        }
    }

    pub async fn read<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        kind: StaffWorkHttpReadKind,
    ) -> Result<StaffWorkHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                Self::access(),
                StaffWorkSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let clock = clock.clone();
                    let kind = kind.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope().into());
                        }
                        current.require_permission("module.operations.read")?;
                        let actor = current_staff_actor(current);
                        let now = clock.now().get();
                        let mut repository = PgStaffTasks::new(connection);
                        let mut sources = PgStaffTaskSources::new(StaffWorkFactDelegates {
                            now,
                            actor_user_id: actor.user_id.clone(),
                            actor_company_id: actor.company_id.clone(),
                            actor_assignment_id: actor.assignment_id.clone(),
                            actor_role: current.selection().assignment().role.clone(),
                        });
                        let data = match kind {
                            StaffWorkHttpReadKind::Workspace { project_id } => {
                                let axes = {
                                    let connection =
                                        repository.connection().ok_or_else(unavailable)?;
                                    OperationsPurchaseHistoryAdapter::project_task_axes(
                                        connection,
                                        current.holding_id(),
                                        &actor.company_id,
                                        now,
                                    )
                                    .await?
                                };
                                repository.set_project_history(project_list_include(axes));
                                let mut rows = list_tasks(
                                    &actor,
                                    &mut repository,
                                    &mut sources,
                                    project_id.as_deref(),
                                    now,
                                )
                                .await?;
                                let decorated = staff_task_work_rows(
                                    &actor,
                                    &mut repository,
                                    &mut sources,
                                    now,
                                )
                                .await?;
                                for work_row in &decorated {
                                    if let Some(blocked_reason) = &work_row.blocked_reason {
                                        if let Some(row) =
                                            rows.iter_mut().find(|row| row.id == work_row.id)
                                        {
                                            row.blocked_reason = Some(blocked_reason.clone());
                                        }
                                    }
                                }
                                serde_json::to_value(&rows).map_err(|_| unavailable())?
                            }
                            StaffWorkHttpReadKind::Inbox { project_id } => {
                                let axes = {
                                    let connection =
                                        repository.connection().ok_or_else(unavailable)?;
                                    OperationsPurchaseHistoryAdapter::project_task_axes(
                                        connection,
                                        current.holding_id(),
                                        &actor.company_id,
                                        now,
                                    )
                                    .await?
                                };
                                repository.set_project_history(project_list_include(axes));
                                serde_json::to_value(
                                    assigned_tasks(
                                        &actor,
                                        &mut repository,
                                        &mut sources,
                                        project_id.as_deref(),
                                        now,
                                    )
                                    .await?,
                                )
                                .map_err(|_| unavailable())?
                            }
                            StaffWorkHttpReadKind::Detail(id) => {
                                let mut detail =
                                    task_detail(&actor, &mut repository, &mut sources, &id, now)
                                        .await?;
                                let timeline = task_timeline(
                                    &actor,
                                    &mut repository,
                                    &mut sources,
                                    &id,
                                    now,
                                )
                                .await?;
                                let connection =
                                    repository.connection().ok_or_else(unavailable)?;
                                let axes = if detail.task.project_id.is_some() {
                                    OperationsPurchaseHistoryAdapter::project_task_axes(
                                        connection,
                                        current.holding_id(),
                                        &actor.company_id,
                                        now,
                                    )
                                    .await?
                                } else {
                                    None
                                };
                                apply_project_task_detail(&mut detail, axes)?;
                                let mut data =
                                    serde_json::to_value(&detail).map_err(|_| unavailable())?;
                                let options =
                                    detail_options(connection, current, &actor, &detail, now)
                                        .await?;
                                if let Some(object) = data.as_object_mut() {
                                    object.insert("options".to_owned(), options);
                                    object.insert(
                                        "timeline".to_owned(),
                                        serde_json::to_value(&timeline)
                                            .map_err(|_| unavailable())?,
                                    );
                                }
                                data
                            }
                        };
                        Ok(StaffWorkHttpResponse {
                            data,
                            context: context_value(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: StaffWorkHttpCommand,
        key: CommandKey,
    ) -> Result<StaffWorkHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let mut selection = input()?;
                    selection.mutation = true;
                    Ok(selection)
                },
                Self::command_access(),
                StaffWorkSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        let actor = current_staff_actor(current);
                        let now = clock.now().get();
                        let mut repository = PgStaffTasks::new(connection);
                        let mut sources = PgStaffTaskSources::new(StaffWorkFactDelegates {
                            now,
                            actor_user_id: actor.user_id.clone(),
                            actor_company_id: actor.company_id.clone(),
                            actor_assignment_id: actor.assignment_id.clone(),
                            actor_role: current.selection().assignment().role.clone(),
                        });
                        let receipt: serde_json::Value = match command {
                            StaffWorkHttpCommand::Save {
                                id,
                                revision,
                                command,
                            } => {
                                let task_id =
                                    task_record_id(&command, key.as_str(), id.as_deref());
                                let operation = if revision {
                                    "task.revise"
                                } else if id.is_some() {
                                    "task.update"
                                } else {
                                    "task.create"
                                };
                                let gate = project_gate_pre(
                                    &mut repository,
                                    current,
                                    &actor,
                                    current.holding_id(),
                                    key.as_str(),
                                    &task_id,
                                    &task_id,
                                    &[operation],
                                    Some((
                                        command.project_id.clone(),
                                        command.assignee_user_id.clone(),
                                    )),
                                    ProjectPurpose::NewWork,
                                    true,
                                    now,
                                )
                                .await?;
                                let value = save_task(
                                    &actor,
                                    &mut repository,
                                    &mut sources,
                                    id.as_deref(),
                                    &command,
                                    key.as_str(),
                                    revision,
                                    now,
                                )
                                .await?;
                                if let Some(gate) = gate.as_ref() {
                                    project_gate_post(
                                        &mut repository,
                                        current,
                                        &actor,
                                        current.holding_id(),
                                        gate,
                                        &value,
                                        now,
                                    )
                                    .await?;
                                }
                                serde_json::to_value(value).map_err(|_| unavailable())?
                            }
                            StaffWorkHttpCommand::Transition { id, command } => {
                                let operation =
                                    format!("task.{}", command.action.as_str());
                                let purpose = if command.action == TaskAction::Submit {
                                    ProjectPurpose::NewWork
                                } else {
                                    ProjectPurpose::SettleExisting
                                };
                                let gate = project_gate_pre(
                                    &mut repository,
                                    current,
                                    &actor,
                                    current.holding_id(),
                                    key.as_str(),
                                    &id,
                                    &id,
                                    &[operation.as_str()],
                                    None,
                                    purpose,
                                    true,
                                    now,
                                )
                                .await?;
                                let value = transition_task(
                                    &actor,
                                    &mut repository,
                                    &mut sources,
                                    &id,
                                    &command,
                                    key.as_str(),
                                    now,
                                )
                                .await?;
                                if let Some(gate) = gate.as_ref() {
                                    project_gate_post(
                                        &mut repository,
                                        current,
                                        &actor,
                                        current.holding_id(),
                                        gate,
                                        &value,
                                        now,
                                    )
                                    .await?;
                                }
                                serde_json::to_value(value).map_err(|_| unavailable())?
                            }
                            StaffWorkHttpCommand::Delegate { id, command } => {
                                let gate = project_gate_pre(
                                    &mut repository,
                                    current,
                                    &actor,
                                    current.holding_id(),
                                    key.as_str(),
                                    &id,
                                    &id,
                                    &["task.delegate"],
                                    None,
                                    ProjectPurpose::SettleExisting,
                                    false,
                                    now,
                                )
                                .await?;
                                let value = delegate_task(
                                    &actor,
                                    &mut repository,
                                    &mut sources,
                                    &id,
                                    &command,
                                    key.as_str(),
                                    now,
                                )
                                .await?;
                                if let Some(gate) = gate.as_ref() {
                                    project_gate_post(
                                        &mut repository,
                                        current,
                                        &actor,
                                        current.holding_id(),
                                        gate,
                                        &value,
                                        now,
                                    )
                                    .await?;
                                }
                                serde_json::to_value(value).map_err(|_| unavailable())?
                            }
                            StaffWorkHttpCommand::Reschedule { id, command } => {
                                let gate = project_gate_pre(
                                    &mut repository,
                                    current,
                                    &actor,
                                    current.holding_id(),
                                    key.as_str(),
                                    &id,
                                    &id,
                                    &["task.reschedule"],
                                    None,
                                    ProjectPurpose::SettleExisting,
                                    false,
                                    now,
                                )
                                .await?;
                                let value = reschedule_task(
                                    &actor,
                                    &mut repository,
                                    &mut sources,
                                    &id,
                                    &command,
                                    key.as_str(),
                                    now,
                                )
                                .await?;
                                if let Some(gate) = gate.as_ref() {
                                    project_gate_post(
                                        &mut repository,
                                        current,
                                        &actor,
                                        current.holding_id(),
                                        gate,
                                        &value,
                                        now,
                                    )
                                    .await?;
                                }
                                serde_json::to_value(value).map_err(|_| unavailable())?
                            }
                            StaffWorkHttpCommand::Revoke { id, command, .. } => {
                                let record_id = revoke_record_id(&id, &command.delegation_id);
                                let gate = project_gate_pre(
                                    &mut repository,
                                    current,
                                    &actor,
                                    current.holding_id(),
                                    key.as_str(),
                                    &id,
                                    &record_id,
                                    &["task.delegate-revoke"],
                                    None,
                                    ProjectPurpose::SettleExisting,
                                    false,
                                    now,
                                )
                                .await?;
                                let value = revoke_task_delegation(
                                    &actor,
                                    &mut repository,
                                    &mut sources,
                                    &id,
                                    &command,
                                    key.as_str(),
                                    now,
                                )
                                .await?;
                                if let Some(gate) = gate.as_ref() {
                                    project_gate_post(
                                        &mut repository,
                                        current,
                                        &actor,
                                        current.holding_id(),
                                        gate,
                                        &value,
                                        now,
                                    )
                                    .await?;
                                }
                                serde_json::to_value(value).map_err(|_| unavailable())?
                            }
                            StaffWorkHttpCommand::Reassign { id, command } => {
                                let gate = project_gate_pre(
                                    &mut repository,
                                    current,
                                    &actor,
                                    current.holding_id(),
                                    key.as_str(),
                                    &id,
                                    &id,
                                    &["task.reassign"],
                                    None,
                                    ProjectPurpose::SettleExisting,
                                    false,
                                    now,
                                )
                                .await?;
                                let value = reassign_task(
                                    &actor,
                                    &mut repository,
                                    &mut sources,
                                    &id,
                                    &command,
                                    key.as_str(),
                                    now,
                                )
                                .await?;
                                if let Some(gate) = gate.as_ref() {
                                    project_gate_post(
                                        &mut repository,
                                        current,
                                        &actor,
                                        current.holding_id(),
                                        gate,
                                        &value,
                                        now,
                                    )
                                    .await?;
                                }
                                serde_json::to_value(value).map_err(|_| unavailable())?
                            }
                            StaffWorkHttpCommand::Reopen { id, command } => {
                                let gate = project_gate_pre(
                                    &mut repository,
                                    current,
                                    &actor,
                                    current.holding_id(),
                                    key.as_str(),
                                    &id,
                                    &id,
                                    &["task.reopen"],
                                    None,
                                    ProjectPurpose::SettleExisting,
                                    false,
                                    now,
                                )
                                .await?;
                                let value = reopen_task(
                                    &actor,
                                    &mut repository,
                                    &mut sources,
                                    &id,
                                    &command,
                                    key.as_str(),
                                    now,
                                )
                                .await?;
                                if let Some(gate) = gate.as_ref() {
                                    project_gate_post(
                                        &mut repository,
                                        current,
                                        &actor,
                                        current.holding_id(),
                                        gate,
                                        &value,
                                        now,
                                    )
                                    .await?;
                                }
                                serde_json::to_value(value).map_err(|_| unavailable())?
                            }
                            StaffWorkHttpCommand::SetProject { id, command } => {
                                let gate = project_gate_pre(
                                    &mut repository,
                                    current,
                                    &actor,
                                    current.holding_id(),
                                    key.as_str(),
                                    &id,
                                    &id,
                                    &["task.set_project"],
                                    None,
                                    ProjectPurpose::SettleExisting,
                                    false,
                                    now,
                                )
                                .await?;
                                let value = set_project_task(
                                    &actor,
                                    &mut repository,
                                    &mut sources,
                                    &id,
                                    &command,
                                    key.as_str(),
                                    now,
                                )
                                .await?;
                                if let Some(gate) = gate.as_ref() {
                                    project_gate_post(
                                        &mut repository,
                                        current,
                                        &actor,
                                        current.holding_id(),
                                        gate,
                                        &value,
                                        now,
                                    )
                                    .await?;
                                }
                                serde_json::to_value(value).map_err(|_| unavailable())?
                            }
                            StaffWorkHttpCommand::Unblock { id, command } => {
                                let gate = project_gate_pre(
                                    &mut repository,
                                    current,
                                    &actor,
                                    current.holding_id(),
                                    key.as_str(),
                                    &id,
                                    &id,
                                    &["task.unblock"],
                                    None,
                                    ProjectPurpose::SettleExisting,
                                    false,
                                    now,
                                )
                                .await?;
                                let value = unblock_task(
                                    &actor,
                                    &mut repository,
                                    &mut sources,
                                    &id,
                                    &command,
                                    key.as_str(),
                                    now,
                                )
                                .await?;
                                if let Some(gate) = gate.as_ref() {
                                    project_gate_post(
                                        &mut repository,
                                        current,
                                        &actor,
                                        current.holding_id(),
                                        gate,
                                        &value,
                                        now,
                                    )
                                    .await?;
                                }
                                serde_json::to_value(value).map_err(|_| unavailable())?
                            }
                            StaffWorkHttpCommand::Reroute { id, command } => {
                                let request = WorkflowRequest {
                                    key: key.as_str().to_owned(),
                                    operation: "task.approval.reroute".to_owned(),
                                    record_id: id.clone(),
                                    input: WorkflowCommandJson::from_serializable(&command)?,
                                };
                                let gate = reroute_gate_pre(
                                    &mut repository,
                                    current,
                                    &actor,
                                    current.holding_id(),
                                    key.as_str(),
                                    &id,
                                    now,
                                )
                                .await?;
                                let mut authority = RerouteAuthority {
                                    current,
                                    clock: clock.as_ref(),
                                    expected: &request,
                                };
                                let mut eligibility = RerouteEligibility;
                                let mut ids = RerouteIds;
                                let outcome = execute_task_reroute(
                                    current.selection().workspace().company_id.clone(),
                                    repository.connection().ok_or_else(unavailable)?,
                                    &mut authority,
                                    clock.as_ref(),
                                    &mut ids,
                                    &mut eligibility,
                                    &request,
                                )
                                .await?;
                                if let Some(gate) = gate.as_ref() {
                                    reroute_gate_post(
                                        &mut repository,
                                        current,
                                        &actor,
                                        current.holding_id(),
                                        gate,
                                        &id,
                                        now,
                                    )
                                    .await?;
                                }
                                serde_json::from_str::<serde_json::Value>(outcome.result.as_str())
                                    .map_err(|_| unavailable())?
                            }
                        };
                        Ok(StaffWorkHttpResponse {
                            data: receipt,
                            context: context_value(current),
                        })
                    })
                },
            )
            .await
    }
}

pub struct StaffWorkBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<StaffWorkService<C>>,
}

impl<C: Clock + Send + Sync + 'static> StaffWorkBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<StaffWorkService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn transport_context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, CapturedHoldingMutation), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            CapturedHoldingMutation::capture(headers, branch, department),
        ))
    }

}

impl<C: Clock + Send + Sync + 'static> StaffWorkHttpBackend for StaffWorkBackend<C> {
    fn read<'a>(
        &'a self,
        request: StaffWorkHttpReadRequest<'a>,
    ) -> StaffWorkHttpFuture<'a, StaffWorkHttpResponse> {
        Box::pin(async move {
            let (proof, captured) = self.transport_context(request.headers)?;
            let default_company = self.service.configuration.default_company.clone();
            let public = unique_request_header(request.headers, "x-erpx-api-transport")? == Some("public");
            let rendered = public || request.headers.contains_key("x-erpx-context-company");
            let mut reply = self.service
                .read(
                    request.host,
                    proof,
                    move || {
                        if rendered {
                            captured.resolve_rendered_read()
                        } else {
                            captured.resolve_read(default_company)
                        }
                    },
                    request.kind,
                )
                .await
                .map_err(business)?;
            if public {
                erpx_work_projection_server::public::work_navigation_http::canonical_destination_links(&mut reply.data);
            }
            Ok(reply)
        })
    }

    fn command<'a>(
        &'a self,
        request: StaffWorkHttpCommandRequest<'a>,
    ) -> StaffWorkHttpFuture<'a, StaffWorkHttpResponse> {
        Box::pin(async move {
            let (proof, captured) = self.transport_context(request.headers)?;
            let public = unique_request_header(request.headers, "x-erpx-api-transport")? == Some("public");
            let mut reply = self.service
                .command(
                    request.host,
                    proof,
                    move || captured.resolve(),
                    request.command,
                    request.key,
                )
                .await
                .map_err(business)?;
            if public {
                erpx_work_projection_server::public::work_navigation_http::canonical_destination_links(&mut reply.data);
            }
            Ok(reply)
        })
    }
}

#[cfg(test)]
mod staff_work_tests {
    use super::*;
    use erpx_operations_server::public::staff_tasks::TaskScope;
    use erpx_platform_shared_server::public::RecordId;

    fn workspace() -> WorkspaceLineageFact {
        WorkspaceLineageFact {
            company_id: CompanyId::new("company").unwrap(),
            branch_id: Some(RecordId::new("branch").unwrap()),
            department_id: Some(RecordId::new("department").unwrap()),
            branch_slug: Some("branch".into()),
            department_slug: Some("department".into()),
        }
    }

    fn assignment() -> WorkAssignmentFact {
        WorkAssignmentFact {
            id: AssignmentId::new("assignment").unwrap(),
            user_id: erpx_platform_shared_server::public::UserId::new("user").unwrap(),
            company_id: CompanyId::new("company").unwrap(),
            role: "manager".into(),
            modules: vec!["operations".into()],
            scope_kind: WorkScopeKind::Department,
            scope_node_id: Some(RecordId::new("department").unwrap()),
            version: 3,
            valid_from: 0,
            valid_until: 9_999_999_999_999,
            revoked: false,
        }
    }

    fn detail_row(
        project_id: Option<&str>,
        actions: &[&str],
        blocked: Option<&str>,
    ) -> TaskDetail {
        TaskDetail {
            task: TaskRow {
                id: "task-1".into(),
                company_id: "company".into(),
                branch_id: None,
                department_id: None,
                title: "Task".into(),
                description: String::new(),
                creator_user_id: "creator".into(),
                assignee_user_id: "assignee".into(),
                due_at: None,
                project_id: project_id.map(|value| value.to_owned()),
                source_post_id: None,
                start_approvers_json: "[]".into(),
                completion_approvers_json: "[]".into(),
                state: "in_progress".into(),
                blocked_reason: None,
                revision: 1,
                version: 1,
                template_id: None,
                template_version: None,
                schedule_id: None,
                occurrence_at: None,
                completion_note: String::new(),
                active_delegation_id: None,
                active_delegate_user_id: None,
                active_delegate_name: None,
                active_delegate_expires_at: None,
                active_delegate_reason: None,
                active_delegate_version: None,
                created_at: 0,
                updated_at: 0,
            },
            approval: ApprovalView {
                state: "in_progress".into(),
                phase: None,
                can_decide: false,
                blocked_reason: None,
                steps: Value::Null,
            },
            permitted_actions: actions.iter().map(|action| action.to_string()).collect(),
            blocked_reason: blocked.map(|value| value.to_owned()),
            delegation: None,
            delegation_history: Vec::new(),
            attachments: Vec::new(),
        }
    }

    #[test]
    fn project_detail_preserves_non_project_and_disabled() {
        let mut plain = detail_row(None, &["edit", "start"], None);
        apply_project_task_detail(&mut plain, Some((false, false, false)))
            .expect("non-project preserved");
        assert_eq!(plain.permitted_actions, ["edit", "start"]);
        assert_eq!(plain.blocked_reason, None);

        let mut disabled = detail_row(Some("project-1"), &["edit", "start"], None);
        apply_project_task_detail(&mut disabled, None).expect("disabled preserved");
        assert_eq!(disabled.permitted_actions, ["edit", "start"]);
        assert_eq!(disabled.blocked_reason, None);
    }

    #[test]
    fn project_detail_requires_history() {
        let mut detail = detail_row(Some("project-1"), &["edit"], None);
        let error = apply_project_task_detail(&mut detail, Some((false, true, true)))
            .expect_err("history denied must refuse");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "PACKAGE_REQUIRED");
    }

    #[test]
    fn project_detail_filters_actions_by_purchase_axes() {
        let mut detail = detail_row(
            Some("project-1"),
            &["edit", "revise", "submit", "start", "complete"],
            None,
        );
        apply_project_task_detail(&mut detail, Some((true, false, true)))
            .expect("history granted");
        assert_eq!(detail.permitted_actions, ["start", "complete"]);
        assert_eq!(detail.blocked_reason, None);

        let mut detail = detail_row(
            Some("project-1"),
            &["edit", "revise", "submit", "start", "complete"],
            None,
        );
        apply_project_task_detail(&mut detail, Some((true, true, false)))
            .expect("history granted");
        assert_eq!(detail.permitted_actions, ["edit", "revise", "submit"]);

        let mut detail = detail_row(Some("project-1"), &["edit", "start"], None);
        apply_project_task_detail(&mut detail, Some((true, true, true)))
            .expect("shadow axes preserve");
        assert_eq!(detail.permitted_actions, ["edit", "start"]);
        assert_eq!(detail.blocked_reason, None);
    }

    #[test]
    fn project_detail_blocked_reason_follows_legacy_shape() {
        let mut emptied = detail_row(Some("project-1"), &["edit", "start"], None);
        apply_project_task_detail(&mut emptied, Some((true, false, false)))
            .expect("history granted");
        assert!(emptied.permitted_actions.is_empty());
        assert_eq!(
            emptied.blocked_reason.as_deref(),
            Some("This retained Project task is available for history.")
        );

        let mut blocked =
            detail_row(Some("project-1"), &["edit", "start"], Some("Route blocked"));
        apply_project_task_detail(&mut blocked, Some((true, false, false)))
            .expect("history granted");
        assert!(blocked.permitted_actions.is_empty());
        assert_eq!(blocked.blocked_reason.as_deref(), Some("Route blocked"));

        let mut already_empty = detail_row(Some("project-1"), &[], None);
        apply_project_task_detail(&mut already_empty, Some((true, false, false)))
            .expect("history granted");
        assert_eq!(already_empty.blocked_reason, None);
    }

    #[test]
    fn project_list_preserves_disabled() {
        assert!(project_list_include(None));
    }

    #[test]
    fn project_list_requires_history() {
        assert!(!project_list_include(Some((false, true, true))));
        assert!(!project_list_include(Some((false, false, false))));
        assert!(project_list_include(Some((true, false, false))));
        assert!(project_list_include(Some((true, true, true))));
    }

    #[test]
    fn project_action_new_work_mapping() {
        for action in ["edit", "revise", "submit"] {
            assert!(project_action_qualifies(action, true, false));
            assert!(!project_action_qualifies(action, false, true));
            assert!(project_action_qualifies(action, true, true));
            assert!(!project_action_qualifies(action, false, false));
        }
    }

    #[test]
    fn project_action_settle_existing_mapping() {
        for action in ["start", "complete", "approve", "delegate", "other"] {
            assert!(!project_action_qualifies(action, true, false));
            assert!(project_action_qualifies(action, false, true));
            assert!(project_action_qualifies(action, true, true));
            assert!(!project_action_qualifies(action, false, false));
        }
    }

    fn stored(project_id: Option<&str>, assignee_user_id: &str) -> StoredTaskSource {
        StoredTaskSource {
            id: "task-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: Some("department".into()),
            creator_user_id: "creator".into(),
            assignee_user_id: assignee_user_id.into(),
            project_id: project_id.map(|value| value.to_owned()),
            template_id: None,
            schedule_id: None,
            state: "ready".into(),
            version: 1,
        }
    }

    #[test]
    fn gate_plan_preserves_ordinary_tasks() {
        let (project, assignee, projects, purpose) = project_gate_plan(
            &None,
            false,
            Some((None, "assignee".into())),
            ProjectPurpose::NewWork,
        );
        assert_eq!(project, None);
        assert_eq!(assignee.as_deref(), Some("assignee"));
        assert!(projects.is_empty());
        assert_eq!(purpose, ProjectPurpose::NewWork);

        let before = stored(None, "assignee");
        let (_, _, projects, purpose) = project_gate_plan(
            &Some(before),
            false,
            None,
            ProjectPurpose::SettleExisting,
        );
        assert!(projects.is_empty());
        assert_eq!(purpose, ProjectPurpose::SettleExisting);
    }

    #[test]
    fn gate_plan_move_out_checks_the_stored_project() {
        let before = stored(Some("project-1"), "assignee");
        let (project, assignee, projects, _) = project_gate_plan(
            &Some(before),
            false,
            Some((None, "next".into())),
            ProjectPurpose::NewWork,
        );
        assert_eq!(project, None);
        assert_eq!(assignee.as_deref(), Some("next"));
        assert_eq!(projects, ["project-1"]);
    }

    #[test]
    fn gate_plan_replay_resolves_the_stored_task() {
        let before = stored(Some("project-1"), "assignee");
        let (project, assignee, projects, purpose) = project_gate_plan(
            &Some(before),
            true,
            Some((Some("project-2".into()), "next".into())),
            ProjectPurpose::NewWork,
        );
        assert_eq!(project.as_deref(), Some("project-1"));
        assert_eq!(assignee.as_deref(), Some("assignee"));
        assert_eq!(projects, ["project-1"]);
        assert_eq!(purpose, ProjectPurpose::History);
    }

    #[test]
    fn gate_plan_move_in_and_across_dedupe_projects() {
        let before = stored(None, "assignee");
        let (project, _, projects, _) = project_gate_plan(
            &Some(before),
            false,
            Some((Some("project-2".into()), "assignee".into())),
            ProjectPurpose::NewWork,
        );
        assert_eq!(project.as_deref(), Some("project-2"));
        assert_eq!(projects, ["project-2"]);

        let before = stored(Some("project-1"), "assignee");
        let (_, _, projects, _) = project_gate_plan(
            &Some(before),
            false,
            Some((Some("project-2".into()), "assignee".into())),
            ProjectPurpose::NewWork,
        );
        assert_eq!(projects, ["project-1", "project-2"]);

        let before = stored(Some("project-1"), "assignee");
        let (_, _, projects, _) = project_gate_plan(
            &Some(before),
            false,
            Some((Some("project-1".into()), "assignee".into())),
            ProjectPurpose::NewWork,
        );
        assert_eq!(projects, ["project-1"]);
    }

    #[test]
    fn gate_purchase_requires_tasks_and_companion_wbs() {
        assert!(!project_purchase_denied(
            (true, true, true),
            (true, true, true),
            ProjectPurpose::NewWork
        ));
        assert!(project_purchase_denied(
            (true, true, true),
            (true, false, true),
            ProjectPurpose::NewWork
        ));
        assert!(!project_purchase_denied(
            (true, true, true),
            (true, false, true),
            ProjectPurpose::SettleExisting
        ));
        assert!(project_purchase_denied(
            (false, true, true),
            (true, true, true),
            ProjectPurpose::History
        ));
        assert!(project_purchase_denied(
            (true, false, true),
            (true, true, true),
            ProjectPurpose::NewWork
        ));
    }

    #[test]
    fn gate_source_changed_covers_immutable_fields() {
        let before = stored(Some("project-1"), "assignee");
        let after = before.clone();
        assert!(!project_source_changed(
            &Some(before.clone()),
            &Some(after),
            &Some("project-1".into()),
            Some("assignee"),
            "creator",
        ));

        let mut moved = before.clone();
        moved.project_id = None;
        assert!(project_source_changed(
            &Some(before.clone()),
            &Some(moved),
            &Some("project-1".into()),
            Some("assignee"),
            "creator",
        ));

        let mut templated = before.clone();
        templated.template_id = Some("template".into());
        assert!(project_source_changed(
            &Some(before.clone()),
            &Some(templated),
            &Some("project-1".into()),
            Some("assignee"),
            "creator",
        ));

        let mut created = before.clone();
        created.creator_user_id = "other".into();
        assert!(project_source_changed(
            &None,
            &Some(created),
            &Some("project-1".into()),
            Some("assignee"),
            "creator",
        ));

        assert!(project_source_changed(
            &Some(before),
            &None,
            &Some("project-1".into()),
            Some("assignee"),
            "creator",
        ));
    }

    #[test]
    fn gate_ack_changed_skips_replay_and_delegate_state() {
        let after = stored(Some("project-1"), "assignee");
        let receipt = TaskReceipt::new("task-1", "ready", 1);
        assert!(!project_ack_changed(&after, &receipt, "task-1", false, true));

        let mut advanced = after.clone();
        advanced.version = 2;
        assert!(project_ack_changed(&advanced, &receipt, "task-1", false, true));
        assert!(!project_ack_changed(&advanced, &receipt, "task-1", true, true));

        let delegated = TaskReceipt::new("task-1", "delegated", 1);
        assert!(!project_ack_changed(&after, &delegated, "task-1", false, false));
        assert!(project_ack_changed(&after, &delegated, "task-1", false, true));
        assert!(!project_ack_changed(
            &advanced,
            &TaskReceipt::new("other", "ready", 9),
            "task-1",
            false,
            true
        ));
    }

    fn receipt(operation: &str, actor_id: &str, company_id: &str, record_id: &str) -> StoredTaskReceipt {
        StoredTaskReceipt {
            operation: operation.into(),
            record_id: record_id.into(),
            request_fingerprint: "fingerprint".into(),
            result_json: None,
            company_id: company_id.into(),
            branch_id: None,
            department_id: None,
            actor_id: actor_id.into(),
        }
    }

    #[test]
    fn gate_replay_requires_actor_company_record_and_operation() {
        let stored = receipt("task.update", "actor", "company", "task-1");
        assert!(project_replay(
            Some(&stored),
            &["task.update"],
            "actor",
            "company",
            "task-1",
        ));
        assert!(!project_replay(
            Some(&stored),
            &["task.create"],
            "actor",
            "company",
            "task-1",
        ));
        assert!(!project_replay(
            Some(&stored),
            &["task.update"],
            "other",
            "company",
            "task-1",
        ));
        assert!(!project_replay(
            Some(&stored),
            &["task.update"],
            "actor",
            "other-company",
            "task-1",
        ));
        assert!(!project_replay(
            Some(&stored),
            &["task.update"],
            "actor",
            "company",
            "task-2",
        ));
        assert!(!project_replay(None, &["task.update"], "actor", "company", "task-1"));
    }

    #[test]
    fn revoke_replay_uses_the_owner_record_identity() {
        let record_id = revoke_record_id("task-1", "delegation-1");
        assert_eq!(record_id, "task-1:delegation-1");
        let stored = receipt("task.delegate-revoke", "actor", "company", &record_id);
        assert!(project_replay(
            Some(&stored),
            &["task.delegate-revoke"],
            "actor",
            "company",
            &record_id,
        ));
        assert!(!project_replay(
            Some(&stored),
            &["task.delegate-revoke"],
            "actor",
            "company",
            "task-1",
        ));
    }

    #[test]
    fn reroute_replay_uses_the_workflow_instance_identity() {
        let stored = receipt("task.approval.reroute", "actor", "company", "instance-1");
        assert!(project_replay(
            Some(&stored),
            &["task.approval.reroute"],
            "actor",
            "company",
            "instance-1",
        ));
        assert!(!project_replay(
            Some(&stored),
            &["task.approval.reroute"],
            "actor",
            "company",
            "task-1",
        ));
        assert!(!project_replay(
            Some(&stored),
            &["task.update"],
            "actor",
            "company",
            "instance-1",
        ));
        assert!(!project_replay(
            Some(&stored),
            &["task.approval.reroute"],
            "other",
            "company",
            "instance-1",
        ));
        assert!(!project_replay(
            Some(&stored),
            &["task.approval.reroute"],
            "actor",
            "other-company",
            "instance-1",
        ));
    }

    #[test]
    fn reroute_gate_plan_settles_existing_from_the_stored_task() {
        let before = stored(Some("project-1"), "assignee");
        let (project, assignee, projects, purpose) = project_gate_plan(
            &Some(before.clone()),
            false,
            None,
            ProjectPurpose::SettleExisting,
        );
        assert_eq!(project.as_deref(), Some("project-1"));
        assert_eq!(assignee.as_deref(), Some("assignee"));
        assert_eq!(projects, ["project-1"]);
        assert_eq!(purpose, ProjectPurpose::SettleExisting);

        let (_, _, _, purpose) = project_gate_plan(
            &Some(before),
            true,
            None,
            ProjectPurpose::SettleExisting,
        );
        assert_eq!(purpose, ProjectPurpose::History);
    }

    #[test]
    fn reroute_source_allows_version_advance_only() {
        let before = stored(Some("project-1"), "assignee");
        let mut advanced = before.clone();
        advanced.version = 2;
        advanced.state = "start_approval".into();
        assert!(!project_source_changed(
            &Some(before.clone()),
            &Some(advanced),
            &Some("project-1".into()),
            Some("assignee"),
            "creator",
        ));

        let mut reassigned = before.clone();
        reassigned.assignee_user_id = "other".into();
        assert!(project_source_changed(
            &Some(before.clone()),
            &Some(reassigned),
            &Some("project-1".into()),
            Some("assignee"),
            "creator",
        ));

        let mut moved = before.clone();
        moved.project_id = None;
        assert!(project_source_changed(
            &Some(before),
            &Some(moved),
            &Some("project-1".into()),
            Some("assignee"),
            "creator",
        ));
    }

    #[test]
    fn reroute_purchase_requires_settle_tasks_and_companion_wbs() {
        assert!(!project_purchase_denied(
            (false, false, true),
            (true, true, true),
            ProjectPurpose::SettleExisting
        ));
        assert!(project_purchase_denied(
            (true, true, false),
            (true, true, true),
            ProjectPurpose::SettleExisting
        ));
        assert!(project_purchase_denied(
            (true, true, true),
            (true, true, false),
            ProjectPurpose::SettleExisting
        ));
        assert!(!project_purchase_denied(
            (true, false, false),
            (true, false, false),
            ProjectPurpose::History
        ));
        assert!(project_purchase_denied(
            (false, true, true),
            (true, true, true),
            ProjectPurpose::History
        ));
    }

    fn snapshot(owner_user_id: &str) -> ProjectSnapshot {
        ProjectSnapshot {
            id: "project-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: Some("department".into()),
            owner_user_id: owner_user_id.into(),
        }
    }

    #[test]
    fn gate_snapshot_changed_covers_owner_company_branch_department() {
        let before = snapshot("owner");
        assert!(!project_snapshot_changed(&before, Some(&before.clone())));
        assert!(project_snapshot_changed(&before, None));

        let mut owner = before.clone();
        owner.owner_user_id = "other".into();
        assert!(project_snapshot_changed(&before, Some(&owner)));

        let mut company = before.clone();
        company.company_id = "other-company".into();
        assert!(project_snapshot_changed(&before, Some(&company)));

        let mut branch = before.clone();
        branch.branch_id = Some("other-branch".into());
        assert!(project_snapshot_changed(&before, Some(&branch)));

        let mut department = before.clone();
        department.department_id = None;
        assert!(project_snapshot_changed(&before, Some(&department)));

        let mut moved = before.clone();
        moved.id = "project-2".into();
        assert!(project_snapshot_changed(&before, Some(&moved)));
    }

    #[test]
    fn actor_carries_the_selected_context_facts() {
        let actor = staff_work_actor(
            "user",
            &workspace(),
            &assignment(),
            vec!["records.read".into(), "records.write".into()],
            vec!["operations".into()],
            9_999_999_999_999,
        );
        assert_eq!(actor.user_id, "user");
        assert_eq!(actor.assignment_id, "assignment");
        assert_eq!(actor.company_id, "company");
        assert_eq!(actor.branch_id.as_deref(), Some("branch"));
        assert_eq!(actor.department_id.as_deref(), Some("department"));
        assert!(actor.require_read(0).is_ok());
        assert!(actor.require_write(0).is_ok());
    }

    #[tokio::test]
    async fn delegates_refuse_without_the_owner_unit() {
        let mut delegates = StaffWorkFactDelegates {
            now: 9_999_999_999_999,
            actor_user_id: "user".into(),
            actor_company_id: "company".into(),
            actor_assignment_id: "assignment".into(),
            actor_role: "manager".into(),
        };
        let actor = staff_work_actor(
            "user",
            &workspace(),
            &assignment(),
            vec!["records.read".into()],
            vec!["operations".into()],
            9_999_999_999_999,
        );
        let error = delegates
            .active_staff(None::<&mut PgConnection>, "company", "user")
            .await
            .unwrap_err();
        assert_eq!(error.code, "TASK_PEOPLE_ACTIVE_STAFF_SOURCE_REQUIRED");

        let error = delegates
            .project(None::<&mut PgConnection>, "company", "project")
            .await
            .unwrap_err();
        assert_eq!(error.code, "TASK_PROJECT_SOURCE_REQUIRED");

        let error = delegates
            .same_person(None::<&mut PgConnection>, &actor, "user")
            .await
            .unwrap_err();
        assert_eq!(error.code, "TASK_IDENTITY_SAME_PERSON_SOURCE_REQUIRED");

        let error = delegates
            .readable_post(None::<&mut PgConnection>, &actor, "post")
            .await
            .unwrap_err();
        assert_eq!(error.code, "TASK_COLLABORATION_POST_SOURCE_REQUIRED");

        let error = delegates
            .attachments(None::<&mut PgConnection>, &actor, "task-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "TASK_FILES_ATTACHMENT_SOURCE_REQUIRED");

        let error = delegates
            .person_name(None::<&mut PgConnection>, "company", "user")
            .await
            .unwrap_err();
        assert_eq!(error.code, "TASK_PEOPLE_NAME_SOURCE_REQUIRED");
    }

    #[tokio::test]
    async fn workflow_and_feature_facts_stay_fail_closed() {
        // The delegate overrides no Workflow or PMS method, so the trait defaults
        // keep refusing with their named source-required codes.
        let mut delegates =
            erpx_operations_server::public::staff_tasks::FailClosedStaffTaskFactDelegates;
        let scope = TaskScope {
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
        };
        let error = delegates
            .task_route(
                None::<&mut PgConnection>,
                &scope,
                "creator",
                "assignee",
                "start",
                &[],
                false,
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "TASK_WORKFLOW_ROUTE_SOURCE_REQUIRED");

        let error = delegates
            .feature_enabled(None::<&mut PgConnection>, "company")
            .await
            .unwrap_err();
        assert_eq!(error.code, "TASK_PMS_FEATURE_SOURCE_REQUIRED");
    }

    #[test]
    fn decision_step_candidates_parse_pool_or_fall_back_to_approver() {
        assert_eq!(
            decision_step_candidates(&Some("[\"alice\",\"bob\"]".into()), "alice"),
            ["alice", "bob"]
        );
        assert_eq!(decision_step_candidates(&None, "alice"), ["alice"]);
        assert_eq!(
            decision_step_candidates(&Some("[]".into()), "alice"),
            ["alice"]
        );
        assert_eq!(
            decision_step_candidates(&Some("not-json".into()), "alice"),
            ["alice"]
        );
    }

    #[test]
    fn decision_guard_facts_unavailable_is_typed_unavailable() {
        let error = decision_guard_facts_unavailable();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "TASK_WORKFLOW_DECISION_GUARD_FACTS_UNAVAILABLE");
    }

    #[test]
    fn open_guard_facts_unavailable_is_typed_unavailable() {
        let error = open_guard_facts_unavailable();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "TASK_WORKFLOW_OPEN_GUARD_FACTS_UNAVAILABLE");
    }

    #[test]
    fn route_guard_checks_render_owner_conditions_in_fact_order() {
        let facts = vec![
            DepartmentRouteCheckFact {
                kind: "department-policy".into(),
                id: "policy-1".into(),
                company_id: "company".into(),
                version: 7,
            },
            DepartmentRouteCheckFact {
                kind: "staff-engagement".into(),
                id: "engagement-1".into(),
                company_id: "company".into(),
                version: 3,
            },
        ];
        let checks = route_guard_checks(&facts).expect("owner check facts");
        assert_eq!(checks.len(), 2);
        assert!(
            checks[0].query.contains("department_flow_versions"),
            "{}",
            checks[0].query
        );
        assert_eq!(
            checks[0].args,
            vec![
                Value::String("policy-1".into()),
                Value::String("company".into()),
                Value::Number(7.into()),
            ]
        );
        assert!(checks[1].query.contains("hr_engagements"), "{}", checks[1].query);
        assert!(checks[1].query.contains("status='active'"), "{}", checks[1].query);
        assert_eq!(
            checks[1].args,
            vec![
                Value::String("engagement-1".into()),
                Value::String("company".into()),
                Value::Number(3.into()),
            ]
        );
    }

    #[test]
    fn route_guard_checks_refuse_unknown_kind() {
        let facts = vec![DepartmentRouteCheckFact {
            kind: "unknown".into(),
            id: "fact-1".into(),
            company_id: "company".into(),
            version: 1,
        }];
        let error = route_guard_checks(&facts).expect_err("unknown check kind must refuse");
        assert_eq!(error.code, "TASK_WORKFLOW_OPEN_GUARD_FACTS_UNAVAILABLE");
    }

    #[tokio::test]
    async fn prepare_decision_refuses_without_the_owner_unit_before_guards() {
        let mut delegates = StaffWorkFactDelegates {
            now: 0,
            actor_user_id: "user".into(),
            actor_company_id: "company".into(),
            actor_assignment_id: "assignment".into(),
            actor_role: "manager".into(),
        };
        let task = TaskRow {
            id: "task-1".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            title: "Task".into(),
            description: String::new(),
            creator_user_id: "creator".into(),
            assignee_user_id: "assignee".into(),
            due_at: None,
            project_id: None,
            source_post_id: None,
            start_approvers_json: "[]".into(),
            completion_approvers_json: "[]".into(),
            state: "in_progress".into(),
            blocked_reason: None,
            revision: 1,
            version: 1,
            template_id: None,
            template_version: None,
            schedule_id: None,
            occurrence_at: None,
            completion_note: String::new(),
            active_delegation_id: None,
            active_delegate_user_id: None,
            active_delegate_name: None,
            active_delegate_expires_at: None,
            active_delegate_reason: None,
            active_delegate_version: None,
            created_at: 0,
            updated_at: 0,
        };
        let error = delegates
            .prepare_decision(None::<&mut PgConnection>, "key", &task, true, "", 1)
            .await
            .unwrap_err();
        assert_eq!(error.code, "TASK_WORKFLOW_DECISION_SOURCE_REQUIRED");
    }
}
