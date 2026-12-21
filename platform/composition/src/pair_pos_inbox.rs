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
            } else if error.code == FACTS_INVALID {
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
        && binding.company_id == actor.company_id
        && binding.holding_id == actor.holding_id
        && actor.branch_id.as_ref() == Some(&binding.branch_id)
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

fn status_assignment_current(
    actor: &PosPairVerifyActor,
    current: Option<&AssignmentId>,
) -> bool {
    current == Some(&actor.assignment_id)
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
    if !case_carries_confirmed(case, stored) {
        return false;
    }
    match receipt {
        Some(incoming) => {
            incoming.checked_at < stored.checked_at
                || (incoming.checked_at == stored.checked_at
                    && incoming.outcome.status() == CommandStatus::Confirmed
                    && incoming.reason == stored.reason)
        }
        None => matches!(
            status,
            CommandStatus::NotYetSent
                | CommandStatus::AwaitingOutcome
                | CommandStatus::Conflicted
        ),
    }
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
    if !status_assignment_current(actor, current.as_ref()) {
        return InboxSyncOutcome::skipped_no_unique_assignment(&outcome.command_id);
    }
    if !outcome_verified(
        &stored,
        &outcome.command_id,
        &outcome.payload_hash,
        outcome.status,
        outcome.receipt.as_ref(),
    ) {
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
    let inbox_actor = status_actor(actor, now);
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
    if stale_after_newer_confirmed(
        stored_receipt.as_ref(),
        outcome.status,
        outcome.receipt.as_ref(),
        inbox_case.as_ref(),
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
        let mut other_company = binding();
        other_company.company_id = CompanyId::new("company-2").unwrap();
        assert!(!status_binding_matches(&actor, &other_company, "cmd-1", 300));
        let mut other_holding = binding();
        other_holding.holding_id = HoldingId::new("holding-2").unwrap();
        assert!(!status_binding_matches(&actor, &other_holding, "cmd-1", 300));
        let mut other_branch = binding();
        other_branch.branch_id = RecordId::new("branch-2").unwrap();
        assert!(!status_binding_matches(&actor, &other_branch, "cmd-1", 300));
        let mut unbranched = verify_actor();
        unbranched.branch_id = None;
        assert!(!status_binding_matches(&unbranched, &stored, "cmd-1", 300));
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
    fn status_action_denies_revoked_or_reassigned_assignment() {
        let actor = verify_actor();
        let same = AssignmentId::new("assignment-1").unwrap();
        let other = AssignmentId::new("assignment-2").unwrap();
        assert!(status_assignment_current(&actor, Some(&same)));
        assert!(!status_assignment_current(&actor, None));
        assert!(!status_assignment_current(&actor, Some(&other)));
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
        let mut older = receipt();
        older.checked_at = 110;
        assert!(!stale_after_newer_confirmed(
            Some(&stored),
            CommandStatus::Confirmed,
            Some(&identical),
            None
        ));
        assert!(!stale_after_newer_confirmed(
            Some(&stored),
            CommandStatus::Confirmed,
            Some(&older),
            None
        ));
        assert!(!stale_after_newer_confirmed(
            Some(&stored),
            CommandStatus::AwaitingOutcome,
            None,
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
        assert!(!stale_after_newer_confirmed(
            Some(&confirmed),
            CommandStatus::AwaitingOutcome,
            None,
            None
        ));
    }
}
