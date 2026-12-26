use crate::pair_inbox_bridge::{CaseScope, sync_replay_outcome, sync_transport_outcome};
use crate::pair_pos_submit::PosPairSubmitAuthority;
use crate::pair_pos_verify::PosPairVerifyActor;
use erpx_collaboration_server::public::pair_outcome_inbox::{
    Actor, Case, current_assignment_id, ensure_schema, read_case,
};
use erpx_identity_access_server::public::field_sharing::{
    CommandCallerBinding, CommandReceipt, CommandStatus, CommandTransportOutcome,
    FieldSharingError, PairCommandRepository, PgFieldSharing, ReceiptOutcome,
};
use erpx_identity_access_server::public::field_sharing_replay::QueuedReplayOutcome;
use erpx_identity_access_server::public::pair_inbox_sync::{InboxSyncOutcome, InboxSyncSkip};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{AssignmentId, BusinessError, FailureKind};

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

pub fn status_scope(binding: &CommandCallerBinding) -> CaseScope {
    CaseScope {
        branch_id: Some(binding.branch_id.as_str().to_owned()),
        assignee: binding.user_id.clone(),
    }
}

const FACTS_INVALID: &str = "PAIR_INBOX_FACTS_INVALID";

fn classify_sync(
    command_id: &str,
    result: Result<Option<Case>, BusinessError>,
) -> InboxSyncOutcome {
    match result {
        Ok(case) => InboxSyncOutcome::synced(command_id, case.is_some()),
        Err(error) => {
            let invalid = InboxSyncSkip::InvalidAtCreation.code();
            let conflict = InboxSyncSkip::PolicyConflict.code();
            if error.code == invalid.as_str() {
                InboxSyncOutcome::skipped_invalid_at_creation(command_id)
            } else if error.code == conflict.as_str() {
                InboxSyncOutcome::skipped_policy_conflict(command_id)
            } else if error.code == FACTS_INVALID || error.kind == FailureKind::Unavailable {
                InboxSyncOutcome::skipped_facts_unavailable(command_id, error.code)
            } else {
                InboxSyncOutcome::failed(command_id, error.code)
            }
        }
    }
}

fn status_binding_matches(
    actor: &PosPairVerifyActor,
    binding: &CommandCallerBinding,
    command_id: &str,
    now: i64,
) -> bool {
    actor.require_current(now).is_ok()
        && binding.command_id == command_id
        && binding.user_id == actor.user_id
        && binding.holding_id == actor.holding_id
}

fn status_stored_matches(
    actor: &PosPairVerifyActor,
    supplied: &CommandCallerBinding,
    stored: &CommandCallerBinding,
    command_id: &str,
    now: i64,
) -> bool {
    supplied == stored && status_binding_matches(actor, stored, command_id, now)
}

fn outcome_verified(
    binding: &CommandCallerBinding,
    command_id: &str,
    payload_hash: &str,
    status: CommandStatus,
    receipt: Option<&CommandReceipt>,
) -> bool {
    if binding.command_id != command_id {
        return false;
    }
    match receipt {
        Some(receipt) => {
            receipt.command_id == command_id
                && receipt.pair_id == binding.pair_id
                && receipt.payload_hash == payload_hash
                && receipt.outcome.status() == status
        }
        None => matches!(
            status,
            CommandStatus::NotYetSent
                | CommandStatus::AwaitingOutcome
                | CommandStatus::Conflicted
        ),
    }
}

fn case_owner_matches(binding: &CommandCallerBinding, case: &Case) -> bool {
    case.command_id == binding.command_id
        && case.pair_id == binding.pair_id.as_str()
        && case.company_id == binding.company_id.as_str()
        && case.branch_id.as_deref() == Some(binding.branch_id.as_str())
        && case.assignee == binding.user_id.as_str()
}

fn case_carries_confirmed(case: Option<&Case>, stored: &CommandReceipt) -> bool {
    case.is_some_and(|case| {
        case.receipt_outcome.as_deref() == Some(ReceiptOutcome::Confirmed.as_str())
            && case.receipt_reason.as_deref() == stored.reason.as_deref()
            && case.receipt_at == Some(stored.checked_at)
    })
}

fn stale_after_newer_confirmed(
    stored: Option<&CommandReceipt>,
    status: CommandStatus,
    receipt: Option<&CommandReceipt>,
    case: Option<&Case>,
) -> bool {
    let Some(stored) = stored else {
        return false;
    };
    if stored.outcome.status() != CommandStatus::Confirmed {
        return false;
    };
    match receipt {
        Some(incoming) => {
            incoming.checked_at < stored.checked_at
                || (incoming.checked_at == stored.checked_at
                    && incoming.outcome.status() == CommandStatus::Confirmed
                    && incoming.reason == stored.reason
                    && case_carries_confirmed(case, stored))
        }
        None => matches!(
            status,
            CommandStatus::NotYetSent
                | CommandStatus::AwaitingOutcome
                | CommandStatus::Conflicted
        ),
    }
}

fn submit_stored_matches(
    authority: &PosPairSubmitAuthority,
    binding: &CommandCallerBinding,
    command_id: &str,
) -> bool {
    binding.command_id == command_id
        && binding.company_id == authority.company_id
        && binding.holding_id == authority.holding_id
        && binding.branch_id == authority.branch_id
        && binding.user_id == authority.user_id
}

fn submit_assignment_current(
    assignment: &AssignmentId,
    current: Option<&AssignmentId>,
) -> bool {
    current == Some(assignment)
}

fn submit_agreement_matches(
    binding: &CommandCallerBinding,
    outcome: &CommandTransportOutcome,
) -> bool {
    outcome_verified(
        binding,
        &outcome.command_id,
        &outcome.payload_hash,
        outcome.status,
        outcome.receipt.as_ref(),
    )
}

fn submit_foreign_case(binding: &CommandCallerBinding, case: Option<&Case>) -> bool {
    case.is_some_and(|case| !case_owner_matches(binding, case))
}

fn duplicate_unresolved(
    case: Option<&Case>,
    status: CommandStatus,
    receipt: Option<&CommandReceipt>,
) -> bool {
    receipt.is_none()
        && matches!(
            status,
            CommandStatus::NotYetSent
                | CommandStatus::AwaitingOutcome
                | CommandStatus::Conflicted
        )
        && case.is_some_and(|case| case.receipt_outcome.is_none())
}

fn submit_duplicate_unresolved(
    authority: &PosPairSubmitAuthority,
    assignment: &AssignmentId,
    current: Option<&AssignmentId>,
    binding: &CommandCallerBinding,
    outcome: &CommandTransportOutcome,
    case: Option<&Case>,
) -> bool {
    submit_assignment_current(assignment, current)
        && !submit_foreign_case(binding, case)
        && submit_stored_matches(authority, binding, &outcome.command_id)
        && duplicate_unresolved(case, outcome.status, outcome.receipt.as_ref())
}

fn submit_stale_after_posted(
    authority: &PosPairSubmitAuthority,
    assignment: &AssignmentId,
    current: Option<&AssignmentId>,
    binding: &CommandCallerBinding,
    stored_receipt: Option<&CommandReceipt>,
    outcome: &CommandTransportOutcome,
    case: Option<&Case>,
) -> bool {
    submit_assignment_current(assignment, current)
        && !submit_foreign_case(binding, case)
        && submit_stored_matches(authority, binding, &outcome.command_id)
        && stale_after_newer_confirmed(
            stored_receipt,
            outcome.status,
            outcome.receipt.as_ref(),
            case,
        )
}

async fn sync(
    pool: DatabasePool,
    outcome: &CommandTransportOutcome,
    actor: &Actor,
    scope: &CaseScope,
    now: i64,
) -> InboxSyncOutcome {
    classify_sync(
        &outcome.command_id,
        sync_transport_outcome(pool, outcome, actor, scope, now).await,
    )
}

pub async fn sync_submit(
    pool: DatabasePool,
    outcome: &CommandTransportOutcome,
    authority: &PosPairSubmitAuthority,
    assignment: &AssignmentId,
    now: i64,
) -> InboxSyncOutcome {
    match load_drain_facts(&pool, &outcome.command_id, now).await {
        Ok(Some((binding, current, stored_receipt, inbox_case))) => {
            if !submit_agreement_matches(&binding, outcome) {
                return InboxSyncOutcome::skipped_policy_conflict(&outcome.command_id);
            }
            if !submit_stored_matches(authority, &binding, &outcome.command_id) {
                return InboxSyncOutcome::skipped_no_caller_binding(&outcome.command_id);
            }
            if submit_foreign_case(&binding, inbox_case.as_ref()) {
                return InboxSyncOutcome::skipped_policy_conflict(&outcome.command_id);
            }
            if submit_stale_after_posted(
                authority,
                assignment,
                current.as_ref(),
                &binding,
                stored_receipt.as_ref(),
                outcome,
                inbox_case.as_ref(),
            ) {
                return InboxSyncOutcome::synced(&outcome.command_id, false);
            }
            if submit_duplicate_unresolved(
                authority,
                assignment,
                current.as_ref(),
                &binding,
                outcome,
                inbox_case.as_ref(),
            ) {
                return InboxSyncOutcome::synced(&outcome.command_id, false);
            }
        }
        Ok(None) => {}
        Err(error) => {
            return InboxSyncOutcome::skipped_facts_unavailable(&outcome.command_id, &error.code);
        }
    }
    let actor = submit_actor(authority, assignment, now);
    let scope = submit_scope(authority);
    sync(pool, outcome, &actor, &scope, now).await
}

pub async fn sync_status(
    pool: DatabasePool,
    outcome: &CommandTransportOutcome,
    actor: &PosPairVerifyActor,
    binding: &CommandCallerBinding,
    now: i64,
) -> InboxSyncOutcome {
    if !status_binding_matches(actor, binding, &outcome.command_id, now) {
        return InboxSyncOutcome::skipped_no_caller_binding(&outcome.command_id);
    }
    let facts = match load_drain_facts(&pool, &outcome.command_id, now).await {
        Ok(Some(facts)) => facts,
        Ok(None) => {
            return InboxSyncOutcome::skipped_no_caller_binding(&outcome.command_id);
        }
        Err(error) => {
            return InboxSyncOutcome::skipped_facts_unavailable(&outcome.command_id, &error.code);
        }
    };
    let (stored, current, stored_receipt, inbox_case) = facts;
    if !status_stored_matches(actor, binding, &stored, &outcome.command_id, now) {
        return InboxSyncOutcome::skipped_no_caller_binding(&outcome.command_id);
    }
    let Some(source_assignment) = current.as_ref() else {
        return InboxSyncOutcome::skipped_no_unique_assignment(&outcome.command_id);
    };
    if !outcome_verified(
        &stored,
        &outcome.command_id,
        &outcome.payload_hash,
        outcome.status,
        outcome.receipt.as_ref(),
    ) {
        return InboxSyncOutcome::skipped_policy_conflict(&outcome.command_id);
    }
    if inbox_case
        .as_ref()
        .is_some_and(|case| !case_owner_matches(&stored, case))
    {
        return InboxSyncOutcome::skipped_policy_conflict(&outcome.command_id);
    }
    if stale_after_newer_confirmed(
        stored_receipt.as_ref(),
        outcome.status,
        outcome.receipt.as_ref(),
        inbox_case.as_ref(),
    ) {
        return InboxSyncOutcome::synced(&outcome.command_id, false);
    }
    if duplicate_unresolved(
        inbox_case.as_ref(),
        outcome.status,
        outcome.receipt.as_ref(),
    ) {
        return InboxSyncOutcome::synced(&outcome.command_id, false);
    }
    let inbox_actor = drain_actor(&stored, source_assignment, now);
    let scope = status_scope(&stored);
    sync(pool, outcome, &inbox_actor, &scope, now).await
}

pub fn drain_actor(binding: &CommandCallerBinding, assignment: &AssignmentId, now: i64) -> Actor {
    Actor {
        user: binding.user_id.clone(),
        company: binding.company_id.clone(),
        assignment: assignment.clone(),
        now,
    }
}

pub fn drain_scope(binding: &CommandCallerBinding) -> CaseScope {
    CaseScope {
        branch_id: Some(binding.branch_id.as_str().to_owned()),
        assignee: binding.user_id.clone(),
    }
}

fn business(error: FieldSharingError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "PAIR_INBOX_UNAVAILABLE",
            "The pair outcome Inbox is unavailable.",
        ),
    }
}

async fn load_drain_facts(
    pool: &DatabasePool,
    command_id: &str,
    now: i64,
) -> Result<
    Option<(
        CommandCallerBinding,
        Option<AssignmentId>,
        Option<CommandReceipt>,
        Option<Case>,
    )>,
    BusinessError,
> {
    let owned = command_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let owned = owned.clone();
            Box::pin(async move {
                let binding = {
                    let mut repo = PgFieldSharing::new(&mut *connection);
                    repo.load_command_caller_binding(&owned).await?
                };
                let Some(binding) = binding else {
                    return Ok(None);
                };
                let receipt = {
                    let mut repo = PgFieldSharing::new(&mut *connection);
                    repo.load_command_receipt(&owned).await?
                };
                let assignment = current_assignment_id(
                    &mut *connection,
                    &binding.company_id,
                    &binding.user_id,
                    now,
                )
                .await?;
                let inbox_case = match &assignment {
                    Some(assignment) => {
                        ensure_schema(&mut *connection).await?;
                        let actor = drain_actor(&binding, assignment, now);
                        read_case(&mut *connection, &actor, &owned).await?
                    }
                    None => None,
                };
                Ok(Some((binding, assignment, receipt, inbox_case)))
            })
        })
        .await
        .map_err(business)
}

fn drain_agreement_matches(
    binding: &CommandCallerBinding,
    outcome: &QueuedReplayOutcome,
) -> bool {
    outcome_verified(
        binding,
        &outcome.command_id,
        &outcome.payload_hash,
        outcome.status,
        outcome.receipt.as_ref(),
    )
}

pub async fn sync_drain_outcome(
    pool: DatabasePool,
    outcome: &QueuedReplayOutcome,
    now: i64,
) -> InboxSyncOutcome {
    let facts = match load_drain_facts(&pool, &outcome.command_id, now).await {
        Ok(Some(facts)) => facts,
        Ok(None) => {
            return InboxSyncOutcome::skipped_no_caller_binding(&outcome.command_id);
        }
        Err(error) => {
            return InboxSyncOutcome::skipped_facts_unavailable(&outcome.command_id, &error.code);
        }
    };
    let (binding, assignment, stored_receipt, inbox_case) = facts;
    if binding.command_id != outcome.command_id {
        return InboxSyncOutcome::skipped_no_caller_binding(&outcome.command_id);
    }
    if !drain_agreement_matches(&binding, outcome) {
        return InboxSyncOutcome::skipped_policy_conflict(&outcome.command_id);
    }
    let Some(assignment) = assignment else {
        return InboxSyncOutcome::skipped_no_unique_assignment(&outcome.command_id);
    };
    if inbox_case
        .as_ref()
        .is_some_and(|case| !case_owner_matches(&binding, case))
    {
        return InboxSyncOutcome::skipped_policy_conflict(&outcome.command_id);
    }
    if stale_after_newer_confirmed(
        stored_receipt.as_ref(),
        outcome.status,
        outcome.receipt.as_ref(),
        inbox_case.as_ref(),
    ) {
        return InboxSyncOutcome::synced(&outcome.command_id, false);
    }
    if duplicate_unresolved(
        inbox_case.as_ref(),
        outcome.status,
        outcome.receipt.as_ref(),
    ) {
        return InboxSyncOutcome::synced(&outcome.command_id, false);
    }
    let actor = drain_actor(&binding, &assignment, now);
    let scope = drain_scope(&binding);
    classify_sync(
        &outcome.command_id,
        sync_replay_outcome(pool, outcome, &actor, &scope, now).await,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_identity_access_server::public::field_sharing::{
        CommandReceipt, CommandStatus, InstallationId, ReceiptOutcome,
    };
    use erpx_platform_shared_server::public::{CompanyId, HoldingId, RecordId, UserId};

    fn authority() -> PosPairSubmitAuthority {
        PosPairSubmitAuthority {
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: RecordId::new("branch-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            user_id: UserId::new("user-cashier").unwrap(),
            local_installation_id: InstallationId::new("install-a").unwrap(),
            offline_grant: None,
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
    fn status_builders_bind_stored_binding_and_source_assignment() {
        let stored = binding();
        let assignment = AssignmentId::new("assignment-1").unwrap();
        let inbox_actor = drain_actor(&stored, &assignment, 300);
        assert_eq!(inbox_actor.user, stored.user_id);
        assert_eq!(inbox_actor.company, stored.company_id);
        assert_eq!(inbox_actor.assignment, assignment);
        assert_eq!(inbox_actor.now, 300);
        let scope = status_scope(&stored);
        assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(scope.assignee, stored.user_id);
    }

    #[test]
    fn drain_builders_bind_stored_caller_assignment_and_branch() {
        let binding = binding();
        let assignment = AssignmentId::new("assignment-1").unwrap();
        let actor = drain_actor(&binding, &assignment, 300);
        assert_eq!(actor.user, binding.user_id);
        assert_eq!(actor.company, binding.company_id);
        assert_eq!(actor.assignment, assignment);
        assert_eq!(actor.now, 300);
        let scope = drain_scope(&binding);
        assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(scope.assignee, binding.user_id);
    }

    fn case() -> Case {
        Case {
            command_id: "cmd-1".to_owned(),
            company_id: "company-1".to_owned(),
            pair_id: "pair-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            payload: "{}".to_owned(),
            sent_at: 120,
            latest_query_at: 300,
            assignee: "user-cashier".to_owned(),
            status: "open".to_owned(),
            receipt_outcome: None,
            receipt_reason: None,
            receipt_at: None,
        }
    }

    fn confirmed_case(receipt: &CommandReceipt) -> Case {
        let mut confirmed = case();
        confirmed.receipt_outcome = Some(receipt.outcome.as_str().to_owned());
        confirmed.receipt_reason = receipt.reason.clone();
        confirmed.receipt_at = Some(receipt.checked_at);
        confirmed
    }

    fn sync_error(code: &'static str) -> BusinessError {
        BusinessError::new(FailureKind::Conflict, code, "sync failed")
    }

    #[test]
    fn classify_sync_preserves_unknown_and_known_outcomes() {
        let unknown = classify_sync("cmd-1", Ok(Some(case())));
        assert_eq!(unknown, InboxSyncOutcome::synced("cmd-1", true));
        assert!(unknown.is_synced());
        assert!(unknown.case_opened());
        assert!(!unknown.is_isolated());
        let known = classify_sync("cmd-1", Ok(None));
        assert_eq!(known, InboxSyncOutcome::synced("cmd-1", false));
        assert!(known.is_synced());
        assert!(!known.case_opened());
    }

    #[test]
    fn classify_sync_isolates_invalid_at_creation_and_policy_conflict() {
        assert_eq!(
            "PAIR_INBOX_SYNC_SKIPPED_INVALID_AT_CREATION",
            InboxSyncSkip::InvalidAtCreation.code()
        );
        assert_eq!(
            "PAIR_INBOX_SYNC_SKIPPED_POLICY_CONFLICT",
            InboxSyncSkip::PolicyConflict.code()
        );
        let invalid = classify_sync(
            "cmd-1",
            Err(sync_error("PAIR_INBOX_SYNC_SKIPPED_INVALID_AT_CREATION")),
        );
        assert_eq!(
            invalid,
            InboxSyncOutcome::skipped_invalid_at_creation("cmd-1")
        );
        assert!(invalid.is_isolated());
        assert!(!invalid.is_synced());
        assert!(!invalid.case_opened());
        assert_eq!(invalid.outcome_str(), "skipped");
        assert_eq!(
            invalid.code(),
            "PAIR_INBOX_SYNC_SKIPPED_INVALID_AT_CREATION"
        );
        assert_eq!(invalid.command_id(), "cmd-1");
        let conflict = classify_sync(
            "cmd-1",
            Err(sync_error("PAIR_INBOX_SYNC_SKIPPED_POLICY_CONFLICT")),
        );
        assert_eq!(conflict, InboxSyncOutcome::skipped_policy_conflict("cmd-1"));
        assert!(conflict.is_isolated());
        assert_eq!(conflict.outcome_str(), "skipped");
        assert_eq!(conflict.code(), "PAIR_INBOX_SYNC_SKIPPED_POLICY_CONFLICT");
    }

    #[test]
    fn classify_sync_maps_facts_unavailable_and_keeps_other_failures() {
        let facts = classify_sync("cmd-1", Err(sync_error(FACTS_INVALID)));
        assert_eq!(
            facts,
            InboxSyncOutcome::skipped_facts_unavailable("cmd-1", FACTS_INVALID)
        );
        assert!(!facts.is_isolated());
        assert!(!facts.is_synced());
        assert_eq!(facts.outcome_str(), "skipped");
        assert_eq!(facts.code(), "PAIR_INBOX_FACTS_INVALID");
        let failed = classify_sync("cmd-1", Err(sync_error("PAIR_OUTCOME_CASE_CONFLICT")));
        assert_eq!(
            failed,
            InboxSyncOutcome::failed("cmd-1", "PAIR_OUTCOME_CASE_CONFLICT")
        );
        assert_eq!(failed.outcome_str(), "failed");
        assert_eq!(failed.code(), "PAIR_OUTCOME_CASE_CONFLICT");
        let unavailable = classify_sync(
            "cmd-1",
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PAIR_INBOX_UNAVAILABLE",
                "sync unavailable",
            )),
        );
        assert_eq!(
            unavailable,
            InboxSyncOutcome::skipped_facts_unavailable("cmd-1", "PAIR_INBOX_UNAVAILABLE")
        );
        assert_eq!(unavailable.outcome_str(), "skipped");
        assert!(!unavailable.is_isolated());
        assert!(!unavailable.is_synced());
    }

    #[test]
    fn status_binding_matches_only_same_command_actor_scope() {
        let actor = verify_actor();
        let stored = binding();
        assert!(status_binding_matches(&actor, &stored, "cmd-1", 300));
        assert!(!status_binding_matches(&actor, &stored, "cmd-2", 300));
        let mut other_user = binding();
        other_user.user_id = UserId::new("user-other").unwrap();
        assert!(!status_binding_matches(&actor, &other_user, "cmd-1", 300));
        let mut other_holding = binding();
        other_holding.holding_id = HoldingId::new("holding-2").unwrap();
        assert!(!status_binding_matches(&actor, &other_holding, "cmd-1", 300));
    }

    #[test]
    fn status_binding_denies_actor_without_permission_with_valid_ids() {
        let stored = binding();
        let mut no_permission = verify_actor();
        no_permission.permissions = Vec::new();
        assert!(!status_binding_matches(
            &no_permission,
            &stored,
            "cmd-1",
            300
        ));
        let mut wrong_permission = verify_actor();
        wrong_permission.permissions = vec!["pms.read".to_owned()];
        assert!(!status_binding_matches(
            &wrong_permission,
            &stored,
            "cmd-1",
            300
        ));
        let mut expired = verify_actor();
        expired.expires_at = 300;
        assert!(!status_binding_matches(&expired, &stored, "cmd-1", 300));
        let mut unassigned = verify_actor();
        unassigned.assignment_applies = false;
        assert!(!status_binding_matches(&unassigned, &stored, "cmd-1", 300));
        let mut foreign_assignment = verify_actor();
        foreign_assignment.assignment_company_id = CompanyId::new("company-2").unwrap();
        assert!(!status_binding_matches(
            &foreign_assignment,
            &stored,
            "cmd-1",
            300
        ));
    }

    #[test]
    fn status_action_denies_stale_binding_with_valid_actor_snapshot() {
        let actor = verify_actor();
        let stored = binding();
        assert!(status_stored_matches(&actor, &stored, &stored, "cmd-1", 300));
        let mut stale_pair = binding();
        stale_pair.pair_id = RecordId::new("pair-2").unwrap();
        assert!(status_binding_matches(&actor, &stale_pair, "cmd-1", 300));
        assert!(!status_stored_matches(
            &actor,
            &stale_pair,
            &stored,
            "cmd-1",
            300
        ));
        let mut stale_branch = binding();
        stale_branch.branch_id = RecordId::new("branch-2").unwrap();
        assert!(!status_stored_matches(
            &actor,
            &stale_branch,
            &stored,
            "cmd-1",
            300
        ));
        let mut stale_submitted = binding();
        stale_submitted.submitted_at = 200;
        assert!(!status_stored_matches(
            &actor,
            &stale_submitted,
            &stored,
            "cmd-1",
            300
        ));
        let mut stored_other_user = binding();
        stored_other_user.user_id = UserId::new("user-other").unwrap();
        assert!(!status_stored_matches(
            &actor,
            &stored_other_user,
            &stored_other_user,
            "cmd-1",
            300
        ));
    }

    #[test]
    fn status_reconciles_original_attempt_under_source_company_on_role_change() {
        let mut actor = verify_actor();
        actor.company_id = CompanyId::new("company-2").unwrap();
        actor.branch_id = Some(RecordId::new("branch-2").unwrap());
        actor.assignment_id = AssignmentId::new("assignment-2").unwrap();
        actor.assignment_company_id = CompanyId::new("company-2").unwrap();
        let stored = binding();
        assert!(status_binding_matches(&actor, &stored, "cmd-1", 300));
        assert!(status_stored_matches(&actor, &stored, &stored, "cmd-1", 300));
        let source_assignment = AssignmentId::new("assignment-3").unwrap();
        let inbox_actor = drain_actor(&stored, &source_assignment, 300);
        assert_eq!(inbox_actor.company, stored.company_id);
        assert_eq!(inbox_actor.company.as_str(), "company-1");
        assert_eq!(inbox_actor.user, stored.user_id);
        assert_eq!(inbox_actor.assignment, source_assignment);
        let scope = status_scope(&stored);
        assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(scope.assignee, stored.user_id);
        let mut other_user_actor = actor.clone();
        other_user_actor.user_id = UserId::new("user-other").unwrap();
        assert!(!status_binding_matches(
            &other_user_actor,
            &stored,
            "cmd-1",
            300
        ));
        let mut other_holding_actor = actor;
        other_holding_actor.holding_id = HoldingId::new("holding-2").unwrap();
        assert!(!status_binding_matches(
            &other_holding_actor,
            &stored,
            "cmd-1",
            300
        ));
    }

    fn receipt() -> CommandReceipt {
        CommandReceipt {
            command_id: "cmd-1".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            payload_hash: "hash-pos-1".to_owned(),
            outcome: ReceiptOutcome::Confirmed,
            reason: None,
            recorded_at: 110,
            checked_at: 120,
        }
    }

    fn replay(receipt: Option<CommandReceipt>) -> QueuedReplayOutcome {
        QueuedReplayOutcome {
            command_id: "cmd-1".to_owned(),
            status: CommandStatus::Confirmed,
            payload_hash: "hash-pos-1".to_owned(),
            receipt,
            held: None,
            resent: true,
        }
    }

    fn transport(
        status: CommandStatus,
        receipt: Option<CommandReceipt>,
    ) -> CommandTransportOutcome {
        CommandTransportOutcome {
            command_id: "cmd-1".to_owned(),
            status,
            payload_hash: "hash-pos-1".to_owned(),
            receipt,
            held: None,
        }
    }

    fn status_verified(
        stored: &CommandCallerBinding,
        outcome: &CommandTransportOutcome,
    ) -> bool {
        outcome_verified(
            stored,
            &outcome.command_id,
            &outcome.payload_hash,
            outcome.status,
            outcome.receipt.as_ref(),
        )
    }

    #[test]
    fn drain_agreement_accepts_identical_receipt_replay() {
        let stored = binding();
        let first = replay(Some(receipt()));
        let second = replay(Some(receipt()));
        assert!(drain_agreement_matches(&stored, &first));
        assert!(drain_agreement_matches(&stored, &second));
        assert_eq!(first, second);
    }

    #[test]
    fn drain_agreement_rejects_stale_pair_and_conflicting_receipt() {
        let stored = binding();
        let mut stale_pair = receipt();
        stale_pair.pair_id = RecordId::new("pair-2").unwrap();
        assert!(!drain_agreement_matches(&stored, &replay(Some(stale_pair))));
        let mut other_command = receipt();
        other_command.command_id = "cmd-2".to_owned();
        assert!(!drain_agreement_matches(
            &stored,
            &replay(Some(other_command))
        ));
        let mut changed_payload = receipt();
        changed_payload.payload_hash = "hash-pos-2".to_owned();
        assert!(!drain_agreement_matches(
            &stored,
            &replay(Some(changed_payload))
        ));
        let mut other_outcome = replay(Some(receipt()));
        other_outcome.command_id = "cmd-2".to_owned();
        assert!(!drain_agreement_matches(&stored, &other_outcome));
    }

    #[test]
    fn drain_agreement_admits_unknown_outcome_without_receipt() {
        let stored = binding();
        let mut lost = replay(None);
        lost.status = CommandStatus::AwaitingOutcome;
        lost.held = Some("PAIR_COMMAND_OUTCOME_UNKNOWN".to_owned());
        assert!(drain_agreement_matches(&stored, &lost));
    }

    #[test]
    fn outcome_verified_admits_matching_receipt_and_open_uncertainty() {
        let stored = binding();
        assert!(status_verified(
            &stored,
            &transport(CommandStatus::Confirmed, Some(receipt()))
        ));
        assert!(status_verified(
            &stored,
            &transport(CommandStatus::AwaitingOutcome, None)
        ));
        assert!(status_verified(
            &stored,
            &transport(CommandStatus::NotYetSent, None)
        ));
        assert!(status_verified(
            &stored,
            &transport(CommandStatus::Conflicted, None)
        ));
    }

    #[test]
    fn outcome_verified_rejects_resolution_without_verified_receipt() {
        let stored = binding();
        assert!(!status_verified(
            &stored,
            &transport(CommandStatus::Confirmed, None)
        ));
        assert!(!status_verified(
            &stored,
            &transport(CommandStatus::Denied, None)
        ));
        assert!(!status_verified(
            &stored,
            &transport(CommandStatus::Partial, None)
        ));
        let mut mismatched_outcome = receipt();
        mismatched_outcome.outcome = ReceiptOutcome::Denied;
        assert!(!status_verified(
            &stored,
            &transport(CommandStatus::Confirmed, Some(mismatched_outcome))
        ));
        let mut stale_pair = receipt();
        stale_pair.pair_id = RecordId::new("pair-2").unwrap();
        assert!(!status_verified(
            &stored,
            &transport(CommandStatus::Confirmed, Some(stale_pair))
        ));
        let mut other_command = receipt();
        other_command.command_id = "cmd-2".to_owned();
        assert!(!status_verified(
            &stored,
            &transport(CommandStatus::Confirmed, Some(other_command))
        ));
    }

    #[test]
    fn drain_agreement_rejects_unverified_resolution() {
        let stored = binding();
        assert!(!drain_agreement_matches(&stored, &replay(None)));
        let mut mismatched_outcome = receipt();
        mismatched_outcome.outcome = ReceiptOutcome::Denied;
        assert!(!drain_agreement_matches(
            &stored,
            &replay(Some(mismatched_outcome))
        ));
        let mut changed_hash = replay(Some(receipt()));
        changed_hash.payload_hash = "hash-pos-2".to_owned();
        assert!(!drain_agreement_matches(&stored, &changed_hash));
    }

    #[test]
    fn stale_after_newer_confirmed_noops_older_unresolved_and_identical() {
        let mut stored = receipt();
        stored.checked_at = 200;
        let carried = confirmed_case(&stored);
        let mut older = receipt();
        older.checked_at = 110;
        assert!(stale_after_newer_confirmed(
            Some(&stored),
            CommandStatus::Confirmed,
            Some(&older),
            Some(&carried)
        ));
        let mut older_denied = receipt();
        older_denied.outcome = ReceiptOutcome::Denied;
        older_denied.checked_at = 110;
        assert!(stale_after_newer_confirmed(
            Some(&stored),
            CommandStatus::Denied,
            Some(&older_denied),
            Some(&carried)
        ));
        let identical = stored.clone();
        assert!(stale_after_newer_confirmed(
            Some(&stored),
            CommandStatus::Confirmed,
            Some(&identical),
            Some(&carried)
        ));
        assert!(stale_after_newer_confirmed(
            Some(&stored),
            CommandStatus::AwaitingOutcome,
            None,
            Some(&carried)
        ));
        assert!(stale_after_newer_confirmed(
            Some(&stored),
            CommandStatus::NotYetSent,
            None,
            Some(&carried)
        ));
        assert!(stale_after_newer_confirmed(
            Some(&stored),
            CommandStatus::Conflicted,
            None,
            Some(&carried)
        ));
    }

    #[test]
    fn stale_after_newer_confirmed_posts_when_case_missing_or_unconfirmed() {
        let mut stored = receipt();
        stored.checked_at = 200;
        let identical = stored.clone();
        assert!(!stale_after_newer_confirmed(
            Some(&stored),
            CommandStatus::Confirmed,
            Some(&identical),
            None
        ));
        assert!(!stale_after_newer_confirmed(
            Some(&stored),
            CommandStatus::Confirmed,
            Some(&identical),
            Some(&case())
        ));
        let mut mismatched = confirmed_case(&stored);
        mismatched.receipt_at = Some(110);
        assert!(!stale_after_newer_confirmed(
            Some(&stored),
            CommandStatus::Confirmed,
            Some(&identical),
            Some(&mismatched)
        ));
        let mut other_reason = confirmed_case(&stored);
        other_reason.receipt_reason = Some("later note".to_owned());
        assert!(!stale_after_newer_confirmed(
            Some(&stored),
            CommandStatus::Confirmed,
            Some(&identical),
            Some(&other_reason)
        ));
        assert!(case_carries_confirmed(
            Some(&confirmed_case(&stored)),
            &stored
        ));
        assert!(!case_carries_confirmed(None, &stored));
        assert!(!case_carries_confirmed(Some(&case()), &stored));
    }

    #[test]
    fn stale_unknown_and_older_receipt_noop_after_posted_before_case_carries_it() {
        let mut stored = receipt();
        stored.checked_at = 200;
        let mut older = receipt();
        older.checked_at = 110;
        let mut older_denied = receipt();
        older_denied.outcome = ReceiptOutcome::Denied;
        older_denied.checked_at = 110;
        assert!(stale_after_newer_confirmed(
            Some(&stored),
            CommandStatus::AwaitingOutcome,
            None,
            None
        ));
        assert!(stale_after_newer_confirmed(
            Some(&stored),
            CommandStatus::AwaitingOutcome,
            None,
            Some(&case())
        ));
        assert!(stale_after_newer_confirmed(
            Some(&stored),
            CommandStatus::Conflicted,
            None,
            None
        ));
        assert!(stale_after_newer_confirmed(
            Some(&stored),
            CommandStatus::Confirmed,
            Some(&older),
            None
        ));
        assert!(stale_after_newer_confirmed(
            Some(&stored),
            CommandStatus::Denied,
            Some(&older_denied),
            Some(&case())
        ));
        assert!(!stale_after_newer_confirmed(
            Some(&stored),
            CommandStatus::Confirmed,
            Some(&stored),
            None
        ));
    }

    #[test]
    fn submit_stale_unknown_and_older_noop_after_posted_before_case_carries_it() {
        let authority = authority();
        let assignment = AssignmentId::new("assignment-1").unwrap();
        let current = Some(AssignmentId::new("assignment-1").unwrap());
        let stored_binding = binding();
        let mut stored_receipt = receipt();
        stored_receipt.checked_at = 200;
        let unknown = transport(CommandStatus::AwaitingOutcome, None);
        assert!(submit_stale_after_posted(
            &authority,
            &assignment,
            current.as_ref(),
            &stored_binding,
            Some(&stored_receipt),
            &unknown,
            None
        ));
        assert!(submit_stale_after_posted(
            &authority,
            &assignment,
            current.as_ref(),
            &stored_binding,
            Some(&stored_receipt),
            &unknown,
            Some(&case())
        ));
        let mut older = receipt();
        older.checked_at = 110;
        assert!(submit_stale_after_posted(
            &authority,
            &assignment,
            current.as_ref(),
            &stored_binding,
            Some(&stored_receipt),
            &transport(CommandStatus::Confirmed, Some(older)),
            None
        ));
        assert!(!submit_stale_after_posted(
            &authority,
            &assignment,
            current.as_ref(),
            &stored_binding,
            Some(&stored_receipt),
            &transport(CommandStatus::Confirmed, Some(stored_receipt.clone())),
            None
        ));
        let mut other_authority = authority.clone();
        other_authority.user_id = UserId::new("user-other").unwrap();
        assert!(!submit_stale_after_posted(
            &other_authority,
            &assignment,
            current.as_ref(),
            &stored_binding,
            Some(&stored_receipt),
            &unknown,
            None
        ));
        let mut other_binding = binding();
        other_binding.branch_id = RecordId::new("branch-2").unwrap();
        assert!(!submit_stale_after_posted(
            &authority,
            &assignment,
            current.as_ref(),
            &other_binding,
            Some(&stored_receipt),
            &unknown,
            None
        ));
    }

    #[test]
    fn submit_stale_denies_revoked_assignment_and_foreign_case_receipt() {
        let authority = authority();
        let assignment = AssignmentId::new("assignment-1").unwrap();
        let current = Some(AssignmentId::new("assignment-1").unwrap());
        let stored_binding = binding();
        let mut stored_receipt = receipt();
        stored_receipt.checked_at = 200;
        let unknown = transport(CommandStatus::AwaitingOutcome, None);
        assert!(submit_assignment_current(&assignment, current.as_ref()));
        assert!(!submit_assignment_current(&assignment, None));
        assert!(submit_stale_after_posted(
            &authority,
            &assignment,
            current.as_ref(),
            &stored_binding,
            Some(&stored_receipt),
            &unknown,
            Some(&confirmed_case(&stored_receipt))
        ));
        assert!(!submit_stale_after_posted(
            &authority,
            &assignment,
            None,
            &stored_binding,
            Some(&stored_receipt),
            &unknown,
            None
        ));
        let reassigned = AssignmentId::new("assignment-2").unwrap();
        assert!(!submit_stale_after_posted(
            &authority,
            &assignment,
            Some(&reassigned),
            &stored_binding,
            Some(&stored_receipt),
            &unknown,
            None
        ));
        let mut foreign_case = confirmed_case(&stored_receipt);
        foreign_case.branch_id = Some("branch-2".to_owned());
        assert!(!submit_stale_after_posted(
            &authority,
            &assignment,
            current.as_ref(),
            &stored_binding,
            Some(&stored_receipt),
            &unknown,
            Some(&foreign_case)
        ));
        let mut foreign_assignee = confirmed_case(&stored_receipt);
        foreign_assignee.assignee = "user-other".to_owned();
        assert!(!submit_stale_after_posted(
            &authority,
            &assignment,
            current.as_ref(),
            &stored_binding,
            Some(&stored_receipt),
            &unknown,
            Some(&foreign_assignee)
        ));
    }

    #[test]
    fn stale_after_newer_confirmed_keeps_newer_conflicting_and_unstored_posting() {
        let mut stored = receipt();
        stored.checked_at = 200;
        let mut newer = receipt();
        newer.checked_at = 300;
        assert!(!stale_after_newer_confirmed(
            Some(&stored),
            CommandStatus::Confirmed,
            Some(&newer),
            None
        ));
        let mut same_at_denied = receipt();
        same_at_denied.outcome = ReceiptOutcome::Denied;
        same_at_denied.checked_at = 200;
        assert!(!stale_after_newer_confirmed(
            Some(&stored),
            CommandStatus::Denied,
            Some(&same_at_denied),
            None
        ));
        let mut same_at_other_reason = receipt();
        same_at_other_reason.checked_at = 200;
        same_at_other_reason.reason = Some("later note".to_owned());
        assert!(!stale_after_newer_confirmed(
            Some(&stored),
            CommandStatus::Confirmed,
            Some(&same_at_other_reason),
            None
        ));
        assert!(!stale_after_newer_confirmed(
            None,
            CommandStatus::AwaitingOutcome,
            None,
            None
        ));
        let mut denied_stored = receipt();
        denied_stored.outcome = ReceiptOutcome::Denied;
        denied_stored.checked_at = 200;
        let mut older = receipt();
        older.checked_at = 110;
        assert!(!stale_after_newer_confirmed(
            Some(&denied_stored),
            CommandStatus::Confirmed,
            Some(&older),
            None
        ));
        assert!(!stale_after_newer_confirmed(
            Some(&stored),
            CommandStatus::Confirmed,
            None,
            None
        ));
    }

    #[test]
    fn stale_after_newer_confirmed_noop_is_gated_by_current_ui_role() {
        let stored = binding();
        let mut lost_role = verify_actor();
        lost_role.permissions = Vec::new();
        assert!(!status_binding_matches(&lost_role, &stored, "cmd-1", 300));
        assert!(status_binding_matches(&verify_actor(), &stored, "cmd-1", 300));
        let mut confirmed = receipt();
        confirmed.checked_at = 200;
        assert!(stale_after_newer_confirmed(
            Some(&confirmed),
            CommandStatus::AwaitingOutcome,
            None,
            Some(&confirmed_case(&confirmed))
        ));
    }

    #[test]
    fn case_owner_scope_matches_only_binding_owner() {
        let stored = binding();
        assert!(case_owner_matches(&stored, &case()));
        let mut other_branch = case();
        other_branch.branch_id = Some("branch-2".to_owned());
        assert!(!case_owner_matches(&stored, &other_branch));
        let mut unbranched = case();
        unbranched.branch_id = None;
        assert!(!case_owner_matches(&stored, &unbranched));
        let mut other_assignee = case();
        other_assignee.assignee = "user-other".to_owned();
        assert!(!case_owner_matches(&stored, &other_assignee));
        let mut other_company = case();
        other_company.company_id = "company-2".to_owned();
        assert!(!case_owner_matches(&stored, &other_company));
        let mut other_pair = case();
        other_pair.pair_id = "pair-2".to_owned();
        assert!(!case_owner_matches(&stored, &other_pair));
        let mut other_command = case();
        other_command.command_id = "cmd-2".to_owned();
        assert!(!case_owner_matches(&stored, &other_command));
    }

    #[test]
    fn submit_agreement_accepts_matching_late_reply_and_open_uncertainty() {
        let stored = binding();
        assert!(submit_agreement_matches(
            &stored,
            &transport(CommandStatus::Confirmed, Some(receipt()))
        ));
        assert!(submit_agreement_matches(
            &stored,
            &transport(CommandStatus::AwaitingOutcome, None)
        ));
        assert!(submit_agreement_matches(
            &stored,
            &transport(CommandStatus::Conflicted, None)
        ));
    }

    #[test]
    fn submit_agreement_rejects_mismatched_late_reply_before_stale_noop() {
        let stored = binding();
        let mut disagreed = receipt();
        disagreed.outcome = ReceiptOutcome::Denied;
        assert!(!submit_agreement_matches(
            &stored,
            &transport(CommandStatus::Confirmed, Some(disagreed))
        ));
        let mut stale_pair = receipt();
        stale_pair.pair_id = RecordId::new("pair-2").unwrap();
        assert!(!submit_agreement_matches(
            &stored,
            &transport(CommandStatus::Confirmed, Some(stale_pair))
        ));
        let mut other_command = receipt();
        other_command.command_id = "cmd-2".to_owned();
        assert!(!submit_agreement_matches(
            &stored,
            &transport(CommandStatus::Confirmed, Some(other_command))
        ));
        let mut changed_receipt_hash = receipt();
        changed_receipt_hash.payload_hash = "hash-pos-2".to_owned();
        assert!(!submit_agreement_matches(
            &stored,
            &transport(CommandStatus::Confirmed, Some(changed_receipt_hash))
        ));
        let mut changed_outcome = transport(CommandStatus::Confirmed, Some(receipt()));
        changed_outcome.payload_hash = "hash-pos-2".to_owned();
        assert!(!submit_agreement_matches(&stored, &changed_outcome));
        assert!(!submit_agreement_matches(
            &stored,
            &transport(CommandStatus::Confirmed, None)
        ));
        assert!(!submit_agreement_matches(
            &stored,
            &transport(CommandStatus::Denied, None)
        ));
        let mut posted = receipt();
        posted.checked_at = 200;
        let mut late = receipt();
        late.pair_id = RecordId::new("pair-2").unwrap();
        late.checked_at = 110;
        assert!(stale_after_newer_confirmed(
            Some(&posted),
            CommandStatus::Confirmed,
            Some(&late),
            Some(&confirmed_case(&posted))
        ));
        assert!(!submit_agreement_matches(
            &stored,
            &transport(CommandStatus::Confirmed, Some(late))
        ));
    }

    #[test]
    fn submit_gate_blocks_foreign_case_and_non_original_caller() {
        let stored = binding();
        assert!(!submit_foreign_case(&stored, None));
        assert!(!submit_foreign_case(&stored, Some(&case())));
        let mut foreign_branch = case();
        foreign_branch.branch_id = Some("branch-2".to_owned());
        assert!(submit_foreign_case(&stored, Some(&foreign_branch)));
        let mut foreign_assignee = case();
        foreign_assignee.assignee = "user-other".to_owned();
        assert!(submit_foreign_case(&stored, Some(&foreign_assignee)));
        let mut foreign_company = case();
        foreign_company.company_id = "company-2".to_owned();
        assert!(submit_foreign_case(&stored, Some(&foreign_company)));
        let authority = authority();
        assert!(submit_stored_matches(&authority, &stored, "cmd-1"));
        assert!(!submit_stored_matches(&authority, &stored, "cmd-2"));
        let mut other_authority = authority.clone();
        other_authority.user_id = UserId::new("user-other").unwrap();
        assert!(!submit_stored_matches(&other_authority, &stored, "cmd-1"));
        let mut other_branch_authority = authority.clone();
        other_branch_authority.branch_id = RecordId::new("branch-2").unwrap();
        assert!(!submit_stored_matches(
            &other_branch_authority,
            &stored,
            "cmd-1"
        ));
        let mut other_holding_authority = authority;
        other_holding_authority.holding_id = HoldingId::new("holding-2").unwrap();
        assert!(!submit_stored_matches(
            &other_holding_authority,
            &stored,
            "cmd-1"
        ));
    }

    #[test]
    fn duplicate_unresolved_noops_only_when_case_open_and_outcome_unresolved() {
        assert!(duplicate_unresolved(
            Some(&case()),
            CommandStatus::AwaitingOutcome,
            None
        ));
        assert!(duplicate_unresolved(
            Some(&case()),
            CommandStatus::Conflicted,
            None
        ));
        assert!(duplicate_unresolved(
            Some(&case()),
            CommandStatus::NotYetSent,
            None
        ));
        assert!(!duplicate_unresolved(
            None,
            CommandStatus::AwaitingOutcome,
            None
        ));
        assert!(!duplicate_unresolved(
            Some(&confirmed_case(&receipt())),
            CommandStatus::AwaitingOutcome,
            None
        ));
        assert!(!duplicate_unresolved(
            Some(&case()),
            CommandStatus::Confirmed,
            Some(&receipt())
        ));
        assert!(!duplicate_unresolved(
            Some(&case()),
            CommandStatus::Denied,
            Some(&receipt())
        ));
        assert!(!duplicate_unresolved(
            Some(&case()),
            CommandStatus::Confirmed,
            None
        ));
        assert!(!duplicate_unresolved(
            Some(&case()),
            CommandStatus::Denied,
            None
        ));
    }

    #[test]
    fn submit_duplicate_unresolved_gated_by_current_assignment_and_owner() {
        let authority = authority();
        let assignment = AssignmentId::new("assignment-1").unwrap();
        let current = Some(AssignmentId::new("assignment-1").unwrap());
        let stored_binding = binding();
        let unknown = transport(CommandStatus::AwaitingOutcome, None);
        assert!(submit_duplicate_unresolved(
            &authority,
            &assignment,
            current.as_ref(),
            &stored_binding,
            &unknown,
            Some(&case())
        ));
        assert!(!submit_duplicate_unresolved(
            &authority,
            &assignment,
            None,
            &stored_binding,
            &unknown,
            Some(&case())
        ));
        let reassigned = AssignmentId::new("assignment-2").unwrap();
        assert!(!submit_duplicate_unresolved(
            &authority,
            &assignment,
            Some(&reassigned),
            &stored_binding,
            &unknown,
            Some(&case())
        ));
        let mut other_authority = authority.clone();
        other_authority.user_id = UserId::new("user-other").unwrap();
        assert!(!submit_duplicate_unresolved(
            &other_authority,
            &assignment,
            current.as_ref(),
            &stored_binding,
            &unknown,
            Some(&case())
        ));
        let mut foreign_case = case();
        foreign_case.branch_id = Some("branch-2".to_owned());
        assert!(!submit_duplicate_unresolved(
            &authority,
            &assignment,
            current.as_ref(),
            &stored_binding,
            &unknown,
            Some(&foreign_case)
        ));
        assert!(!submit_duplicate_unresolved(
            &authority,
            &assignment,
            current.as_ref(),
            &stored_binding,
            &unknown,
            None
        ));
        assert!(!submit_duplicate_unresolved(
            &authority,
            &assignment,
            current.as_ref(),
            &stored_binding,
            &transport(CommandStatus::Confirmed, Some(receipt())),
            Some(&case())
        ));
    }
}
