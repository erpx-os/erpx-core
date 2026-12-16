//! Project purchase admission and row visibility for the Records Staff Task reader.

use erpx_commercial_server::public::{
    capability_decision::{PgCapabilityDecisionReader, PurchasedAccess},
    purchases::{CommercialCatalogue, PackageEnforcementMode, bind_purchase_read_sources},
};
use erpx_identity_access_server::public::{
    effective_authority::AuthorizedWorkContext,
    selected_command_authority::require_selected_actor_current,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, TimestampMillis,
};
use sqlx::PgConnection;
use std::io::Write;

type Error = PgTransactionError<BusinessError>;
const TASKS: &str = "projects.tasks";

/// The caller applies this to the actual project reference from the Task row.
pub(crate) struct ProjectTaskReadScope<'a> {
    company: CompanyId,
    catalogue: &'a CommercialCatalogue,
    mode: PackageEnforcementMode,
}

impl ProjectTaskReadScope<'_> {
    pub(crate) async fn allows_task_project(
        &self,
        connection: &mut PgConnection,
        project_id: Option<&str>,
    ) -> Result<bool, Error> {
        let Some(project_id) = project_id else {
            return Ok(true);
        };
        if self.mode != PackageEnforcementMode::Enforced {
            return Ok(true);
        }
        if !project_exists(connection, &self.company, project_id).await? {
            return Ok(false);
        }
        let now: i64 =
            sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint")
                .fetch_one(&mut *connection)
                .await?;
        let access =
            PgCapabilityDecisionReader::new(self.company.clone(), connection, self.catalogue)
                .access(TASKS, self.mode, TimestampMillis::new(now))
                .await?;
        Ok(access.history)
    }
}

/// Project point admission runs before the separate Work point and list gates.
pub(crate) async fn project_task_purchase_access(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    catalogue: &CommercialCatalogue,
    mode: PackageEnforcementMode,
    task_id: &str,
    now: TimestampMillis,
) -> Result<(), Error> {
    if mode == PackageEnforcementMode::Disabled {
        return Ok(());
    }
    let company = &current.selection().workspace().company_id;
    let project_id = sqlx::query_scalar::<_, Option<String>>(
        "SELECT project_id FROM staff_tasks WHERE id=$1 AND company_id=$2",
    )
    .bind(task_id)
    .bind(company.as_str())
    .fetch_optional(&mut *connection)
    .await?
    .flatten();
    let Some(project_id) = project_id.filter(|id| !id.is_empty()) else {
        return Ok(());
    };
    if !project_purchase_controls(connection, current, catalogue, mode, now).await? {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PACKAGE_REQUIRED",
            "This Project work requires its purchased capability or retained history.",
        )
        .into());
    }
    if !project_exists(connection, company, &project_id).await? {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "PROJECT_NOT_FOUND",
            "Project not found in the current workspace.",
        )
        .into());
    }
    // The legacy point reader separately observes this capability after the
    // owner witness. Its result only supplies presentation, not admission.
    let access = PgCapabilityDecisionReader::new(company.clone(), connection, catalogue)
        .access(TASKS, mode, now)
        .await?;
    observe_shadow(company, TASKS, mode, &access);
    Ok(())
}

/// Independently revalidate the selected Project authority, even if the
/// point reader encountered a task without a project.
pub(crate) async fn project_task_read_scope<'a>(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    catalogue: &'a CommercialCatalogue,
    mode: PackageEnforcementMode,
    now: TimestampMillis,
) -> Result<ProjectTaskReadScope<'a>, Error> {
    let company = current.selection().workspace().company_id.clone();
    if mode != PackageEnforcementMode::Disabled {
        project_purchase_controls(connection, current, catalogue, mode, now).await?;
    }
    Ok(ProjectTaskReadScope {
        company,
        catalogue,
        mode,
    })
}

/// The actual Project source is Company-scoped. This task use case passes
/// member=false and does not restrict the Project to the selected Branch.
async fn project_exists(
    connection: &mut PgConnection,
    company: &CompanyId,
    project_id: &str,
) -> Result<bool, Error> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM staff_projects WHERE id=$1 AND company_id=$2)",
    )
    .bind(project_id)
    .bind(company.as_str())
    .fetch_one(connection)
    .await?)
}

async fn project_purchase_controls(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    catalogue: &CommercialCatalogue,
    mode: PackageEnforcementMode,
    now: TimestampMillis,
) -> Result<bool, Error> {
    if !current.has_permission("records.read") {
        return Err(project_authority_changed().into());
    }
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    let company = &workspace.company_id;
    let covers_workspace: bool = sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT 1 FROM assignments g
            WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=$4
              AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
              AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
              AND iam_role_allows(g.role,g.company_id,'records.read')
              AND (g.scope_kind='holding'
                OR g.scope_kind='branch' AND g.scope_node_id=$5
                OR g.scope_kind='department' AND g.scope_node_id=$6)
        )",
    )
    .bind(assignment.id.as_str())
    .bind(current.user_id().as_str())
    .bind(&assignment.role)
    .bind(company.as_str())
    .bind(workspace.branch_id.as_ref().map(RecordId::as_str))
    .bind(workspace.department_id.as_ref().map(RecordId::as_str))
    .fetch_one(&mut *connection)
    .await?;
    if !covers_workspace {
        return Err(project_authority_changed().into());
    }
    require_selected_actor_current(connection, current, now.get()).await?;

    bind_purchase_read_sources(connection).await?;
    let capabilities = [
        "projects.wbs",
        TASKS,
        "projects.time",
        "projects.handover",
        "projects.costs",
    ];
    let access = PgCapabilityDecisionReader::new(company.clone(), connection, catalogue)
        .accesses(&capabilities.map(str::to_owned), mode, now)
        .await?;
    for capability in capabilities {
        observe_shadow(company, capability, mode, &access[capability]);
    }
    Ok(access[TASKS].history)
}

fn project_authority_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PROJECT_ACCESS_CHANGED",
        "Choose a current Project assignment.",
    )
}

fn observe_shadow(
    company: &CompanyId,
    capability: &str,
    mode: PackageEnforcementMode,
    access: &PurchasedAccess,
) {
    if mode != PackageEnforcementMode::Shadow {
        return;
    }
    let mut output = std::io::stdout().lock();
    for (purpose, code) in [
        ("new-work", access.codes.new_work),
        ("settle-existing", access.codes.settle_existing),
        ("history", access.codes.history),
    ] {
        let event = serde_json::json!({
            "event": "commercial.purchase.shadow",
            "phase": "read",
            "companyId": company.as_str(),
            "capability": capability,
            "purpose": purpose,
            "code": code.as_code(),
            "purchaseRevision": access.revision,
        });
        if serde_json::to_writer(&mut output, &event).is_ok() {
            let _ = output.write_all(b"\n");
        }
    }
}
