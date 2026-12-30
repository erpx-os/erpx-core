//! Native generic Records command for all modules. Current Identity authority,
//! Company/workspace scope, module membership, command receipt, version CAS,
//! audit and outbox all live in the caller's serializable unit.
use crate::records::RecordsConfiguration;
use erpx_identity_access_server::public::{
    DeviceProof,
    effective_authority::{AuthorizedWorkContext, HoldingWorkAuthorizer, WorkAuthorizationRequest},
    records_principal_search::{active_assignment_on, active_principal_display_name},
    work_context::{HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_records_server::public::native_command::{
    NativeCommand, PgNativeCommandRepository, execute_native_command,
};
use erpx_records_server::public::record_context::{
    PgRecordContext, RecordContextActor, RecordContextDocument, RecordContextRepository,
    record_context, record_context_document,
};
use erpx_records_server::public::record_social::{
    AddPrincipalMentionInput, FIELD_WRITE_STATEMENT, MENTION_STATEMENT, MentionWrite, OP_MENTION,
    OP_SUGGESTION, OP_SUGGESTION_DECIDE, SUGGESTION_STATE_STATEMENT, SUGGESTION_STATEMENT,
    SuggestionInput, guard_social_owner, mention_target_not_eligible, mention_target_unavailable,
    parse_proposed_value, parse_sources, plan_mention, plan_suggestion_request,
    suggestion_conflict, suggestion_unavailable, validate_mention_input,
};
use erpx_files_server::public::employee_request_attachment::PgEmployeeRequestAttachment;
use erpx_files_server::public::rfq_request_attachments::read_rfq_request_attachments;
use erpx_records_server::public::employee_request_attachment::{
    EmployeeRequestAttachmentRequest, attachment_evidence, prepare_employee_request_attachment,
};
use erpx_records_server::public::record_write::{
    ArchiveRecordInput, CreateRecordInput, MAX_REFERENCES, MAX_SAFE, RecordFieldInput,
    ReferenceRecordInput, TRANSITION_ACTIONS, TransitionRecordInput, UpdateRecordInput,
    ValidatedRecord, ValidatedRecordUpdate, reference_limit, validate_archive, validate_create,
    validate_reference, validate_transition, validate_update, version_conflict,
};
use erpx_people_payroll_server::public::assistant_quota_sql::{
    ExpenseAuthoritySnapshot, expense_authority_snapshot,
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, IdentifierSource,
    RecordId, TimestampMillis,
};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandDisposition, CommandField, CommandJson, PgCommandAuthority,
    PgCommandLedger, PgOwnerCommandEffects, WorkAuthority, WorkflowOutput, WorkflowRequest,
};
use erpx_workflow_server::public::workflow_wave3::{
    WF_NATIVE_COMMAND_ASSERTIONS_3, WorkflowWave3Statement, plan as workflow_statement,
};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection};
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your selected work context changed. Choose a current role again.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "RECORDS_WRITE_UNAVAILABLE",
        "The Records write is unavailable.",
    )
}

fn outcome_unknown() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "RECORDS_WRITE_OUTCOME_UNKNOWN",
        "The Records write outcome is unknown. Retry with the same command key to resolve it.",
    )
}

fn resolve_outcome(error: Error) -> Error {
    match error {
        PgTransactionError::Persistence(error)
            if error.code == "TRANSACTION_COMMIT_AMBIGUOUS" =>
        {
            PgTransactionError::Business(outcome_unknown())
        }
        other => other,
    }
}

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "RECORDS_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "RECORDS_MODULE_FORBIDDEN",
        "Change to a role with access to this module.",
    )
}

fn record_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Record not found in this workspace.",
    )
}

fn valid_record_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 180
        && !value.contains('\0')
        && !value.bytes().any(|byte| byte.is_ascii_control())
}

fn actor(
    current: &AuthorizedWorkContext,
    now: TimestampMillis,
) -> Result<CommandActor, BusinessError> {
    command_actor(current, now, true)
}

fn request_actor(
    current: &AuthorizedWorkContext,
    now: TimestampMillis,
) -> Result<CommandActor, BusinessError> {
    command_actor(current, now, false)
}

fn command_actor(
    current: &AuthorizedWorkContext,
    now: TimestampMillis,
    require_write: bool,
) -> Result<CommandActor, BusinessError> {
    if require_write {
        current.require_permission("records.write")?;
    }
    if now.get() >= current.expires_at() {
        return Err(changed());
    }
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    Ok(CommandActor {
        user_id: current.user_id().clone(),
        assignment_id: assignment.id.clone(),
        role: assignment.role.clone(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| CommandField::Value(value.as_str().into()))
            .unwrap_or(CommandField::Null),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| CommandField::Value(value.as_str().into()))
            .unwrap_or(CommandField::Null),
        authority: CommandField::Value(WorkAuthority {
            session_id: current.session_id().as_str().into(),
            revision: selected.revision(),
            assignment_version: assignment.version,
        }),
        iam: CommandField::Value(CommandJson::from_serializable(
            &erpx_identity_access_server::public::command_metadata::project_command_iam(current)?,
        )?),
        assignment_scope_kind: match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        }
        .into(),
        assignment_scope_node_id: assignment
            .scope_node_id
            .as_ref()
            .map(|value| value.as_str().into()),
    })
}

fn require_module(current: &AuthorizedWorkContext, module_id: &str) -> Result<(), BusinessError> {
    if current.modules().iter().any(|value| value == module_id) {
        Ok(())
    } else {
        Err(forbidden())
    }
}

struct Authority<'a, C> {
    current: &'a AuthorizedWorkContext,
    request: &'a WorkflowRequest,
    clock: &'a C,
}

impl<C: Clock + Sync> PgCommandAuthority for Authority<'_, C> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        if !connection.is_in_transaction() {
            return Err(
                erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                    "RECORDS_WRITE_TRANSACTION_REQUIRED",
                )
                .into(),
            );
        }
        Ok(())
    }

    async fn authorize(
        &mut self,
        _: &mut PgConnection,
        request: &WorkflowRequest,
    ) -> Result<CommandActor, Error> {
        if request.key != self.request.key
            || request.operation != self.request.operation
            || request.record_id != self.request.record_id
            || request.input.as_str() != self.request.input.as_str()
        {
            return Err(changed().into());
        }
        Ok(actor(self.current, self.clock.now())?)
    }

    async fn verify_command(
        &mut self,
        _: &mut PgConnection,
        current: &CommandActor,
        _: &WorkflowRequest,
        _: CommandDisposition,
    ) -> Result<(), Error> {
        if &actor(self.current, self.clock.now())? != current {
            return Err(changed().into());
        }
        Ok(())
    }
}

/// Authority for the employee-request draft save: the retained TypeScript path
/// required company membership, not `records.write`, so this variant keeps the
/// Account/context/expiry checks without adding the Record-writer permission.
pub(crate) struct RequestAuthority<'a, C> {
    current: &'a AuthorizedWorkContext,
    request: &'a WorkflowRequest,
    clock: &'a C,
}

pub(crate) fn request_authority<'a, C: Clock + Sync>(
    current: &'a AuthorizedWorkContext,
    request: &'a WorkflowRequest,
    clock: &'a C,
) -> RequestAuthority<'a, C> {
    RequestAuthority {
        current,
        request,
        clock,
    }
}

impl<C: Clock + Sync> PgCommandAuthority for RequestAuthority<'_, C> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        if !connection.is_in_transaction() {
            return Err(
                erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                    "RECORDS_WRITE_TRANSACTION_REQUIRED",
                )
                .into(),
            );
        }
        Ok(())
    }

    async fn authorize(
        &mut self,
        _: &mut PgConnection,
        request: &WorkflowRequest,
    ) -> Result<CommandActor, Error> {
        if request.key != self.request.key
            || request.operation != self.request.operation
            || request.record_id != self.request.record_id
            || request.input.as_str() != self.request.input.as_str()
        {
            return Err(changed().into());
        }
        Ok(request_actor(self.current, self.clock.now())?)
    }

    async fn verify_command(
        &mut self,
        _: &mut PgConnection,
        current: &CommandActor,
        _: &WorkflowRequest,
        _: CommandDisposition,
    ) -> Result<(), Error> {
        if &request_actor(self.current, self.clock.now())? != current {
            return Err(changed().into());
        }
        Ok(())
    }
}

type RecordRow = (
    String,
    Option<String>,
    Option<String>,
    String,
    String,
    String,
    String,
    i64,
    String,
);

struct Effects<'a, C> {
    current: &'a AuthorizedWorkContext,
    clock: &'a C,
    module_id: &'a str,
    validated: &'a ValidatedRecord,
}

impl<C: Clock + Sync> PgOwnerCommandEffects for Effects<'_, C> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        sqlx::query(
            "LOCK TABLE workspace_records,workspace_record_transitions \
             IN SHARE ROW EXCLUSIVE MODE NOWAIT",
        )
        .execute(&mut *connection)
        .await
        .map_err(
            erpx_platform_runtime_server::public::postgres::PersistenceError::pre_snapshot_lock_conflict,
        )?;
        Ok(())
    }

    async fn prepare(
        &mut self,
        _: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        Ok(WorkflowOutput {
            version: 1,
            result: CommandJson::from_serializable(
                &serde_json::json!({ "id": self.validated.id }),
            )?,
            event_scope: None,
        })
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        current: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let selected = self.current.selection().workspace();
        let now = self.clock.now().get();
        sqlx::query(
            "INSERT INTO workspace_records(module_id,id,section_id,title,description,status,\
             fields_json,company_id,branch_id,department_id,version,created_by,updated_by,\
             created_at,updated_at) VALUES($1,$2,$3,$4,$5,'draft',$6,$7,$8,$9,1,$10,$10,$11,$11)",
        )
        .bind(self.module_id)
        .bind(&self.validated.id)
        .bind(&self.validated.section_id)
        .bind(&self.validated.title)
        .bind(&self.validated.description)
        .bind(&self.validated.fields_json)
        .bind(selected.company_id.as_str())
        .bind(selected.branch_id.as_ref().map(|value| value.as_str()))
        .bind(selected.department_id.as_ref().map(|value| value.as_str()))
        .bind(current.user_id.as_str())
        .bind(now)
        .execute(&mut *connection)
        .await?;
        Ok(())
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        current: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let row: Option<RecordRow> = sqlx::query_as(
            "SELECT company_id,branch_id,department_id,section_id,title,description,\
             fields_json,version,created_by FROM workspace_records WHERE module_id=$1 AND id=$2",
        )
        .bind(self.module_id)
        .bind(&self.validated.id)
        .fetch_optional(&mut *connection)
        .await?;
        let selected = self.current.selection().workspace();
        let Some((
            company,
            branch,
            department,
            section,
            title,
            description,
            fields,
            version,
            created_by,
        )) = row
        else {
            return Err(unavailable().into());
        };
        if company != selected.company_id.as_str()
            || branch.as_deref() != selected.branch_id.as_ref().map(|value| value.as_str())
            || department.as_deref() != selected.department_id.as_ref().map(|value| value.as_str())
            || section != self.validated.section_id
            || title != self.validated.title
            || description != self.validated.description
            || fields != self.validated.fields_json
            || version != 1
            || created_by != current.user_id.as_str()
        {
            return Err(changed().into());
        }
        Ok(())
    }
}

struct UpdateEffects<'a, C> {
    current: &'a AuthorizedWorkContext,
    clock: &'a C,
    module_id: &'a str,
    record_id: &'a str,
    input: &'a UpdateRecordInput,
    prepared: Option<ValidatedRecordUpdate>,
}

impl<C: Clock + Sync> PgOwnerCommandEffects for UpdateEffects<'_, C> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        sqlx::query(
            "LOCK TABLE workspace_records,workspace_record_transitions \
             IN SHARE ROW EXCLUSIVE MODE NOWAIT",
        )
        .execute(&mut *connection)
        .await
        .map_err(
            erpx_platform_runtime_server::public::postgres::PersistenceError::pre_snapshot_lock_conflict,
        )?;
        Ok(())
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let row: Option<(String, i64)> = sqlx::query_as(
            "SELECT fields_json,version FROM workspace_records \
             WHERE module_id=$1 AND id=$2 AND company_id=$3 FOR UPDATE",
        )
        .bind(self.module_id)
        .bind(self.record_id)
        .bind(self.current.selection().workspace().company_id.as_str())
        .fetch_optional(&mut *connection)
        .await?;
        let (fields_json, version) = row.ok_or_else(record_not_found)?;
        let current_fields: Vec<RecordFieldInput> =
            serde_json::from_str(&fields_json).map_err(|_| unavailable())?;
        let validated = validate_update(self.module_id, self.input, &current_fields, version)?;
        self.prepared = Some(validated);
        Ok(WorkflowOutput {
            version: self.input.expected_version,
            result: CommandJson::from_serializable(&serde_json::json!({ "id": self.record_id }))?,
            event_scope: None,
        })
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        current: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let prepared = self.prepared.as_ref().ok_or_else(unavailable)?;
        let now = self.clock.now().get();
        let changed = sqlx::query(
            "UPDATE workspace_records SET fields_json=$1,version=$2,updated_by=$3,updated_at=$4 \
             WHERE module_id=$5 AND id=$6 AND company_id=$7 AND version=$8",
        )
        .bind(&prepared.fields_json)
        .bind(prepared.version)
        .bind(current.user_id.as_str())
        .bind(now)
        .bind(self.module_id)
        .bind(self.record_id)
        .bind(self.current.selection().workspace().company_id.as_str())
        .bind(self.input.expected_version)
        .execute(&mut *connection)
        .await?;
        if changed.rows_affected() != 1 {
            return Err(version_conflict().into());
        }
        Ok(())
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        current: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let prepared = self.prepared.as_ref().ok_or_else(unavailable)?;
        let row: Option<(String, i64, String)> = sqlx::query_as(
            "SELECT fields_json,version,updated_by FROM workspace_records \
             WHERE module_id=$1 AND id=$2 AND company_id=$3",
        )
        .bind(self.module_id)
        .bind(self.record_id)
        .bind(self.current.selection().workspace().company_id.as_str())
        .fetch_optional(&mut *connection)
        .await?;
        let Some((fields, version, updated_by)) = row else {
            return Err(record_not_found().into());
        };
        if fields != prepared.fields_json
            || version != prepared.version
            || updated_by != current.user_id.as_str()
        {
            return Err(changed().into());
        }
        Ok(())
    }
}

struct ArchiveEffects<'a, C> {
    current: &'a AuthorizedWorkContext,
    clock: &'a C,
    module_id: &'a str,
    record_id: &'a str,
    input: &'a ArchiveRecordInput,
    prepared: Option<(i64, i64)>,
}

impl<C: Clock + Sync> PgOwnerCommandEffects for ArchiveEffects<'_, C> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        sqlx::query(
            "LOCK TABLE workspace_records,workspace_record_transitions \
             IN SHARE ROW EXCLUSIVE MODE NOWAIT",
        )
        .execute(&mut *connection)
        .await
        .map_err(
            erpx_platform_runtime_server::public::postgres::PersistenceError::pre_snapshot_lock_conflict,
        )?;
        Ok(())
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let row: Option<i64> = sqlx::query_scalar(
            "SELECT version FROM workspace_records \
             WHERE module_id=$1 AND id=$2 AND company_id=$3 AND archived_at IS NULL FOR UPDATE",
        )
        .bind(self.module_id)
        .bind(self.record_id)
        .bind(self.current.selection().workspace().company_id.as_str())
        .fetch_optional(&mut *connection)
        .await?;
        let version = row.ok_or_else(record_not_found)?;
        validate_archive(self.module_id, self.input, version)?;
        self.prepared = Some((version, self.clock.now().get()));
        Ok(WorkflowOutput {
            version: self.input.expected_version,
            result: CommandJson::from_serializable(&serde_json::json!({ "id": self.record_id }))?,
            event_scope: None,
        })
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        current: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let (version, archived_at) = self.prepared.ok_or_else(unavailable)?;
        let changed = sqlx::query(
            "UPDATE workspace_records SET archived_at=$1,version=version+1,updated_by=$2,updated_at=$1 \
             WHERE module_id=$3 AND id=$4 AND company_id=$5 AND version=$6 AND archived_at IS NULL",
        )
        .bind(archived_at)
        .bind(current.user_id.as_str())
        .bind(self.module_id)
        .bind(self.record_id)
        .bind(self.current.selection().workspace().company_id.as_str())
        .bind(version)
        .execute(&mut *connection)
        .await?;
        if changed.rows_affected() != 1 {
            return Err(version_conflict().into());
        }
        Ok(())
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        current: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let (version, expected_archived_at) = self.prepared.ok_or_else(unavailable)?;
        let row: Option<(Option<i64>, i64, String)> = sqlx::query_as(
            "SELECT archived_at,version,updated_by FROM workspace_records \
             WHERE module_id=$1 AND id=$2 AND company_id=$3",
        )
        .bind(self.module_id)
        .bind(self.record_id)
        .bind(self.current.selection().workspace().company_id.as_str())
        .fetch_optional(&mut *connection)
        .await?;
        let Some((archived_at, current_version, updated_by)) = row else {
            return Err(record_not_found().into());
        };
        if archived_at != Some(expected_archived_at)
            || current_version != version + 1
            || updated_by != current.user_id.as_str()
        {
            return Err(changed().into());
        }
        Ok(())
    }
}

struct ReferenceEffects<'a, C> {
    current: &'a AuthorizedWorkContext,
    clock: &'a C,
    module_id: &'a str,
    record_id: &'a str,
    input: &'a ReferenceRecordInput,
    prepared: Option<i64>,
}

impl<C: Clock + Sync> PgOwnerCommandEffects for ReferenceEffects<'_, C> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        sqlx::query(
            "LOCK TABLE workspace_records,record_reference_edges \
             IN SHARE ROW EXCLUSIVE MODE NOWAIT",
        )
        .execute(&mut *connection)
        .await
        .map_err(
            erpx_platform_runtime_server::public::postgres::PersistenceError::pre_snapshot_lock_conflict,
        )?;
        Ok(())
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let company = self.current.selection().workspace().company_id.clone();
        let version: Option<i64> = sqlx::query_scalar(
            "SELECT version FROM workspace_records \
             WHERE module_id=$1 AND id=$2 AND company_id=$3 AND archived_at IS NULL FOR UPDATE",
        )
        .bind(self.module_id)
        .bind(self.record_id)
        .bind(company.as_str())
        .fetch_optional(&mut *connection)
        .await?;
        let version = version.ok_or_else(record_not_found)?;
        let target: Option<String> = sqlx::query_scalar(
            "SELECT id FROM workspace_records \
             WHERE module_id=$1 AND id=$2 AND company_id=$3 AND archived_at IS NULL",
        )
        .bind(&self.input.target_module)
        .bind(&self.input.target_id)
        .bind(company.as_str())
        .fetch_optional(&mut *connection)
        .await?;
        if target.is_none() {
            return Err(record_not_found().into());
        }
        validate_reference(self.module_id, self.record_id, self.input)?;
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM record_reference_edges WHERE host_module=$1 AND host_id=$2",
        )
        .bind(self.module_id)
        .bind(self.record_id)
        .fetch_one(&mut *connection)
        .await?;
        let linked: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM record_reference_edges \
             WHERE host_module=$1 AND host_id=$2 AND target_module=$3 AND target_id=$4",
        )
        .bind(self.module_id)
        .bind(self.record_id)
        .bind(&self.input.target_module)
        .bind(&self.input.target_id)
        .fetch_one(&mut *connection)
        .await?;
        if linked == 0 && count >= MAX_REFERENCES {
            return Err(reference_limit().into());
        }
        self.prepared = Some(version);
        Ok(WorkflowOutput {
            version,
            result: CommandJson::from_serializable(&serde_json::json!({ "id": self.record_id }))?,
            event_scope: None,
        })
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        current: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let _version = self.prepared.ok_or_else(unavailable)?;
        let now = self.clock.now().get();
        sqlx::query(
            "INSERT INTO record_reference_edges(host_module,host_id,target_module,target_id,kind,\
             ordinal,created_by,created_at) \
             VALUES($1,$2,$3,$4,$5,COALESCE((SELECT MAX(ordinal)+1 FROM \
             record_reference_edges WHERE host_module=$1 AND host_id=$2),0),$6,$7) \
             ON CONFLICT DO NOTHING",
        )
        .bind(self.module_id)
        .bind(self.record_id)
        .bind(&self.input.target_module)
        .bind(&self.input.target_id)
        .bind(&self.input.kind)
        .bind(current.user_id.as_str())
        .bind(now)
        .execute(&mut *connection)
        .await?;
        Ok(())
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let _version = self.prepared.ok_or_else(unavailable)?;
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM record_reference_edges \
             WHERE host_module=$1 AND host_id=$2 AND target_module=$3 AND target_id=$4",
        )
        .bind(self.module_id)
        .bind(self.record_id)
        .bind(&self.input.target_module)
        .bind(&self.input.target_id)
        .fetch_one(&mut *connection)
        .await?;
        if count != 1 {
            return Err(changed().into());
        }
        Ok(())
    }
}

struct MentionEffects<'a> {
    display_name: &'a Result<Option<String>, BusinessError>,
    actor: &'a RecordContextActor,
    module_id: &'a str,
    record_id: &'a str,
    input: &'a AddPrincipalMentionInput,
    now: i64,
    write: Option<MentionWrite>,
}

// The workflow ledger fingerprints the captured input in legacy field order.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct MentionReceiptInput<'a> {
    module_id: &'a str,
    #[serde(flatten)]
    mention: &'a AddPrincipalMentionInput,
}

impl PgOwnerCommandEffects for MentionEffects<'_> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        sqlx::query(
            "LOCK TABLE workspace_records,record_principal_mentions \
             IN SHARE ROW EXCLUSIVE MODE NOWAIT",
        )
        .execute(&mut *connection)
        .await
        .map_err(
            erpx_platform_runtime_server::public::postgres::PersistenceError::pre_snapshot_lock_conflict,
        )?;
        Ok(())
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let record = PgRecordContext::new(connection)
            .record(self.actor, self.module_id, self.record_id)
            .await?
            .ok_or_else(record_not_found)?;
        if !active_assignment_on(connection, &self.input.target_id, self.now).await? {
            return Err(mention_target_not_eligible().into());
        }
        let name = self
            .display_name
            .as_ref()
            .map_err(Clone::clone)?
            .as_deref()
            .ok_or_else(mention_target_unavailable)?;
        self.write = Some(plan_mention(
            self.module_id,
            self.record_id,
            self.input,
            name,
        )?);
        Ok(WorkflowOutput {
            version: record.version,
            result: CommandJson::from_serializable(&serde_json::json!({"id": self.record_id}))?,
            event_scope: None,
        })
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        current: &CommandActor,
        command: &WorkflowRequest,
    ) -> Result<(), Error> {
        let write = self.write.as_ref().ok_or_else(unavailable)?;
        let statement = NativeCommand {
            kind: MENTION_STATEMENT.to_owned(),
            values: write.values(current.user_id.as_str(), self.now),
            now: self.now,
        };
        execute_native_command(
            &statement,
            &command.key,
            &mut PgNativeCommandRepository::new(connection),
        )
        .await?;
        Ok(())
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let rows = PgRecordContext::new(connection)
            .mentions(self.module_id, self.record_id)
            .await?;
        if rows
            .iter()
            .any(|row| row.target_kind == "person" && row.target_id == self.input.target_id)
        {
            Ok(())
        } else {
            Err(changed().into())
        }
    }
}

#[derive(Clone)]
pub(crate) enum SuggestionOperation {
    Request {
        field_key: String,
    },
    Decide {
        suggestion_id: String,
        expected_version: i64,
        apply: bool,
    },
}

impl SuggestionOperation {
    fn receipt_input(&self, module_id: &str) -> Result<(&'static str, CommandJson), BusinessError> {
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Request<'a> {
            module_id: &'a str,
            field_key: &'a str,
        }
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Decision<'a> {
            module_id: &'a str,
            suggestion_id: &'a str,
            expected_version: i64,
            action: &'a str,
        }
        match self {
            Self::Request { field_key } => Ok((
                OP_SUGGESTION,
                CommandJson::from_serializable(&Request {
                    module_id,
                    field_key,
                })?,
            )),
            Self::Decide {
                suggestion_id,
                expected_version,
                apply,
            } => Ok((
                OP_SUGGESTION_DECIDE,
                CommandJson::from_serializable(&Decision {
                    module_id,
                    suggestion_id,
                    expected_version: *expected_version,
                    action: if *apply { "apply" } else { "reject" },
                })?,
            )),
        }
    }
}

struct StagedSuggestion {
    id: String,
    state: &'static str,
    version: i64,
    writes: Vec<NativeCommand>,
}

struct SuggestionEffects<'a> {
    actor: &'a RecordContextActor,
    module_id: &'a str,
    record_id: &'a str,
    operation: &'a SuggestionOperation,
    now: i64,
    staged: Option<StagedSuggestion>,
}

fn suggestion_write(now: i64, kind: &str, values: Vec<serde_json::Value>) -> NativeCommand {
    NativeCommand {
        kind: kind.into(),
        values,
        now,
    }
}

impl SuggestionEffects<'_> {
    fn stage_request(
        &self,
        actor: &CommandActor,
        context: RecordContextDocument,
        field_key: &str,
    ) -> Result<StagedSuggestion, BusinessError> {
        let fields: Vec<RecordFieldInput> = serde_json::from_value(context.record.fields)
            .map_err(|_| erpx_records_server::public::record_context::source_invalid())?;
        let id = Ids.next().as_str().to_owned();
        let plan = plan_suggestion_request(
            &SuggestionInput {
                field_key: field_key.into(),
            },
            self.module_id,
            self.record_id,
            &fields,
            &context.references,
            &id,
            |raw| {
                Ok(hex::encode(Sha256::digest(
                    CommandJson::parse(raw)?.as_str(),
                )))
            },
        )?;
        Ok(StagedSuggestion {
            id,
            state: "ready",
            version: context.record.version,
            writes: vec![suggestion_write(
                self.now,
                SUGGESTION_STATEMENT,
                plan.values(actor.user_id.as_str(), self.now),
            )],
        })
    }
}

impl PgOwnerCommandEffects for SuggestionEffects<'_> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        sqlx::query(
            "LOCK TABLE workspace_records,record_reference_edges,record_field_suggestions \
             IN SHARE ROW EXCLUSIVE MODE NOWAIT",
        )
        .execute(&mut *connection)
        .await
        .map_err(
            erpx_platform_runtime_server::public::postgres::PersistenceError::pre_snapshot_lock_conflict,
        )?;
        Ok(())
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        current: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let mut repository = PgRecordContext::new(connection);
        let context = record_context_document(
            &mut repository,
            &mut crate::records::RecordsContextGuardImpl::probe_less(),
            self.actor,
            self.module_id,
            self.record_id,
            self.now,
        )
        .await?;
        let original_version = context.record.version;
        let staged = match self.operation {
            SuggestionOperation::Request { field_key } => {
                self.stage_request(current, context, field_key)?
            }
            SuggestionOperation::Decide {
                suggestion_id,
                expected_version,
                apply,
            } => {
                let stored = context
                    .suggestions
                    .iter()
                    .find(|row| row.id == *suggestion_id && row.state == "ready")
                    .ok_or_else(suggestion_unavailable)?;
                if original_version != *expected_version {
                    return Err(suggestion_conflict().into());
                }
                let mut writes = Vec::new();
                let mut version = original_version;
                let state = if *apply {
                    // The preview-only Modules in the current workspace catalogue.
                    let preview = matches!(
                        self.module_id,
                        "brand"
                            | "commercial"
                            | "organization"
                            | "platform_administration"
                            | "quality"
                            | "manage_erpx"
                    );
                    guard_social_owner(self.module_id, preview)?;
                    for source in parse_sources(&stored.source_versions_json)? {
                        let (module, id) = source
                            .record
                            .split_once('/')
                            .ok_or_else(suggestion_conflict)?;
                        if !self.actor.permits_module(module) {
                            return Err(forbidden().into());
                        }
                        let fact = repository
                            .link_target(self.actor, module, id)
                            .await?
                            .ok_or_else(record_not_found)?;
                        if fact.version != source.version {
                            return Err(BusinessError::new(
                                FailureKind::Conflict,
                                "CONFLICT",
                                "The record changed, a reference is unavailable, or this value already exists. Refresh and review again.",
                            ).into());
                        }
                    }
                    let mut fields = context.record.fields;
                    let field = fields
                        .as_array_mut()
                        .and_then(|fields| {
                            fields.iter_mut().find(|field| {
                                field.get("key").and_then(serde_json::Value::as_str)
                                    == Some(&stored.field_key)
                            })
                        })
                        .and_then(|field| field.get_mut("value"))
                        .ok_or_else(suggestion_conflict)?;
                    *field = parse_proposed_value(&stored.proposed_value_json)?;
                    writes.push(suggestion_write(
                        self.now,
                        FIELD_WRITE_STATEMENT,
                        vec![
                            CommandJson::from_serializable(&fields)?.as_str().into(),
                            current.user_id.as_str().into(),
                            self.now.into(),
                            self.module_id.into(),
                            self.record_id.into(),
                        ],
                    ));
                    version += 1;
                    "applied"
                } else {
                    "rejected"
                };
                writes.push(suggestion_write(
                    self.now,
                    SUGGESTION_STATE_STATEMENT,
                    vec![
                        state.into(),
                        current.user_id.as_str().into(),
                        self.now.into(),
                        suggestion_id.clone().into(),
                    ],
                ));
                StagedSuggestion {
                    id: suggestion_id.clone(),
                    state,
                    version,
                    writes,
                }
            }
        };
        self.staged = Some(staged);
        Ok(WorkflowOutput {
            version: original_version,
            result: CommandJson::from_serializable(&serde_json::json!({"id": self.record_id}))?,
            event_scope: None,
        })
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        command: &WorkflowRequest,
    ) -> Result<(), Error> {
        let staged = self.staged.as_ref().ok_or_else(unavailable)?;
        let mut repository = PgNativeCommandRepository::new(connection);
        for write in &staged.writes {
            if execute_native_command(write, &command.key, &mut repository)
                .await?
                .rows
                != 1
            {
                return Err(suggestion_conflict().into());
            }
        }
        Ok(())
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let staged = self.staged.as_ref().ok_or_else(unavailable)?;
        let mut repository = PgRecordContext::new(connection);
        let record = repository
            .record(self.actor, self.module_id, self.record_id)
            .await?;
        let suggestions = repository
            .suggestions(self.module_id, self.record_id)
            .await?;
        if record.is_some_and(|record| record.version == staged.version)
            && suggestions
                .iter()
                .any(|row| row.id == staged.id && row.state == staged.state)
        {
            Ok(())
        } else {
            Err(suggestion_conflict().into())
        }
    }
}

struct TransitionEffects<'a, C> {
    current: &'a AuthorizedWorkContext,
    clock: &'a C,
    module_id: &'a str,
    record_id: &'a str,
    key: &'a str,
    input: &'a TransitionRecordInput,
    prepared: Option<(i64, String, String)>,
}

impl<C: Clock + Sync> PgOwnerCommandEffects for TransitionEffects<'_, C> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        sqlx::query(
            "LOCK TABLE workspace_records,workspace_record_transitions \
             IN SHARE ROW EXCLUSIVE MODE NOWAIT",
        )
        .execute(&mut *connection)
        .await
        .map_err(
            erpx_platform_runtime_server::public::postgres::PersistenceError::pre_snapshot_lock_conflict,
        )?;
        Ok(())
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let row: Option<(String, i64, String)> = sqlx::query_as(
            "SELECT status,version,created_by FROM workspace_records \
             WHERE module_id=$1 AND id=$2 AND company_id=$3 AND archived_at IS NULL FOR UPDATE",
        )
        .bind(self.module_id)
        .bind(self.record_id)
        .bind(self.current.selection().workspace().company_id.as_str())
        .fetch_optional(&mut *connection)
        .await?;
        let (status, version, created_by) = row.ok_or_else(record_not_found)?;
        let can_review = self.current.require_permission("records.review").is_ok();
        let to_status = validate_transition(
            self.module_id,
            self.input,
            &status,
            version,
            can_review,
            &created_by,
            actor.user_id.as_str(),
        )?
        .to_owned();
        self.prepared = Some((version, status, to_status.clone()));
        Ok(WorkflowOutput {
            version: version + 1,
            result: CommandJson::from_serializable(&serde_json::json!({
                "id": self.record_id,
                "status": to_status,
                "version": version + 1,
            }))?,
            event_scope: None,
        })
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        current: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let (version, from_status, to_status) =
            self.prepared.as_ref().ok_or_else(unavailable)?.clone();
        let now = self.clock.now().get();
        let updated = sqlx::query(
            "UPDATE workspace_records SET status=$1,version=$2,updated_by=$3,updated_at=$4 \
             WHERE module_id=$5 AND id=$6 AND company_id=$7 AND version=$8 AND archived_at IS NULL",
        )
        .bind(&to_status)
        .bind(version + 1)
        .bind(current.user_id.as_str())
        .bind(now)
        .bind(self.module_id)
        .bind(self.record_id)
        .bind(self.current.selection().workspace().company_id.as_str())
        .bind(version)
        .execute(&mut *connection)
        .await?;
        if updated.rows_affected() != 1 {
            return Err(version_conflict().into());
        }
        let inserted = sqlx::query(
            "INSERT INTO workspace_record_transitions(id,module_id,record_id,from_status,to_status,\
             action,note,actor_id,assignment_id,record_version,created_at) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
        )
        .bind(self.key)
        .bind(self.module_id)
        .bind(self.record_id)
        .bind(&from_status)
        .bind(&to_status)
        .bind(&self.input.action)
        .bind(&self.input.note)
        .bind(current.user_id.as_str())
        .bind(current.assignment_id.as_str())
        .bind(version + 1)
        .bind(now)
        .execute(&mut *connection)
        .await?;
        if inserted.rows_affected() != 1 {
            return Err(changed().into());
        }
        Ok(())
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        current: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let (version, from_status, to_status) =
            self.prepared.as_ref().ok_or_else(unavailable)?.clone();
        let row: Option<(String, i64, String)> = sqlx::query_as(
            "SELECT status,version,updated_by FROM workspace_records \
             WHERE module_id=$1 AND id=$2 AND company_id=$3",
        )
        .bind(self.module_id)
        .bind(self.record_id)
        .bind(self.current.selection().workspace().company_id.as_str())
        .fetch_optional(&mut *connection)
        .await?;
        let Some((status, current_version, updated_by)) = row else {
            return Err(record_not_found().into());
        };
        if status != to_status
            || current_version != version + 1
            || updated_by != current.user_id.as_str()
        {
            return Err(changed().into());
        }
        let transition: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM workspace_record_transitions \
             WHERE id=$1 AND module_id=$2 AND record_id=$3 AND from_status=$4 AND to_status=$5 \
             AND action=$6 AND note=$7 AND actor_id=$8 AND assignment_id=$9 AND record_version=$10",
        )
        .bind(self.key)
        .bind(self.module_id)
        .bind(self.record_id)
        .bind(&from_status)
        .bind(&to_status)
        .bind(&self.input.action)
        .bind(&self.input.note)
        .bind(current.user_id.as_str())
        .bind(current.assignment_id.as_str())
        .bind(version + 1)
        .fetch_one(&mut *connection)
        .await?;
        if transition != 1 {
            return Err(changed().into());
        }
        Ok(())
    }
}

pub(crate) struct Ids;

impl IdentifierSource for Ids {
    fn next(&mut self) -> RecordId {
        RecordId::new(uuid::Uuid::new_v4().to_string()).expect("generated UUID")
    }
}

pub struct UpdateRecordCommand {
    pub module_id: String,
    pub record_id: String,
    pub update: UpdateRecordInput,
    pub key: CommandKey,
}

pub struct ArchiveRecordCommand {
    pub module_id: String,
    pub record_id: String,
    pub archive: ArchiveRecordInput,
    pub key: CommandKey,
}

pub struct ReferenceRecordCommand {
    pub module_id: String,
    pub record_id: String,
    pub reference: ReferenceRecordInput,
    pub key: CommandKey,
}

pub struct TransitionRecordCommand {
    pub module_id: String,
    pub record_id: String,
    pub transition: TransitionRecordInput,
    pub key: CommandKey,
}

pub struct MentionRecordCommand {
    pub control: DatabasePool,
    pub module_id: String,
    pub record_id: String,
    pub mention: AddPrincipalMentionInput,
    pub key: Option<CommandKey>,
}

pub(crate) struct SuggestionRecordCommand {
    pub module_id: String,
    pub record_id: String,
    pub operation: SuggestionOperation,
    pub key: Option<CommandKey>,
}

pub struct RecordsCommandService<C> {
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub configuration: RecordsConfiguration,
    pub clock: Arc<C>,
    pub pool: Option<DatabasePool>,
}

impl<C: Clock + Send + Sync + 'static> RecordsCommandService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: RecordsConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
            pool: None,
        }
    }

    pub fn with_holding_pool(mut self, pool: DatabasePool) -> Self {
        self.pool = Some(pool);
        self
    }

    fn access(module_id: &str) -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: erpx_identity_access_server::public::effective_authority::WorkPermissionRequirement::Exact("records.write".into()),
            module: Some(module_id.into()),
            destination: "records".into(),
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
        let company = self.configuration.company().clone();
        move || {
            let mut request = input()?;
            if request.company_id != company {
                return Err(scope());
            }
            request.mutation = true;
            Ok(request)
        }
    }

    pub async fn create<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        module_id: String,
        create: CreateRecordInput,
        key: CommandKey,
    ) -> Result<CommandJson, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        Ok(self
            .create_with_context(host, proof, input, module_id, create, key)
            .await?
            .0)
    }

    pub async fn create_with_context<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        module_id: String,
        create: CreateRecordInput,
        key: CommandKey,
    ) -> Result<(CommandJson, serde_json::Value, serde_json::Value), Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        validate_create(&module_id, key.as_str(), &create)?;
        let holding = self.configuration.holding_id().clone();
        let company = self.configuration.company().clone();
        let clock = self.clock.clone();
        let wire = CommandJson::from_serializable(&serde_json::json!({
            "moduleId": module_id,
            "sectionId": create.section_id,
            "title": create.title,
            "description": create.description,
            "fields": create.fields,
        }))?;
        let record_id = format!("rec-{module_id}-{}", key.as_str());
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(&module_id),
                crate::records::RecordsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let module_id = module_id.clone();
                    let wire = wire.clone();
                    let record_id = record_id.clone();
                    let create = create.clone();
                    let command_key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        require_module(current, &module_id)?;
                        let validated = validate_create(&module_id, command_key.as_str(), &create)?;
                        let request = WorkflowRequest {
                            key: command_key.as_str().to_owned(),
                            operation: "record.create".into(),
                            record_id,
                            input: wire,
                        };
                        let clock_ref = clock.as_ref();
                        let mut authority = Authority {
                            current,
                            request: &request,
                            clock: clock_ref,
                        };
                        let mut effects = Effects {
                            current,
                            clock: clock_ref,
                            module_id: &module_id,
                            validated: &validated,
                        };
                        let mut ids = Ids;
                        let mut ledger = PgCommandLedger::new(
                            current.selection().workspace().company_id.clone(),
                            connection,
                            &mut authority,
                            clock_ref,
                            &mut ids,
                        );
                        let outcome = ledger.execute(&request, &mut effects).await?;
                        // Return the persisted current row for both a new command and
                        // exact replay; a later owner transition must be visible here.
                        let row: (String, String, String, String, String, i64, String, i64) =
                            sqlx::query_as(
                                "SELECT section_id,title,description,status,fields_json,version,                                 created_by,updated_at FROM workspace_records                                  WHERE module_id=$1 AND id=$2 AND company_id=$3",
                            )
                            .bind(&module_id)
                            .bind(&validated.id)
                            .bind(current.selection().workspace().company_id.as_str())
                            .fetch_one(&mut *connection)
                            .await?;
                        let fields: serde_json::Value = serde_json::from_str(&row.4)
                            .map_err(|_| unavailable())?;
                        let view = serde_json::json!({
                            "moduleId": module_id,
                            "id": validated.id,
                            "sectionId": row.0,
                            "title": row.1,
                            "description": row.2,
                            "status": row.3,
                            "fields": fields,
                            "version": row.5,
                            "createdBy": row.6,
                            "updatedAt": row.7,
                        });
                        Ok((
                            outcome.result,
                            crate::records::context_value(current),
                            view,
                        ))
                    })
                },
            )
            .await
            .map_err(resolve_outcome)
    }

    pub async fn update<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: UpdateRecordCommand,
    ) -> Result<CommandJson, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        Ok(self.update_with_context(host, proof, input, command).await?.0)
    }

    pub async fn update_with_context<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: UpdateRecordCommand,
    ) -> Result<(CommandJson, serde_json::Value, serde_json::Value), Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let UpdateRecordCommand {
            module_id,
            record_id,
            update,
            key,
        } = command;
        if !valid_record_id(&record_id) {
            return Err(record_not_found().into());
        }
        if !(1..=MAX_SAFE).contains(&update.expected_version) {
            return Err(BusinessError::invalid(
                "RECORD_VERSION_INVALID",
                "Reload the record and try again.",
            )
            .into());
        }
        let holding = self.configuration.holding_id().clone();
        let company = self.configuration.company().clone();
        let clock = self.clock.clone();
        let wire = CommandJson::from_serializable(&serde_json::json!({
            "moduleId": module_id,
            "expectedVersion": update.expected_version,
            "fields": update.fields,
        }))?;
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(&module_id),
                crate::records::RecordsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let module_id = module_id.clone();
                    let wire = wire.clone();
                    let record_id = record_id.clone();
                    let update = update.clone();
                    let command_key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        require_module(current, &module_id)?;
                        let request = WorkflowRequest {
                            key: command_key.as_str().to_owned(),
                            operation: "record.update".into(),
                            record_id: record_id.clone(),
                            input: wire,
                        };
                        let clock_ref = clock.as_ref();
                        let mut authority = Authority {
                            current,
                            request: &request,
                            clock: clock_ref,
                        };
                        let mut effects = UpdateEffects {
                            current,
                            clock: clock_ref,
                            module_id: &module_id,
                            record_id: &record_id,
                            input: &update,
                            prepared: None,
                        };
                        let mut ids = Ids;
                        let mut ledger = PgCommandLedger::new(
                            current.selection().workspace().company_id.clone(),
                            connection,
                            &mut authority,
                            clock_ref,
                            &mut ids,
                        );
                        let outcome = ledger.execute(&request, &mut effects).await?;
                        // Return the persisted current row for both a new command and
                        // exact replay; a later owner transition must be visible here.
                        let row: (String, String, String, String, String, i64, String, i64) =
                            sqlx::query_as(
                                "SELECT section_id,title,description,status,fields_json,version,                                 created_by,updated_at FROM workspace_records                                  WHERE module_id=$1 AND id=$2 AND company_id=$3",
                            )
                            .bind(&module_id)
                            .bind(&record_id)
                            .bind(current.selection().workspace().company_id.as_str())
                            .fetch_one(&mut *connection)
                            .await?;
                        let fields: serde_json::Value = serde_json::from_str(&row.4)
                            .map_err(|_| unavailable())?;
                        let view = serde_json::json!({
                            "moduleId": module_id,
                            "id": record_id,
                            "sectionId": row.0,
                            "title": row.1,
                            "description": row.2,
                            "status": row.3,
                            "fields": fields,
                            "version": row.5,
                            "createdBy": row.6,
                            "updatedAt": row.7,
                        });
                        Ok((
                            outcome.result,
                            crate::records::context_value(current),
                            view,
                        ))
                    })
                },
            )
            .await
            .map_err(resolve_outcome)
    }

    pub async fn archive<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: ArchiveRecordCommand,
    ) -> Result<CommandJson, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        Ok(self.archive_with_context(host, proof, input, command).await?.0)
    }

    pub async fn archive_with_context<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: ArchiveRecordCommand,
    ) -> Result<(CommandJson, serde_json::Value, serde_json::Value), Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let ArchiveRecordCommand {
            module_id,
            record_id,
            archive,
            key,
        } = command;
        if !valid_record_id(&record_id) {
            return Err(record_not_found().into());
        }
        if !(1..=MAX_SAFE).contains(&archive.expected_version) {
            return Err(BusinessError::invalid(
                "RECORD_VERSION_INVALID",
                "Reload the record and try again.",
            )
            .into());
        }
        let holding = self.configuration.holding_id().clone();
        let company = self.configuration.company().clone();
        let clock = self.clock.clone();
        let wire = CommandJson::from_serializable(&serde_json::json!({
            "moduleId": module_id,
            "expectedVersion": archive.expected_version,
        }))?;
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(&module_id),
                crate::records::RecordsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let module_id = module_id.clone();
                    let wire = wire.clone();
                    let record_id = record_id.clone();
                    let archive = archive.clone();
                    let command_key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        require_module(current, &module_id)?;
                        let request = WorkflowRequest {
                            key: command_key.as_str().to_owned(),
                            operation: "record.archive".into(),
                            record_id: record_id.clone(),
                            input: wire,
                        };
                        let clock_ref = clock.as_ref();
                        let mut authority = Authority {
                            current,
                            request: &request,
                            clock: clock_ref,
                        };
                        let mut effects = ArchiveEffects {
                            current,
                            clock: clock_ref,
                            module_id: &module_id,
                            record_id: &record_id,
                            input: &archive,
                            prepared: None,
                        };
                        let mut ids = Ids;
                        let mut ledger = PgCommandLedger::new(
                            current.selection().workspace().company_id.clone(),
                            connection,
                            &mut authority,
                            clock_ref,
                            &mut ids,
                        );
                        let outcome = ledger.execute(&request, &mut effects).await?;
                        Ok((
                            outcome.result,
                            crate::records::context_value(current),
                            serde_json::json!({
                                "id": record_id,
                                "moduleId": module_id,
                                "archived": true,
                            }),
                        ))
                    })
                },
            )
            .await
            .map_err(resolve_outcome)
    }

    pub async fn reference<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: ReferenceRecordCommand,
    ) -> Result<CommandJson, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        Ok(self.reference_with_context(host, proof, input, command).await?.0)
    }

    pub async fn reference_with_context<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: ReferenceRecordCommand,
    ) -> Result<(CommandJson, serde_json::Value, serde_json::Value), Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let ReferenceRecordCommand {
            module_id,
            record_id,
            reference,
            key,
        } = command;
        validate_reference(&module_id, &record_id, &reference)?;
        let holding = self.configuration.holding_id().clone();
        let company = self.configuration.company().clone();
        let clock = self.clock.clone();
        let wire = CommandJson::from_serializable(&serde_json::json!({
            "moduleId": module_id,
            "targetModule": reference.target_module,
            "targetId": reference.target_id,
            "kind": reference.kind,
        }))?;
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(&module_id),
                crate::records::RecordsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let module_id = module_id.clone();
                    let wire = wire.clone();
                    let record_id = record_id.clone();
                    let reference = reference.clone();
                    let command_key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        require_module(current, &module_id)?;
                        let request = WorkflowRequest {
                            key: command_key.as_str().to_owned(),
                            operation: "record.reference".into(),
                            record_id: record_id.clone(),
                            input: wire,
                        };
                        let clock_ref = clock.as_ref();
                        let mut authority = Authority {
                            current,
                            request: &request,
                            clock: clock_ref,
                        };
                        let mut effects = ReferenceEffects {
                            current,
                            clock: clock_ref,
                            module_id: &module_id,
                            record_id: &record_id,
                            input: &reference,
                            prepared: None,
                        };
                        let mut ids = Ids;
                        let mut ledger = PgCommandLedger::new(
                            current.selection().workspace().company_id.clone(),
                            connection,
                            &mut authority,
                            clock_ref,
                            &mut ids,
                        );
                        let outcome = ledger.execute(&request, &mut effects).await?;
                        Ok((
                            outcome.result,
                            crate::records::context_value(current),
                            serde_json::json!({
                                "id": record_id,
                                "moduleId": module_id,
                            }),
                        ))
                    })
                },
            )
            .await
            .map_err(resolve_outcome)
    }

    pub async fn mention_with_context<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: MentionRecordCommand,
    ) -> Result<(serde_json::Value, serde_json::Value), Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let MentionRecordCommand {
            control,
            module_id,
            record_id,
            mention,
            key,
        } = command;
        erpx_records_server::public::record_context::validate_request(&module_id, &record_id)?;
        validate_mention_input(&mention)?;
        let holding = self.configuration.holding_id().clone();
        let company = self.configuration.company().clone();
        let clock = self.clock.clone();
        let pool = self.pool.clone();
        let key = match key {
            Some(key) => key,
            None => CommandKey::new(Ids.next().as_str())?,
        };
        let request = WorkflowRequest {
            key: key.as_str().to_owned(),
            operation: OP_MENTION.into(),
            record_id,
            input: CommandJson::from_serializable(&MentionReceiptInput {
                module_id: &module_id,
                mention: &mention,
            })?,
        };
        // Resolve the Control fact before the authorizer takes its Control
        // lease, so concurrent Holding writes never wait for a second slot.
        let display_name = if proof.active.is_some() {
            active_principal_display_name(&control, &mention.target_id).await
        } else {
            Ok(None)
        };
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(&module_id),
                crate::records::RecordsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let pool = pool.clone();
                    let module_id = module_id.clone();
                    let mention = mention.clone();
                    let request = request.clone();
                    let display_name = display_name.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        current.require_permission("records.read")?;
                        require_module(current, &module_id)?;
                        let actor = crate::records::records_actor(current)?;
                        let now = clock.now().get();
                        let mut authority = RequestAuthority {
                            current,
                            request: &request,
                            clock: clock.as_ref(),
                        };
                        let mut effects = MentionEffects {
                            display_name: &display_name,
                            actor: &actor,
                            module_id: &module_id,
                            record_id: &request.record_id,
                            input: &mention,
                            now,
                            write: None,
                        };
                        let mut ids = Ids;
                        PgCommandLedger::new(
                            company,
                            connection,
                            &mut authority,
                            clock.as_ref(),
                            &mut ids,
                        )
                        .execute(&request, &mut effects)
                        .await?;
                        let data = record_context(
                            &mut PgRecordContext::new(connection),
                            &mut crate::records::RecordsContextGuardImpl::new(
                                pool.clone(),
                                Some(clock.clone()),
                            ),
                            &actor,
                            &module_id,
                            &request.record_id,
                            now,
                        )
                        .await?;
                        Ok((data, crate::records::context_value(current)))
                    })
                },
            )
            .await
            .map_err(resolve_outcome)
    }

    pub(crate) async fn suggestion_with_context<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: SuggestionRecordCommand,
    ) -> Result<(serde_json::Value, serde_json::Value), Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let SuggestionRecordCommand {
            module_id,
            record_id,
            operation,
            key,
        } = command;
        erpx_records_server::public::record_context::validate_request(&module_id, &record_id)?;
        let holding = self.configuration.holding_id().clone();
        let company = self.configuration.company().clone();
        let clock = self.clock.clone();
        let pool = self.pool.clone();
        let key = match key {
            Some(key) => key,
            None => CommandKey::new(Ids.next().as_str())?,
        };
        let (name, wire) = operation.receipt_input(&module_id)?;
        let request = WorkflowRequest {
            key: key.as_str().to_owned(),
            operation: name.into(),
            record_id,
            input: wire,
        };
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(&module_id),
                crate::records::RecordsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let pool = pool.clone();
                    let module_id = module_id.clone();
                    let operation = operation.clone();
                    let request = request.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let actor = crate::records::records_actor(current)?;
                        let now = clock.now().get();
                        let mut authority = Authority {
                            current,
                            request: &request,
                            clock: clock.as_ref(),
                        };
                        let mut effects = SuggestionEffects {
                            actor: &actor,
                            module_id: &module_id,
                            record_id: &request.record_id,
                            operation: &operation,
                            now,
                            staged: None,
                        };
                        let mut ids = Ids;
                        PgCommandLedger::new(
                            company,
                            connection,
                            &mut authority,
                            clock.as_ref(),
                            &mut ids,
                        )
                        .execute(&request, &mut effects)
                        .await?;
                        let data = record_context(
                            &mut PgRecordContext::new(connection),
                            &mut crate::records::RecordsContextGuardImpl::new(
                                pool.clone(),
                                Some(clock.clone()),
                            ),
                            &actor,
                            &module_id,
                            &request.record_id,
                            now,
                        )
                        .await?;
                        Ok((data, crate::records::context_value(current)))
                    })
                },
            )
            .await
            .map_err(resolve_outcome)
    }

    pub async fn transition<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: TransitionRecordCommand,
    ) -> Result<CommandJson, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        Ok(self.transition_with_context(host, proof, input, command).await?.0)
    }

    pub async fn transition_with_context<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: TransitionRecordCommand,
    ) -> Result<(CommandJson, serde_json::Value, serde_json::Value), Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let TransitionRecordCommand {
            module_id,
            record_id,
            transition,
            key,
        } = command;
        if !valid_record_id(&record_id)
            || !(1..=MAX_SAFE).contains(&transition.expected_version)
            || !TRANSITION_ACTIONS.contains(&transition.action.as_str())
            || transition.note.encode_utf16().count() > 1_000
        {
            return Err(BusinessError::invalid(
                "TRANSITION_INPUT_INVALID",
                "Choose a valid transition and note.",
            )
            .into());
        }
        let holding = self.configuration.holding_id().clone();
        let company = self.configuration.company().clone();
        let clock = self.clock.clone();
        let wire = CommandJson::from_serializable(&serde_json::json!({
            "expectedVersion": transition.expected_version,
            "action": transition.action,
            "note": transition.note,
        }))?;
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(&module_id),
                crate::records::RecordsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let module_id = module_id.clone();
                    let wire = wire.clone();
                    let record_id = record_id.clone();
                    let transition = transition.clone();
                    let command_key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        require_module(current, &module_id)?;
                        if matches!(transition.action.as_str(), "approve" | "reject") {
                            current.require_permission("records.review")?;
                        }
                        let request = WorkflowRequest {
                            key: command_key.as_str().to_owned(),
                            operation: format!("record.{}", transition.action),
                            record_id: record_id.clone(),
                            input: wire,
                        };
                        let clock_ref = clock.as_ref();
                        let mut authority = Authority {
                            current,
                            request: &request,
                            clock: clock_ref,
                        };
                        let mut effects = TransitionEffects {
                            current,
                            clock: clock_ref,
                            module_id: &module_id,
                            record_id: &record_id,
                            key: command_key.as_str(),
                            input: &transition,
                            prepared: None,
                        };
                        let mut ids = Ids;
                        let mut ledger = PgCommandLedger::new(
                            current.selection().workspace().company_id.clone(),
                            connection,
                            &mut authority,
                            clock_ref,
                            &mut ids,
                        );
                        let outcome = ledger.execute(&request, &mut effects).await?;
                        let row: (String, String, String, String, String, i64, String, i64) =
                            sqlx::query_as(
                                "SELECT section_id,title,description,status,fields_json,version,                                 created_by,updated_at FROM workspace_records                                  WHERE module_id=$1 AND id=$2 AND company_id=$3",
                            )
                            .bind(&module_id)
                            .bind(&record_id)
                            .bind(current.selection().workspace().company_id.as_str())
                            .fetch_one(&mut *connection)
                            .await?;
                        let fields: serde_json::Value =
                            serde_json::from_str(&row.4).map_err(|_| unavailable())?;
                        let view = serde_json::json!({
                            "moduleId": module_id,
                            "id": record_id,
                            "sectionId": row.0,
                            "title": row.1,
                            "description": row.2,
                            "status": row.3,
                            "fields": fields,
                            "version": row.5,
                            "createdBy": row.6,
                            "updatedAt": row.7,
                        });
                        Ok((
                            outcome.result,
                            crate::records::context_value(current),
                            view,
                        ))
                    })
                },
            )
            .await
            .map_err(resolve_outcome)
    }
}

// ---------------------------------------------------------------------------
// Native employee-request draft save (create/edit)
// ---------------------------------------------------------------------------

use erpx_records_server::public::employee_request_save::{
    SaveEmployeeRequestInput, ValidatedSave, editable, record_id as request_record_id, validate,
};
use erpx_support_server::public::rfq_request_access::request_team_member;
use erpx_support_server::public::service_teams::{
    RecordScope, ServiceTeamActor, company_member, service_member, validate_service_scope,
};

fn request_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "REQUEST_LOCKED",
        "Only the requester or preparer can edit an unsubmitted request.",
    )
}

fn request_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "REQUEST_NOT_FOUND",
        "Request not found.",
    )
}

fn membership_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MEMBERSHIP_REQUIRED",
        "Current company membership is required.",
    )
}

fn version_conflict_request() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "VERSION_CONFLICT",
        "This request changed. Review the current version before saving.",
    )
}

fn identity_locked() -> BusinessError {
    BusinessError::invalid(
        "REQUEST_IDENTITY_LOCKED",
        "Request type and original service link cannot change.",
    )
}

fn resource_link_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "RESOURCE_LINK_FORBIDDEN",
        "Create a resource request from an active service job you handle or requested.",
    )
}

fn requester_scope_required() -> BusinessError {
    BusinessError::invalid(
        "REQUESTER_SCOPE_REQUIRED",
        "The requester needs access covering this location.",
    )
}

fn engagement_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ENGAGEMENT_CHANGED",
        "Start a new request for the current engagement.",
    )
}

#[derive(Clone)]
struct EmployeeRequestSources;

impl erpx_identity_access_server::public::effective_authority::HoldingWorkSourcePreparation
    for EmployeeRequestSources
{
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> erpx_platform_runtime_server::public::postgres::PgWorkFuture<'c, (), BusinessError>
    {
        Box::pin(async move {
            sqlx::query(
                "LOCK TABLE employee_requests,employee_request_events \
                 IN SHARE ROW EXCLUSIVE MODE NOWAIT",
            )
            .execute(&mut *connection)
            .await
            .map_err(
                erpx_platform_runtime_server::public::postgres::PersistenceError::pre_snapshot_lock_conflict,
            )?;
            Ok(())
        })
    }
}

/// Fence the employee-request sources in a caller-owned serializable unit.
/// Cross-owner commands that write a draft in their own transaction must hold
/// the same pre-snapshot locks the standalone Records writer holds.
pub(crate) async fn lock_employee_request_sources(
    connection: &mut PgConnection,
) -> Result<(), Error> {
    <EmployeeRequestSources as erpx_identity_access_server::public::effective_authority::HoldingWorkSourcePreparation>::prepare(
        &EmployeeRequestSources,
        connection,
    )
    .await
}

type CurrentRequestRow = (
    String,
    String,
    String,
    i64,
    String,
    String,
    Option<String>,
    Option<String>,
);

struct CurrentRequest {
    id: String,
    kind: String,
    state: String,
    version: i64,
    requester_user_id: String,
    created_by: String,
    parent_request_id: Option<String>,
    engagement_id: Option<String>,
}

async fn current_request(
    connection: &mut PgConnection,
    id: &str,
    company: &str,
) -> Result<Option<CurrentRequest>, Error> {
    let row: Option<CurrentRequestRow> = sqlx::query_as(
        "SELECT id,kind,state,version,requester_user_id,created_by,\
         parent_request_id,engagement_id \
         FROM employee_requests WHERE id=$1 AND company_id=$2",
    )
    .bind(id)
    .bind(company)
    .fetch_optional(&mut *connection)
    .await?;
    Ok(row.map(
        |(
            id,
            kind,
            state,
            version,
            requester_user_id,
            created_by,
            parent_request_id,
            engagement_id,
        )| CurrentRequest {
            id,
            kind,
            state,
            version,
            requester_user_id,
            created_by,
            parent_request_id,
            engagement_id,
        },
    ))
}

#[derive(Clone)]
struct SavePlan {
    id: String,
    version: i64,
    requester: String,
    engagement_id: Option<String>,
    scope: RecordScope,
}

struct SaveEffects<'a, C> {
    current: &'a AuthorizedWorkContext,
    clock: &'a C,
    request_id: Option<&'a str>,
    key: &'a str,
    input: &'a SaveEmployeeRequestInput,
    validated: ValidatedSave,
    plan: Option<SavePlan>,
}

impl<C: Clock + Sync> PgOwnerCommandEffects for SaveEffects<'_, C> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        if !connection.is_in_transaction() {
            return Err(
                erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                    "RECORDS_WRITE_TRANSACTION_REQUIRED",
                )
                .into(),
            );
        }
        Ok(())
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let company = actor.company_id.as_str();
        if !company_member(connection, company, actor.user_id.as_str()).await? {
            return Err(membership_required().into());
        }
        let workspace = self.current.selection().workspace();
        let existing = if let Some(id) = self.request_id {
            let row = current_request(connection, id, company)
                .await?
                .ok_or_else(request_not_found)?;
            if row.requester_user_id != actor.user_id.as_str()
                && row.created_by != actor.user_id.as_str()
            {
                return Err(request_forbidden().into());
            }
            if !editable(&row.state) {
                return Err(request_forbidden().into());
            }
            if row.version != self.input.expected_version {
                return Err(version_conflict_request().into());
            }
            if row.kind != self.input.kind
                || row.parent_request_id.as_deref() != self.input.parent_request_id.as_deref()
            {
                return Err(identity_locked().into());
            }
            Some(row)
        } else {
            None
        };
        let mut requester = actor.user_id.as_str().to_owned();
        if let Some(parent_id) = self.input.parent_request_id.as_deref()
            && existing.is_none() {
                let parent: Option<(String, String, String, String, Option<String>)> =
                    sqlx::query_as(
                        "SELECT kind,state,requester_user_id,created_by,team_id \
                         FROM employee_requests WHERE id=$1 AND company_id=$2",
                    )
                    .bind(parent_id)
                    .bind(company)
                    .fetch_optional(&mut *connection)
                    .await?;
                let (kind, state, requester_id, created_by, team_id) =
                    parent.ok_or_else(resource_link_forbidden)?;
                let member = match team_id.as_deref() {
                    Some(team) => {
                        request_team_member(connection, company, team, actor.user_id.as_str())
                            .await?
                    }
                    None => false,
                };
                let own = requester_id == actor.user_id.as_str()
                    || created_by == actor.user_id.as_str();
                if kind != "service"
                    || self.input.kind == "service"
                    || (!member && !own)
                    || records_command_terminal(&state)
                {
                    return Err(resource_link_forbidden().into());
                }
                requester = requester_id;
            }
        let branch_id = self
            .input
            .branch_id
            .clone()
            .or_else(|| workspace.branch_id.as_ref().map(|value| value.as_str().to_owned()));
        let department_id = self.input.department_id.clone().or_else(|| {
            workspace
                .department_id
                .as_ref()
                .map(|value| value.as_str().to_owned())
        });
        let scope = RecordScope {
            company_id: company.to_owned(),
            branch_id: branch_id.clone(),
            department_id: department_id.clone(),
        };
        let team_actor = ServiceTeamActor {
            company_id: company.to_owned(),
            branch_id: workspace.branch_id.as_ref().map(|value| value.as_str().to_owned()),
            department_id: workspace
                .department_id
                .as_ref()
                .map(|value| value.as_str().to_owned()),
            user_id: actor.user_id.as_str().to_owned(),
            assignment_id: actor.assignment_id.as_str().to_owned(),
            role: actor.role.clone(),
            holding_owner: actor.role == "holding_owner",
        };
        validate_service_scope(connection, &team_actor, &scope).await?;
        if !service_member(connection, &scope, &requester).await? {
            return Err(requester_scope_required().into());
        }
        let engagement_id = if self.input.kind == "purchase" {
            let staff = erpx_people_payroll_server::public::staff_facts::active_staff(
                connection, company, &requester,
            )
            .await
            .map_err(PgTransactionError::Business)?;
            let staff = staff.ok_or_else(|| {
                BusinessError::invalid(
                    "STAFF_LINK_REQUIRED",
                    "Link the requester to an active People profile before creating this request.",
                )
            })?;
            let _ = staff;
            let value: Option<String> = sqlx::query_scalar(
                "SELECT e.id FROM hr_people p \
                 JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id \
                 WHERE p.company_id=$1 AND p.user_id=$2 AND p.status='active' \
                   AND p.merged_into_id IS NULL AND e.status='active' \
                   AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') \
                   AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) \
                 ORDER BY e.start_date DESC,e.id LIMIT 1",
            )
            .bind(company)
            .bind(&requester)
            .fetch_optional(&mut *connection)
            .await?;
            value
        } else {
            None
        };
        if let Some(row) = existing.as_ref()
            && let (Some(current), Some(next)) = (row.engagement_id.as_deref(), engagement_id.as_deref())
                && current != next
            {
                return Err(engagement_changed().into());
            }
        let version = existing
            .as_ref()
            .map(|row| row.version + 1)
            .unwrap_or(1);
        let id = existing
            .as_ref()
            .map(|row| row.id.clone())
            .unwrap_or_else(|| {
                self.request_id
                    .map(str::to_owned)
                    .unwrap_or_else(|| request_record_id(self.key))
            });
        let result = CommandJson::from_serializable(&serde_json::json!({
            "id": id,
            "version": version,
            "state": "draft",
        }))?;
        self.plan = Some(SavePlan {
            id,
            version,
            requester,
            engagement_id,
            scope,
        });
        Ok(WorkflowOutput {
            version,
            result,
            event_scope: None,
        })
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let plan = self.plan.as_ref().ok_or_else(unavailable)?;
        let now = self.clock.now().get();
        let changed = if self.request_id.is_some() {
            sqlx::query(
                "UPDATE employee_requests SET branch_id=$1,department_id=$2,category=$3,\
                 title=$4,description=$5,location=$6,impact=$7,needed_date=$8,\
                 items_json=$9,currency=$10,state='draft',blocked_reason=NULL,\
                 approval_json='{}',version=$11,updated_at=$12 \
                 WHERE id=$13 AND company_id=$14",
            )
            .bind(plan.scope.branch_id.as_deref())
            .bind(plan.scope.department_id.as_deref())
            .bind(&self.validated.category)
            .bind(&self.validated.title)
            .bind(&self.validated.description)
            .bind(&self.validated.location)
            .bind(&self.validated.impact)
            .bind(self.validated.needed_date.as_deref())
            .bind(&self.validated.items_json)
            .bind(&self.validated.currency)
            .bind(plan.version)
            .bind(now)
            .bind(&plan.id)
            .bind(actor.company_id.as_str())
            .execute(&mut *connection)
            .await?
            .rows_affected()
        } else {
            sqlx::query(
                "INSERT INTO employee_requests(id,company_id,engagement_id,branch_id,\
                 department_id,category,title,description,location,impact,needed_date,\
                 items_json,currency,kind,requester_user_id,created_by,parent_request_id,\
                 version,created_at,updated_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20)",
            )
            .bind(&plan.id)
            .bind(actor.company_id.as_str())
            .bind(plan.engagement_id.as_deref())
            .bind(plan.scope.branch_id.as_deref())
            .bind(plan.scope.department_id.as_deref())
            .bind(&self.validated.category)
            .bind(&self.validated.title)
            .bind(&self.validated.description)
            .bind(&self.validated.location)
            .bind(&self.validated.impact)
            .bind(self.validated.needed_date.as_deref())
            .bind(&self.validated.items_json)
            .bind(&self.validated.currency)
            .bind(&self.validated.kind)
            .bind(&plan.requester)
            .bind(actor.user_id.as_str())
            .bind(self.validated.parent_request_id.as_deref())
            .bind(plan.version)
            .bind(now)
            .bind(now)
            .execute(&mut *connection)
            .await?
            .rows_affected()
        };
        if changed != 1 {
            return Err(version_conflict_request().into());
        }
        let evidence = serde_json::json!({
            "fields": self.validated.wire(),
            "requester": plan.requester,
        });
        sqlx::query(
            "INSERT INTO employee_request_events(id,company_id,request_id,request_version,\
             action,actor_id,note,evidence_json,created_at) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(actor.company_id.as_str())
        .bind(&plan.id)
        .bind(plan.version)
        .bind(if self.request_id.is_some() {
            "edit"
        } else {
            "create"
        })
        .bind(actor.user_id.as_str())
        .bind("")
        .bind(evidence.to_string())
        .bind(now)
        .execute(&mut *connection)
        .await?;
        Ok(())
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let plan = self.plan.as_ref().ok_or_else(unavailable)?;
        let row: Option<(String, i64, String)> = sqlx::query_as(
            "SELECT company_id,version,state FROM employee_requests WHERE id=$1",
        )
        .bind(&plan.id)
        .fetch_optional(&mut *connection)
        .await?;
        let Some((company, version, state)) = row else {
            return Err(version_conflict_request().into());
        };
        if company != actor.company_id.as_str()
            || version != plan.version
            || state != "draft"
        {
            return Err(version_conflict_request().into());
        }
        Ok(())
    }
}

/// Persisted employee-request draft returned to a cross-owner caller.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub(crate) struct EmployeeRequestDraft {
    pub id: String,
    pub version: i64,
    pub state: String,
}

/// Save one employee-request draft on a caller-owned `&mut PgConnection`.
/// `request_id` is `None` for create and `Some` for edit. The caller owns the
/// Account authority, source fences, Idempotency-Key and serializable unit;
/// this function never checks out a pool or opens a transaction. Receipt,
/// audit and outbox come from the shared `PgCommandLedger` on that connection.
pub(crate) async fn create_employee_request_draft_in_unit<C: Clock + Sync, I: IdentifierSource>(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    clock: &C,
    identifiers: &mut I,
    request_id: Option<&str>,
    body: SaveEmployeeRequestInput,
    key: &CommandKey,
) -> Result<EmployeeRequestDraft, Error> {
    let validated = validate(body.clone())?;
    if let Some(id) = request_id
        && !valid_record_id(id)
    {
        return Err(BusinessError::invalid(
            "REQUEST_INVALID",
            "Provide a valid request id.",
        )
        .into());
    }
    let operation = if request_id.is_some() {
        "employee.request.update"
    } else {
        "employee.request.create"
    };
    let record_id = request_id
        .map(str::to_owned)
        .unwrap_or_else(|| request_record_id(key.as_str()));
    let wire = CommandJson::from_serializable(&validated.wire())?;
    let request = WorkflowRequest {
        key: key.as_str().to_owned(),
        operation: operation.into(),
        record_id,
        input: wire,
    };
    let mut authority = request_authority(current, &request, clock);
    let mut effects = SaveEffects {
        current,
        clock,
        request_id,
        key: request.key.as_str(),
        input: &body,
        validated,
        plan: None,
    };
    let mut ledger = PgCommandLedger::new(
        company_of(current),
        connection,
        &mut authority,
        clock,
        identifiers,
    );
    let outcome = ledger.execute(&request, &mut effects).await?;
    serde_json::from_str(outcome.result.as_str()).map_err(|_| unavailable().into())
}

impl<C: Clock + Send + Sync + 'static> RecordsCommandService<C> {
    fn request_access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "records.read".into(),
            module: None,
            destination: "requests".into(),
            api: true,
        }
    }

    /// Save one employee-request draft. `request_id` is `None` for create and
    /// `Some` for edit; the caller owns the Account session, Idempotency-Key and
    /// serializable unit. Receipt/audit/outbox come from the shared ledger.
    pub async fn save_employee_request_with_context<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        request_id: Option<String>,
        body: SaveEmployeeRequestInput,
        key: CommandKey,
    ) -> Result<(CommandJson, serde_json::Value, serde_json::Value), Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::request_access(),
                EmployeeRequestSources,
                move |connection, current| {
                    let clock = clock.clone();
                    let request_id = request_id.clone();
                    let body = body.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        let mut ids = Ids;
                        let draft = create_employee_request_draft_in_unit(
                            connection,
                            current,
                            clock.as_ref(),
                            &mut ids,
                            request_id.as_deref(),
                            body,
                            &key,
                        )
                        .await?;
                        Ok((
                            CommandJson::from_serializable(&serde_json::json!({
                                "id": draft.id,
                                "version": draft.version,
                                "state": draft.state,
                            }))?,
                            crate::records::context_value(current),
                            serde_json::json!({}),
                        ))
                    })
                },
            )
            .await
            .map_err(resolve_outcome)
    }
}

fn company_of(current: &AuthorizedWorkContext) -> CompanyId {
    current.selection().workspace().company_id.clone()
}

fn records_command_terminal(state: &str) -> bool {
    erpx_records_server::public::employee_request_save::terminal(state)
}

// ---------------------------------------------------------------------------
// Native employee-request simple actions (comment/start/ask/reply/cancel/resolve)
// ---------------------------------------------------------------------------

/// Actions owned by this slice. Approval/routing, assignment, submit, repair and
/// purchase fulfillment stay on the retained TypeScript path for now.
pub const EMPLOYEE_REQUEST_SIMPLE_ACTIONS: &[&str] = &[
    "comment", "start", "ask", "reply", "cancel", "resolve", "assign", "confirm", "reopen",
    "link-order",
];

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ActEmployeeRequestInput {
    pub action: String,
    pub expected_version: i64,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub asset_reference: String,
    #[serde(default)]
    pub assignee_user_id: Option<String>,
    #[serde(default)]
    pub team_id: Option<String>,
    #[serde(default)]
    pub purchase_order_id: Option<String>,
    #[serde(default, rename = "override")]
    pub override_decision: bool,
    #[serde(default)]
    pub approver_user_id: Option<String>,
    #[serde(default)]
    pub attachment_set_ids: Vec<String>,
}

#[derive(Clone)]
struct ActPlan {
    id: String,
    version: i64,
    from: String,
    to: String,
    title: String,
    requester: String,
    created_by: String,
    assignee: Option<String>,
    previous_assignee: Option<String>,
    resolution: String,
    handover_json: String,
    routing_json: String,
    kind: String,
    items_json: String,
    purchase_order_id: Option<String>,
    link: Option<(String, Option<String>)>,
    evidence_version: i64,
    scope: RecordScope,
}

fn purchase_handoff_required() -> BusinessError {
    BusinessError::invalid(
        "PURCHASE_HANDOFF_REQUIRED",
        "Link the approved purchase request to its purchase order before confirming fulfillment.",
    )
}

/// Convert the retained `quantity` decimal string to thousandths without
/// floating point. The request schema allows at most three fractional digits.
fn quantity_milli(value: &str) -> Option<i64> {
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    if whole.is_empty() || whole.len() > 9 || !whole.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let whole: i64 = whole.parse().ok()?;
    let fraction = match fraction {
        Some(value) => {
            if value.len() > 3 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            format!("{value:0<3}").parse::<i64>().ok()?
        }
        None => 0,
    };
    whole.checked_mul(1000)?.checked_add(fraction)
}

/// Rewrite the owner read's D1-style placeholders for sqlx/PostgreSQL.
fn placeholders(sql: &str) -> String {
    let mut index = 0usize;
    sql.chars()
        .map(|character| {
            if character == '?' {
                index += 1;
                format!("${index}")
            } else {
                character.to_string()
            }
        })
        .collect()
}

type OrderRow = (String, Option<String>, Option<String>, String, i64);

struct ActEffects<'a, C> {
    current: &'a AuthorizedWorkContext,
    clock: &'a C,
    id: &'a str,
    key: &'a str,
    input: &'a ActEmployeeRequestInput,
    plan: Option<ActPlan>,
}

fn action_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "REQUEST_ACTION_FORBIDDEN",
        "This action is not available to you at the current step.",
    )
}

fn reason_required() -> BusinessError {
    BusinessError::invalid(
        "REASON_REQUIRED",
        "Record a short reason or evidence for this action.",
    )
}

fn request_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "VERSION_CONFLICT",
        "The request changed. Refresh and review before continuing.",
    )
}

#[derive(Clone)]
struct ActRequestRow {
    id: String,
    kind: String,
    state: String,
    version: i64,
    title: String,
    description: String,
    location: String,
    category: String,
    needed_date: Option<String>,
    currency: String,
    evidence_version: i64,
    branch_id: Option<String>,
    department_id: Option<String>,
    engagement_id: Option<String>,
    items_json: String,
    resolution: String,
    handover_json: String,
    routing_json: String,
    approval_json: String,
    requester_user_id: String,
    created_by: String,
    team_id: Option<String>,
    assignee_user_id: Option<String>,
    purchase_order_id: Option<String>,
}

async fn act_row(
    connection: &mut PgConnection,
    id: &str,
    company: &str,
) -> Result<Option<ActRequestRow>, Error> {
    let row = sqlx::query(
        "SELECT id,kind,state,version,title,description,location,category,\
         needed_date,currency,evidence_version,branch_id,department_id,engagement_id,items_json,\
         resolution,handover_json,routing_json,approval_json,requester_user_id,\
         created_by,team_id,assignee_user_id,purchase_order_id \
         FROM employee_requests WHERE id=$1 AND company_id=$2 FOR UPDATE",
    )
    .bind(id)
    .bind(company)
    .fetch_optional(&mut *connection)
    .await?;
    row.map(|row| {
        use sqlx::Row;
        Ok::<_, Error>(ActRequestRow {
            id: row.try_get("id")?,
            kind: row.try_get("kind")?,
            state: row.try_get("state")?,
            version: row.try_get("version")?,
            title: row.try_get("title")?,
            description: row.try_get("description")?,
            location: row.try_get("location")?,
            category: row.try_get("category")?,
            needed_date: row.try_get("needed_date")?,
            currency: row.try_get("currency")?,
            evidence_version: row.try_get("evidence_version")?,
            branch_id: row.try_get("branch_id")?,
            department_id: row.try_get("department_id")?,
            engagement_id: row.try_get("engagement_id")?,
            items_json: row.try_get("items_json")?,
            resolution: row.try_get("resolution")?,
            handover_json: row.try_get("handover_json")?,
            routing_json: row.try_get("routing_json")?,
            approval_json: row.try_get("approval_json")?,
            requester_user_id: row.try_get("requester_user_id")?,
            created_by: row.try_get("created_by")?,
            team_id: row.try_get("team_id")?,
            assignee_user_id: row.try_get("assignee_user_id")?,
            purchase_order_id: row.try_get("purchase_order_id")?,
        })
    })
    .transpose()
}

fn approval_allows(approval_json: &str, user: &str) -> bool {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(approval_json) else {
        return false;
    };
    let same = |value: Option<&serde_json::Value>| value.and_then(|value| value.as_str()) == Some(user);
    if same(value.get("decidedBy")) {
        return true;
    }
    if value
        .get("decisions")
        .and_then(|value| value.as_array())
        .is_some_and(|rows| {
            rows.iter()
                .any(|row| same(row.get("userId")))
        })
    {
        return true;
    }
    let step = value
        .get("currentStep")
        .and_then(|value| value.as_u64())
        .unwrap_or(0) as usize;
    let route = value.get("route");
    if route
        .and_then(|route| route.get("steps"))
        .and_then(|steps| steps.as_array())
        .and_then(|steps| steps.get(step))
        .and_then(|step| step.get("userId"))
        .and_then(|value| value.as_str())
        == Some(user)
    {
        return true;
    }
    value
        .get("pool")
        .and_then(|value| value.as_array())
        .is_some_and(|pool| pool.iter().any(|id| id.as_str() == Some(user)))
}

impl<C: Clock + Sync> PgOwnerCommandEffects for ActEffects<'_, C> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        if !connection.is_in_transaction() {
            return Err(
                erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                    "RECORDS_WRITE_TRANSACTION_REQUIRED",
                )
                .into(),
            );
        }
        Ok(())
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let action = self.input.action.as_str();
        if !EMPLOYEE_REQUEST_SIMPLE_ACTIONS.contains(&action) {
            return Err(action_forbidden().into());
        }
        let company = actor.company_id.as_str();
        let row = act_row(connection, self.id, company)
            .await?
            .ok_or_else(request_not_found)?;
        if row.version != self.input.expected_version {
            return Err(request_changed().into());
        }
        let own = row.requester_user_id == actor.user_id.as_str()
            || row.created_by == actor.user_id.as_str();
        let member = match row.team_id.as_deref() {
            Some(team) => {
                request_team_member(connection, company, team, actor.user_id.as_str()).await?
            }
            None => false,
        };
        let assignee = row.assignee_user_id.as_deref() == Some(actor.user_id.as_str());
        let editable_state = editable(&row.state);
        let terminal_state = records_command_terminal(&row.state);
        let owner = self.current.has_permission("company.owner");
        let note = self.input.note.trim();
        if ["ask", "reply", "resolve", "comment", "reopen"].contains(&action)
            && note.chars().count() < 2
        {
            return Err(reason_required().into());
        }
        let allowed = match action {
            "cancel" => own && (editable_state || row.state == "blocked"),
            "comment" => {
                (own || member || owner || approval_allows(&row.approval_json, actor.user_id.as_str()))
                    && !terminal_state
                    && !editable_state
            }
            "start" => member && assignee && row.state == "queued",
            "ask" => member && assignee && row.state == "in_progress",
            "reply" => own && row.state == "waiting_requester",
            "resolve" => member && assignee && row.state == "in_progress",
            "assign" => {
                member
                    && ["queued", "in_progress", "waiting_requester"].contains(&row.state.as_str())
            }
            "confirm" | "reopen" => {
                actor.user_id.as_str() == row.requester_user_id
                    && ["resolved", "fulfilled"].contains(&row.state.as_str())
            }
            "link-order" => member && assignee && row.kind == "purchase" && row.state == "in_progress",
            _ => false,
        };
        if !allowed {
            return Err(action_forbidden().into());
        }
        let mut assign_target = None;
        if action == "assign" {
            let target = self
                .input
                .assignee_user_id
                .as_deref()
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    BusinessError::invalid(
                        "HANDLER_INVALID",
                        "Choose a current team member with access covering this request.",
                    )
                })?;
            let in_team: Option<String> = sqlx::query_scalar(
                "SELECT responsibility FROM service_team_members \
                 WHERE team_id=$1 AND company_id=$2 AND user_id=$3",
            )
            .bind(row.team_id.as_deref())
            .bind(company)
            .bind(target)
            .fetch_optional(&mut *connection)
            .await?;
            let scope = RecordScope {
                company_id: company.to_owned(),
                branch_id: row.branch_id.clone(),
                department_id: row.department_id.clone(),
            };
            if in_team.is_none() || !service_member(connection, &scope, target).await? {
                return Err(BusinessError::invalid(
                    "HANDLER_INVALID",
                    "Choose a current team member with access covering this request.",
                )
                .into());
            }
            assign_target = Some(target.to_owned());
        }
        let mut link = None;
        let mut link_order = None;
        if action == "link-order" {
            if self.current.beta() {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "BETA_CAPABILITY_UNAVAILABLE",
                    "Purchasing execution is unavailable in this beta workspace.",
                )
                .into());
            }
            self.current.require_permission("commerce.purchase")?;
            let order_id = self
                .input
                .purchase_order_id
                .as_deref()
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    BusinessError::invalid("ORDER_REQUIRED", "Choose a purchase order.")
                })?;
            let quotations: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM procurement_rfqs \
                 WHERE company_id=$1 AND request_id=$2 AND status<>'cancelled'",
            )
            .bind(company)
            .bind(&row.id)
            .fetch_one(&mut *connection)
            .await?;
            let quotation: Option<(String, Option<String>)> = sqlx::query_as(
                "SELECT id,order_id FROM procurement_rfqs \
                 WHERE company_id=$1 AND request_id=$2 AND order_id=$3 AND status='ordered'",
            )
            .bind(company)
            .bind(&row.id)
            .bind(order_id)
            .fetch_optional(&mut *connection)
            .await?;
            if quotations > 0 && quotation.is_none() {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "REQUEST_RFQ_REQUIRED",
                    "The linked purchase order must come from the active approved supplier award.",
                )
                .into());
            }
            let order: Option<OrderRow> = sqlx::query_as(
                "SELECT kind,branch_id,department_id,state,version FROM commerce_orders WHERE id=$1 AND company_id=$2",
            )
            .bind(order_id)
            .bind(company)
            .fetch_optional(&mut *connection)
            .await?;
            let Some((kind, branch, department, state, _)) = order else {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "ORDER_NOT_FOUND",
                    "Purchase order not found.",
                )
                .into());
            };
            if kind != "purchase"
                || branch.as_deref() != row.branch_id.as_deref()
                || department.as_deref() != row.department_id.as_deref()
                || state == "cancelled"
            {
                return Err(BusinessError::invalid(
                    "ORDER_SCOPE_INVALID",
                    "Choose a purchase order for the same company, branch, and department.",
                )
                .into());
            }
            let linked: Option<String> = sqlx::query_scalar(
                "SELECT request_id FROM procurement_request_orders WHERE request_id=$1 AND order_id=$2",
            )
            .bind(&row.id)
            .bind(order_id)
            .fetch_optional(&mut *connection)
            .await?;
            if linked.is_none() {
                link = Some((
                    order_id.to_owned(),
                    quotation.as_ref().map(|quotation| quotation.0.clone()),
                ));
            }
            link_order = Some(order_id.to_owned());
        }
        if action == "resolve" && row.kind == "purchase" {
            let order = row
                .purchase_order_id
                .as_deref()
                .ok_or_else(purchase_handoff_required)?;
            let items: Vec<serde_json::Value> = serde_json::from_str(&row.items_json)
                .map_err(|_| BusinessError::invalid(
                    "REQUEST_INVALID",
                    "The request items are invalid.",
                ))?;
            let statement = erpx_procurement_server::public::native_procurement_read::read_statement(
                erpx_procurement_server::public::native_procurement_read::RD_REQUEST_ALLOCATIONS_SCOPED,
            )
            .ok_or_else(unavailable)?;
            let allocations: Vec<(i64, i64)> =
                sqlx::query_as(sqlx::AssertSqlSafe(placeholders(&format!(
                    "SELECT ordinal::bigint,allocated_milli::bigint FROM ({}) allocated",
                    statement.sql
                ))))
                    .bind(company)
                    .bind(&row.id)
                    .fetch_all(&mut *connection)
                    .await?;
            let mut allocated = std::collections::BTreeMap::new();
            for (ordinal, milli) in allocations {
                allocated.insert(ordinal, milli);
            }
            for (index, item) in items.iter().enumerate() {
                let quantity = item
                    .get("quantity")
                    .and_then(|value| value.as_str())
                    .and_then(quantity_milli)
                    .ok_or_else(|| {
                        BusinessError::invalid(
                            "REQUEST_INVALID",
                            "The request item quantity is invalid.",
                        )
                    })?;
                if quantity != allocated.get(&(index as i64)).copied().unwrap_or(0) {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "PURCHASE_ALLOCATION_INCOMPLETE",
                        "Allocate every approved request quantity before confirming fulfillment.",
                    )
                    .into());
                }
            }
            let orders: Vec<(String, String, i64)> = sqlx::query_as(
                "SELECT o.id,o.state,o.version FROM commerce_orders o \
                 WHERE o.company_id=$1 AND o.kind='purchase' \
                   AND o.branch_id IS NOT DISTINCT FROM $2 \
                   AND o.department_id IS NOT DISTINCT FROM $3 \
                   AND (o.id=$4 OR EXISTS(SELECT 1 FROM procurement_request_orders l \
                                          WHERE l.request_id=$5 AND l.order_id=o.id)) \
                 ORDER BY o.id FOR SHARE OF o",
            )
            .bind(company)
            .bind(row.branch_id.as_deref())
            .bind(row.department_id.as_deref())
            .bind(order)
            .bind(&row.id)
            .fetch_all(&mut *connection)
            .await?;
            if orders.is_empty()
                || orders
                    .iter()
                    .any(|(_, state, _)| state != "fulfilled" && state != "invoiced")
            {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "PURCHASE_NOT_RECEIVED",
                    "Record completed receipt through every linked purchase order before confirming fulfillment.",
                )
                .into());
            }
        }
        let to = match action {
            "cancel" => "cancelled".to_owned(),
            "comment" => row.state.clone(),
            "start" => "in_progress".to_owned(),
            "ask" => "waiting_requester".to_owned(),
            "reply" => "in_progress".to_owned(),
            "resolve" if row.kind == "service" => "resolved".to_owned(),
            "resolve" => "fulfilled".to_owned(),
            "confirm" => "closed".to_owned(),
            "reopen" => "in_progress".to_owned(),
            _ => row.state.clone(),
        };
        let version = row.version + 1;
        let result = CommandJson::from_serializable(&serde_json::json!({
            "id": row.id,
            "version": version,
            "state": to,
        }))?;
        self.plan = Some(ActPlan {
            id: row.id,
            version,
            from: row.state,
            to,
            title: row.title,
            requester: row.requester_user_id,
            created_by: row.created_by,
            assignee: assign_target.clone().or(row.assignee_user_id.clone()),
            previous_assignee: row.assignee_user_id.clone(),
            resolution: if action == "reopen" {
                String::new()
            } else {
                row.resolution.clone()
            },
            handover_json: row.handover_json.clone(),
            routing_json: row.routing_json,
            kind: row.kind,
            items_json: row.items_json,
            purchase_order_id: link_order.or(row.purchase_order_id),
            link,
            evidence_version: row.evidence_version,
            scope: RecordScope {
                company_id: company.to_owned(),
                branch_id: row.branch_id,
                department_id: row.department_id,
            },
        });
        Ok(WorkflowOutput {
            version,
            result,
            event_scope: None,
        })
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let plan = self.plan.as_ref().ok_or_else(unavailable)?;
        let now = self.clock.now().get();
        let note = self.input.note.trim();
        let (resolution, handover_json) = if self.input.action == "resolve" {
            let handover = if plan.kind == "equipment" {
                serde_json::json!({
                    "handedBy": actor.user_id.as_str(),
                    "receivedBy": plan.requester,
                    "assetReference": self.input.asset_reference.trim(),
                    "items": serde_json::from_str::<serde_json::Value>(&plan.items_json).unwrap_or(serde_json::Value::Null),
                    "note": note,
                    "at": now,
                })
                .to_string()
            } else {
                "{}".to_owned()
            };
            (note.to_owned(), handover)
        } else {
            (plan.resolution.clone(), plan.handover_json.clone())
        };
        let changed = sqlx::query(
            "UPDATE employee_requests SET state=$1,resolution=$2,handover_json=$3,\
             assignee_user_id=COALESCE($4,assignee_user_id),\
             purchase_order_id=COALESCE($5,purchase_order_id),\
             blocked_reason=CASE WHEN $1='cancelled' THEN NULL ELSE blocked_reason END,\
             version=$6,updated_at=$7 WHERE id=$8 AND company_id=$9",
        )
        .bind(&plan.to)
        .bind(&resolution)
        .bind(&handover_json)
        .bind(plan.assignee.as_deref())
        .bind(plan.purchase_order_id.as_deref())
        .bind(plan.version)
        .bind(now)
        .bind(&plan.id)
        .bind(actor.company_id.as_str())
        .execute(&mut *connection)
        .await?
        .rows_affected();
        if changed != 1 {
            return Err(request_changed().into());
        }
        let attachment = EmployeeRequestAttachmentRequest::new(
            &self.input.action,
            self.input.attachment_set_ids.clone(),
            plan.id.clone(),
            plan.version - 1,
            self.key.to_owned(),
        )?;
        let prepared_attachment = if let Some(request) = attachment {
            let mut port = PgEmployeeRequestAttachment::new(
                &mut *connection,
                actor.company_id.clone(),
                actor.user_id.as_str().to_owned(),
                plan.scope.branch_id.clone(),
                plan.scope.department_id.clone(),
                TimestampMillis::new(now),
            );
            prepare_employee_request_attachment(&mut port, request)
                .await
                .map_err(PgEmployeeRequestAttachment::business)?
        } else {
            None
        };
        if let Some((order, quotation)) = plan.link.as_ref() {
            sqlx::query(
                "INSERT INTO procurement_request_orders(request_id,order_id,rfq_id,\
                 request_version,request_evidence_version,linked_by,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7)",
            )
            .bind(&plan.id)
            .bind(order)
            .bind(quotation.as_deref())
            .bind(plan.version)
            .bind(plan.evidence_version)
            .bind(actor.user_id.as_str())
            .bind(now)
            .execute(&mut *connection)
            .await?;
        }
        let mut evidence = serde_json::json!({
            "routing": serde_json::from_str::<serde_json::Value>(&plan.routing_json).unwrap_or(serde_json::Value::Null),
            "from": plan.from,
            "to": plan.to,
        });
        if prepared_attachment.is_some() {
            let extra = attachment_evidence(&self.input.attachment_set_ids);
            if let (Some(evidence), Some(extra)) = (evidence.as_object_mut(), extra.as_object()) {
                evidence.extend(extra.clone());
            }
        }
        if self.input.action == "resolve" && plan.kind == "equipment" {
            evidence["handover"] = serde_json::from_str(&handover_json)
                .unwrap_or(serde_json::Value::Null);
        }
        if self.input.action == "assign" {
            evidence["previousAssignee"] = serde_json::json!(plan.previous_assignee);
            evidence["assigneeUserId"] = serde_json::json!(plan.assignee);
        }
        if self.input.action == "confirm" {
            evidence["confirmedBy"] = serde_json::json!(actor.user_id.as_str());
        }
        if self.input.action == "link-order" {
            evidence["purchaseOrderId"] = serde_json::json!(plan.purchase_order_id);
        }
        sqlx::query(
            "INSERT INTO employee_request_events(id,company_id,request_id,request_version,\
             action,actor_id,note,evidence_json,created_at) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(actor.company_id.as_str())
        .bind(&plan.id)
        .bind(plan.version)
        .bind(&self.input.action)
        .bind(actor.user_id.as_str())
        .bind(note)
        .bind(evidence.to_string())
        .bind(now)
        .execute(&mut *connection)
        .await?;
        let mut recipients = vec![plan.requester.clone(), plan.created_by.clone()];
        match self.input.action.as_str() {
            "comment" => {
                if let Some(assignee) = plan.assignee.as_ref() {
                    recipients.push(assignee.clone());
                }
            }
            "reply" => {
                if let Some(assignee) = plan.assignee.as_ref() {
                    recipients.push(assignee.clone());
                }
            }
            _ => {}
        }
        recipients.sort();
        recipients.dedup();
        let message = if self.input.action == "ask" {
            format!("{} · Your reply is needed", plan.title)
        } else {
            format!("{} · {}", plan.title, plan.to.replace('_', " "))
        };
        for user in recipients {
            if user == actor.user_id.as_str()
                || !service_member(connection, &plan.scope, &user).await?
            {
                continue;
            }
            let notice = erpx_collaboration_server::public::notification_statement::explicit_notification_statement(
                connection,
                &actor.company_id,
                &erpx_collaboration_server::public::notification_statement::NotificationStatementInput {
                    company_id: actor.company_id.as_str().to_owned(),
                    user_id: user.clone(),
                    record_type: "request".into(),
                    record_id: plan.id.clone(),
                    record_version: plan.version,
                    message: message.clone(),
                    now,
                    idempotency_key: format!("{}:notice:{user}", self.key),
                    ..Default::default()
                },
            )
            .await?;
            let mut index = 0usize;
            let sql = notice
                .sql
                .chars()
                .map(|character| {
                    if character == '?' {
                        index += 1;
                        format!("${index}")
                    } else {
                        character.to_string()
                    }
                })
                .collect::<String>();
            let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
            for value in notice.values {
                query = match value {
                    serde_json::Value::String(value) => query.bind(value),
                    serde_json::Value::Number(value) => {
                        query.bind(value.as_i64().unwrap_or_default())
                    }
                    serde_json::Value::Null => query.bind(Option::<String>::None),
                    other => query.bind(other.to_string()),
                };
            }
            query.execute(&mut *connection).await?;
        }
        if let Some(prepared) = prepared_attachment.as_ref() {
            let mut port = PgEmployeeRequestAttachment::new(
                &mut *connection,
                actor.company_id.clone(),
                actor.user_id.as_str().to_owned(),
                plan.scope.branch_id.clone(),
                plan.scope.department_id.clone(),
                TimestampMillis::new(now),
            );
            port.require_current(prepared)
                .await
                .map_err(PgEmployeeRequestAttachment::business)?;
        }
        Ok(())
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let plan = self.plan.as_ref().ok_or_else(unavailable)?;
        let row: Option<(String, i64, String)> = sqlx::query_as(
            "SELECT company_id,version,state FROM employee_requests WHERE id=$1",
        )
        .bind(&plan.id)
        .fetch_optional(&mut *connection)
        .await?;
        let Some((company, version, state)) = row else {
            return Err(request_changed().into());
        };
        if company != actor.company_id.as_str()
            || version != plan.version
            || state != plan.to
        {
            return Err(request_changed().into());
        }
        Ok(())
    }
}

impl<C: Clock + Send + Sync + 'static> RecordsCommandService<C> {
    /// Apply one simple employee-request action on the shared ledger. Actions
    /// outside [`EMPLOYEE_REQUEST_SIMPLE_ACTIONS`] stay on the retained path.
    pub async fn act_employee_request_with_context<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        request_id: String,
        body: ActEmployeeRequestInput,
        key: CommandKey,
    ) -> Result<(CommandJson, serde_json::Value, serde_json::Value), Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !valid_record_id(&request_id)
            || !EMPLOYEE_REQUEST_SIMPLE_ACTIONS.contains(&body.action.as_str())
            || body.expected_version < 1
        {
            return Err(BusinessError::invalid(
                "REQUEST_ACTION_INVALID",
                "Choose an available request action.",
            )
            .into());
        }
        let operation = format!("employee.request.{}", body.action);
        let wire = CommandJson::from_serializable(&body)?;
        let request = WorkflowRequest {
            key: key.as_str().to_owned(),
            operation,
            record_id: request_id.clone(),
            input: wire,
        };
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::request_access(),
                EmployeeRequestSources,
                move |connection, current| {
                    let clock = clock.clone();
                    let request = request.clone();
                    let request_id = request_id.clone();
                    let body = body.clone();
                    Box::pin(async move {
                        let mut authority = RequestAuthority {
                            current,
                            request: &request,
                            clock: clock.as_ref(),
                        };
                        let mut ids = Ids;
                        let mut effects = ActEffects {
                            current,
                            clock: clock.as_ref(),
                            id: &request_id,
                            key: request.key.as_str(),
                            input: &body,
                            plan: None,
                        };
                        let mut ledger = PgCommandLedger::new(
                            company_of(current),
                            connection,
                            &mut authority,
                            clock.as_ref(),
                            &mut ids,
                        );
                        let outcome = ledger.execute(&request, &mut effects).await?;
                        Ok((outcome.result, crate::records::context_value(current), serde_json::json!({})))
                    })
                },
            )
            .await
            .map_err(resolve_outcome)
    }
}

// ---------------------------------------------------------------------------
// Native employee-request service submit
// ---------------------------------------------------------------------------

fn submitted_details_required() -> BusinessError {
    BusinessError::invalid(
        "REQUEST_DETAILS_REQUIRED",
        "Add a title, description or purpose, and location before submitting.",
    )
}

fn category_label(category: &str) -> &str {
    match category {
        "it" => "IT support",
        "engineering" => "Engineering",
        "maintenance" => "Maintenance",
        "facilities" => "Facilities",
        "housekeeping" => "Housekeeping",
        "people" => "People & HR",
        "finance" => "Accounts & Finance",
        "purchasing" => "Purchasing",
        "operations" => "Warehouse & Operations",
        "sales" => "Sales & Customer Support",
        other => other,
    }
}

/// Resolve the retained Support team coverage for a request category and
/// location. Returns the state, team, routing JSON, blocker and lead handlers.
async fn resolve_service_team_route(
    connection: &mut PgConnection,
    company: &str,
    category: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    now: i64,
) -> Result<(String, Option<String>, String, Option<String>, Vec<String>), Error> {
    let statement = erpx_support_server::public::native_support_read_sql::read_statement(
        erpx_support_server::public::native_support_read_sql::RD_SERVICE_TEAM_COVERAGE,
    )
    .ok_or_else(unavailable)?;
    let teams: Vec<(String, i64, String, String)> = sqlx::query_as(
        sqlx::AssertSqlSafe(placeholders(&format!(
            "SELECT id,version,scope_kind,scope_node_id FROM ({}) coverage",
            statement.sql
        ))),
    )
    .bind(company)
    .bind(category)
    .bind(company)
    .bind(branch_id)
    .bind(department_id)
    .fetch_all(&mut *connection)
    .await?;
    for team in teams {
        let leads: Vec<String> = sqlx::query_scalar(
            "SELECT user_id FROM service_team_members \
             WHERE team_id=$1 AND company_id=$2 AND responsibility='lead' \
             ORDER BY user_id",
        )
        .bind(&team.0)
        .bind(company)
        .fetch_all(&mut *connection)
        .await?;
        if leads.is_empty() {
            continue;
        }
        let routing = serde_json::json!({
            "teamId": team.0,
            "teamVersion": team.1,
            "scopeKind": team.2,
            "scopeNodeId": team.3,
            "category": category,
            "at": now,
        })
        .to_string();
        return Ok(("queued".to_owned(), Some(team.0), routing, None, leads));
    }
    Ok((
        "blocked".to_owned(),
        None,
        "{}".to_owned(),
        Some(format!(
            "Configure {} coverage for this location in Administration.",
            category_label(category)
        )),
        vec![],
    ))
}

#[derive(Clone)]
struct SubmitPlan {
    id: String,
    version: i64,
    from: String,
    to: String,
    title: String,
    requester: String,
    created_by: String,
    team_id: Option<String>,
    routing_json: String,
    approval_json: String,
    engagement_id: Option<String>,
    blocked_reason: Option<String>,
    scope: RecordScope,
    recipients: Vec<String>,
}

fn mark_repaired(approval: String, by: Option<&str>) -> String {
    let Some(by) = by else { return approval };
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&approval) else {
        return approval;
    };
    value["repairedBy"] = serde_json::json!(by);
    value.to_string()
}

async fn equipment_department_plan(
    connection: &mut PgConnection,
    company: &str,
    row: &ActRequestRow,
    version: i64,
    repaired_by: Option<&str>,
) -> Result<(String, String, Option<String>, Vec<String>), Error> {
    let items: Vec<serde_json::Value> = serde_json::from_str(&row.items_json)
        .map_err(|_| BusinessError::invalid(
            "REQUEST_INVALID",
            "The request items are invalid.",
        ))?;
    let invalid_item = items.is_empty()
        || items.iter().any(|item| {
            let description = item
                .get("description")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .trim();
            let quantity = item
                .get("quantity")
                .and_then(|value| value.as_str())
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|value| value.is_finite() && *value > 0.0);
            description.is_empty() || quantity.is_none()
        });
    if invalid_item {
        return Err(BusinessError::invalid(
            "RESOURCE_DETAILS_REQUIRED",
            "Add the requested items, positive quantities, and needed date.",
        )
        .into());
    }
    if row.needed_date.as_deref().is_none_or(str::is_empty) {
        return Err(BusinessError::invalid(
            "RESOURCE_DETAILS_REQUIRED",
            "Add the requested items, positive quantities, and needed date.",
        )
        .into());
    }
    if items.iter().any(|item| {
        item.get("estimatedCost")
            .and_then(|value| value.as_str())
            .is_some_and(|value| !value.trim().is_empty())
    }) && row.currency.trim().is_empty()
    {
        return Err(BusinessError::invalid(
            "CURRENCY_REQUIRED",
            "Choose a currency for estimated costs.",
        )
        .into());
    }
    let staff = erpx_people_payroll_server::public::staff_facts::active_staff(
        connection,
        company,
        &row.requester_user_id,
    )
    .await
    .map_err(PgTransactionError::Business)?
    .ok_or_else(|| {
        BusinessError::invalid(
            "STAFF_LINK_REQUIRED",
            "Link the requester to an active People profile before submitting.",
        )
    })?;
    if staff.branch_id.as_deref() != row.branch_id.as_deref()
        || staff.department_id.as_deref() != row.department_id.as_deref()
    {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "REQUESTER_LOCATION_REQUIRED",
            "Use the requester’s active branch and department. Review their People profile.",
        )
        .into());
    }
    let people = erpx_people_payroll_server::public::staff_facts::staff_people(
        connection, company,
    )
    .await
    .map_err(PgTransactionError::Business)?;
    let facts: Vec<erpx_organization_server::public::staff_department_route::DepartmentPersonFact> =
        people
            .into_iter()
            .map(|person| {
                erpx_organization_server::public::staff_department_route::DepartmentPersonFact {
                    user_id: person.user_id,
                    person_id: person.person_id,
                    department_id: person.department_id,
                    position_id: person.position_id,
                    level_number: person.level_number,
                    manager_person_id: person.manager_person_id,
                    engagement_id: person.engagement_id,
                    engagement_version: person.engagement_version,
                }
            })
            .collect();
    let route = erpx_organization_server::public::staff_department_route::staff_department_route(
        connection,
        company,
        &row.requester_user_id,
        &facts,
    )
    .await
    .map_err(PgTransactionError::Business)?;
    let scope = serde_json::json!({
        "company_id": company,
        "branch_id": row.branch_id,
        "department_id": row.department_id,
    });
    if let Some(reason) = route.blocked_reason.clone() {
        let approval = serde_json::json!({
            "pool": [],
            "route": {"scope": scope, "steps": [], "blockedReason": reason},
            "currentStep": 0,
            "decisions": [],
            "version": version,
            "evidenceVersion": row.evidence_version,
        })
        .to_string();
        Ok((
            "blocked".to_owned(),
            mark_repaired(approval, repaired_by),
            Some(reason),
            vec![],
        ))
    } else {
        let steps: Vec<serde_json::Value> = route
            .steps
            .iter()
            .map(|step| {
                serde_json::json!({
                    "userId": step.user_id,
                    "authority": step.authority,
                    "candidateUserIds": step.candidate_user_ids,
                    "stage": step.stage,
                    "snapshot": step.snapshot_json
                        .as_deref()
                        .and_then(|value| serde_json::from_str::<serde_json::Value>(value).ok()),
                })
            })
            .collect();
        let pool = route
            .steps
            .first()
            .map(|step| {
                if step.candidate_user_ids.is_empty() {
                    vec![step.user_id.clone()]
                } else {
                    step.candidate_user_ids.clone()
                }
            })
            .unwrap_or_default();
        let approval = serde_json::json!({
            "pool": pool,
            "route": {"scope": scope, "steps": steps, "blockedReason": null},
            "currentStep": 0,
            "decisions": [],
            "version": version,
            "evidenceVersion": row.evidence_version,
        })
        .to_string();
        Ok((
            "awaiting_approval".to_owned(),
            mark_repaired(approval, repaired_by),
            None,
            pool,
        ))
    }
}

fn independent_spending_team(preparers: &[String], reviewers: &[String], payers: &[String], excluded: &[String]) -> bool {
    preparers.iter().any(|preparer| {
        !excluded.iter().any(|id| id == preparer)
            && reviewers.iter().any(|reviewer| {
                reviewer != preparer
                    && !excluded.iter().any(|id| id == reviewer)
                    && payers.iter().any(|payer| {
                        payer != preparer
                            && payer != reviewer
                            && !excluded.iter().any(|id| id == payer)
                    })
            })
    })
}

async fn purchase_expense_plan(
    connection: &mut PgConnection,
    company: &str,
    row: &ActRequestRow,
    version: i64,
) -> Result<(String, String, Option<String>, Vec<String>, String), Error> {
    let scope_value = serde_json::json!({
        "company_id": company,
        "branch_id": row.branch_id,
        "department_id": row.department_id,
    });
    let blocked = |reason: String| {
        let approval = serde_json::json!({
            "pool": [],
            "route": {"scope": scope_value, "steps": [], "blockedReason": reason},
            "currentStep": 0,
            "decisions": [],
            "version": version,
            "evidenceVersion": row.evidence_version,
        })
        .to_string();
        (approval, reason)
    };
    let items: Vec<serde_json::Value> = serde_json::from_str(&row.items_json)
        .map_err(|_| BusinessError::invalid("REQUEST_INVALID", "The request items are invalid."))?;
    let invalid_item = items.is_empty()
        || items.iter().any(|item| {
            let description = item
                .get("description")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .trim();
            let quantity = item
                .get("quantity")
                .and_then(|value| value.as_str())
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|value| value.is_finite() && *value > 0.0);
            description.is_empty() || quantity.is_none()
        });
    if invalid_item {
        return Err(BusinessError::invalid(
            "RESOURCE_DETAILS_REQUIRED",
            "Add the requested items and positive quantities.",
        )
        .into());
    }
    if items.iter().any(|item| {
        item.get("estimatedCost")
            .and_then(|value| value.as_str())
            .is_some_and(|value| !value.trim().is_empty())
    }) && row.currency.trim().is_empty()
    {
        return Err(BusinessError::invalid(
            "CURRENCY_REQUIRED",
            "Choose a currency for estimated costs.",
        )
        .into());
    }
    let staff = erpx_people_payroll_server::public::staff_facts::active_staff(
        connection,
        company,
        &row.requester_user_id,
    )
    .await
    .map_err(PgTransactionError::Business)?;
    let Some(staff) = staff else {
        let (approval, reason) = blocked(
            "Link the requester to an active People profile before submitting.".to_owned(),
        );
        return Ok(("blocked".to_owned(), approval, Some(reason), vec![], String::new()));
    };
    if staff.branch_id.as_deref() != row.branch_id.as_deref()
        || staff.department_id.as_deref() != row.department_id.as_deref()
    {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "REQUESTER_LOCATION_REQUIRED",
            "Use the requester’s active branch and department. Review their People profile.",
        )
        .into());
    }
    let people = expense_people(connection, company).await?;
    let positions = expense_positions(connection, company).await?;
    let Some(person) = people
        .iter()
        .find(|person| person.user_id == row.requester_user_id)
        .cloned()
    else {
        let (approval, reason) = blocked(
            "Complete the requester’s People profile.".to_owned(),
        );
        return Ok(("blocked".to_owned(), approval, Some(reason), vec![], String::new()));
    };
    if let Some(engagement) = row.engagement_id.as_deref()
        && engagement != person.engagement_id
    {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "ENGAGEMENT_CHANGED",
            "Start a new purchase request for the current engagement.",
        )
        .into());
    }
    let template: Option<(i64, String)> = sqlx::query_as(
        "SELECT version,exceptions_json FROM spending_approval_templates WHERE company_id=$1",
    )
    .bind(company)
    .fetch_optional(&mut *connection)
    .await?;
    let (template_version, exceptions_json) =
        template.unwrap_or((1, "[]".to_owned()));
    let exceptions: Vec<serde_json::Value> =
        serde_json::from_str(&exceptions_json).unwrap_or_default();
    let exception = exceptions
        .into_iter()
        .filter(|exception| {
            exception
                .get("positionId")
                .and_then(|value| value.as_str())
                .is_none_or(|value| value.is_empty() || Some(value) == person.position_id.as_deref())
                && exception
                    .get("requestKind")
                    .and_then(|value| value.as_str())
                    .is_none_or(|value| value.is_empty() || value == "purchase")
        })
        .max_by_key(|exception| {
            exception
                .get("positionId")
                .and_then(|value| value.as_str())
                .is_some_and(|value| !value.is_empty()) as i32
                * 2
                + exception
                    .get("requestKind")
                    .and_then(|value| value.as_str())
                    .is_some_and(|value| !value.is_empty()) as i32
        });
    let issues = reporting_issues(&person, &people, &positions);
    let remaining: Vec<String> = issues
        .into_iter()
        .filter(|issue| {
            !(exception.is_some() && issue == "Assign a reporting manager.")
        })
        .collect();
    if !remaining.is_empty() {
        let (approval, reason) = blocked(remaining.join(" "));
        return Ok(("blocked".to_owned(), approval, Some(reason), vec![], person.engagement_id));
    }
    let facts: Vec<erpx_organization_server::public::staff_department_route::DepartmentPersonFact> =
        people
            .iter()
            .map(|person| {
                erpx_organization_server::public::staff_department_route::DepartmentPersonFact {
                    user_id: person.user_id.clone(),
                    person_id: person.person_id.clone(),
                    department_id: person.department_id.clone(),
                    position_id: person.position_id.clone(),
                    level_number: person.level_number,
                    manager_person_id: person.manager_person_id.clone(),
                    engagement_id: person.engagement_id.clone(),
                    engagement_version: person.engagement_version,
                }
            })
            .collect();
    let department = erpx_organization_server::public::staff_department_route::staff_department_route(
        connection,
        company,
        &row.requester_user_id,
        &facts,
    )
    .await
    .map_err(PgTransactionError::Business)?;
    if let Some(reason) = department.blocked_reason.clone() {
        let (approval, stored) = blocked(reason);
        return Ok(("blocked".to_owned(), approval, Some(stored), vec![], person.engagement_id));
    }
    let branch = row.branch_id.as_deref();
    let department_id = row.department_id.as_deref();
    let members = role_users(connection, company, branch, department_id, None).await?;
    if !members.iter().any(|user| user == &row.requester_user_id) {
        let (approval, reason) = blocked(
            "The requester’s account must cover this branch and department.".to_owned(),
        );
        return Ok(("blocked".to_owned(), approval, Some(reason), vec![], person.engagement_id));
    }
    let mut forbidden = vec![row.requester_user_id.clone(), row.created_by.clone()];
    for step in &department.steps {
        forbidden.push(step.user_id.clone());
    }
    let preparers = role_users(connection, company, branch, department_id, Some("finance_preparer")).await?;
    let reviewers = role_users(connection, company, branch, department_id, Some("finance_approver")).await?;
    let payers = role_users(connection, company, branch, department_id, Some("treasury")).await?;
    let pick = |role_ids: &[String], level_limit: bool| -> Vec<String> {
        people
            .iter()
            .filter(|person| {
                person.user_id != row.requester_user_id
                    && role_ids.iter().any(|id| id == &person.user_id)
                    && !forbidden.iter().any(|id| id == &person.user_id)
                    && reporting_issues(person, &people, &positions).is_empty()
                    && (!level_limit || person.level_number.is_some_and(|level| level <= 4))
            })
            .map(|person| person.user_id.clone())
            .collect()
    };
    let preparers = pick(&preparers, false);
    let reviewers = pick(&reviewers, true);
    let payers = pick(&payers, false);
    if !independent_spending_team(&preparers, &reviewers, &payers, &[]) {
        let (approval, reason) = blocked(
            "Complete independent Accounting preparer, Accounting approver (Level 1–4), and Finance/Treasury payer profiles and scoped access.".to_owned(),
        );
        return Ok(("blocked".to_owned(), approval, Some(reason), vec![], person.engagement_id));
    }
    let spending_snapshot = serde_json::json!({
        "spendingPolicy": 1,
        "templateVersion": template_version,
        "requestKind": "purchase",
        "positionId": person.position_id,
        "requesterLevel": person.level_number,
        "exception": exception.unwrap_or(serde_json::Value::Null),
        "excluded": [row.created_by],
    });
    let mut steps: Vec<serde_json::Value> = Vec::new();
    for step in &department.steps {
        let mut snapshot = spending_snapshot.clone();
        if let Some(saved) = step
            .snapshot_json
            .as_deref()
            .and_then(|value| serde_json::from_str::<serde_json::Value>(value).ok())
            && let (Some(target), Some(source)) = (snapshot.as_object_mut(), saved.as_object())
        {
            for (key, value) in source {
                target.insert(key.clone(), value.clone());
            }
        }
        steps.push(serde_json::json!({
            "userId": step.user_id,
            "authority": step.authority,
            "candidateUserIds": step.candidate_user_ids,
            "stage": step.stage,
            "snapshot": snapshot,
        }));
    }
    steps.push(serde_json::json!({
        "userId": preparers[0],
        "authority": "named",
        "candidateUserIds": preparers,
        "requiredRole": "finance_preparer",
        "stage": "accounts_review",
        "snapshot": spending_snapshot,
    }));
    steps.push(serde_json::json!({
        "userId": reviewers[0],
        "authority": "named",
        "candidateUserIds": reviewers,
        "requiredRole": "finance_approver",
        "stage": "accounts_approval",
        "snapshot": spending_snapshot,
    }));
    let pool: Vec<String> = steps
        .first()
        .and_then(|step| step.get("candidateUserIds"))
        .and_then(|value| value.as_array())
        .map(|ids| ids.iter().filter_map(|id| id.as_str().map(str::to_owned)).collect())
        .unwrap_or_default();
    let approval = serde_json::json!({
        "pool": pool,
        "route": {"scope": scope_value, "steps": steps, "blockedReason": null},
        "currentStep": 0,
        "decisions": [],
        "version": version,
        "evidenceVersion": row.evidence_version,
    })
    .to_string();
    Ok((
        "awaiting_approval".to_owned(),
        approval,
        None,
        pool,
        person.engagement_id,
    ))
}

type PositionRow = (String, Option<String>, Option<String>, bool, bool);

#[derive(Clone)]
struct PositionFact {
    id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    is_ceo: bool,
    active: bool,
}

type ExpensePersonRow = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<i32>,
    Option<String>,
    String,
    i64,
);

#[derive(Clone)]
struct ExpensePerson {
    user_id: String,
    person_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    position_id: Option<String>,
    level_number: Option<i64>,
    manager_person_id: Option<String>,
    engagement_id: String,
    engagement_version: i64,
}

async fn expense_people(
    connection: &mut PgConnection,
    company: &str,
) -> Result<Vec<ExpensePerson>, Error> {
    let rows: Vec<ExpensePersonRow> = sqlx::query_as(
        "SELECT p.user_id,p.id,e.branch_id,e.department_id,e.position_id,\
         l.level_number,e.manager_person_id,e.id,e.version \
         FROM hr_people p \
         JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id \
         LEFT JOIN staff_levels l ON l.id=e.level_id AND l.company_id=e.company_id \
         LEFT JOIN organization_positions pos ON pos.id=e.position_id AND pos.company_id=e.company_id AND pos.active=1 \
         WHERE p.company_id=$1 AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL \
           AND e.status='active' \
           AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') \
           AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) \
         ORDER BY p.legal_name,e.start_date DESC,e.id",
    )
    .bind(company)
    .fetch_all(&mut *connection)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(
                user_id,
                person_id,
                branch_id,
                department_id,
                position_id,
                level_number,
                manager_person_id,
                engagement_id,
                engagement_version,
            )| ExpensePerson {
                user_id,
                person_id,
                branch_id,
                department_id,
                position_id,
                level_number: level_number.map(i64::from),
                manager_person_id,
                engagement_id,
                engagement_version,
            },
        )
        .collect())
}

async fn expense_positions(
    connection: &mut PgConnection,
    company: &str,
) -> Result<Vec<PositionFact>, Error> {
    let rows: Vec<PositionRow> = sqlx::query_as(
        "SELECT id,branch_id,department_id,is_ceo=1,active=1 \
         FROM organization_positions WHERE company_id=$1",
    )
    .bind(company)
    .fetch_all(&mut *connection)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, branch_id, department_id, is_ceo, active)| PositionFact {
            id,
            branch_id,
            department_id,
            is_ceo,
            active,
        })
        .collect())
}

fn reporting_issues(
    person: &ExpensePerson,
    people: &[ExpensePerson],
    positions: &[PositionFact],
) -> Vec<String> {
    let mut issues = Vec::new();
    let position = person
        .position_id
        .as_deref()
        .and_then(|id| positions.iter().find(|position| position.id == id && position.active));
    if person.level_number.is_none() {
        issues.push("Assign one of the six staff levels.".to_owned());
    }
    let Some(position) = position else {
        issues.push("Assign an active position.".to_owned());
        if person.manager_person_id.is_none() {
            issues.push("Assign a reporting manager.".to_owned());
        }
        return issues;
    };
    if position.branch_id.is_some() && position.branch_id != person.branch_id
        || position.department_id.is_some() && position.department_id != person.department_id
    {
        issues.push("Position does not match staff placement.".to_owned());
    }
    if position.is_ceo && person.level_number != Some(1) {
        issues.push("The CEO must have Level 1.".to_owned());
    }
    if person.manager_person_id.is_none() {
        if !position.is_ceo {
            issues.push("Assign a reporting manager.".to_owned());
        }
        return issues;
    }
    let mut seen = std::collections::BTreeSet::new();
    seen.insert(person.person_id.clone());
    let mut current = person;
    while let Some(manager_id) = current.manager_person_id.as_ref() {
        if !seen.insert(manager_id.clone()) {
            issues.push("Correct the circular reporting relationship.".to_owned());
            break;
        }
        let managers: Vec<&ExpensePerson> = people
            .iter()
            .filter(|candidate| &candidate.person_id == manager_id)
            .collect();
        let Some(manager) = managers.first().filter(|_| managers.len() == 1) else {
            issues.push(
                "The reporting manager needs one active engagement in this company.".to_owned(),
            );
            break;
        };
        if manager.level_number.is_none()
            || current.level_number.is_none()
            || manager.level_number >= current.level_number
        {
            issues.push("The reporting manager must have a more senior level.".to_owned());
        }
        current = manager;
    }
    issues
}

async fn role_users(
    connection: &mut PgConnection,
    company: &str,
    branch: Option<&str>,
    department: Option<&str>,
    role: Option<&str>,
) -> Result<Vec<String>, Error> {
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT a.user_id FROM assignments a \
         JOIN hr_people p ON p.user_id=a.user_id AND p.company_id=a.company_id \
         JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id \
         WHERE a.company_id=$1 \
           AND ($2::text IS NULL OR iam_role_allows(a.role,a.company_id,'workflow.'||$2)) \
           AND a.revoked_at IS NULL \
           AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
           AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
           AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint \
           AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint \
           AND (a.scope_kind='holding' OR a.scope_kind='branch' AND a.scope_node_id=$3 \
             OR a.scope_kind='department' AND a.scope_node_id=$4) \
           AND p.status='active' AND p.merged_into_id IS NULL \
           AND e.status='active' \
           AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') \
           AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) \
         GROUP BY a.user_id ORDER BY a.user_id",
    )
    .bind(company)
    .bind(role)
    .bind(branch)
    .bind(department)
    .fetch_all(&mut *connection)
    .await?;
    Ok(rows)
}

struct SubmitEffects<'a, C> {
    clock: &'a C,
    id: &'a str,
    key: &'a str,
    input: &'a ActEmployeeRequestInput,
    plan: Option<SubmitPlan>,
}

impl<C: Clock + Sync> PgOwnerCommandEffects for SubmitEffects<'_, C> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        if !connection.is_in_transaction() {
            return Err(
                erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                    "RECORDS_WRITE_TRANSACTION_REQUIRED",
                )
                .into(),
            );
        }
        Ok(())
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let company = actor.company_id.as_str();
        let row = act_row(connection, self.id, company)
            .await?
            .ok_or_else(request_not_found)?;
        if row.version != self.input.expected_version {
            return Err(request_changed().into());
        }
        let own = row.requester_user_id == actor.user_id.as_str()
            || row.created_by == actor.user_id.as_str();
        if !own || !editable(&row.state) {
            return Err(action_forbidden().into());
        }
        if row.title.trim().chars().count() < 2
            || row.description.trim().chars().count() < 2
            || row.location.trim().is_empty()
        {
            return Err(submitted_details_required().into());
        }
        let now = self.clock.now().get();
        let version = row.version + 1;
        let mut engagement_id = row.engagement_id.clone();
        let (state, team_id, routing_json, blocked_reason, approval_json, recipients) =
            if row.kind == "purchase" {
                let (state, approval, blocked, recipients, purchase_engagement) =
                    purchase_expense_plan(connection, company, &row, version).await?;
                if !purchase_engagement.is_empty() {
                    engagement_id = Some(purchase_engagement);
                }
                (state, None, "{}".to_owned(), blocked, approval, recipients)
            } else if row.kind == "service" {
        let (state, team_id, routing_json, blocked_reason, leads) =
            resolve_service_team_route(
                connection,
                company,
                &row.category,
                row.branch_id.as_deref(),
                row.department_id.as_deref(),
                now,
            )
            .await?;
        (state, team_id, routing_json, blocked_reason, "{}".to_owned(), leads)
            } else {
                let (state, approval, blocked, recipients) =
                    equipment_department_plan(connection, company, &row, version, None).await?;
                (state, None, "{}".to_owned(), blocked, approval, recipients)
            };
        let result = CommandJson::from_serializable(&serde_json::json!({
            "id": row.id,
            "version": version,
            "state": state,
        }))?;
        self.plan = Some(SubmitPlan {
            id: row.id,
            version,
            from: row.state,
            to: state,
            title: row.title,
            requester: row.requester_user_id,
            created_by: row.created_by,
            team_id,
            routing_json,
            approval_json,
            engagement_id,
            blocked_reason,
            scope: RecordScope {
                company_id: company.to_owned(),
                branch_id: row.branch_id,
                department_id: row.department_id,
            },
            recipients,
        });
        Ok(WorkflowOutput {
            version,
            result,
            event_scope: None,
        })
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let plan = self.plan.as_ref().ok_or_else(unavailable)?;
        let now = self.clock.now().get();
        let changed = sqlx::query(
            "UPDATE employee_requests SET state=$1,team_id=$2,assignee_user_id=NULL,\
             routing_json=$3,approval_json=$4,engagement_id=COALESCE($5,engagement_id),\
             blocked_reason=$6,version=$7,updated_at=$8 \
             WHERE id=$9 AND company_id=$10",
        )
        .bind(&plan.to)
        .bind(plan.team_id.as_deref())
        .bind(&plan.routing_json)
        .bind(&plan.approval_json)
        .bind(plan.engagement_id.as_deref())
        .bind(plan.blocked_reason.as_deref())
        .bind(plan.version)
        .bind(now)
        .bind(&plan.id)
        .bind(actor.company_id.as_str())
        .execute(&mut *connection)
        .await?
        .rows_affected();
        if changed != 1 {
            return Err(request_changed().into());
        }
        let attachment = EmployeeRequestAttachmentRequest::new(
            "submit",
            self.input.attachment_set_ids.clone(),
            plan.id.clone(),
            plan.version - 1,
            self.key.to_owned(),
        )?;
        let prepared_attachment = if let Some(request) = attachment {
            let mut port = PgEmployeeRequestAttachment::new(
                &mut *connection,
                actor.company_id.clone(),
                actor.user_id.as_str().to_owned(),
                plan.scope.branch_id.clone(),
                plan.scope.department_id.clone(),
                TimestampMillis::new(now),
            );
            prepare_employee_request_attachment(&mut port, request)
                .await
                .map_err(PgEmployeeRequestAttachment::business)?
        } else {
            None
        };
        let mut evidence = serde_json::json!({
            "routing": serde_json::from_str::<serde_json::Value>(&plan.routing_json).unwrap_or(serde_json::Value::Null),
            "from": plan.from,
            "to": plan.to,
        });
        if prepared_attachment.is_some() {
            let extra = attachment_evidence(&self.input.attachment_set_ids);
            if let (Some(evidence), Some(extra)) = (evidence.as_object_mut(), extra.as_object()) {
                evidence.extend(extra.clone());
            }
        }
        sqlx::query(
            "INSERT INTO employee_request_events(id,company_id,request_id,request_version,\
             action,actor_id,note,evidence_json,created_at) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(actor.company_id.as_str())
        .bind(&plan.id)
        .bind(plan.version)
        .bind("submit")
        .bind(actor.user_id.as_str())
        .bind(self.input.note.trim())
        .bind(evidence.to_string())
        .bind(now)
        .execute(&mut *connection)
        .await?;
        let mut recipients = vec![plan.requester.clone(), plan.created_by.clone()];
        recipients.extend(plan.recipients.iter().cloned());
        recipients.sort();
        recipients.dedup();
        let message = if self.input.action == "assign" {
            format!("{} · Assigned to you", plan.title)
        } else {
            format!("{} · {}", plan.title, plan.to.replace('_', " "))
        };
        for user in recipients {
            if user == actor.user_id.as_str()
                || !service_member(connection, &plan.scope, &user).await?
            {
                continue;
            }
            let notice = erpx_collaboration_server::public::notification_statement::explicit_notification_statement(
                connection,
                &actor.company_id,
                &erpx_collaboration_server::public::notification_statement::NotificationStatementInput {
                    company_id: actor.company_id.as_str().to_owned(),
                    user_id: user.clone(),
                    record_type: "request".into(),
                    record_id: plan.id.clone(),
                    record_version: plan.version,
                    message: message.clone(),
                    now,
                    idempotency_key: format!("{}:submit:{user}", self.key),
                    ..Default::default()
                },
            )
            .await?;
            let mut index = 0usize;
            let sql = notice
                .sql
                .chars()
                .map(|character| {
                    if character == '?' {
                        index += 1;
                        format!("${index}")
                    } else {
                        character.to_string()
                    }
                })
                .collect::<String>();
            let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
            for value in notice.values {
                query = match value {
                    serde_json::Value::String(value) => query.bind(value),
                    serde_json::Value::Number(value) => {
                        query.bind(value.as_i64().unwrap_or_default())
                    }
                    serde_json::Value::Null => query.bind(Option::<String>::None),
                    other => query.bind(other.to_string()),
                };
            }
            query.execute(&mut *connection).await?;
        }
        if let Some(prepared) = prepared_attachment.as_ref() {
            let mut port = PgEmployeeRequestAttachment::new(
                &mut *connection,
                actor.company_id.clone(),
                actor.user_id.as_str().to_owned(),
                plan.scope.branch_id.clone(),
                plan.scope.department_id.clone(),
                TimestampMillis::new(now),
            );
            port.require_current(prepared)
                .await
                .map_err(PgEmployeeRequestAttachment::business)?;
        }
        Ok(())
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let plan = self.plan.as_ref().ok_or_else(unavailable)?;
        let row: Option<(String, i64, String, Option<String>)> = sqlx::query_as(
            "SELECT company_id,version,state,team_id FROM employee_requests WHERE id=$1",
        )
        .bind(&plan.id)
        .fetch_optional(&mut *connection)
        .await?;
        let Some((company, version, state, team)) = row else {
            return Err(request_changed().into());
        };
        if company != actor.company_id.as_str()
            || version != plan.version
            || state != plan.to
            || team != plan.team_id
        {
            return Err(request_changed().into());
        }
        Ok(())
    }
}

impl<C: Clock + Send + Sync + 'static> RecordsCommandService<C> {
    /// Submit one service employee request through the native team-coverage
    /// route. Equipment/purchase submission remains on the retained path.
    pub async fn submit_employee_request_with_context<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        request_id: String,
        body: ActEmployeeRequestInput,
        key: CommandKey,
    ) -> Result<(CommandJson, serde_json::Value, serde_json::Value), Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !valid_record_id(&request_id)
            || body.action != "submit"
            || body.expected_version < 1
        {
            return Err(BusinessError::invalid(
                "REQUEST_ACTION_INVALID",
                "Choose an available request action.",
            )
            .into());
        }
        let wire = CommandJson::from_serializable(&body)?;
        let request = WorkflowRequest {
            key: key.as_str().to_owned(),
            operation: "employee.request.submit".into(),
            record_id: request_id.clone(),
            input: wire,
        };
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::request_access(),
                EmployeeRequestSources,
                move |connection, current| {
                    let clock = clock.clone();
                    let request = request.clone();
                    let request_id = request_id.clone();
                    let body = body.clone();
                    Box::pin(async move {
                        let mut authority = RequestAuthority {
                            current,
                            request: &request,
                            clock: clock.as_ref(),
                        };
                        let mut ids = Ids;
                        let mut effects = SubmitEffects {
                            clock: clock.as_ref(),
                            id: &request_id,
                            key: request.key.as_str(),
                            input: &body,
                            plan: None,
                        };
                        let mut ledger = PgCommandLedger::new(
                            company_of(current),
                            connection,
                            &mut authority,
                            clock.as_ref(),
                            &mut ids,
                        );
                        let outcome = ledger.execute(&request, &mut effects).await?;
                        Ok((outcome.result, crate::records::context_value(current), serde_json::json!({})))
                    })
                },
            )
            .await
            .map_err(resolve_outcome)
    }
}

// ---------------------------------------------------------------------------
// Native employee-request approval decisions (approve/return/reject)
// ---------------------------------------------------------------------------

pub const EMPLOYEE_REQUEST_DECISION_ACTIONS: &[&str] = &["approve", "return", "reject"];

#[derive(Clone)]
struct DecisionPlan {
    id: String,
    version: i64,
    from: String,
    to: String,
    title: String,
    requester: String,
    created_by: String,
    team_id: Option<String>,
    routing_json: String,
    approval_json: String,
    blocked_reason: Option<String>,
    scope: RecordScope,
    recipients: Vec<String>,
    authority: ExpenseAuthoritySnapshot,
}

/// Execute one Workflow-owned statement on the caller's connection. `?` binds
/// are renumbered to PostgreSQL placeholders and values are bound in order;
/// no separate transaction or transport is used.
async fn execute_workflow_statement(
    connection: &mut PgConnection,
    statement: WorkflowWave3Statement,
) -> Result<(), Error> {
    let mut index = 0usize;
    let sql = statement
        .sql
        .chars()
        .map(|character| {
            if character == '?' {
                index += 1;
                format!("${index}")
            } else {
                character.to_string()
            }
        })
        .collect::<String>();
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for value in statement.values {
        query = match value {
            serde_json::Value::String(value) => query.bind(value),
            serde_json::Value::Number(value) => query.bind(value.as_i64().unwrap_or_default()),
            serde_json::Value::Bool(value) => query.bind(value),
            serde_json::Value::Null => query.bind(Option::<String>::None),
            other => query.bind(other.to_string()),
        };
    }
    query.execute(connection).await?;
    Ok(())
}

/// Stage the retained `purchase-approval-authority` guard. The snapshot was
/// read in `prepare`; re-evaluating the same owner expression inside the
/// committing batch fails the `command_assertions_ok_check` constraint when
/// authority changed, rolling the whole decision back.
fn authority_guard(key: &str, authority: &ExpenseAuthoritySnapshot) -> Result<WorkflowWave3Statement, BusinessError> {
    let mut values = vec![
        serde_json::Value::String(key.to_owned()),
        serde_json::Value::String("purchase-approval-authority".into()),
    ];
    values.extend(authority.args.iter().cloned().map(serde_json::Value::String));
    values.push(serde_json::Value::String(authority.snapshot.clone()));
    values.push(serde_json::Value::String(authority.condition.clone()));
    workflow_statement(WF_NATIVE_COMMAND_ASSERTIONS_3, values)
}

/// Plain identity inputs of the department-override staff check. No session,
/// cookie or authority grant is carried: the shared owner port below consumes
/// only the bounded identifiers it actually needs, so the native `act` path and
/// the un-gated override read compute the same answer from the same facts.
#[derive(Clone, Debug)]
pub(crate) struct DepartmentOverrideActor {
    pub(crate) user_id: String,
    pub(crate) assignment_id: String,
}

impl DepartmentOverrideActor {
    pub(crate) fn from_context(current: &AuthorizedWorkContext) -> Self {
        Self {
            user_id: current.user_id().as_str().to_owned(),
            assignment_id: current.selection().assignment().id.as_str().to_owned(),
        }
    }
}

/// The request facts the shared department-override check reads. Kept separate
/// from the write path's locked row so the read path can supply the same facts
/// from its own sqlx row read.
#[derive(Clone, Debug)]
pub(crate) struct DepartmentOverrideRequest {
    pub(crate) requester_user_id: String,
    pub(crate) created_by: String,
    pub(crate) branch_id: Option<String>,
    pub(crate) department_id: Option<String>,
}

/// Shared owner port: the department-override staff check used by both the
/// native `act` decision path and the un-gated override read. The query facts
/// and the authority expression are identical in both callers.
pub(crate) async fn can_override_department_step(
    connection: &mut PgConnection,
    company: &str,
    actor: &DepartmentOverrideActor,
    row: &DepartmentOverrideRequest,
    step: &serde_json::Value,
) -> Result<bool, Error> {
    let assigned = step
        .get("userId")
        .and_then(|value| value.as_str())
        .unwrap_or_default();
    let actor_id = actor.user_id.as_str();
    if assigned.is_empty() || assigned == actor_id {
        return Ok(false);
    }
    let people = erpx_people_payroll_server::public::staff_facts::staff_people(connection, company)
        .await
        .map_err(PgTransactionError::Business)?;
    let Some(assigned_fact) = people.iter().find(|person| person.user_id == assigned) else {
        return Ok(false);
    };
    let Some(reviewer) = people.iter().find(|person| person.user_id == actor_id) else {
        return Ok(false);
    };
    let (Some(assigned_level), Some(reviewer_level)) =
        (assigned_fact.level_number, reviewer.level_number)
    else {
        return Ok(false);
    };
    if reviewer_level >= assigned_level {
        return Ok(false);
    }
    if [Some(row.requester_user_id.as_str()), Some(row.created_by.as_str())]
        .into_iter()
        .flatten()
        .any(|user| {
            people
                .iter()
                .any(|person| person.user_id == user && person.person_id == reviewer.person_id)
        })
    {
        return Ok(false);
    }
    let mut cursor = Some(assigned_fact.person_id.clone());
    let mut seen = std::collections::BTreeSet::new();
    let mut in_chain = false;
    while let Some(person) = cursor {
        if !seen.insert(person.clone()) {
            break;
        }
        if person == reviewer.person_id {
            in_chain = true;
            break;
        }
        cursor = people
            .iter()
            .find(|candidate| candidate.person_id == person)
            .and_then(|candidate| candidate.manager_person_id.clone());
    }
    if !in_chain {
        return Ok(false);
    }
    let appointed: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM authority_seats WHERE company_id=$1 AND person_id=$2 \
         AND kind IN ('ceo','hr') AND effective_at<=$3 LIMIT 1",
    )
    .bind(company)
    .bind(&reviewer.person_id)
    .bind(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_millis() as i64)
            .unwrap_or_default(),
    )
    .fetch_optional(&mut *connection)
    .await?;
    if appointed.is_some() {
        return Ok(true);
    }
    let assignment = actor.assignment_id.as_str();
    let role: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM assignments WHERE id=$1 AND company_id=$2 AND user_id=$3 \
         AND iam_role_allows(role,company_id,'workflow.people_manager') \
         AND revoked_at IS NULL \
         AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
         AND (scope_kind='holding' OR scope_kind='branch' AND scope_node_id=$4 \
           OR scope_kind='department' AND scope_node_id=$5)",
    )
    .bind(assignment)
    .bind(company)
    .bind(actor_id)
    .bind(row.branch_id.as_deref())
    .bind(row.department_id.as_deref())
    .fetch_optional(&mut *connection)
    .await?;
    Ok(role.is_some())
}

struct DecisionEffects<'a, C> {
    current: &'a AuthorizedWorkContext,
    clock: &'a C,
    id: &'a str,
    key: &'a str,
    input: &'a ActEmployeeRequestInput,
    plan: Option<DecisionPlan>,
}

fn approver_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "APPROVER_UNAVAILABLE",
        "Current independent department authority is required.",
    )
}

fn approval_value(approval_json: &str) -> Result<serde_json::Value, BusinessError> {
    serde_json::from_str(approval_json).map_err(|_| {
        BusinessError::new(
            FailureKind::Unavailable,
            "REQUEST_APPROVAL_INVALID",
            "The saved approval plan is unavailable.",
        )
    })
}

impl<C: Clock + Sync> PgOwnerCommandEffects for DecisionEffects<'_, C> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        if !connection.is_in_transaction() {
            return Err(
                erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                    "RECORDS_WRITE_TRANSACTION_REQUIRED",
                )
                .into(),
            );
        }
        Ok(())
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let action = self.input.action.as_str();
        if !EMPLOYEE_REQUEST_DECISION_ACTIONS.contains(&action) {
            return Err(action_forbidden().into());
        }
        let company = actor.company_id.as_str();
        let row = act_row(connection, self.id, company)
            .await?
            .ok_or_else(request_not_found)?;
        if row.version != self.input.expected_version {
            return Err(request_changed().into());
        }
        if row.state != "awaiting_approval" {
            return Err(action_forbidden().into());
        }
        if self.input.note.trim().chars().count() < 2 {
            return Err(reason_required().into());
        }
        // Captured before the command, exactly as the retained TS writer does.
        let authority = expense_authority_snapshot(connection, company).await?;
        let now = self.clock.now().get();
        let mut saved = approval_value(&row.approval_json)?;
        let current_step = saved
            .get("currentStep")
            .and_then(|value| value.as_u64())
            .unwrap_or(0) as usize;
        let steps = saved
            .get("route")
            .and_then(|route| route.get("steps"))
            .and_then(|value| value.as_array())
            .cloned()
            .unwrap_or_default();
        let same = |value: Option<&serde_json::Value>| {
            value.and_then(|value| value.as_str()) == Some(actor.user_id.as_str())
        };
        let pool_has_actor = saved
            .get("pool")
            .and_then(|value| value.as_array())
            .is_some_and(|pool| pool.iter().any(|id| id.as_str() == Some(actor.user_id.as_str())));
        let step_user = steps.get(current_step).and_then(|step| step.get("userId"));
        let step = steps.get(current_step).cloned();
        let overridden = if self.input.override_decision {
            let stage = step
                .as_ref()
                .and_then(|step| step.get("stage"))
                .and_then(|value| value.as_str());
            if stage != Some("department_approval") {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "OVERRIDE_STEP_CHANGED",
                    "The department step changed. Reload before deciding.",
                )
                .into());
            }
            let allowed = match step.as_ref() {
                Some(step) => {
                    let actor = DepartmentOverrideActor::from_context(self.current);
                    let request = DepartmentOverrideRequest {
                        requester_user_id: row.requester_user_id.clone(),
                        created_by: row.created_by.clone(),
                        branch_id: row.branch_id.clone(),
                        department_id: row.department_id.clone(),
                    };
                    can_override_department_step(connection, company, &actor, &request, step)
                        .await?
                }
                None => false,
            };
            if !allowed {
                return Err(approver_unavailable().into());
            }
            true
        } else {
            if !pool_has_actor && !same(step_user) {
                return Err(approver_unavailable().into());
            }
            false
        };
        let strict = steps.iter().any(|step| {
            step.get("snapshot").is_some_and(|snapshot| {
                snapshot.get("spendingPolicy").is_some()
                    || snapshot.get("departmentPolicyVersion").is_some()
            })
        });
        let mut decisions = saved
            .get("decisions")
            .and_then(|value| value.as_array())
            .cloned()
            .unwrap_or_default();
        let original = step_user.and_then(|value| value.as_str());
        let mut decision = serde_json::json!({
            "stage": steps
                .get(current_step)
                .and_then(|step| step.get("stage"))
                .and_then(|value| value.as_str())
                .unwrap_or("department_approval"),
            "userId": actor.user_id.as_str(),
            "note": self.input.note.trim(),
            "at": now,
            "version": row.version,
        });
        if overridden {
            decision["override"] = serde_json::json!(true);
            decision["originalApproverUserId"] = serde_json::json!(original);
            decision["actualApproverUserId"] = serde_json::json!(actor.user_id.as_str());
        }
        decisions.push(decision);
        saved["decisions"] = serde_json::Value::Array(decisions);
        let version = row.version + 1;
        let (state, team_id, routing_json, blocked_reason, recipients) = match action {
            "approve" => {
                let next = if strict {
                    steps.get(current_step + 1).cloned()
                } else {
                    None
                };
                saved["currentStep"] = serde_json::json!(current_step + 1);
                saved["decidedBy"] = serde_json::json!(actor.user_id.as_str());
                saved["reviewedVersion"] = serde_json::json!(row.version);
                saved["evidenceVersion"] = serde_json::json!(row.evidence_version);
                saved["decisionAt"] = serde_json::json!(now);
                if let Some(next) = next {
                    let next_pool = next
                        .get("candidateUserIds")
                        .and_then(|value| value.as_array())
                        .cloned()
                        .filter(|pool| !pool.is_empty())
                        .or_else(|| {
                            next.get("userId")
                                .cloned()
                                .map(|value| vec![value])
                        })
                        .unwrap_or_default();
                    saved["pool"] = serde_json::Value::Array(next_pool.clone());
                    saved["decision"] = serde_json::json!("pending");
                    let recipients = next_pool
                        .iter()
                        .filter_map(|value| value.as_str().map(str::to_owned))
                        .collect();
                    (
                        "awaiting_approval".to_owned(),
                        None,
                        "{}".to_owned(),
                        None,
                        recipients,
                    )
                } else {
                    saved["pool"] = serde_json::json!([]);
                    saved["decision"] = serde_json::json!("approved");
                    let (state, team_id, routing, blocked, leads) =
                        resolve_service_team_route(
                            connection,
                            company,
                            &row.category,
                            row.branch_id.as_deref(),
                            row.department_id.as_deref(),
                            now,
                        )
                        .await?;
                    (state, team_id, routing, blocked, leads)
                }
            }
            "return" | "reject" => {
                saved["decision"] = serde_json::json!(action);
                saved["decidedBy"] = serde_json::json!(actor.user_id.as_str());
                saved["reviewedVersion"] = serde_json::json!(row.version);
                (
                    if action == "return" { "returned" } else { "rejected" }.to_owned(),
                    None,
                    row.routing_json.clone(),
                    None,
                    vec![],
                )
            }
            _ => return Err(action_forbidden().into()),
        };
        let result = CommandJson::from_serializable(&serde_json::json!({
            "id": row.id,
            "version": version,
            "state": state,
        }))?;
        self.plan = Some(DecisionPlan {
            id: row.id,
            version,
            from: row.state,
            to: state,
            title: row.title,
            requester: row.requester_user_id,
            created_by: row.created_by,
            team_id,
            routing_json,
            approval_json: saved.to_string(),
            blocked_reason,
            scope: RecordScope {
                company_id: company.to_owned(),
                branch_id: row.branch_id,
                department_id: row.department_id,
            },
            recipients,
            authority,
        });
        Ok(WorkflowOutput {
            version,
            result,
            event_scope: None,
        })
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let plan = self.plan.as_ref().ok_or_else(unavailable)?;
        let now = self.clock.now().get();
        let changed = sqlx::query(
            "UPDATE employee_requests SET state=$1,team_id=$2,assignee_user_id=NULL,\
             routing_json=$3,approval_json=$4,blocked_reason=$5,version=$6,updated_at=$7 \
             WHERE id=$8 AND company_id=$9",
        )
        .bind(&plan.to)
        .bind(plan.team_id.as_deref())
        .bind(&plan.routing_json)
        .bind(&plan.approval_json)
        .bind(plan.blocked_reason.as_deref())
        .bind(plan.version)
        .bind(now)
        .bind(&plan.id)
        .bind(actor.company_id.as_str())
        .execute(&mut *connection)
        .await?
        .rows_affected();
        if changed != 1 {
            return Err(request_changed().into());
        }
        // Same owner guard the retained TS writer stages under this label:
        // captured in prepare, checked here inside the committing unit.
        execute_workflow_statement(connection, authority_guard(self.key, &plan.authority)?).await?;
        let mut evidence = serde_json::json!({
            "approval": serde_json::from_str::<serde_json::Value>(&plan.approval_json).unwrap_or(serde_json::Value::Null),
            "routing": serde_json::from_str::<serde_json::Value>(&plan.routing_json).unwrap_or(serde_json::Value::Null),
            "from": plan.from,
            "to": plan.to,
        });
        if self.input.action == "approve" {
            let attachments = read_rfq_request_attachments(connection, &plan.id).await?;
            let rows = attachments
                .into_iter()
                .map(|item| {
                    serde_json::json!({
                        "id": item.id,
                        "original_name": item.original_name,
                        "media_type": item.media_type,
                        "bytes": item.bytes,
                        "checksum_sha256": item.checksum_sha256,
                        "purpose": item.purpose,
                        "revision": item.revision,
                    })
                })
                .collect::<Vec<_>>();
            evidence["attachments"] = serde_json::Value::Array(rows);
        }
        sqlx::query(
            "INSERT INTO employee_request_events(id,company_id,request_id,request_version,\
             action,actor_id,note,evidence_json,created_at) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(actor.company_id.as_str())
        .bind(&plan.id)
        .bind(plan.version)
        .bind(&self.input.action)
        .bind(actor.user_id.as_str())
        .bind(self.input.note.trim())
        .bind(evidence.to_string())
        .bind(now)
        .execute(&mut *connection)
        .await?;
        let mut recipients = vec![plan.requester.clone(), plan.created_by.clone()];
        recipients.extend(plan.recipients.iter().cloned());
        recipients.sort();
        recipients.dedup();
        let message = format!("{} · {}", plan.title, plan.to.replace('_', " "));
        for user in recipients {
            if user == actor.user_id.as_str()
                || !service_member(connection, &plan.scope, &user).await?
            {
                continue;
            }
            let notice = erpx_collaboration_server::public::notification_statement::explicit_notification_statement(
                connection,
                &actor.company_id,
                &erpx_collaboration_server::public::notification_statement::NotificationStatementInput {
                    company_id: actor.company_id.as_str().to_owned(),
                    user_id: user.clone(),
                    record_type: "request".into(),
                    record_id: plan.id.clone(),
                    record_version: plan.version,
                    message: message.clone(),
                    now,
                    idempotency_key: format!("{}:decision:{user}", self.key),
                    ..Default::default()
                },
            )
            .await?;
            let mut index = 0usize;
            let sql = notice
                .sql
                .chars()
                .map(|character| {
                    if character == '?' {
                        index += 1;
                        format!("${index}")
                    } else {
                        character.to_string()
                    }
                })
                .collect::<String>();
            let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
            for value in notice.values {
                query = match value {
                    serde_json::Value::String(value) => query.bind(value),
                    serde_json::Value::Number(value) => {
                        query.bind(value.as_i64().unwrap_or_default())
                    }
                    serde_json::Value::Null => query.bind(Option::<String>::None),
                    other => query.bind(other.to_string()),
                };
            }
            query.execute(&mut *connection).await?;
        }
        Ok(())
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let plan = self.plan.as_ref().ok_or_else(unavailable)?;
        let row: Option<(String, i64, String)> = sqlx::query_as(
            "SELECT company_id,version,state FROM employee_requests WHERE id=$1",
        )
        .bind(&plan.id)
        .fetch_optional(&mut *connection)
        .await?;
        let Some((company, version, state)) = row else {
            return Err(request_changed().into());
        };
        if company != actor.company_id.as_str()
            || version != plan.version
            || state != plan.to
        {
            return Err(request_changed().into());
        }
        Ok(())
    }
}

impl<C: Clock + Send + Sync + 'static> RecordsCommandService<C> {
    /// Apply one saved department approval decision on the shared ledger.
    pub async fn decide_employee_request_with_context<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        request_id: String,
        body: ActEmployeeRequestInput,
        key: CommandKey,
    ) -> Result<(CommandJson, serde_json::Value, serde_json::Value), Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !valid_record_id(&request_id)
            || !EMPLOYEE_REQUEST_DECISION_ACTIONS.contains(&body.action.as_str())
            || body.expected_version < 1
        {
            return Err(BusinessError::invalid(
                "REQUEST_ACTION_INVALID",
                "Choose an available request action.",
            )
            .into());
        }
        let wire = CommandJson::from_serializable(&body)?;
        let request = WorkflowRequest {
            key: key.as_str().to_owned(),
            operation: format!("employee.request.{}", body.action),
            record_id: request_id.clone(),
            input: wire,
        };
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::request_access(),
                EmployeeRequestSources,
                move |connection, current| {
                    let clock = clock.clone();
                    let request = request.clone();
                    let request_id = request_id.clone();
                    let body = body.clone();
                    Box::pin(async move {
                        let mut authority = RequestAuthority {
                            current,
                            request: &request,
                            clock: clock.as_ref(),
                        };
                        let mut ids = Ids;
                        let mut effects = DecisionEffects {
                            current,
                            clock: clock.as_ref(),
                            id: &request_id,
                            key: request.key.as_str(),
                            input: &body,
                            plan: None,
                        };
                        let mut ledger = PgCommandLedger::new(
                            company_of(current),
                            connection,
                            &mut authority,
                            clock.as_ref(),
                            &mut ids,
                        );
                        let outcome = ledger.execute(&request, &mut effects).await?;
                        Ok((outcome.result, crate::records::context_value(current), serde_json::json!({})))
                    })
                },
            )
            .await
            .map_err(resolve_outcome)
    }
}

// ---------------------------------------------------------------------------
// Native service-request repair (re-route team coverage)
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct RepairPlan {
    id: String,
    version: i64,
    from: String,
    to: String,
    title: String,
    requester: String,
    created_by: String,
    team_id: Option<String>,
    routing_json: String,
    approval_json: Option<String>,
    blocked_reason: Option<String>,
    scope: RecordScope,
    leads: Vec<String>,
    previous_routing: String,
    previous_approval: String,
}

struct RepairEffects<'a, C> {
    current: &'a AuthorizedWorkContext,
    clock: &'a C,
    id: &'a str,
    key: &'a str,
    input: &'a ActEmployeeRequestInput,
    plan: Option<RepairPlan>,
}

fn team_coverage_required() -> BusinessError {
    BusinessError::invalid(
        "TEAM_COVERAGE_REQUIRED",
        "Choose the currently eligible team covering this category and location.",
    )
}

impl<C: Clock + Sync> PgOwnerCommandEffects for RepairEffects<'_, C> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        if !connection.is_in_transaction() {
            return Err(
                erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                    "RECORDS_WRITE_TRANSACTION_REQUIRED",
                )
                .into(),
            );
        }
        Ok(())
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let company = actor.company_id.as_str();
        let row = act_row(connection, self.id, company)
            .await?
            .ok_or_else(request_not_found)?;
        if row.version != self.input.expected_version {
            return Err(request_changed().into());
        }
        if records_command_terminal(&row.state)
            || editable(&row.state)
            || !self.current.has_permission("company.owner")
        {
            return Err(action_forbidden().into());
        }
        let now = self.clock.now().get();
        let version = row.version + 1;
        let saved = approval_value(&row.approval_json)?;
        let approved = saved.get("decision").and_then(|value| value.as_str()) == Some("approved");
        let mut approval_json = None;
        let (state, team_id, routing_json, blocked_reason, leads) =
            if row.kind != "service" && !approved {
                let (state, approval, blocked, mut recipients) = if row.kind == "purchase" {
                    let (state, approval, blocked, recipients, _purchase_engagement) =
                        purchase_expense_plan(connection, company, &row, version).await?;
                    (state, approval, blocked, recipients)
                } else {
                    let (state, approval, blocked, recipients) =
                        equipment_department_plan(connection, company, &row, version, None).await?;
                    (state, approval, blocked, recipients)
                };
                if state != "awaiting_approval" {
                    let _ = blocked;
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "ROUTING_SETUP_REQUIRED",
                        "Configure an eligible independent department approver.",
                    )
                    .into());
                }
                let mut value = approval_value(&approval)?;
                let pool: Vec<String> = value
                    .get("pool")
                    .and_then(|pool| pool.as_array())
                    .map(|pool| {
                        pool.iter()
                            .filter_map(|id| id.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                if let Some(approver) = self.input.approver_user_id.as_deref()
                    && !approver.is_empty()
                {
                    if !pool.iter().any(|id| id == approver) {
                        return Err(BusinessError::invalid(
                            "REPLACEMENT_INELIGIBLE",
                            "The replacement must have current independent department authority.",
                        )
                        .into());
                    }
                    value["pool"] = serde_json::json!([approver]);
                    recipients = vec![approver.to_owned()];
                }
                value["repairedBy"] = serde_json::json!(actor.user_id.as_str());
                approval_json = Some(value.to_string());
                ("awaiting_approval".to_owned(), None, "{}".to_owned(), None, recipients)
            } else {
                let (state, team_id, routing, blocked, leads) =
                    resolve_service_team_route(
                        connection,
                        company,
                        &row.category,
                        row.branch_id.as_deref(),
                        row.department_id.as_deref(),
                        now,
                    )
                    .await?;
                if let Some(explicit) = self.input.team_id.as_deref()
                    && team_id.as_deref() != Some(explicit)
                {
                    return Err(team_coverage_required().into());
                }
                (state, team_id, routing, blocked, leads)
            };
        let result = CommandJson::from_serializable(&serde_json::json!({
            "id": row.id,
            "version": version,
            "state": state,
        }))?;
        self.plan = Some(RepairPlan {
            id: row.id,
            version,
            from: row.state,
            to: state,
            title: row.title,
            requester: row.requester_user_id,
            created_by: row.created_by,
            team_id,
            routing_json,
            approval_json,
            blocked_reason,
            scope: RecordScope {
                company_id: company.to_owned(),
                branch_id: row.branch_id,
                department_id: row.department_id,
            },
            leads,
            previous_routing: row.routing_json,
            previous_approval: row.approval_json,
        });
        Ok(WorkflowOutput {
            version,
            result,
            event_scope: None,
        })
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let plan = self.plan.as_ref().ok_or_else(unavailable)?;
        let now = self.clock.now().get();
        let changed = sqlx::query(
            "UPDATE employee_requests SET state=$1,team_id=$2,assignee_user_id=NULL,\
             routing_json=$3,approval_json=COALESCE($4,approval_json),             blocked_reason=$5,version=$6,updated_at=$7 \
             WHERE id=$8 AND company_id=$9",
        )
        .bind(&plan.to)
        .bind(plan.team_id.as_deref())
        .bind(&plan.routing_json)
        .bind(plan.approval_json.as_deref())
        .bind(plan.blocked_reason.as_deref())
        .bind(plan.version)
        .bind(now)
        .bind(&plan.id)
        .bind(actor.company_id.as_str())
        .execute(&mut *connection)
        .await?
        .rows_affected();
        if changed != 1 {
            return Err(request_changed().into());
        }
        let evidence = serde_json::json!({
            "previousRouting": serde_json::from_str::<serde_json::Value>(&plan.previous_routing).unwrap_or(serde_json::Value::Null),
            "previousApproval": serde_json::from_str::<serde_json::Value>(&plan.previous_approval).unwrap_or(serde_json::Value::Null),
            "routing": serde_json::from_str::<serde_json::Value>(&plan.routing_json).unwrap_or(serde_json::Value::Null),
            "from": plan.from,
            "to": plan.to,
        });
        sqlx::query(
            "INSERT INTO employee_request_events(id,company_id,request_id,request_version,\
             action,actor_id,note,evidence_json,created_at) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(actor.company_id.as_str())
        .bind(&plan.id)
        .bind(plan.version)
        .bind("repair")
        .bind(actor.user_id.as_str())
        .bind(self.input.note.trim())
        .bind(evidence.to_string())
        .bind(now)
        .execute(&mut *connection)
        .await?;
        let mut recipients = vec![plan.requester.clone(), plan.created_by.clone()];
        recipients.extend(plan.leads.iter().cloned());
        recipients.sort();
        recipients.dedup();
        let message = format!("{} · {}", plan.title, plan.to.replace('_', " "));
        for user in recipients {
            if user == actor.user_id.as_str()
                || !service_member(connection, &plan.scope, &user).await?
            {
                continue;
            }
            let notice = erpx_collaboration_server::public::notification_statement::explicit_notification_statement(
                connection,
                &actor.company_id,
                &erpx_collaboration_server::public::notification_statement::NotificationStatementInput {
                    company_id: actor.company_id.as_str().to_owned(),
                    user_id: user.clone(),
                    record_type: "request".into(),
                    record_id: plan.id.clone(),
                    record_version: plan.version,
                    message: message.clone(),
                    now,
                    idempotency_key: format!("{}:repair:{user}", self.key),
                    ..Default::default()
                },
            )
            .await?;
            let mut index = 0usize;
            let sql = notice
                .sql
                .chars()
                .map(|character| {
                    if character == '?' {
                        index += 1;
                        format!("${index}")
                    } else {
                        character.to_string()
                    }
                })
                .collect::<String>();
            let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
            for value in notice.values {
                query = match value {
                    serde_json::Value::String(value) => query.bind(value),
                    serde_json::Value::Number(value) => {
                        query.bind(value.as_i64().unwrap_or_default())
                    }
                    serde_json::Value::Null => query.bind(Option::<String>::None),
                    other => query.bind(other.to_string()),
                };
            }
            query.execute(&mut *connection).await?;
        }
        Ok(())
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let plan = self.plan.as_ref().ok_or_else(unavailable)?;
        let row: Option<(String, i64, String, Option<String>)> = sqlx::query_as(
            "SELECT company_id,version,state,team_id FROM employee_requests WHERE id=$1",
        )
        .bind(&plan.id)
        .fetch_optional(&mut *connection)
        .await?;
        let Some((company, version, state, team)) = row else {
            return Err(request_changed().into());
        };
        if company != actor.company_id.as_str()
            || version != plan.version
            || state != plan.to
            || team != plan.team_id
        {
            return Err(request_changed().into());
        }
        Ok(())
    }
}

impl<C: Clock + Send + Sync + 'static> RecordsCommandService<C> {
    /// Repair one service request by re-resolving its team coverage.
    pub async fn repair_employee_request_with_context<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        request_id: String,
        body: ActEmployeeRequestInput,
        key: CommandKey,
    ) -> Result<(CommandJson, serde_json::Value, serde_json::Value), Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !valid_record_id(&request_id)
            || body.action != "repair"
            || body.expected_version < 1
        {
            return Err(BusinessError::invalid(
                "REQUEST_ACTION_INVALID",
                "Choose an available request action.",
            )
            .into());
        }
        let wire = CommandJson::from_serializable(&body)?;
        let request = WorkflowRequest {
            key: key.as_str().to_owned(),
            operation: "employee.request.repair".into(),
            record_id: request_id.clone(),
            input: wire,
        };
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::request_access(),
                EmployeeRequestSources,
                move |connection, current| {
                    let clock = clock.clone();
                    let request = request.clone();
                    let request_id = request_id.clone();
                    let body = body.clone();
                    Box::pin(async move {
                        let mut authority = RequestAuthority {
                            current,
                            request: &request,
                            clock: clock.as_ref(),
                        };
                        let mut ids = Ids;
                        let mut effects = RepairEffects {
                            current,
                            clock: clock.as_ref(),
                            id: &request_id,
                            key: request.key.as_str(),
                            input: &body,
                            plan: None,
                        };
                        let mut ledger = PgCommandLedger::new(
                            company_of(current),
                            connection,
                            &mut authority,
                            clock.as_ref(),
                            &mut ids,
                        );
                        let outcome = ledger.execute(&request, &mut effects).await?;
                        Ok((outcome.result, crate::records::context_value(current), serde_json::json!({})))
                    })
                },
            )
            .await
            .map_err(resolve_outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::PersistenceError;

    #[test]
    fn ambiguous_commit_becomes_outcome_unknown() {
        let error = resolve_outcome(PgTransactionError::Persistence(
            PersistenceError::new("TRANSACTION_COMMIT_AMBIGUOUS"),
        ));
        let PgTransactionError::Business(error) = error else {
            panic!("ambiguous commit must resolve to a business outcome");
        };
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "RECORDS_WRITE_OUTCOME_UNKNOWN");
    }

    #[test]
    fn business_and_retryable_persistence_pass_through() {
        let business = BusinessError::invalid("RECORD_INVALID", "Invalid.");
        let PgTransactionError::Business(error) =
            resolve_outcome(PgTransactionError::Business(business.clone()))
        else {
            panic!("business errors must pass through");
        };
        assert_eq!(error, business);
        let retryable = PgTransactionError::Persistence(PersistenceError::serialization_failure(
            "RECORDS_WRITE_SER",
        ));
        let PgTransactionError::Persistence(error) = resolve_outcome(retryable) else {
            panic!("retryable persistence must pass through");
        };
        assert!(error.retryable());
        assert_eq!(error.code, "RECORDS_WRITE_SER");
    }
}
