//! Work purchase and Operations release gates for the Records Staff Task reader.

use crate::messaging_attachment_history::scheduled_pilot_module_released;
use erpx_collaboration_server::public::work_task_social_classifier::work_task_requires_paid_social;
use erpx_commercial_server::public::{
    capability_decision::PgCapabilityDecisionReader,
    purchases::{CommercialCatalogue, PackageEnforcementMode, bind_purchase_read_sources},
};
use erpx_identity_access_server::public::{
    effective_authority::AuthorizedWorkContext,
    selected_command_authority::require_selected_actor_current,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId, TimestampMillis};
use sqlx::PgConnection;
use std::io::Write;

type Error = PgTransactionError<BusinessError>;
const ACTIONS: &str = "work.actions";
const ROUTINES: &str = "work.advanced-routines";
const SOCIAL: &str = "work.social";

/// The separate Social owner governs both the point and the selected-row read.
pub(crate) fn work_task_social_gate_applies(
    apps_mode: PackageEnforcementMode,
    project_mode: PackageEnforcementMode,
) -> bool {
    apps_mode != PackageEnforcementMode::Disabled
        || project_mode == PackageEnforcementMode::Enforced
}

/// The caller applies the separate Social point gate first when it is enabled.
pub(crate) async fn work_task_purchase_access(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    catalogue: &CommercialCatalogue,
    mode: PackageEnforcementMode,
    scheduled_release: bool,
    task_id: &RecordId,
    now: TimestampMillis,
) -> Result<(), Error> {
    if mode == PackageEnforcementMode::Disabled {
        return Ok(());
    }
    let company = &current.selection().workspace().company_id;
    let source: Option<(Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT project_id,template_id FROM staff_tasks WHERE id=$1 AND company_id=$2",
    )
    .bind(task_id.as_str())
    .bind(company.as_str())
    .fetch_optional(&mut *connection)
    .await?;
    let Some((project_id, template_id)) = source else {
        return Ok(());
    };
    if project_id.as_deref().is_some_and(|id| !id.is_empty()) {
        return Ok(());
    }

    require_work_task_actor(connection, current, scheduled_release, now).await?;
    let mut capabilities = vec![ACTIONS];
    if template_id.as_deref().is_some_and(|id| !id.is_empty()) {
        capabilities.push(ROUTINES);
    }
    if work_task_requires_paid_social(connection, company, task_id).await? {
        capabilities.push(SOCIAL);
    }
    if !purchase_history(connection, current, catalogue, &capabilities, mode, now).await? {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PACKAGE_REQUIRED",
            "This ordinary Work task requires its purchased capability or retained history.",
        )
        .into());
    }
    Ok(())
}

/// Row-time Work restrictions. The caller separately constrains the same
/// selected Task row with the Project, Social and participant predicates.
pub(crate) struct WorkTaskReadScope<'a> {
    current: &'a AuthorizedWorkContext,
    catalogue: &'a CommercialCatalogue,
    mode: PackageEnforcementMode,
    scheduled_release: bool,
}

impl WorkTaskReadScope<'_> {
    pub(crate) async fn allows_task(
        &self,
        connection: &mut PgConnection,
        task_id: &RecordId,
        project_id: Option<&str>,
        template_id: Option<&str>,
    ) -> Result<bool, Error> {
        if self.mode != PackageEnforcementMode::Enforced {
            return Ok(true);
        }
        let now: i64 =
            sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint")
                .fetch_one(&mut *connection)
                .await?;
        let now = TimestampMillis::new(now);
        if !work_task_actor_current(connection, self.current, self.scheduled_release, now).await? {
            return Ok(false);
        }
        if project_id.is_some() {
            return Ok(true);
        }
        let company = &self.current.selection().workspace().company_id;
        let mut capabilities = vec![ACTIONS];
        if template_id.is_some() {
            capabilities.push(ROUTINES);
        }
        if work_task_requires_paid_social(connection, company, task_id).await? {
            capabilities.push(SOCIAL);
        }
        purchase_history(
            connection,
            self.current,
            self.catalogue,
            &capabilities,
            self.mode,
            now,
        )
        .await
    }
}

/// Prepare after forming the separate Social row scope. Any Apps-enabled
/// request requires a current Operations actor, even for Project-only tasks.
pub(crate) async fn work_task_read_scope<'a>(
    connection: &mut PgConnection,
    current: &'a AuthorizedWorkContext,
    catalogue: &'a CommercialCatalogue,
    mode: PackageEnforcementMode,
    scheduled_release: bool,
    now: TimestampMillis,
) -> Result<WorkTaskReadScope<'a>, Error> {
    if mode != PackageEnforcementMode::Disabled {
        require_work_task_actor(connection, current, scheduled_release, now).await?;
        purchase_history(
            connection,
            current,
            catalogue,
            &[ACTIONS, ROUTINES, SOCIAL],
            mode,
            now,
        )
        .await?;
    }
    Ok(WorkTaskReadScope {
        current,
        catalogue,
        mode,
        scheduled_release,
    })
}

async fn require_work_task_actor(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    scheduled_release: bool,
    now: TimestampMillis,
) -> Result<(), Error> {
    if work_task_actor_current(connection, current, scheduled_release, now).await? {
        return Ok(());
    }
    Err(BusinessError::new(
        FailureKind::Forbidden,
        "WORK_TASK_AUTHORITY_CHANGED",
        "Choose the current original task account and Company role.",
    )
    .into())
}

async fn work_task_actor_current(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    scheduled_release: bool,
    now: TimestampMillis,
) -> Result<bool, Error> {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    let active_in_scope: bool = sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT 1 FROM assignments g
            WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=$4
              AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
              AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
              AND (g.scope_kind='holding'
                OR g.scope_kind='branch' AND g.scope_node_id=$5
                OR g.scope_kind='department' AND g.scope_node_id=$6)
        )",
    )
    .bind(assignment.id.as_str())
    .bind(current.user_id().as_str())
    .bind(&assignment.role)
    .bind(workspace.company_id.as_str())
    .bind(workspace.branch_id.as_ref().map(RecordId::as_str))
    .bind(workspace.department_id.as_ref().map(RecordId::as_str))
    .fetch_one(&mut *connection)
    .await?;
    if !active_in_scope {
        return Ok(false);
    }
    match require_selected_actor_current(connection, current, now.get()).await {
        Ok(()) => {}
        Err(PgTransactionError::Business(error))
            if matches!(
                error.kind,
                FailureKind::Unauthenticated | FailureKind::Forbidden | FailureKind::Conflict
            ) =>
        {
            return Ok(false);
        }
        Err(error) => return Err(error),
    }
    if !scheduled_release {
        return Ok(true);
    }
    scheduled_pilot_module_released(connection, &workspace.company_id, "operations", now).await
}

async fn purchase_history(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    catalogue: &CommercialCatalogue,
    capabilities: &[&str],
    mode: PackageEnforcementMode,
    now: TimestampMillis,
) -> Result<bool, Error> {
    bind_purchase_read_sources(connection).await?;
    let company = &current.selection().workspace().company_id;
    let keys: Vec<String> = capabilities
        .iter()
        .map(|value| (*value).to_owned())
        .collect();
    let access = PgCapabilityDecisionReader::new(company.clone(), connection, catalogue)
        .accesses(&keys, mode, now)
        .await?;
    if mode == PackageEnforcementMode::Shadow {
        let mut output = std::io::stdout().lock();
        for capability in capabilities {
            let purchase = &access[*capability];
            for (purpose, code) in [
                ("new-work", purchase.codes.new_work),
                ("settle-existing", purchase.codes.settle_existing),
                ("history", purchase.codes.history),
            ] {
                let event = serde_json::json!({
                    "event": "commercial.purchase.shadow",
                    "phase": "read",
                    "companyId": company.as_str(),
                    "capability": capability,
                    "purpose": purpose,
                    "code": code.as_code(),
                    "purchaseRevision": purchase.revision,
                });
                if serde_json::to_writer(&mut output, &event).is_ok() {
                    let _ = output.write_all(b"\n");
                }
            }
        }
    }
    Ok(capabilities
        .iter()
        .all(|capability| access[*capability].history))
}
