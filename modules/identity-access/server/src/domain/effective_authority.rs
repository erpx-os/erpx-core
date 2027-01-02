use crate::domain::permission_catalog::PermissionEdition;
use crate::domain::work_context::CurrentWorkSelection;
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, HoldingId, RecordId, UserId,
};
use std::collections::BTreeSet;

/// Route policy evaluated against current, catalogue-filtered permissions.
/// This value declares a requirement; it is never an authorization witness.
#[derive(Clone, Debug)]
pub enum WorkPermissionRequirement {
    Exact(String),
    AnyOf(Vec<String>),
    /// Requires a current selected assignment. A resource dispatcher using
    /// this variant must authorize the selected resource in its owner unit.
    SelectedAssignment,
}
impl WorkPermissionRequirement {
    pub fn is_satisfied_by(&self, permissions: &BTreeSet<String>) -> bool {
        match self {
            Self::SelectedAssignment => true,
            Self::Exact(permission) => permissions.contains(permission),
            Self::AnyOf(required) => required
                .iter()
                .any(|permission| permissions.contains(permission)),
        }
    }
}
impl From<String> for WorkPermissionRequirement {
    fn from(permission: String) -> Self {
        Self::Exact(permission)
    }
}
impl From<&str> for WorkPermissionRequirement {
    fn from(permission: &str) -> Self {
        Self::Exact(permission.into())
    }
}
#[derive(Clone, Debug)]
pub struct WorkAuthorizationRequest {
    pub permission: WorkPermissionRequirement,
    pub module: Option<String>,
    /// The router's matched owner route; not a forwarded browser header.
    pub destination: String,
    pub api: bool,
}
#[derive(Clone, Debug)]
pub(crate) struct EffectiveRoleFact {
    pub id: String,
    pub revision: i64,
    pub permissions: Vec<String>,
    pub grantable_permissions: Vec<String>,
    pub scopes: Vec<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LoginPolicy {
    Local,
    Directory,
    Emergency,
}
#[derive(Clone, Debug)]
pub(crate) struct EffectiveMemberFact {
    pub active: bool,
    pub login_policy: LoginPolicy,
    pub version: i64,
    pub principal_id: String,
    pub person_id: Option<RecordId>,
    pub directory_enabled: bool,
    pub directory_provenance_current: Option<bool>,
    pub directory_connection_active: bool,
    pub directory_observed_at: i64,
}
#[derive(Clone, Debug)]
pub(crate) struct HrAppointmentFact {
    pub version: i64,
    pub active_person: bool,
    pub unmerged_person: bool,
    pub active_engagement: bool,
    pub person_user_id: Option<UserId>,
    pub same_person_as_principal: bool,
}
#[derive(Clone, Debug)]
pub(crate) struct IamAuthorityQuery {
    pub company_id: CompanyId,
    pub user_id: UserId,
    pub role: String,
    pub session_id: Option<RecordId>,
}
#[derive(Clone, Debug)]
pub(crate) struct CurrentIamAuthorityFacts {
    pub role: EffectiveRoleFact,
    pub member: Option<EffectiveMemberFact>,
    pub fallback_person_id: Option<RecordId>,
    pub aliases: Vec<UserId>,
    pub hr: Option<HrAppointmentFact>,
    pub emergency_until: Option<i64>,
}
#[derive(Debug)]
pub(crate) struct EvaluatedIamAuthority {
    pub permissions: Vec<String>,
    pub hr_appointment_version: Option<i64>,
    pub emergency_until: Option<i64>,
    pub fresh_until: Option<i64>,
}
#[derive(Clone, Debug)]
pub(crate) struct EffectiveAuthorityFacts {
    pub selection: CurrentWorkSelection,
    pub iam: CurrentIamAuthorityFacts,
    pub beta: bool,
    pub edition: PermissionEdition,
}
/// Current audit/receipt metadata only. A copied snapshot is never a permission
/// proof and cannot reconstruct a sealed AuthorizedWorkContext.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandIamMetadata {
    pub person_user_ids: Vec<UserId>,
    pub emergency_until: Option<i64>,
    pub role_revision: i64,
    pub identity_version: i64,
    pub permissions: Vec<String>,
    pub hr_appointment_version: Option<i64>,
    pub grantable_permissions: Vec<String>,
    pub principal_id: String,
    pub person_id: Option<RecordId>,
    pub fresh_until: Option<i64>,
}
/// Read-only presentation of a genuine selected context. It is not a Work actor
/// and cannot be converted to one or used as a command grant.
#[derive(Clone, Debug)]
pub struct SelectedContextRead {
    pub(crate) holding_id: HoldingId,
    pub(crate) user_id: UserId,
    pub(crate) selection: CurrentWorkSelection,
    pub(crate) modules: Vec<String>,
    pub(crate) permissions: Vec<String>,
    pub(crate) expires_at: i64,
}
impl SelectedContextRead {
    pub fn holding_id(&self) -> &HoldingId {
        &self.holding_id
    }
    pub fn user_id(&self) -> &UserId {
        &self.user_id
    }
    pub fn selection(&self) -> &CurrentWorkSelection {
        &self.selection
    }
    pub fn modules(&self) -> &[String] {
        &self.modules
    }
    pub fn permissions(&self) -> &[String] {
        &self.permissions
    }
    pub fn expires_at(&self) -> i64 {
        self.expires_at
    }
}
/// Only the owning PostgreSQL coordinator can construct this context. It lends
/// a reference during the retained Control/Holding transaction; no constructor,
/// serialization, deserialization or cloning can move it into a queued command.
/// Owner-specific record, commercial, MFA and independent-review policy remains required.
#[derive(Debug)]
pub struct AuthorizedWorkContext {
    pub(crate) prepared_holding_token: Option<PreparedHoldingToken>,
    /// Actual composition route policy retained for same-unit revalidation.
    pub(crate) admitted_access: WorkAuthorizationRequest,
    pub(crate) selected_unit: Option<(String, i32, String, String)>,
    pub(crate) selected_request: Option<super::work_context::WorkContextRequest>,
    pub(crate) holding_id: HoldingId,
    pub(crate) user_id: UserId,
    pub(crate) session_id: RecordId,
    pub(crate) selection: CurrentWorkSelection,
    /// Company beta policy observed when this sealed context was admitted.
    pub(crate) beta: bool,
    pub(crate) edition: PermissionEdition,
    pub(crate) permissions: BTreeSet<String>,
    pub(crate) grantable_permissions: Vec<String>,
    pub(crate) modules: Vec<String>,
    pub(crate) person_user_ids: BTreeSet<UserId>,
    pub(crate) person_id: Option<RecordId>,
    pub(crate) principal_id: String,
    pub(crate) identity_version: i64,
    pub(crate) hr_appointment_version: Option<i64>,
    pub(crate) emergency_until: Option<i64>,
    pub(crate) expires_at: i64,
    pub(crate) command_iam: CommandIamMetadata,
    #[cfg(feature = "directory-ldaps")]
    pub(crate) directory_administration:
        Option<super::directory_source_review::DirectoryAdministrationProof>,
}
impl AuthorizedWorkContext {
    /// Admission-time beta fact. The owning transaction remains responsible
    /// for its existing source/revalidation policy; this getter adds no guard.
    pub fn beta(&self) -> bool {
        self.beta
    }
    pub fn edition(&self) -> PermissionEdition {
        self.edition
    }
    pub fn command_iam_metadata(&self) -> &CommandIamMetadata {
        &self.command_iam
    }
    pub fn holding_id(&self) -> &HoldingId {
        &self.holding_id
    }
    pub fn user_id(&self) -> &UserId {
        &self.user_id
    }
    pub fn session_id(&self) -> &RecordId {
        &self.session_id
    }
    pub fn selection(&self) -> &CurrentWorkSelection {
        &self.selection
    }
    pub fn person_id(&self) -> Option<&RecordId> {
        self.person_id.as_ref()
    }
    pub fn principal_id(&self) -> &str {
        &self.principal_id
    }
    pub fn identity_version(&self) -> i64 {
        self.identity_version
    }
    pub fn hr_appointment_version(&self) -> Option<i64> {
        self.hr_appointment_version
    }
    pub fn emergency_until(&self) -> Option<i64> {
        self.emergency_until
    }
    pub fn expires_at(&self) -> i64 {
        self.expires_at
    }
    pub fn modules(&self) -> &[String] {
        &self.modules
    }
    pub fn grantable_permissions(&self) -> &[String] {
        &self.grantable_permissions
    }
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.contains(permission)
    }
    pub fn permissions(&self) -> &BTreeSet<String> {
        &self.permissions
    }
    pub fn same_person_user(&self, user: &UserId) -> bool {
        self.person_user_ids.contains(user)
    }
    /// Compare a persisted user reference without normalizing or parsing it.
    /// The aliases come from the selected, revalidated authority context.
    pub fn same_person_user_raw(&self, user: &str) -> bool {
        self.user_id.as_str() == user
            || self
                .person_user_ids
                .iter()
                .any(|alias| alias.as_str() == user)
    }
    pub fn require_permission(&self, permission: &str) -> Result<(), BusinessError> {
        if self.has_permission(permission) {
            Ok(())
        } else {
            Err(authority_error(
                "PERMISSION_REQUIRED",
                "Your selected role does not grant this permission.",
            ))
        }
    }
    pub(crate) fn require_current_time(&self, now: i64) -> Result<(), BusinessError> {
        if now < self.expires_at {
            Ok(())
        } else {
            Err(authority_error(
                "WORK_AUTHORITY_EXPIRED",
                "Your work authority expired. Review your current access.",
            ))
        }
    }
}
pub(crate) fn authority_error(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}
pub fn effective_authority_permissions(
    role: &str,
    permissions: &[String],
    hr_appointment: bool,
) -> Vec<String> {
    let appointment = [
        "people.read",
        "people.manage",
        "leave.policy.manage",
        "module.people_payroll.read",
    ];
    let mut result: Vec<String> = permissions
        .iter()
        .filter(|p| role != "hr_admin" || hr_appointment || !appointment.contains(&p.as_str()))
        .cloned()
        .collect();
    if hr_appointment {
        for id in appointment {
            if !result.iter().any(|p| p == id) {
                result.push(id.into());
            }
        }
    }
    result
}

/// Attempt-local owner storage. It carries no authorization by itself.
pub struct PreparedHoldingToken(pub(crate) Box<dyn std::any::Any + Send + Sync>);
impl std::fmt::Debug for PreparedHoldingToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PreparedHoldingToken(..)")
    }
}
