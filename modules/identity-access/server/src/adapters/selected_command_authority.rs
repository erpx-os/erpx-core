//! Synchronous selected-browser authority; this does not assert queued work.
use crate::{
    adapters::{
        permission_catalog::permission_catalog,
        postgres_effective_authority::current_authority_facts, work_admission::work_module_catalog,
    },
    application::{
        command_metadata::project,
        effective_authority::authorize_effective_work,
        selected_command_authority::{
            ServicePartsAuthorityPurpose, required_permission, same_selected_command,
        },
    },
    domain::{
        command_metadata::CommandIamProjection,
        effective_authority::{AuthorizedWorkContext, WorkAuthorizationRequest},
        work_context::{WorkContextRequest, WorkScopeKind},
    },
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use sqlx::{Connection, PgConnection};
type Error = PgTransactionError<BusinessError>;
type Unit = (String, i32, String, String);

pub(crate) async fn selected_unit(c: &mut PgConnection) -> Result<Unit, Error> {
    if !c.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *c)
            .await?
            != "serializable"
    {
        return Err(PersistenceError::new("SELECTED_COMMAND_SERIALIZABLE_REQUIRED").into());
    }
    Ok(sqlx::query_as("SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text").fetch_one(c).await?)
}
/// An in-flight selected Identity witness; its projection is not a grant.
pub struct CurrentServicePartsCommandAuthority<'a> {
    context: &'a AuthorizedWorkContext,
    unit: Unit,
    projection: CommandIamProjection,
    purpose: ServicePartsAuthorityPurpose,
}
impl CurrentServicePartsCommandAuthority<'_> {
    pub fn iam(&self) -> &CommandIamProjection {
        &self.projection
    }
    pub async fn require_current(
        &self,
        c: &mut PgConnection,
        clock: &impl Clock,
    ) -> Result<(), Error> {
        let projection = inspect(c, self.context, self.purpose, clock).await?;
        if selected_unit(c).await? != self.unit || projection != self.projection {
            return Err(changed());
        }
        Ok(())
    }
}
/// Only a context lent by the real selected Account/Holding coordinator can
/// authorize this synchronous setup. No durable queue claim is created.
pub async fn capture_service_parts_command_authority<'a>(
    c: &mut PgConnection,
    context: &'a AuthorizedWorkContext,
    purpose: ServicePartsAuthorityPurpose,
    clock: &impl Clock,
) -> Result<CurrentServicePartsCommandAuthority<'a>, Error> {
    let unit = selected_unit(c).await?;
    if context.selected_unit.as_ref() != Some(&unit) {
        return Err(changed());
    }
    let projection = inspect(c, context, purpose, clock).await?;
    Ok(CurrentServicePartsCommandAuthority {
        context,
        unit,
        projection,
        purpose,
    })
}
async fn inspect(
    c: &mut PgConnection,
    context: &AuthorizedWorkContext,
    purpose: ServicePartsAuthorityPurpose,
    clock: &impl Clock,
) -> Result<CommandIamProjection, Error> {
    if context.selected_unit.as_ref() != Some(&selected_unit(c).await?) {
        return Err(changed());
    }
    if let Some(error) = company_finance_scope_error(context) {
        return Err(error);
    }
    let permission = required_permission(context, purpose)?;
    let now = clock.now().get();
    context.require_current_time(now)?;
    let request = context.selected_request.as_ref().ok_or_else(changed)?;
    if let Some(error) = selected_target_error(context, request) {
        return Err(error);
    }
    let access = WorkAuthorizationRequest {
        permission: permission.into(),
        module: None,
        destination: "services/field-service".into(),
        api: true,
    };
    let facts = current_authority_facts(c, request, now).await?;
    let mut current = authorize_effective_work(
        request,
        &access,
        facts,
        permission_catalog()?,
        work_module_catalog()?,
        now,
    )?;
    current.expires_at = current.expires_at.min(context.expires_at());
    if !same_selected_command(context, &current)? {
        return Err(changed());
    }
    required_permission(&current, purpose)?;
    Ok(project(
        &current,
        Some(current.selection().assignment().version),
    )?)
}
/// Company Finance scope retained from the original service-parts
/// authority: a Holding-scope assignment in a Company-only workspace.
/// A Branch or Department workspace, or a non-Holding assignment scope, is
/// a scope failure, not a later change of the selected authority.
fn company_finance_scope_error(context: &AuthorizedWorkContext) -> Option<Error> {
    let selection = context.selection();
    let workspace = selection.workspace();
    if workspace.branch_id.is_some()
        || workspace.department_id.is_some()
        || !matches!(selection.assignment().scope_kind, WorkScopeKind::Holding)
    {
        return Some(
            BusinessError::new(
                FailureKind::Forbidden,
                "COMPANY_FINANCE_REQUIRED",
                "Use the original Company Finance assignment.",
            )
            .into(),
        );
    }
    None
}
fn selected_target_error(
    context: &AuthorizedWorkContext,
    request: &WorkContextRequest,
) -> Option<Error> {
    let workspace = context.selection().workspace();
    if request.holding_id == *context.holding_id()
        && request.user_id == *context.user_id()
        && request.session_id == *context.session_id()
        && request.company_id == workspace.company_id
        && request.branch_slug == workspace.branch_slug
        && request.department_slug == workspace.department_slug
    {
        None
    } else {
        Some(changed())
    }
}
fn changed() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "QUEUED_AUTHORITY_CHANGED",
        "The original selected Work authority changed.",
    )
    .into()
}

/// Synchronous selected Stock authority for Service master discovery and writes.
/// This is an in-flight witness, not a delegated or queued permission.
pub struct CurrentServiceStockAuthority<'a> {
    context: &'a AuthorizedWorkContext,
    unit: Unit,
    projection: CommandIamProjection,
}
impl CurrentServiceStockAuthority<'_> {
    pub fn iam(&self) -> &CommandIamProjection {
        &self.projection
    }
    pub async fn require_current(
        &self,
        c: &mut PgConnection,
        clock: &impl Clock,
    ) -> Result<(), Error> {
        let projection = inspect_stock(c, self.context, clock).await?;
        if selected_unit(c).await? != self.unit || projection != self.projection {
            return Err(changed());
        }
        Ok(())
    }
}
pub async fn capture_service_stock_authority<'a>(
    c: &mut PgConnection,
    context: &'a AuthorizedWorkContext,
    clock: &impl Clock,
) -> Result<CurrentServiceStockAuthority<'a>, Error> {
    let unit = selected_unit(c).await?;
    if context.selected_unit.as_ref() != Some(&unit) {
        return Err(changed());
    }
    let projection = inspect_stock(c, context, clock).await?;
    Ok(CurrentServiceStockAuthority {
        context,
        unit,
        projection,
    })
}
async fn inspect_stock(
    c: &mut PgConnection,
    context: &AuthorizedWorkContext,
    clock: &impl Clock,
) -> Result<CommandIamProjection, Error> {
    if context.selected_unit.as_ref() != Some(&selected_unit(c).await?) {
        return Err(changed());
    }
    if context.selection().workspace().department_id.is_some() {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "INVENTORY_SCOPE_REQUIRED",
            "Use a current Company or Branch Stock assignment.",
        )
        .into());
    }
    context.require_permission("inventory.read")?;
    context.require_permission("inventory.prepare")?;
    let now = clock.now().get();
    context.require_current_time(now)?;
    let request = context.selected_request.as_ref().ok_or_else(changed)?;
    if let Some(error) = selected_target_error(context, request) {
        return Err(error);
    }
    let access = WorkAuthorizationRequest {
        permission: "inventory.prepare".into(),
        module: None,
        destination: "services/field-service".into(),
        api: true,
    };
    let facts = current_authority_facts(c, request, now).await?;
    let mut current = authorize_effective_work(
        request,
        &access,
        facts,
        permission_catalog()?,
        work_module_catalog()?,
        now,
    )?;
    current.expires_at = current.expires_at.min(context.expires_at());
    if !same_selected_command(context, &current)? {
        return Err(changed());
    }
    current.require_permission("inventory.read")?;
    current.require_permission("inventory.prepare")?;
    Ok(project(
        &current,
        Some(current.selection().assignment().version),
    )?)
}

/// Revalidate an opaque selected actor in its original SERIALIZABLE unit.
/// This is used for security evidence after source-level denial; it grants no
/// source read/write permission and accepts no caller-created Actor projection.
pub async fn require_selected_actor_current(
    c: &mut PgConnection,
    context: &AuthorizedWorkContext,
    now: i64,
) -> Result<(), Error> {
    if context.selected_unit.as_ref() != Some(&selected_unit(c).await?) {
        return Err(changed());
    }
    context.require_current_time(now)?;
    let request = context.selected_request.as_ref().ok_or_else(changed)?;
    if let Some(error) = selected_target_error(context, request) {
        return Err(error);
    }
    let facts = current_authority_facts(c, request, now).await?;
    let mut current = authorize_effective_work(
        request,
        &context.admitted_access,
        facts,
        permission_catalog()?,
        work_module_catalog()?,
        now,
    )?;
    current.expires_at = current.expires_at.min(context.expires_at());
    if !super::authorized_work::same_authority(context, &current) || {
        let a = context.selection().workspace();
        let b = current.selection().workspace();
        (
            &a.company_id,
            &a.branch_id,
            &a.department_id,
            &a.branch_slug,
            &a.department_slug,
        ) != (
            &b.company_id,
            &b.branch_id,
            &b.department_id,
            &b.branch_slug,
            &b.department_slug,
        )
    } {
        return Err(changed());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        effective_authority::CommandIamMetadata,
        permission_catalog::PermissionEdition,
        work_context::{CurrentWorkSelection, WorkAssignmentFact, WorkspaceLineageFact},
    };
    use erpx_platform_shared_server::public::{
        AssignmentId, CompanyId, HoldingId, RecordId, UserId,
    };
    use std::collections::BTreeSet;

    const NOW: i64 = 1_800_000_000_000;

    fn context(
        branch_id: Option<&str>,
        department_id: Option<&str>,
        scope_kind: WorkScopeKind,
    ) -> AuthorizedWorkContext {
        let user = UserId::new("user-1").unwrap();
        AuthorizedWorkContext {
            prepared_holding_token: None,
            admitted_access: WorkAuthorizationRequest {
                permission: "finance.write".into(),
                module: None,
                destination: "services/field-service".into(),
                api: true,
            },
            selected_unit: None,
            selected_request: None,
            #[cfg(feature = "directory-ldaps")]
            directory_administration: None,
            holding_id: HoldingId::new("holding-1").unwrap(),
            user_id: user.clone(),
            session_id: RecordId::new("session-1").unwrap(),
            selection: CurrentWorkSelection {
                workspace: WorkspaceLineageFact {
                    company_id: CompanyId::new("company-1").unwrap(),
                    branch_id: branch_id.map(|value| RecordId::new(value).unwrap()),
                    department_id: department_id.map(|value| RecordId::new(value).unwrap()),
                    branch_slug: None,
                    department_slug: None,
                },
                assignment: WorkAssignmentFact {
                    id: AssignmentId::new("assignment-1").unwrap(),
                    user_id: user.clone(),
                    company_id: CompanyId::new("company-1").unwrap(),
                    role: "finance".into(),
                    modules: vec!["finance".into()],
                    scope_kind,
                    scope_node_id: None,
                    version: 2,
                    valid_from: 0,
                    valid_until: NOW + 3_600_000,
                    revoked: false,
                },
                revision: 5,
                role_revision: 2,
                expires_at: NOW + 60_000,
            },
            beta: false,
            edition: PermissionEdition::Community,
            permissions: BTreeSet::from(["finance.read".to_owned(), "finance.write".to_owned()]),
            grantable_permissions: vec![],
            modules: vec!["finance".to_owned()],
            person_user_ids: BTreeSet::from([user]),
            person_id: Some(RecordId::new("person-1").unwrap()),
            principal_id: "principal-1".into(),
            identity_version: 3,
            hr_appointment_version: Some(2),
            emergency_until: None,
            expires_at: NOW + 60_000,
            command_iam: CommandIamMetadata {
                person_user_ids: vec![],
                emergency_until: None,
                role_revision: 2,
                identity_version: 3,
                permissions: vec!["finance.read".into(), "finance.write".into()],
                hr_appointment_version: Some(2),
                grantable_permissions: vec![],
                principal_id: "principal-1".into(),
                person_id: Some(RecordId::new("person-1").unwrap()),
                fresh_until: None,
            },
        }
    }

    fn assert_company_finance_required(context: &AuthorizedWorkContext) {
        let error = company_finance_scope_error(context)
            .expect("non-Company Finance scope must be rejected before permission checks");
        let PgTransactionError::Business(error) = error else {
            panic!("scope failure must be a business error");
        };
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "COMPANY_FINANCE_REQUIRED");
        assert_eq!(
            error.message,
            "Use the original Company Finance assignment."
        );
    }

    #[test]
    fn company_finance_scope_rejects_branch_workspace() {
        // Retained TS: scope.kind!=='holding' || branchId || departmentId
        // throws 403 COMPANY_FINANCE_REQUIRED before finance permissions.
        assert_company_finance_required(&context(Some("branch-1"), None, WorkScopeKind::Holding));
    }

    #[test]
    fn company_finance_scope_rejects_department_workspace() {
        assert_company_finance_required(&context(
            None,
            Some("department-1"),
            WorkScopeKind::Holding,
        ));
    }

    #[test]
    fn company_finance_scope_rejects_non_holding_assignment_scope() {
        for scope_kind in [WorkScopeKind::Branch, WorkScopeKind::Department] {
            assert_company_finance_required(&context(None, None, scope_kind));
        }
    }

    #[test]
    fn company_finance_scope_accepts_holding_company_workspace() {
        assert!(
            company_finance_scope_error(&context(None, None, WorkScopeKind::Holding)).is_none()
        );
    }

    fn target_request() -> WorkContextRequest {
        WorkContextRequest {
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_slug: None,
            department_slug: None,
            session_id: RecordId::new("session-1").unwrap(),
            user_id: UserId::new("user-1").unwrap(),
            session_expires_at: NOW + 3_600_000,
            expected: None,
            mutation: true,
        }
    }

    fn assert_target_changed(context: &AuthorizedWorkContext, request: &WorkContextRequest) {
        let error = selected_target_error(context, request)
            .expect("mismatched command target must be rejected before owner execution");
        let PgTransactionError::Business(error) = error else {
            panic!("target failure must be a business error");
        };
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "QUEUED_AUTHORITY_CHANGED");
    }

    #[test]
    fn selected_target_accepts_matching_company_and_branch() {
        let company = context(None, None, WorkScopeKind::Holding);
        assert!(selected_target_error(&company, &target_request()).is_none());
        let mut branched = context(Some("branch-1"), None, WorkScopeKind::Holding);
        branched.selection.workspace.branch_slug = Some("north".into());
        let mut request = target_request();
        request.branch_slug = Some("north".into());
        assert!(selected_target_error(&branched, &request).is_none());
    }

    #[test]
    fn selected_target_rejects_other_company() {
        let selected = context(None, None, WorkScopeKind::Holding);
        let mut request = target_request();
        request.company_id = CompanyId::new("company-2").unwrap();
        assert_target_changed(&selected, &request);
    }

    #[test]
    fn selected_target_rejects_other_branch_or_department() {
        let selected = context(None, None, WorkScopeKind::Holding);
        let mut request = target_request();
        request.branch_slug = Some("north".into());
        assert_target_changed(&selected, &request);
        let mut branched = context(Some("branch-1"), None, WorkScopeKind::Holding);
        branched.selection.workspace.branch_slug = Some("north".into());
        assert_target_changed(&branched, &target_request());
        let mut drifted = target_request();
        drifted.branch_slug = Some("south".into());
        assert_target_changed(&branched, &drifted);
        let mut north_request = target_request();
        north_request.branch_slug = Some("north".into());
        assert!(selected_target_error(&branched, &north_request).is_none());
        let mut department = target_request();
        department.department_slug = Some("operations".into());
        assert_target_changed(&selected, &department);
    }

    #[test]
    fn selected_target_rejects_other_holding_user_or_session() {
        let selected = context(None, None, WorkScopeKind::Holding);
        let mut holding = target_request();
        holding.holding_id = HoldingId::new("holding-2").unwrap();
        assert_target_changed(&selected, &holding);
        let mut user = target_request();
        user.user_id = UserId::new("user-2").unwrap();
        assert_target_changed(&selected, &user);
        let mut session = target_request();
        session.session_id = RecordId::new("session-2").unwrap();
        assert_target_changed(&selected, &session);
    }

    #[test]
    fn changed_authority_keeps_queued_code_distinct_from_company_scope() {
        let PgTransactionError::Business(error) = changed() else {
            panic!("changed authority must be a business error");
        };
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "QUEUED_AUTHORITY_CHANGED");
        assert_eq!(
            error.message,
            "The original selected Work authority changed."
        );
    }
}
