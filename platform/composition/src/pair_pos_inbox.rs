use crate::pair_inbox_bridge::{CaseScope, sync_transport_outcome};
use crate::pair_pos_submit::PosPairSubmitAuthority;
use crate::pair_pos_verify::PosPairVerifyActor;
use erpx_collaboration_server::public::pair_outcome_inbox::Actor;
use erpx_identity_access_server::public::field_sharing::{
    CommandCallerBinding, CommandTransportOutcome,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::AssignmentId;

pub fn submit_actor(
    authority: &PosPairSubmitAuthority,
    assignment: &AssignmentId,
    now: i64,
) -> Actor {
    Actor {
        user: authority.user_id.clone(),
        company: authority.company_id.clone(),
        assignment: assignment.clone(),
        now,
    }
}

pub fn submit_scope(authority: &PosPairSubmitAuthority) -> CaseScope {
    CaseScope {
        branch_id: Some(authority.branch_id.as_str().to_owned()),
        assignee: authority.user_id.clone(),
    }
}

pub fn status_actor(actor: &PosPairVerifyActor, now: i64) -> Actor {
    Actor {
        user: actor.user_id.clone(),
        company: actor.company_id.clone(),
        assignment: actor.assignment_id.clone(),
        now,
    }
}

pub fn status_scope(binding: &CommandCallerBinding) -> CaseScope {
    CaseScope {
        branch_id: Some(binding.branch_id.as_str().to_owned()),
        assignee: binding.user_id.clone(),
    }
}

pub async fn sync_submit(
    pool: DatabasePool,
    outcome: &CommandTransportOutcome,
    authority: &PosPairSubmitAuthority,
    assignment: &AssignmentId,
    now: i64,
) {
    let actor = submit_actor(authority, assignment, now);
    let scope = submit_scope(authority);
    if let Err(error) = sync_transport_outcome(pool, outcome, &actor, &scope, now).await {
        eprintln!(
            "POS Inbox sync failed ({}). Verify the command status before retrying.",
            error.code
        );
    }
}

pub async fn sync_status(
    pool: DatabasePool,
    outcome: &CommandTransportOutcome,
    actor: &PosPairVerifyActor,
    binding: &CommandCallerBinding,
    now: i64,
) {
    let inbox_actor = status_actor(actor, now);
    let scope = status_scope(binding);
    if let Err(error) = sync_transport_outcome(pool, outcome, &inbox_actor, &scope, now).await {
        eprintln!(
            "POS Inbox sync failed ({}). Verify the command status before retrying.",
            error.code
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_identity_access_server::public::field_sharing::InstallationId;
    use erpx_platform_shared_server::public::{CompanyId, HoldingId, RecordId, UserId};

    fn authority() -> PosPairSubmitAuthority {
        PosPairSubmitAuthority {
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: RecordId::new("branch-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            user_id: UserId::new("user-cashier").unwrap(),
            local_installation_id: InstallationId::new("install-a").unwrap(),
        }
    }

    fn verify_actor() -> PosPairVerifyActor {
        PosPairVerifyActor {
            user_id: UserId::new("user-cashier").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: Some(RecordId::new("branch-1").unwrap()),
            department_id: None,
            assignment_id: AssignmentId::new("assignment-1").unwrap(),
            assignment_company_id: CompanyId::new("company-1").unwrap(),
            assignment_applies: true,
            permissions: vec!["pos.read".to_owned()],
            modules: vec!["pos".to_owned()],
            expires_at: 1000,
        }
    }

    fn binding() -> CommandCallerBinding {
        CommandCallerBinding {
            command_id: "cmd-1".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            branch_id: RecordId::new("branch-1").unwrap(),
            user_id: UserId::new("user-cashier").unwrap(),
            submitted_at: 100,
        }
    }

    #[test]
    fn submit_builders_bind_original_user_branch_company_and_assignment() {
        let authority = authority();
        let assignment = AssignmentId::new("assignment-1").unwrap();
        let actor = submit_actor(&authority, &assignment, 300);
        assert_eq!(actor.user, authority.user_id);
        assert_eq!(actor.company, authority.company_id);
        assert_eq!(actor.assignment, assignment);
        assert_eq!(actor.now, 300);
        let scope = submit_scope(&authority);
        assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(scope.assignee, authority.user_id);
    }

    #[test]
    fn status_builders_bind_verified_actor_and_stored_binding() {
        let actor = verify_actor();
        let binding = binding();
        let inbox_actor = status_actor(&actor, 300);
        assert_eq!(inbox_actor.user, actor.user_id);
        assert_eq!(inbox_actor.company, actor.company_id);
        assert_eq!(inbox_actor.assignment, actor.assignment_id);
        assert_eq!(inbox_actor.now, 300);
        let scope = status_scope(&binding);
        assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(scope.assignee, binding.user_id);
        assert_eq!(scope.assignee, actor.user_id);
    }
}
