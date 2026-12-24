use crate::domain::effective_authority::{AuthorizedWorkContext, authority_error};
use crate::domain::permission_catalog::PermissionCatalog;
use crate::domain::work_context::{WorkspaceLineageFact, assignment_applies};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, HoldingId, RecordId, UserId,
};
use serde::Serialize;
use std::collections::BTreeSet;

const MAX_TEXT: usize = 200;

fn step_invalid() -> BusinessError {
    BusinessError::invalid(
        "WORKFLOW_STEP_INVALID",
        "Review the workflow step and try again.",
    )
}

fn company_mismatch() -> BusinessError {
    authority_error(
        "WORKFLOW_STEP_COMPANY_MISMATCH",
        "This workflow step belongs to another Company.",
    )
}

fn scope_forbidden() -> BusinessError {
    authority_error(
        "WORKFLOW_STEP_SCOPE_FORBIDDEN",
        "This workflow step is outside your selected scope.",
    )
}

fn module_unavailable() -> BusinessError {
    authority_error(
        "MODULE_UNAVAILABLE",
        "This module is unavailable for the current role.",
    )
}

fn permission_denied() -> BusinessError {
    authority_error(
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

fn field_permission_denied() -> BusinessError {
    authority_error(
        "WORKFLOW_FIELD_PERMISSION_REQUIRED",
        "Your selected role does not grant this field.",
    )
}

fn grant_expired() -> BusinessError {
    authority_error(
        "WORKFLOW_GRANT_EXPIRED",
        "Your offline workflow grant expired. Reconnect and review current access.",
    )
}

fn authority_changed() -> BusinessError {
    authority_error(
        "WORKFLOW_AUTHORITY_CHANGED",
        "Your workflow access changed. Reconnect and review current access.",
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkflowFieldAction {
    Read,
    Write,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowFieldAccess {
    pub field_id: String,
    pub permission: String,
    pub action: WorkflowFieldAction,
    pub sensitive: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowStepAccess {
    pub company_id: CompanyId,
    pub branch_id: Option<RecordId>,
    pub department_id: Option<RecordId>,
    pub module: String,
    pub permissions: Vec<String>,
    pub fields: Vec<WorkflowFieldAccess>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SensitiveReadAudit {
    pub field_id: String,
    pub permission: String,
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub module: String,
    pub assignment_id: String,
    pub role_revision: i64,
    pub identity_version: i64,
    pub at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowStepDecision {
    pub company_id: CompanyId,
    pub branch_id: Option<RecordId>,
    pub module: String,
    pub sensitive_reads: Vec<SensitiveReadAudit>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowOfflineGrant {
    pub holding_id: HoldingId,
    pub company_id: CompanyId,
    pub branch_id: Option<RecordId>,
    pub department_id: Option<RecordId>,
    pub user_id: UserId,
    pub session_id: RecordId,
    pub assignment_id: AssignmentId,
    pub assignment_version: i64,
    pub role: String,
    pub role_revision: i64,
    pub identity_version: i64,
    pub selection_revision: i64,
    pub hr_appointment_version: Option<i64>,
    pub emergency_until: Option<i64>,
    pub expires_at: i64,
}

impl WorkflowOfflineGrant {
    pub fn issue(ctx: &AuthorizedWorkContext) -> Self {
        let selection = ctx.selection();
        let workspace = selection.workspace();
        Self {
            holding_id: ctx.holding_id().clone(),
            company_id: workspace.company_id.clone(),
            branch_id: workspace.branch_id.clone(),
            department_id: workspace.department_id.clone(),
            user_id: ctx.user_id().clone(),
            session_id: ctx.session_id().clone(),
            assignment_id: selection.assignment().id.clone(),
            assignment_version: selection.assignment().version,
            role: selection.assignment().role.clone(),
            role_revision: selection.role_revision(),
            identity_version: ctx.identity_version(),
            selection_revision: selection.revision(),
            hr_appointment_version: ctx.hr_appointment_version(),
            emergency_until: ctx.emergency_until(),
            expires_at: selection.expires_at(),
        }
    }

    pub fn require_fresh(
        &self,
        ctx: &AuthorizedWorkContext,
        now: i64,
    ) -> Result<(), BusinessError> {
        if self.assignment_version < 1
            || self.role.is_empty()
            || self.role_revision < 1
            || self.identity_version < 0
            || self.selection_revision < 0
            || self.hr_appointment_version.is_some_and(|v| v < 1)
        {
            return Err(authority_changed());
        }
        if self.expires_at <= now
            || ctx.expires_at() <= now
            || ctx.selection().expires_at() <= now
            || self.emergency_until.is_some_and(|until| until <= now)
        {
            return Err(grant_expired());
        }
        let selection = ctx.selection();
        let workspace = selection.workspace();
        let assignment = selection.assignment();
        if assignment.revoked
            || now < assignment.valid_from
            || assignment.valid_until <= now
            || self.holding_id != *ctx.holding_id()
            || self.user_id != *ctx.user_id()
            || self.session_id != *ctx.session_id()
            || self.company_id != workspace.company_id
            || self.branch_id != workspace.branch_id
            || self.department_id != workspace.department_id
            || self.assignment_id != assignment.id
            || self.assignment_version != assignment.version
            || assignment.user_id != *ctx.user_id()
            || assignment.company_id != workspace.company_id
            || self.role != assignment.role
            || self.role_revision != selection.role_revision()
            || self.selection_revision != selection.revision()
            || self.identity_version != ctx.identity_version()
            || self.emergency_until != ctx.emergency_until()
            || self.hr_appointment_version != ctx.hr_appointment_version()
            || !assignment_applies(assignment, workspace)
        {
            return Err(authority_changed());
        }
        Ok(())
    }
}

fn valid_text(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= MAX_TEXT && !value.chars().any(char::is_control)
}

fn scope_kind(ctx: &AuthorizedWorkContext) -> &'static str {
    let workspace = ctx.selection().workspace();
    if workspace.department_id.is_some() {
        "department"
    } else if workspace.branch_id.is_some() {
        "branch"
    } else {
        "holding"
    }
}

fn catalog_allows(
    catalog: &PermissionCatalog,
    ctx: &AuthorizedWorkContext,
    permission: &str,
) -> bool {
    ctx.permissions.contains(permission)
        && catalog.allows_current_permissions_in_edition(
            permission,
            scope_kind(ctx),
            !ctx.principal_id().is_empty(),
            &ctx.permissions,
            ctx.edition(),
        )
}

fn validate_step_shape(step: &WorkflowStepAccess) -> Result<(), BusinessError> {
    if !valid_text(&step.module) || step.permissions.iter().any(|value| !valid_text(value)) {
        return Err(step_invalid());
    }
    let mut field_ids = BTreeSet::new();
    for field in &step.fields {
        if !valid_text(&field.field_id)
            || !valid_text(&field.permission)
            || !field_ids.insert(&field.field_id)
        {
            return Err(step_invalid());
        }
    }
    Ok(())
}

pub fn require_workflow_step(
    ctx: &AuthorizedWorkContext,
    catalog: &PermissionCatalog,
    step: &WorkflowStepAccess,
    now: i64,
) -> Result<WorkflowStepDecision, BusinessError> {
    ctx.require_current_time(now)?;
    validate_step_shape(step)?;
    let selection = ctx.selection();
    let workspace = selection.workspace();
    if step.company_id != workspace.company_id {
        return Err(company_mismatch());
    }
    if step.branch_id.is_some() || step.department_id.is_some() {
        let pinned = WorkspaceLineageFact {
            company_id: step.company_id.clone(),
            branch_id: step.branch_id.clone(),
            department_id: step.department_id.clone(),
            branch_slug: None,
            department_slug: None,
        };
        if !assignment_applies(selection.assignment(), &pinned) {
            return Err(scope_forbidden());
        }
    }
    if !ctx.modules().iter().any(|value| value == &step.module) {
        return Err(module_unavailable());
    }
    for permission in &step.permissions {
        if !catalog_allows(catalog, ctx, permission) {
            return Err(permission_denied());
        }
    }
    for field in &step.fields {
        if !catalog_allows(catalog, ctx, &field.permission) {
            return Err(field_permission_denied());
        }
    }
    let mut sensitive_reads = Vec::new();
    for field in &step.fields {
        if field.sensitive && field.action == WorkflowFieldAction::Read {
            sensitive_reads.push(SensitiveReadAudit {
                field_id: field.field_id.clone(),
                permission: field.permission.clone(),
                user_id: ctx.user_id().as_str().to_owned(),
                company_id: workspace.company_id.as_str().to_owned(),
                branch_id: step
                    .branch_id
                    .as_ref()
                    .map(|value| value.as_str().to_owned())
                    .or_else(|| {
                        workspace
                            .branch_id
                            .as_ref()
                            .map(|value| value.as_str().to_owned())
                    }),
                module: step.module.clone(),
                assignment_id: selection.assignment().id.as_str().to_owned(),
                role_revision: selection.role_revision(),
                identity_version: ctx.identity_version(),
                at: now,
            });
        }
    }
    Ok(WorkflowStepDecision {
        company_id: step.company_id.clone(),
        branch_id: step.branch_id.clone(),
        module: step.module.clone(),
        sensitive_reads,
    })
}

pub fn require_workflow_step_offline(
    ctx: &AuthorizedWorkContext,
    catalog: &PermissionCatalog,
    grant: &WorkflowOfflineGrant,
    step: &WorkflowStepAccess,
    now: i64,
) -> Result<WorkflowStepDecision, BusinessError> {
    grant.require_fresh(ctx, now)?;
    require_workflow_step(ctx, catalog, step, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::effective_authority::{
        CommandIamMetadata, WorkAuthorizationRequest, WorkPermissionRequirement,
    };
    use crate::domain::permission_catalog::{
        PermissionAvailability, PermissionEdition, PermissionMetadata, PermissionNamespace,
    };
    use crate::domain::work_context::{CurrentWorkSelection, WorkAssignmentFact, WorkScopeKind};

    const NOW: i64 = 1_800_000_000_000;

    fn meta(id: &str) -> PermissionMetadata {
        PermissionMetadata {
            id: id.to_owned(),
            label: id.to_owned(),
            module: "inventory".to_owned(),
            roles: vec!["counter".to_owned()],
            conditions: Vec::new(),
            risk: "normal".to_owned(),
            availability: PermissionAvailability::Live,
            namespace: PermissionNamespace::Customer,
            permitted_scopes: None,
            identity_based: false,
            edition: PermissionEdition::Community,
        }
    }

    fn catalog() -> PermissionCatalog {
        let mut preview = meta("preview.read");
        preview.availability = PermissionAvailability::Preview;
        let mut enterprise = meta("enterprise.read");
        enterprise.edition = PermissionEdition::Enterprise;
        PermissionCatalog::new(vec![
            meta("inventory.read"),
            meta("people.salary.read"),
            preview,
            enterprise,
        ])
        .unwrap()
    }

    fn ctx() -> AuthorizedWorkContext {
        let user = UserId::new("user-1").unwrap();
        AuthorizedWorkContext {
            prepared_holding_token: None,
            admitted_access: WorkAuthorizationRequest {
                permission: WorkPermissionRequirement::Exact("inventory.read".to_owned()),
                module: Some("inventory".to_owned()),
                destination: "/inventory".into(),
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
                    branch_id: None,
                    department_id: None,
                    branch_slug: None,
                    department_slug: None,
                },
                assignment: WorkAssignmentFact {
                    id: AssignmentId::new("assignment-1").unwrap(),
                    user_id: user.clone(),
                    company_id: CompanyId::new("company-1").unwrap(),
                    role: "counter".to_owned(),
                    modules: vec!["inventory".to_owned()],
                    scope_kind: WorkScopeKind::Holding,
                    scope_node_id: None,
                    version: 2,
                    valid_from: NOW - 1_000,
                    valid_until: NOW + 3_600_000,
                    revoked: false,
                },
                revision: 5,
                role_revision: 2,
                expires_at: NOW + 60_000,
            },
            beta: false,
            edition: PermissionEdition::Community,
            permissions: BTreeSet::from([
                "inventory.read".to_owned(),
                "people.salary.read".to_owned(),
                "preview.read".to_owned(),
                "enterprise.read".to_owned(),
            ]),
            grantable_permissions: vec![],
            modules: vec!["inventory".to_owned()],
            person_user_ids: BTreeSet::from([user]),
            person_id: None,
            principal_id: "principal-1".to_owned(),
            identity_version: 3,
            hr_appointment_version: Some(2),
            emergency_until: None,
            expires_at: NOW + 60_000,
            command_iam: CommandIamMetadata {
                person_user_ids: vec![],
                emergency_until: None,
                role_revision: 2,
                identity_version: 3,
                permissions: vec!["inventory.read".to_owned()],
                hr_appointment_version: Some(2),
                grantable_permissions: vec![],
                principal_id: "principal-1".to_owned(),
                person_id: None,
                fresh_until: None,
            },
        }
    }

    fn branch_ctx() -> AuthorizedWorkContext {
        let mut value = ctx();
        value.selection.assignment.scope_kind = WorkScopeKind::Branch;
        value.selection.assignment.scope_node_id = Some(RecordId::new("branch-1").unwrap());
        value.selection.workspace.branch_id = Some(RecordId::new("branch-1").unwrap());
        value
    }

    fn step() -> WorkflowStepAccess {
        WorkflowStepAccess {
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: None,
            department_id: None,
            module: "inventory".to_owned(),
            permissions: vec!["inventory.read".to_owned()],
            fields: vec![],
        }
    }

    fn field(
        field_id: &str,
        permission: &str,
        action: WorkflowFieldAction,
        sensitive: bool,
    ) -> WorkflowFieldAccess {
        WorkflowFieldAccess {
            field_id: field_id.to_owned(),
            permission: permission.to_owned(),
            action,
            sensitive,
        }
    }

    fn denied(error: BusinessError, code: &str) {
        assert_eq!(error.code, code);
    }

    #[test]
    fn holding_step_passes_without_sensitive_fields() {
        let decision = require_workflow_step(&ctx(), &catalog(), &step(), NOW).unwrap();
        assert_eq!(decision.module, "inventory");
        assert!(decision.sensitive_reads.is_empty());
        let mut plain = step();
        plain.fields = vec![field(
            "quantity",
            "inventory.read",
            WorkflowFieldAction::Read,
            false,
        )];
        let decision = require_workflow_step(&ctx(), &catalog(), &plain, NOW).unwrap();
        assert!(decision.sensitive_reads.is_empty());
    }

    #[test]
    fn foreign_company_and_unavailable_module_denied() {
        let mut foreign = step();
        foreign.company_id = CompanyId::new("company-2").unwrap();
        denied(
            require_workflow_step(&ctx(), &catalog(), &foreign, NOW).unwrap_err(),
            "WORKFLOW_STEP_COMPANY_MISMATCH",
        );
        let mut module = step();
        module.module = "payroll".to_owned();
        denied(
            require_workflow_step(&ctx(), &catalog(), &module, NOW).unwrap_err(),
            "MODULE_UNAVAILABLE",
        );
    }

    #[test]
    fn pinned_branch_requires_applicable_assignment() {
        let mut own = step();
        own.branch_id = Some(RecordId::new("branch-1").unwrap());
        assert!(require_workflow_step(&branch_ctx(), &catalog(), &own, NOW).is_ok());
        let mut other = step();
        other.branch_id = Some(RecordId::new("branch-2").unwrap());
        denied(
            require_workflow_step(&branch_ctx(), &catalog(), &other, NOW).unwrap_err(),
            "WORKFLOW_STEP_SCOPE_FORBIDDEN",
        );
        assert!(require_workflow_step(&ctx(), &catalog(), &other, NOW).is_ok());
    }

    #[test]
    fn step_permission_requires_current_catalog_grant() {
        let mut missing = ctx();
        missing.permissions.remove("inventory.read");
        denied(
            require_workflow_step(&missing, &catalog(), &step(), NOW).unwrap_err(),
            "PERMISSION_REQUIRED",
        );
        let mut preview = step();
        preview.permissions = vec!["preview.read".to_owned()];
        denied(
            require_workflow_step(&ctx(), &catalog(), &preview, NOW).unwrap_err(),
            "PERMISSION_REQUIRED",
        );
        let mut enterprise = step();
        enterprise.permissions = vec!["enterprise.read".to_owned()];
        denied(
            require_workflow_step(&ctx(), &catalog(), &enterprise, NOW).unwrap_err(),
            "PERMISSION_REQUIRED",
        );
        let mut enterprise_ctx = ctx();
        enterprise_ctx.edition = PermissionEdition::Enterprise;
        assert!(require_workflow_step(&enterprise_ctx, &catalog(), &enterprise, NOW).is_ok());
    }

    #[test]
    fn identity_based_permission_requires_selected_grant() {
        let mut identity = meta("unrelated.identity.read");
        identity.identity_based = true;
        identity.roles = vec!["holding_owner".to_owned()];
        let catalog = PermissionCatalog::new(vec![meta("inventory.read"), identity]).unwrap();
        let mut identity_step = step();
        identity_step.permissions = vec!["unrelated.identity.read".to_owned()];
        denied(
            require_workflow_step(&ctx(), &catalog, &identity_step, NOW).unwrap_err(),
            "PERMISSION_REQUIRED",
        );
        let mut granted = ctx();
        granted.permissions.insert("unrelated.identity.read".to_owned());
        assert!(require_workflow_step(&granted, &catalog, &identity_step, NOW).is_ok());
        let mut field_step = step();
        field_step.fields = vec![field(
            "identity_note",
            "unrelated.identity.read",
            WorkflowFieldAction::Read,
            true,
        )];
        denied(
            require_workflow_step(&ctx(), &catalog, &field_step, NOW).unwrap_err(),
            "WORKFLOW_FIELD_PERMISSION_REQUIRED",
        );
        let decision = require_workflow_step(&granted, &catalog, &field_step, NOW).unwrap();
        assert_eq!(decision.sensitive_reads.len(), 1);
    }

    #[test]
    fn field_permission_and_sensitive_read_audit() {
        let mut denied_step = step();
        denied_step.fields = vec![field(
            "salary_amount",
            "people.salary.read",
            WorkflowFieldAction::Read,
            true,
        )];
        let mut no_grant = ctx();
        no_grant.permissions.remove("people.salary.read");
        denied(
            require_workflow_step(&no_grant, &catalog(), &denied_step, NOW).unwrap_err(),
            "WORKFLOW_FIELD_PERMISSION_REQUIRED",
        );
        let mut mixed = step();
        mixed.fields = vec![
            field(
                "salary_amount",
                "people.salary.read",
                WorkflowFieldAction::Read,
                true,
            ),
            field(
                "salary_amount_next",
                "people.salary.read",
                WorkflowFieldAction::Write,
                true,
            ),
            field(
                "quantity",
                "inventory.read",
                WorkflowFieldAction::Read,
                false,
            ),
        ];
        let decision = require_workflow_step(&ctx(), &catalog(), &mixed, NOW).unwrap();
        assert_eq!(decision.sensitive_reads.len(), 1);
        let audit = &decision.sensitive_reads[0];
        assert_eq!(audit.field_id, "salary_amount");
        assert_eq!(audit.permission, "people.salary.read");
        assert_eq!(audit.user_id, "user-1");
        assert_eq!(audit.company_id, "company-1");
        assert_eq!(audit.module, "inventory");
        assert_eq!(audit.at, NOW);
        let json = serde_json::to_string(&decision.sensitive_reads).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let object = value[0].as_object().unwrap();
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            vec![
                "assignmentId",
                "at",
                "branchId",
                "companyId",
                "fieldId",
                "identityVersion",
                "module",
                "permission",
                "roleRevision",
                "userId",
            ]
        );
        assert!(object.get("value").is_none());
        assert!(!json.contains("raw-secret-value"));
    }

    #[test]
    fn offline_grant_expiry_denied() {
        let current = ctx();
        let grant = WorkflowOfflineGrant::issue(&current);
        assert!(require_workflow_step_offline(&current, &catalog(), &grant, &step(), NOW).is_ok());
        assert!(
            require_workflow_step_offline(&current, &catalog(), &grant, &step(), NOW + 59_999,)
                .is_ok()
        );
        let mut expired = grant.clone();
        expired.expires_at = NOW;
        denied(
            require_workflow_step_offline(&current, &catalog(), &expired, &step(), NOW)
                .unwrap_err(),
            "WORKFLOW_GRANT_EXPIRED",
        );
        denied(
            require_workflow_step_offline(&current, &catalog(), &grant, &step(), NOW + 60_000)
                .unwrap_err(),
            "WORKFLOW_GRANT_EXPIRED",
        );
        denied(
            require_workflow_step(&current, &catalog(), &step(), NOW + 60_000).unwrap_err(),
            "WORK_AUTHORITY_EXPIRED",
        );
    }

    #[test]
    fn offline_grant_revoked_or_changed_claims_denied() {
        let grant = WorkflowOfflineGrant::issue(&ctx());
        let mut revoked = ctx();
        revoked.selection.assignment.revoked = true;
        denied(
            require_workflow_step_offline(&revoked, &catalog(), &grant, &step(), NOW).unwrap_err(),
            "WORKFLOW_AUTHORITY_CHANGED",
        );
        let mut drifted = ctx();
        drifted.selection.role_revision += 1;
        denied(
            require_workflow_step_offline(&drifted, &catalog(), &grant, &step(), NOW).unwrap_err(),
            "WORKFLOW_AUTHORITY_CHANGED",
        );
        let mut drifted = ctx();
        drifted.identity_version += 1;
        denied(
            require_workflow_step_offline(&drifted, &catalog(), &grant, &step(), NOW).unwrap_err(),
            "WORKFLOW_AUTHORITY_CHANGED",
        );
        let mut broken = grant.clone();
        broken.assignment_version = 0;
        denied(
            require_workflow_step_offline(&ctx(), &catalog(), &broken, &step(), NOW).unwrap_err(),
            "WORKFLOW_AUTHORITY_CHANGED",
        );
        let mut other_company = grant.clone();
        other_company.company_id = CompanyId::new("company-2").unwrap();
        denied(
            require_workflow_step_offline(&ctx(), &catalog(), &other_company, &step(), NOW)
                .unwrap_err(),
            "WORKFLOW_AUTHORITY_CHANGED",
        );
        let mut out_of_window = ctx();
        out_of_window.selection.assignment.valid_until = NOW + 1_000;
        let grant = WorkflowOfflineGrant::issue(&out_of_window);
        denied(
            require_workflow_step_offline(&out_of_window, &catalog(), &grant, &step(), NOW + 1_000)
                .unwrap_err(),
            "WORKFLOW_AUTHORITY_CHANGED",
        );
    }

    #[test]
    fn offline_grant_role_actor_company_and_scope_drift_denied() {
        let grant = WorkflowOfflineGrant::issue(&ctx());
        let mut role = ctx();
        role.selection.assignment.role = "holding_owner".to_owned();
        denied(
            require_workflow_step_offline(&role, &catalog(), &grant, &step(), NOW).unwrap_err(),
            "WORKFLOW_AUTHORITY_CHANGED",
        );
        let mut actor = ctx();
        actor.selection.assignment.user_id = UserId::new("user-2").unwrap();
        denied(
            require_workflow_step_offline(&actor, &catalog(), &grant, &step(), NOW).unwrap_err(),
            "WORKFLOW_AUTHORITY_CHANGED",
        );
        let mut company = ctx();
        company.selection.assignment.company_id = CompanyId::new("company-2").unwrap();
        denied(
            require_workflow_step_offline(&company, &catalog(), &grant, &step(), NOW).unwrap_err(),
            "WORKFLOW_AUTHORITY_CHANGED",
        );
        let branch_grant = WorkflowOfflineGrant::issue(&branch_ctx());
        let mut scope = branch_ctx();
        scope.selection.assignment.scope_node_id = Some(RecordId::new("branch-2").unwrap());
        denied(
            require_workflow_step_offline(&scope, &catalog(), &branch_grant, &step(), NOW)
                .unwrap_err(),
            "WORKFLOW_AUTHORITY_CHANGED",
        );
        let mut blank_role = grant.clone();
        blank_role.role = String::new();
        denied(
            require_workflow_step_offline(&ctx(), &catalog(), &blank_role, &step(), NOW)
                .unwrap_err(),
            "WORKFLOW_AUTHORITY_CHANGED",
        );
    }

    #[test]
    fn offline_grant_hr_gain_emergency_deadline_and_rollback_denied() {
        let mut no_hr = ctx();
        no_hr.hr_appointment_version = None;
        let grant = WorkflowOfflineGrant::issue(&no_hr);
        denied(
            require_workflow_step_offline(&ctx(), &catalog(), &grant, &step(), NOW).unwrap_err(),
            "WORKFLOW_AUTHORITY_CHANGED",
        );
        let mut emergency = ctx();
        emergency.emergency_until = Some(NOW + 1_000);
        let grant = WorkflowOfflineGrant::issue(&emergency);
        assert!(
            require_workflow_step_offline(&emergency, &catalog(), &grant, &step(), NOW + 999,)
                .is_ok()
        );
        denied(
            require_workflow_step_offline(&emergency, &catalog(), &grant, &step(), NOW + 1_000)
                .unwrap_err(),
            "WORKFLOW_GRANT_EXPIRED",
        );
        let grant = WorkflowOfflineGrant::issue(&ctx());
        denied(
            require_workflow_step_offline(&ctx(), &catalog(), &grant, &step(), NOW - 2_000)
                .unwrap_err(),
            "WORKFLOW_AUTHORITY_CHANGED",
        );
    }

    #[test]
    fn offline_grant_policy_narrowing_denied() {
        let grant = WorkflowOfflineGrant::issue(&ctx());
        let mut narrowed = ctx();
        narrowed.permissions.remove("inventory.read");
        denied(
            require_workflow_step_offline(&narrowed, &catalog(), &grant, &step(), NOW)
                .unwrap_err(),
            "PERMISSION_REQUIRED",
        );
        let mut field_step = step();
        field_step.fields = vec![field(
            "salary_amount",
            "people.salary.read",
            WorkflowFieldAction::Read,
            true,
        )];
        let mut narrowed = ctx();
        narrowed.permissions.remove("people.salary.read");
        denied(
            require_workflow_step_offline(&narrowed, &catalog(), &grant, &field_step, NOW)
                .unwrap_err(),
            "WORKFLOW_FIELD_PERMISSION_REQUIRED",
        );
    }

    #[test]
    fn invalid_step_shape_denied() {
        let mut empty_module = step();
        empty_module.module = String::new();
        denied(
            require_workflow_step(&ctx(), &catalog(), &empty_module, NOW).unwrap_err(),
            "WORKFLOW_STEP_INVALID",
        );
        let mut duplicate = step();
        duplicate.fields = vec![
            field(
                "quantity",
                "inventory.read",
                WorkflowFieldAction::Read,
                false,
            ),
            field(
                "quantity",
                "inventory.read",
                WorkflowFieldAction::Write,
                false,
            ),
        ];
        denied(
            require_workflow_step(&ctx(), &catalog(), &duplicate, NOW).unwrap_err(),
            "WORKFLOW_STEP_INVALID",
        );
    }
}
