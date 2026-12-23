use super::{
    effective_authority::AuthorizedWorkContext,
    work_context::{ExpectedWorkSelection, WorkContextRequest},
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, HoldingId, RecordId, UserId,
};
use serde::{Deserialize, Serialize};

/// Historical owner-job input, NOT authorization. The mandatory owner source
/// port must bind these bytes to its current private job/source/lease. There is
/// no compatibility default for missing native producer witnesses.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QueuedWorkBinding {
    pub version: u32,
    pub holding_id: HoldingId,
    pub company_id: CompanyId,
    pub user_id: UserId,
    #[serde(deserialize_with = "present_optional")]
    pub branch_id: Option<RecordId>,
    #[serde(deserialize_with = "present_optional")]
    pub department_id: Option<RecordId>,
    #[serde(deserialize_with = "present_optional")]
    pub branch_slug: Option<String>,
    #[serde(deserialize_with = "present_optional")]
    pub department_slug: Option<String>,
    pub assignment_id: AssignmentId,
    pub assignment_version: i64,
    pub role: String,
    pub session_id: RecordId,
    pub selection_revision: i64,
    pub identity_version: i64,
    pub role_revision: i64,
    #[serde(deserialize_with = "present_optional")]
    pub hr_appointment_version: Option<i64>,
    #[serde(deserialize_with = "present_optional")]
    pub emergency_until: Option<i64>,
    pub expires_at: i64,
}
fn present_optional<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    Option::<T>::deserialize(deserializer)
}
impl QueuedWorkBinding {
    pub fn parse(source: &str) -> Result<Self, BusinessError> {
        if source.chars().count() > 16384 {
            return Err(changed());
        }
        serde_json::from_str(source).map_err(|_| changed())
    }
    pub fn to_json(&self) -> Result<String, BusinessError> {
        let json = serde_json::to_string(self).map_err(|_| changed())?;
        if json.chars().count() > 16384 {
            return Err(changed());
        }
        Ok(json)
    }
    /// Only a current borrowed context supplies the native producer snapshot.
    /// Capturing it does not extend a grant, session or selected-context expiry.
    pub fn from_current(context: &AuthorizedWorkContext) -> Self {
        let selection = context.selection();
        let workspace = selection.workspace();
        Self {
            version: 1,
            holding_id: context.holding_id().clone(),
            company_id: workspace.company_id.clone(),
            user_id: context.user_id().clone(),
            branch_id: workspace.branch_id.clone(),
            department_id: workspace.department_id.clone(),
            branch_slug: workspace.branch_slug.clone(),
            department_slug: workspace.department_slug.clone(),
            assignment_id: selection.assignment().id.clone(),
            assignment_version: selection.assignment().version,
            role: selection.assignment().role.clone(),
            session_id: context.session_id().clone(),
            selection_revision: selection.revision(),
            identity_version: context.identity_version(),
            role_revision: selection.role_revision(),
            hr_appointment_version: context.hr_appointment_version(),
            emergency_until: context.emergency_until(),
            expires_at: selection.expires_at().min(context.expires_at()),
        }
    }
    pub(crate) fn request(
        &self,
        holding: &HoldingId,
        now: i64,
    ) -> Result<WorkContextRequest, BusinessError> {
        if self.version != 1
            || &self.holding_id != holding
            || self.assignment_version < 1
            || self.role_revision < 1
            || self.identity_version < 0
            || self.selection_revision < 0
            || self.role.is_empty()
            || self.expires_at <= now
            || self.hr_appointment_version.is_some_and(|v| v < 1)
            || self.department_slug.is_some() && self.department_id.is_none()
            || self.branch_slug.is_some() && self.branch_id.is_none()
        {
            return Err(changed());
        }
        Ok(WorkContextRequest {
            holding_id: self.holding_id.clone(),
            company_id: self.company_id.clone(),
            user_id: self.user_id.clone(),
            session_id: self.session_id.clone(),
            branch_slug: self.branch_slug.clone(),
            department_slug: self.department_slug.clone(),
            session_expires_at: self.expires_at,
            expected: Some(ExpectedWorkSelection {
                revision: self.selection_revision,
                assignment_id: self.assignment_id.clone(),
                assignment_version: self.assignment_version,
            }),
            mutation: true,
        })
    }
    pub(crate) fn matches_current(&self, current: &AuthorizedWorkContext) -> bool {
        let s = current.selection();
        let w = s.workspace();
        self.holding_id == *current.holding_id()
            && self.user_id == *current.user_id()
            && self.session_id == *current.session_id()
            && self.company_id == w.company_id
            && self.branch_id == w.branch_id
            && self.department_id == w.department_id
            && self.branch_slug == w.branch_slug
            && self.department_slug == w.department_slug
            && self.assignment_id == s.assignment().id
            && self.assignment_version == s.assignment().version
            && self.role == s.assignment().role
            && self.role_revision == s.role_revision()
            && self.selection_revision == s.revision()
            && self.identity_version == current.identity_version()
            && self.emergency_until == current.emergency_until()
            && self.hr_appointment_version == current.hr_appointment_version()
    }
    pub(crate) fn require_reconnect_fresh(
        &self,
        current: &AuthorizedWorkContext,
        now: i64,
    ) -> Result<(), BusinessError> {
        let assignment = current.selection().assignment();
        if self.version != 1
            || self.assignment_version < 1
            || self.role_revision < 1
            || self.identity_version < 0
            || self.selection_revision < 0
            || self.role.is_empty()
            || self.hr_appointment_version.is_some_and(|v| v < 1)
            || self.department_slug.is_some() && self.department_id.is_none()
            || self.branch_slug.is_some() && self.branch_id.is_none()
            || self.expires_at <= now
            || current.expires_at() <= now
            || current.selection().expires_at() <= now
            || assignment.revoked
            || now < assignment.valid_from
            || assignment.valid_until <= now
            || !self.matches_current(current)
        {
            return Err(changed());
        }
        Ok(())
    }
}
pub(crate) fn changed() -> BusinessError {
    super::effective_authority::authority_error(
        "QUEUED_AUTHORITY_CHANGED",
        "The original queued authority is no longer current.",
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        effective_authority::{CommandIamMetadata, WorkAuthorizationRequest, WorkPermissionRequirement},
        permission_catalog::PermissionEdition,
        work_context::{CurrentWorkSelection, WorkAssignmentFact, WorkScopeKind, WorkspaceLineageFact},
    };
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId};
    use std::collections::BTreeSet;

    const NOW: i64 = 1_800_000_000_000;

    fn ctx() -> AuthorizedWorkContext {
        let user = UserId::new("user-1").unwrap();
        AuthorizedWorkContext {
            prepared_holding_token: None,
            admitted_access: WorkAuthorizationRequest {
                permission: WorkPermissionRequirement::Exact("inventory.read".into()),
                module: Some("inventory".into()),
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
                    role: "counter".into(),
                    modules: vec!["inventory".into()],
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
            permissions: BTreeSet::from(["inventory.read".to_owned()]),
            grantable_permissions: vec![],
            modules: vec!["inventory".to_owned()],
            person_user_ids: BTreeSet::from([user]),
            person_id: None,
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
                permissions: vec!["inventory.read".into()],
                hr_appointment_version: Some(2),
                grantable_permissions: vec![],
                principal_id: "principal-1".into(),
                person_id: None,
                fresh_until: None,
            },
        }
    }

    fn denied(binding: &QueuedWorkBinding, current: &AuthorizedWorkContext, now: i64) {
        let error = binding
            .require_reconnect_fresh(current, now)
            .unwrap_err();
        assert_eq!(error.code, "QUEUED_AUTHORITY_CHANGED");
    }

    #[test]
    fn fresh_grant_admitted_at_reconnect() {
        let current = ctx();
        let binding = QueuedWorkBinding::from_current(&current);
        assert!(binding.require_reconnect_fresh(&current, NOW).is_ok());
        assert!(binding
            .require_reconnect_fresh(&current, NOW + 59_999)
            .is_ok());
    }

    #[test]
    fn different_user_rejected_at_reconnect() {
        let granted = ctx();
        let binding = QueuedWorkBinding::from_current(&granted);
        assert!(binding.require_reconnect_fresh(&granted, NOW).is_ok());
        let mut other = ctx();
        let other_user = UserId::new("user-2").unwrap();
        other.user_id = other_user.clone();
        other.selection.assignment.user_id = other_user.clone();
        other.person_user_ids = BTreeSet::from([other_user]);
        denied(&binding, &other, NOW);
    }

    #[test]
    fn queued_grant_expires_at_context_deadline() {
        let mut granted = ctx();
        granted.expires_at = NOW + 10_000;
        let binding = QueuedWorkBinding::from_current(&granted);
        assert_eq!(binding.expires_at, NOW + 10_000);
        let current = ctx();
        assert!(binding
            .require_reconnect_fresh(&current, NOW + 9_999)
            .is_ok());
        denied(&binding, &current, NOW + 10_000);
        let holding = current.holding_id().clone();
        let request = binding.request(&holding, NOW + 9_999).unwrap();
        assert_eq!(request.session_expires_at, NOW + 10_000);
        assert!(binding.request(&holding, NOW + 10_000).is_err());
    }

    #[test]
    fn expired_grant_rejected_at_reconnect() {
        let current = ctx();
        let mut binding = QueuedWorkBinding::from_current(&current);
        binding.expires_at = NOW;
        denied(&binding, &current, NOW);
        binding.expires_at = NOW - 1;
        denied(&binding, &current, NOW);
        let binding = QueuedWorkBinding::from_current(&current);
        denied(&binding, &current, NOW + 60_000);
    }

    #[test]
    fn revoked_grant_rejected_at_reconnect() {
        let binding = QueuedWorkBinding::from_current(&ctx());
        let mut revoked = ctx();
        revoked.selection.assignment.revoked = true;
        denied(&binding, &revoked, NOW);
        let mut drifted = ctx();
        drifted.selection.role_revision += 1;
        denied(&binding, &drifted, NOW);
        let mut drifted = ctx();
        drifted.identity_version += 1;
        denied(&binding, &drifted, NOW);
    }

    #[test]
    fn out_of_range_value_rejected_immediately() {
        let mut current = ctx();
        current.selection.assignment.valid_until = NOW + 1_000;
        let binding = QueuedWorkBinding::from_current(&current);
        denied(&binding, &current, NOW + 1_000);
        denied(&binding, &current, NOW + 1_001);
        let current = ctx();
        let mut binding = QueuedWorkBinding::from_current(&current);
        binding.assignment_version = 0;
        denied(&binding, &current, NOW);
        let mut binding = QueuedWorkBinding::from_current(&current);
        binding.role_revision = 0;
        denied(&binding, &current, NOW);
    }

    #[test]
    fn drifted_or_missing_slug_and_hr_witness_rejected_at_reconnect() {
        fn branched() -> AuthorizedWorkContext {
            let mut current = ctx();
            current.selection.workspace.branch_id =
                Some(RecordId::new("branch-1").unwrap());
            current.selection.workspace.branch_slug = Some("north".into());
            current.selection.workspace.department_id =
                Some(RecordId::new("department-1").unwrap());
            current.selection.workspace.department_slug = Some("engineering".into());
            current
        }
        let current = branched();
        let binding = QueuedWorkBinding::from_current(&current);
        assert!(binding.require_reconnect_fresh(&current, NOW).is_ok());
        let mut drifted = branched();
        drifted.selection.workspace.branch_slug = Some("south".into());
        denied(&binding, &drifted, NOW);
        let mut drifted = branched();
        drifted.selection.workspace.department_slug = Some("operations".into());
        denied(&binding, &drifted, NOW);
        let mut incomplete = binding.clone();
        incomplete.branch_slug = None;
        denied(&incomplete, &current, NOW);
        let mut incomplete = binding.clone();
        incomplete.department_slug = None;
        denied(&incomplete, &current, NOW);
        let mut no_hr_current = ctx();
        no_hr_current.hr_appointment_version = None;
        let mut no_hr_binding = QueuedWorkBinding::from_current(&no_hr_current);
        assert!(no_hr_binding
            .require_reconnect_fresh(&no_hr_current, NOW)
            .is_ok());
        denied(&no_hr_binding, &ctx(), NOW);
        no_hr_binding.hr_appointment_version = Some(2);
        denied(&no_hr_binding, &no_hr_current, NOW);
    }
}
