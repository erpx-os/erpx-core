use crate::domain::field_sharing::{
    AppGrantBatch, AppGrantBatchOutcome, CommandEnvelope, CommandInput, CommandCallerBinding, CommandIntent,
    CommandReceipt, CommandStatus, DEFAULT_FIELD_ID, DecidePair, DetachApproval, DetachClearance, DetachWorkItem,
    FieldAccess, FieldAccessGrant, FieldRevocationTombstone, FieldSharingKey, FieldSharingPolicy,
    InstallationPair, PairAppGrant, PairDirection, ProjectedField, ProposePair, PublicationRegistry,
    ReceiptOutcome, RevocationScope, SharingDecision, SnapshotFreshness, TransportReply,
    admit_field_write, admits,
    app_grant_batch_digest, app_grant_idempotency_conflict, apply_app_grant_batch, assess_freshness,
    caller_binding_required, command_payload_hash_targeted, cross_company_forbidden,
    decide_field_sharing,
    detach_revision_stale, field_not_registered, field_policy_stale, field_publication_invalid,
    field_revoked, field_write_denied, pair_expired, pair_revision_stale, pending_tombstones_since,
    project_publication, propose_pair, require_field_not_revoked_for_key, require_offline_grant,
    resolve_field_policy,
    transport_command_not_found, transport_invalid, validate_field_sharing_register,
    validate_revocation_tombstones,
};
use crate::domain::effective_authority::AuthorizedWorkContext;
use crate::domain::permission_catalog::PermissionCatalog;
use crate::domain::workflow_access::WorkflowOfflineGrant;
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, HoldingId, RecordId, UserId,
};
use std::future::Future;
use std::pin::Pin;
use std::time::Instant;

pub type PairFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait InstallationPairRepository {
    type Error: From<BusinessError>;

    fn load_pair<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Option<InstallationPair>, Self::Error>;

    fn load_policies<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<FieldSharingPolicy>, Self::Error>;

    fn save_pair<'a>(
        &'a mut self,
        pair: &'a InstallationPair,
    ) -> PairFuture<'a, InstallationPair, Self::Error>;

    fn load_revocation_tombstones<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<FieldRevocationTombstone>, Self::Error> {
        Box::pin(async move {
            let _ = pair_id;
            Err(revocation_register_unsupported().into())
        })
    }

    fn load_detach_open_work<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<DetachWorkItem>, Self::Error> {
        Box::pin(async move {
            let _ = pair_id;
            Err(detach_open_work_unsupported().into())
        })
    }

    fn load_detach_successor_proof<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, DetachSuccessorProof, Self::Error> {
        Box::pin(async move {
            let _ = pair_id;
            Err(detach_successor_proof_unsupported().into())
        })
    }
}

fn pair_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "INSTALLATION_PAIR_NOT_FOUND",
        "Installation pair not found for this Company.",
    )
}

fn detach_open_work_unsupported() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "DETACH_OPEN_WORK_UNSUPPORTED",
        "This repository cannot load detachment open work.",
    )
}

fn detach_successor_proof_unsupported() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "DETACH_SUCCESSOR_PROOF_UNSUPPORTED",
        "This repository cannot load the successor permission proof for detachment.",
    )
}

fn detach_successor_proof_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "DETACH_SUCCESSOR_PROOF_INVALID",
        "The successor permission proof does not match this detachment approval.",
    )
}

fn revocation_register_unsupported() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "FIELD_REVOCATION_UNSUPPORTED",
        "This repository cannot load field revocation tombstones.",
    )
}

pub fn require_pair_current(pair: &InstallationPair, now: i64) -> Result<(), BusinessError> {
    pair.require_active()?;
    if pair.expires_at.is_some_and(|expiry| now >= expiry) {
        return Err(pair_expired());
    }
    Ok(())
}

fn current_decision(
    pair: &InstallationPair,
    policies: &[FieldSharingPolicy],
    tombstones: &[FieldRevocationTombstone],
    key: &FieldSharingKey,
    purpose: &str,
    grant_revision: &str,
    now: i64,
) -> Result<SharingDecision, BusinessError> {
    let decision = decide_field_sharing(pair, policies, key, purpose, grant_revision, now)?;
    let policy = resolve_field_policy(policies, &pair.id, key)?.ok_or_else(field_not_registered)?;
    require_field_not_revoked_for_key(tombstones, policy, key)?;
    Ok(decision)
}

pub fn require_intent_current(
    pair: &InstallationPair,
    intent: &CommandIntent,
    policies: &[FieldSharingPolicy],
    tombstones: &[FieldRevocationTombstone],
    now: i64,
) -> Result<(), BusinessError> {
    require_pair_current(pair, now)?;
    if intent.pair_id != pair.id || intent.company_id != pair.company_id {
        return Err(cross_company_forbidden());
    }
    if intent.grant_revision != pair.grant_revision {
        return Err(field_policy_stale());
    }
    for field in &intent.fields {
        let decision = current_decision(
            pair,
            policies,
            tombstones,
            &field.key,
            &intent.purpose,
            &intent.grant_revision,
            now,
        )?;
        if matches!(decision, SharingDecision::ShareMasked) != field.masked {
            return Err(field_not_registered());
        }
    }
    Ok(())
}

fn resolved_access<'a>(
    access_grants: &'a [FieldAccessGrant],
    key: &FieldSharingKey,
) -> Option<&'a FieldAccessGrant> {
    if let Some(grant) = access_grants.iter().find(|grant| grant.key == *key) {
        return Some(grant);
    }
    let mut matched = access_grants.iter().filter(|grant| {
        grant.key.field_id == DEFAULT_FIELD_ID
            && grant.key.app_id == key.app_id
            && grant.key.module_id == key.module_id
            && grant.key.record_type == key.record_type
    });
    match (matched.next(), matched.next()) {
        (Some(grant), None) => Some(grant),
        _ => None,
    }
}

fn hq_ceiling<'a>(
    pair: &InstallationPair,
    policies: &'a [FieldSharingPolicy],
    tombstones: &[FieldRevocationTombstone],
    access_grants: &'a [FieldAccessGrant],
    key: &FieldSharingKey,
    purpose: &str,
    now: i64,
) -> Option<(&'a FieldSharingPolicy, &'a FieldAccess)> {
    let ceiling_key = FieldSharingKey {
        app_id: key.app_id.clone(),
        module_id: key.module_id.clone(),
        record_type: key.record_type.clone(),
        field_id: DEFAULT_FIELD_ID.to_owned(),
    };
    let mut matched = policies
        .iter()
        .filter(|policy| policy.pair_id == pair.id && policy.key() == ceiling_key);
    let ceiling_policy = match (matched.next(), matched.next()) {
        (Some(policy), None) => policy,
        _ => return None,
    };
    if decide_field_sharing(
        pair,
        std::slice::from_ref(ceiling_policy),
        key,
        purpose,
        &pair.grant_revision,
        now,
    )
    .is_err()
    {
        return None;
    }
    if require_field_not_revoked_for_key(tombstones, ceiling_policy, key).is_err() {
        return None;
    }
    let mut access = access_grants
        .iter()
        .filter(|grant| grant.key == ceiling_key);
    let ceiling_access = match (access.next(), access.next()) {
        (Some(grant), None) => &grant.access,
        _ => return None,
    };
    Some((ceiling_policy, ceiling_access))
}

fn admit_projected_write(
    pair: &InstallationPair,
    policies: &[FieldSharingPolicy],
    tombstones: &[FieldRevocationTombstone],
    access_grants: &[FieldAccessGrant],
    purpose: &str,
    field: &ProjectedField<i64>,
    now: i64,
) -> Result<(), BusinessError> {
    let policy =
        resolve_field_policy(policies, &pair.id, &field.key)?.ok_or_else(field_not_registered)?;
    require_field_not_revoked_for_key(tombstones, policy, &field.key)?;
    let grant = resolved_access(access_grants, &field.key).ok_or_else(field_write_denied)?;
    admit_field_write(
        pair,
        policy,
        &grant.access,
        field.value,
        &pair.grant_revision,
        now,
    )?;
    if policy.key() == field.key {
        if let Some((ceiling_policy, ceiling_access)) = hq_ceiling(
            pair,
            policies,
            tombstones,
            access_grants,
            &field.key,
            purpose,
            now,
        ) {
            admit_field_write(
                pair,
                ceiling_policy,
                ceiling_access,
                field.value,
                &pair.grant_revision,
                now,
            )?;
        }
    }
    Ok(())
}

pub async fn propose_installation_pair<R: InstallationPairRepository>(
    repository: &mut R,
    input: ProposePair,
) -> Result<InstallationPair, R::Error> {
    let pair = propose_pair(input)?;
    repository.save_pair(&pair).await
}

pub async fn decide_installation_pair<R: InstallationPairRepository>(
    repository: &mut R,
    pair_id: &str,
    decide: &DecidePair,
    now: i64,
) -> Result<InstallationPair, R::Error> {
    let mut pair = repository
        .load_pair(pair_id)
        .await?
        .ok_or_else(pair_not_found)?;
    pair.activate(decide, now)?;
    repository.save_pair(&pair).await
}

pub async fn suspend_installation_pair<R: InstallationPairRepository>(
    repository: &mut R,
    pair_id: &str,
    expected_version: i64,
) -> Result<InstallationPair, R::Error> {
    let mut pair = repository
        .load_pair(pair_id)
        .await?
        .ok_or_else(pair_not_found)?;
    pair.suspend(expected_version)?;
    repository.save_pair(&pair).await
}

pub async fn resume_installation_pair<R: InstallationPairRepository>(
    repository: &mut R,
    pair_id: &str,
    expected_version: i64,
    now: i64,
) -> Result<InstallationPair, R::Error> {
    let mut pair = repository
        .load_pair(pair_id)
        .await?
        .ok_or_else(pair_not_found)?;
    pair.resume(expected_version, now)?;
    repository.save_pair(&pair).await
}

pub async fn revoke_installation_pair<R: InstallationPairRepository>(
    repository: &mut R,
    pair_id: &str,
    expected_version: i64,
    now: i64,
) -> Result<InstallationPair, R::Error> {
    let mut pair = repository
        .load_pair(pair_id)
        .await?
        .ok_or_else(pair_not_found)?;
    pair.revoke(expected_version, now)?;
    repository.save_pair(&pair).await
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetachSuccessorProof {
    pub pair_id: RecordId,
    pub pair_version: i64,
    pub agreement_ref: String,
    pub grant_revision: String,
    pub branch_approver_person_id: String,
    pub branch_approver_user_id: UserId,
    pub centre_approver_person_id: String,
    pub centre_approver_user_id: UserId,
    pub manifest_ref: String,
    pub rollback_plan_ref: String,
    pub replacement_sign_in_approved: bool,
    pub verified_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetachWithClearanceOutcome {
    pub pair: InstallationPair,
    pub clearance: DetachClearance,
}

const DETACH_SUCCESSOR_PROOF_MAX_AGE_MS: i64 = 86_400_000;

fn successor_proof_text(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
        && !value.chars().any(char::is_whitespace)
}

fn require_detach_successor_proof(
    pair: &InstallationPair,
    approval: &DetachApproval,
    proof: &DetachSuccessorProof,
    expected_version: i64,
    now: i64,
) -> Result<(), BusinessError> {
    if proof.pair_id != pair.id {
        return Err(detach_successor_proof_invalid());
    }
    if proof.pair_version != pair.version {
        return Err(pair_revision_stale());
    }
    if expected_version != pair.version {
        return Err(pair_revision_stale());
    }
    if proof.grant_revision != pair.grant_revision
        || proof.grant_revision != approval.grant_revision
    {
        return Err(detach_revision_stale());
    }
    if proof.agreement_ref != pair.agreement_ref
        || !successor_proof_text(&proof.agreement_ref)
        || !successor_proof_text(&pair.agreement_ref)
    {
        return Err(detach_successor_proof_invalid());
    }
    if proof.manifest_ref != approval.manifest_ref
        || proof.rollback_plan_ref != approval.rollback_plan_ref
        || !successor_proof_text(&proof.manifest_ref)
        || !successor_proof_text(&proof.rollback_plan_ref)
        || proof.manifest_ref == proof.rollback_plan_ref
    {
        return Err(detach_successor_proof_invalid());
    }
    if !proof.replacement_sign_in_approved
        || proof.branch_approver_person_id != approval.branch_approver_person_id
        || proof.branch_approver_user_id != approval.branch_approver_user_id
        || proof.centre_approver_person_id != approval.centre_approver_person_id
        || proof.centre_approver_user_id != approval.centre_approver_user_id
        || !successor_proof_text(&proof.branch_approver_person_id)
        || !successor_proof_text(&proof.centre_approver_person_id)
        || proof.branch_approver_person_id == proof.centre_approver_person_id
        || proof.branch_approver_user_id == proof.centre_approver_user_id
        || proof.branch_approver_person_id == pair.initiator_person_id
        || proof.centre_approver_person_id == pair.initiator_person_id
        || proof.branch_approver_user_id == pair.initiator_user_id
        || proof.centre_approver_user_id == pair.initiator_user_id
        || proof.verified_at <= 0
        || proof.verified_at < pair.proposed_at
        || proof.verified_at > now
        || now.saturating_sub(proof.verified_at) > DETACH_SUCCESSOR_PROOF_MAX_AGE_MS
    {
        return Err(detach_successor_proof_invalid());
    }
    Ok(())
}

pub async fn detach_installation_pair_with_clearance<R: InstallationPairRepository>(
    repository: &mut R,
    pair_id: &str,
    expected_version: i64,
    approval: &DetachApproval,
    now: i64,
) -> Result<DetachWithClearanceOutcome, R::Error> {
    approval.validate()?;
    let mut pair = repository
        .load_pair(pair_id)
        .await?
        .ok_or_else(pair_not_found)?;
    let work_items = repository.load_detach_open_work(pair.id.as_str()).await?;
    let proof = repository
        .load_detach_successor_proof(pair.id.as_str())
        .await?;
    require_detach_successor_proof(&pair, approval, &proof, expected_version, now)?;
    let clearance = pair.detach_with_clearance(expected_version, &work_items, approval, now)?;
    let saved = repository.save_pair(&pair).await?;
    Ok(DetachWithClearanceOutcome {
        pair: saved,
        clearance,
    })
}

pub async fn field_sharing_decision<R: InstallationPairRepository>(
    repository: &mut R,
    pair_id: &str,
    key: &FieldSharingKey,
    purpose: &str,
    grant_revision: &str,
    now: i64,
) -> Result<SharingDecision, R::Error> {
    let pair = repository
        .load_pair(pair_id)
        .await?
        .ok_or_else(pair_not_found)?;
    let policies = repository.load_policies(pair_id).await?;
    let tombstones = repository
        .load_revocation_tombstones(pair.id.as_str())
        .await?;
    current_decision(
        &pair,
        &policies,
        &tombstones,
        key,
        purpose,
        grant_revision,
        now,
    )
    .map_err(Into::into)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthoritativeRevocationSnapshot {
    pub pair: InstallationPair,
    pub complete_high_water_at: i64,
    pub tombstones: Vec<FieldRevocationTombstone>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoreBarrierRequest {
    pub pair_id: RecordId,
    pub holding_id: HoldingId,
    pub company_id: CompanyId,
    pub backup_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoreBarrierReceipt {
    pub pair_id: RecordId,
    pub backup_at: i64,
    pub source_high_water_at: i64,
    pub pending_count: usize,
    pub applied_count: usize,
    pub already_present_count: usize,
    pub pair_reconciled: bool,
}

pub trait RestoreBarrierRepository {
    type Error: From<BusinessError>;

    fn load_pair<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Option<InstallationPair>, Self::Error>;

    fn load_policies<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<FieldSharingPolicy>, Self::Error>;

    fn load_restored_tombstones<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<FieldRevocationTombstone>, Self::Error>;

    fn load_authoritative_snapshot<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, AuthoritativeRevocationSnapshot, Self::Error>;

    fn record_tombstone<'a>(
        &'a mut self,
        tombstone: &'a FieldRevocationTombstone,
    ) -> PairFuture<'a, FieldRevocationTombstone, Self::Error>;

    fn save_restored_pair<'a>(
        &'a mut self,
        pair: &'a InstallationPair,
    ) -> PairFuture<'a, InstallationPair, Self::Error>;
}

fn restore_scope_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "RESTORE_BARRIER_SCOPE_MISMATCH",
        "The restored pair does not match the requested pair and tenant scope.",
    )
}

fn restore_incomplete() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "RESTORE_BARRIER_INCOMPLETE",
        "The authoritative revocation source is not complete for this restore.",
    )
}

fn restore_pending() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "RESTORE_BARRIER_PENDING",
        "Pending revocations after the backup have not been re-applied yet.",
    )
}

fn restore_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "RESTORE_BARRIER_CONFLICT",
        "The restored revocation register conflicts with the authoritative source.",
    )
}

fn restore_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "RESTORE_BARRIER_INVALID",
        "Review the restore backup time and try again.",
    )
}

fn tombstone_key(
    tombstone: &FieldRevocationTombstone,
) -> (RecordId, RevocationScope, Option<i64>) {
    (
        tombstone.pair_id.clone(),
        tombstone.scope.clone(),
        tombstone.field_version,
    )
}

fn restore_receipt(
    request: &RestoreBarrierRequest,
    snapshot: &AuthoritativeRevocationSnapshot,
    pending_count: usize,
    applied_count: usize,
    already_present_count: usize,
    pair_reconciled: bool,
) -> RestoreBarrierReceipt {
    RestoreBarrierReceipt {
        pair_id: request.pair_id.clone(),
        backup_at: request.backup_at,
        source_high_water_at: snapshot.complete_high_water_at,
        pending_count,
        applied_count,
        already_present_count,
        pair_reconciled,
    }
}

struct RestoreState {
    pair: InstallationPair,
    snapshot: AuthoritativeRevocationSnapshot,
    tombstones: Vec<FieldRevocationTombstone>,
}

async fn load_restore_state<R: RestoreBarrierRepository>(
    repository: &mut R,
    request: &RestoreBarrierRequest,
    now: i64,
) -> Result<RestoreState, R::Error> {
    if request.backup_at <= 0 || request.backup_at > now {
        return Err(restore_invalid().into());
    }
    let pair = repository
        .load_pair(request.pair_id.as_str())
        .await?
        .ok_or_else(pair_not_found)?;
    if pair.id != request.pair_id
        || pair.holding_id != request.holding_id
        || pair.company_id != request.company_id
    {
        return Err(restore_scope_mismatch().into());
    }
    let policies = repository.load_policies(pair.id.as_str()).await?;
    validate_field_sharing_register(&policies)?;
    if policies.iter().any(|row| row.pair_id != pair.id) {
        return Err(restore_scope_mismatch().into());
    }
    let tombstones = repository
        .load_restored_tombstones(pair.id.as_str())
        .await?;
    validate_revocation_tombstones(&tombstones)?;
    if tombstones.iter().any(|row| row.pair_id != pair.id) {
        return Err(restore_scope_mismatch().into());
    }
    let snapshot = repository
        .load_authoritative_snapshot(pair.id.as_str())
        .await?;
    validate_revocation_tombstones(&snapshot.tombstones)?;
    let source = &snapshot.pair;
    if source.id != pair.id
        || source.holding_id != request.holding_id
        || source.company_id != request.company_id
        || source.initiator_company_id != pair.initiator_company_id
        || source.peer_company_id != pair.peer_company_id
        || source.initiator_installation_id != pair.initiator_installation_id
        || source.peer_installation_id != pair.peer_installation_id
        || source.peer_fingerprint != pair.peer_fingerprint
        || source.agreement_ref != pair.agreement_ref
        || source.grant_revision != pair.grant_revision
        || source.initiator_person_id != pair.initiator_person_id
        || source.initiator_user_id != pair.initiator_user_id
        || source.proposed_at != pair.proposed_at
        || snapshot
            .tombstones
            .iter()
            .any(|row| row.pair_id != pair.id)
    {
        return Err(restore_scope_mismatch().into());
    }
    let high_water = snapshot.complete_high_water_at;
    let greatest_revoked = snapshot
        .tombstones
        .iter()
        .map(|row| row.revoked_at)
        .max()
        .unwrap_or(0);
    if high_water <= 0
        || high_water < request.backup_at
        || high_water < greatest_revoked
        || source.version < pair.version
    {
        return Err(restore_incomplete().into());
    }
    let pair_tombstone = snapshot
        .tombstones
        .iter()
        .find(|row| row.scope == RevocationScope::Pair);
    if source.state.is_terminal() {
        let bound = matches!(
            (source.terminal_at, pair_tombstone),
            (Some(at), Some(row))
                if at == row.revoked_at && row.grant_revision == source.grant_revision
        );
        if !bound {
            return Err(restore_incomplete().into());
        }
    } else if pair_tombstone.is_some() {
        return Err(restore_incomplete().into());
    }
    if pair.state.is_terminal() && pair.state != source.state {
        return Err(restore_conflict().into());
    }
    Ok(RestoreState {
        pair,
        snapshot,
        tombstones,
    })
}

pub async fn require_restored_state_current<R: RestoreBarrierRepository>(
    repository: &mut R,
    request: &RestoreBarrierRequest,
    now: i64,
) -> Result<RestoreBarrierReceipt, R::Error> {
    let state = load_restore_state(repository, request, now).await?;
    let pending = pending_tombstones_since(&state.snapshot.tombstones, request.backup_at)?;
    if state.pair.state != state.snapshot.pair.state
        || pending
            .iter()
            .any(|row| !state.tombstones.contains(row))
    {
        return Err(restore_pending().into());
    }
    Ok(restore_receipt(
        request,
        &state.snapshot,
        pending.len(),
        0,
        pending.len(),
        false,
    ))
}

pub async fn reapply_pending_revocations_after_restore<R: RestoreBarrierRepository>(
    repository: &mut R,
    request: &RestoreBarrierRequest,
    now: i64,
) -> Result<RestoreBarrierReceipt, R::Error> {
    let mut state = load_restore_state(repository, request, now).await?;
    let pending = pending_tombstones_since(&state.snapshot.tombstones, request.backup_at)?;
    let mut applied_count = 0;
    let mut already_present_count = 0;
    let mut pair_reconciled = false;
    if state.pair.state != state.snapshot.pair.state {
        if state.pair.state.is_terminal()
            || state.snapshot.pair.version <= state.pair.version
        {
            return Err(restore_conflict().into());
        }
        let mut reconciled = state.pair.clone();
        reconciled.state = state.snapshot.pair.state;
        reconciled.version = state.snapshot.pair.version;
        reconciled.peer_approver_person_id =
            state.snapshot.pair.peer_approver_person_id.clone();
        reconciled.peer_approver_user_id = state.snapshot.pair.peer_approver_user_id.clone();
        reconciled.effective_at = state.snapshot.pair.effective_at;
        reconciled.expires_at = state.snapshot.pair.expires_at;
        reconciled.decided_at = state.snapshot.pair.decided_at;
        reconciled.terminal_at = state.snapshot.pair.terminal_at;
        let saved = repository.save_restored_pair(&reconciled).await?;
        if saved.state != reconciled.state
            || saved.version != reconciled.version
            || saved.terminal_at != reconciled.terminal_at
        {
            return Err(restore_conflict().into());
        }
        state.pair = saved;
        pair_reconciled = true;
    }
    for tombstone in &pending {
        let key = tombstone_key(tombstone);
        if let Some(existing) = state
            .tombstones
            .iter()
            .find(|row| tombstone_key(row) == key)
        {
            if existing != tombstone {
                return Err(restore_conflict().into());
            }
            already_present_count += 1;
            continue;
        }
        let stored = repository.record_tombstone(tombstone).await?;
        if stored != *tombstone {
            return Err(restore_conflict().into());
        }
        state.tombstones.push(stored);
        applied_count += 1;
    }
    let readback = repository
        .load_restored_tombstones(request.pair_id.as_str())
        .await?;
    validate_revocation_tombstones(&readback)?;
    let readback_pair = repository
        .load_pair(request.pair_id.as_str())
        .await?
        .ok_or_else(pair_not_found)?;
    if pending.iter().any(|row| !readback.contains(row))
        || readback_pair.state != state.snapshot.pair.state
    {
        return Err(restore_incomplete().into());
    }
    Ok(restore_receipt(
        request,
        &state.snapshot,
        pending.len(),
        applied_count,
        already_present_count,
        pair_reconciled,
    ))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppGrantBatchReceipt {
    pub key: String,
    pub digest: String,
    pub outcome: AppGrantBatchOutcome,
}

pub trait PairAppGrantRepository {
    type Error: From<BusinessError>;

    fn load_pair<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Option<InstallationPair>, Self::Error>;

    fn load_app_grants<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<PairAppGrant>, Self::Error>;

    fn save_app_grants<'a>(
        &'a mut self,
        pair_id: &'a str,
        grants: &'a [PairAppGrant],
    ) -> PairFuture<'a, (), Self::Error>;

    fn load_app_grant_receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> PairFuture<'a, Option<AppGrantBatchReceipt>, Self::Error>;

    fn save_app_grant_receipt<'a>(
        &'a mut self,
        receipt: &'a AppGrantBatchReceipt,
    ) -> PairFuture<'a, (), Self::Error>;

    fn load_revocation_tombstones<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<FieldRevocationTombstone>, Self::Error> {
        Box::pin(async move {
            let _ = pair_id;
            Err(revocation_register_unsupported().into())
        })
    }
}

pub async fn apply_pair_app_grant_batch<R: PairAppGrantRepository>(
    repository: &mut R,
    catalog: &PermissionCatalog,
    batch: &AppGrantBatch,
    now: i64,
) -> Result<AppGrantBatchOutcome, R::Error> {
    let digest = app_grant_batch_digest(batch)?;
    let pair = repository
        .load_pair(batch.pair_id.as_str())
        .await?
        .ok_or_else(pair_not_found)?;
    if let Some(receipt) = repository
        .load_app_grant_receipt(&batch.idempotency_key)
        .await?
    {
        if receipt.digest != digest {
            return Err(app_grant_idempotency_conflict().into());
        }
        require_pair_current(&pair, now)?;
        return Ok(receipt.outcome);
    }
    let current = repository.load_app_grants(pair.id.as_str()).await?;
    let outcome = apply_app_grant_batch(&pair, &current, batch, catalog, now)?;
    repository
        .save_app_grants(pair.id.as_str(), &outcome.grants)
        .await?;
    repository
        .save_app_grant_receipt(&AppGrantBatchReceipt {
            key: batch.idempotency_key.clone(),
            digest: digest.clone(),
            outcome: outcome.clone(),
        })
        .await?;
    let stored_receipt = repository
        .load_app_grant_receipt(&batch.idempotency_key)
        .await?;
    if !stored_receipt
        .as_ref()
        .is_some_and(|receipt| receipt.digest == digest)
    {
        return Err(app_grant_idempotency_conflict().into());
    }
    Ok(outcome)
}

pub async fn admit_pair_app_traffic<R: PairAppGrantRepository>(
    repository: &mut R,
    pair_id: &str,
    package_id: &str,
    direction: PairDirection,
    now: i64,
) -> Result<(), R::Error> {
    let pair = repository
        .load_pair(pair_id)
        .await?
        .ok_or_else(pair_not_found)?;
    let tombstones = repository
        .load_revocation_tombstones(pair.id.as_str())
        .await?;
    validate_revocation_tombstones(&tombstones)?;
    let grants = repository.load_app_grants(pair_id).await?;
    admits(&pair, &grants, package_id, direction, now)?;
    let grant = grants
        .iter()
        .find(|grant| grant.pair_id == pair.id && grant.package_id == package_id)
        .ok_or_else(field_not_registered)?;
    for tombstone in &tombstones {
        if tombstone.pair_id != pair.id {
            continue;
        }
        let blocked = match &tombstone.scope {
            RevocationScope::Pair => true,
            RevocationScope::App { app_id } => {
                app_id == package_id && grant.version <= tombstone.field_version.unwrap_or(0)
            }
            RevocationScope::Field { .. } => false,
        };
        if blocked {
            return Err(field_revoked().into());
        }
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandTransportOutcome {
    pub command_id: String,
    pub status: CommandStatus,
    pub payload_hash: String,
    pub receipt: Option<CommandReceipt>,
    pub held: Option<String>,
}

pub trait PairCommandRepository {
    type Error: From<BusinessError>;

    fn load_pair<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Option<InstallationPair>, Self::Error>;

    fn load_app_grants<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<PairAppGrant>, Self::Error>;

    fn load_policies<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<FieldSharingPolicy>, Self::Error>;

    fn load_publication_registry<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Option<PublicationRegistry>, Self::Error>;

    fn load_field_access<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<FieldAccessGrant>, Self::Error>;

    fn load_revocation_tombstones<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<FieldRevocationTombstone>, Self::Error> {
        Box::pin(async move {
            let _ = pair_id;
            Err(revocation_register_unsupported().into())
        })
    }

    fn load_command_intent<'a>(
        &'a mut self,
        command_id: &'a str,
    ) -> PairFuture<'a, Option<CommandIntent>, Self::Error>;

    fn save_command_intent<'a>(
        &'a mut self,
        intent: &'a CommandIntent,
    ) -> PairFuture<'a, (), Self::Error>;

    fn load_command_caller_binding<'a>(
        &'a mut self,
        command_id: &'a str,
    ) -> PairFuture<'a, Option<CommandCallerBinding>, Self::Error> {
        Box::pin(async move {
            let _ = command_id;
            Ok(None)
        })
    }

    fn save_command_caller_binding<'a>(
        &'a mut self,
        binding: &'a CommandCallerBinding,
    ) -> PairFuture<'a, (), Self::Error> {
        Box::pin(async move {
            let _ = binding;
            Err(BusinessError::new(
                FailureKind::Conflict,
                "PAIR_COMMAND_CONFLICT",
                "This pair command was already recorded with different content.",
            )
            .into())
        })
    }

    fn load_command_receipt<'a>(
        &'a mut self,
        command_id: &'a str,
    ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error>;

    fn save_command_receipt<'a>(
        &'a mut self,
        receipt: &'a CommandReceipt,
    ) -> PairFuture<'a, (), Self::Error>;

    fn load_queued_command_intents<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<CommandIntent>, Self::Error> {
        Box::pin(async move {
            let _ = pair_id;
            Err(BusinessError::new(
                FailureKind::Conflict,
                "PAIR_COMMAND_QUEUE_UNSUPPORTED",
                "This repository cannot list queued pair commands.",
            )
            .into())
        })
    }
}

pub trait PairCommandTransport {
    type Error: From<BusinessError>;

    fn send<'a>(
        &'a mut self,
        envelope: &'a CommandEnvelope,
    ) -> PairFuture<'a, TransportReply, Self::Error>;

    fn lookup_receipt<'a>(
        &'a mut self,
        command_id: &'a str,
    ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error>;
}

fn receipt_outcome(intent: &CommandIntent, receipt: CommandReceipt) -> CommandTransportOutcome {
    let status = if receipt_matches(intent, &receipt) {
        receipt.status()
    } else {
        CommandStatus::Conflicted
    };
    CommandTransportOutcome {
        command_id: intent.command_id.clone(),
        status,
        payload_hash: intent.payload_hash.clone(),
        receipt: Some(receipt),
        held: None,
    }
}

fn conflicted_outcome(
    intent: &CommandIntent,
    receipt: Option<CommandReceipt>,
) -> CommandTransportOutcome {
    CommandTransportOutcome {
        command_id: intent.command_id.clone(),
        status: CommandStatus::Conflicted,
        payload_hash: intent.payload_hash.clone(),
        receipt,
        held: None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairCommandPrepare {
    Done(CommandTransportOutcome),
    Ready {
        intent: CommandIntent,
        envelope: CommandEnvelope,
    },
}

pub async fn prepare_pair_command<R>(
    repository: &mut R,
    input: &CommandInput,
    now: i64,
) -> Result<PairCommandPrepare, R::Error>
where
    R: PairCommandRepository,
{
    input.validate()?;
    let pair = repository
        .load_pair(input.pair_id.as_str())
        .await?
        .ok_or_else(pair_not_found)?;
    if pair.id != input.pair_id {
        return Err(pair_not_found().into());
    }
    let grants = repository.load_app_grants(pair.id.as_str()).await?;
    let registry = repository
        .load_publication_registry(pair.id.as_str())
        .await?;
    let policies = repository.load_policies(pair.id.as_str()).await?;
    let access_grants = repository.load_field_access(pair.id.as_str()).await?;
    let tombstones = repository
        .load_revocation_tombstones(pair.id.as_str())
        .await?;
    let existing = repository.load_command_intent(&input.command_id).await?;
    let stored_receipt = repository.load_command_receipt(&input.command_id).await?;
    let mut validation_error: Option<BusinessError> = None;
    if let Err(error) = admits(&pair, &grants, &input.package_id, PairDirection::Transact, now) {
        validation_error = Some(error);
    }
    let projected = match &registry {
        Some(registry) => {
            match project_publication(&pair, registry, &input.purpose, now, &input.fields) {
                Ok(projected) if projected.is_empty() => {
                    if validation_error.is_none() {
                        validation_error = Some(field_not_registered());
                    }
                    Some(projected)
                }
                Ok(projected) => Some(projected),
                Err(error) => {
                    if validation_error.is_none() {
                        validation_error = Some(error);
                    }
                    None
                }
            }
        }
        None => {
            if validation_error.is_none() {
                validation_error = Some(field_not_registered());
            }
            None
        }
    };
    if let Some(projected) = &projected {
        if validation_error.is_none() {
            if let Err(error) = require_package_scope(&input.package_id, projected) {
                validation_error = Some(error);
            }
        }
        for field in projected {
            let step = (|| -> Result<(), BusinessError> {
                decide_field_sharing(
                    &pair,
                    &policies,
                    &field.key,
                    &input.purpose,
                    &pair.grant_revision,
                    now,
                )?;
                admit_projected_write(
                    &pair,
                    &policies,
                    &tombstones,
                    &access_grants,
                    &input.purpose,
                    field,
                    now,
                )
            })();
            if let Err(error) = step {
                if validation_error.is_none() {
                    validation_error = Some(error);
                }
                break;
            }
        }
    }
    let payload_hash = match &projected {
        Some(projected) => {
            match command_payload_hash_targeted(
                &pair.id,
                &input.package_id,
                &input.kind,
                &input.purpose,
                projected,
                input.target.as_ref(),
            ) {
                Ok(payload_hash) => Some(payload_hash),
                Err(error) => {
                    if validation_error.is_none() {
                        validation_error = Some(error);
                    }
                    None
                }
            }
        }
        None => None,
    };
    let revision_stale = existing
        .as_ref()
        .is_some_and(|intent| intent.grant_revision != pair.grant_revision);
    let same_command = match (&existing, &projected, &payload_hash) {
        (Some(intent), Some(projected), Some(payload_hash)) => Some(
            intent.pair_id == pair.id
                && intent.company_id == pair.company_id
                && intent.package_id == input.package_id
                && intent.kind == input.kind
                && intent.purpose == input.purpose
                && intent.payload_hash == *payload_hash
                && intent.target == input.target
                && intent.fields == *projected,
        ),
        (Some(intent), _, _) => Some(
            intent.pair_id == pair.id
                && intent.company_id == pair.company_id
                && intent.package_id == input.package_id
                && intent.kind == input.kind
                && intent.purpose == input.purpose
                && intent.target == input.target
                && !intent.fields.is_empty()
                && intent
                    .fields
                    .iter()
                    .all(|field| input.fields.contains(&(field.key.clone(), field.value))),
        ),
        _ => None,
    };
    let intent_held = match &existing {
        Some(intent) => {
            require_intent_current(&pair, intent, &policies, &tombstones, now)
                .err()
                .map(|error| error.code.to_owned())
        }
        None => require_pair_current(&pair, now)
            .err()
            .map(|error| error.code.to_owned()),
    };
    let held = validation_error
        .as_ref()
        .map(|error| error.code.to_owned())
        .or_else(|| revision_stale.then(|| field_policy_stale().code.to_owned()))
        .or(intent_held);
    let is_replay = stored_receipt.is_some()
        || existing
            .as_ref()
            .is_some_and(|intent| intent.sent_at.is_some());
    if !is_replay {
        if let Some(error) = validation_error {
            return Err(error.into());
        }
        if existing.is_some() && same_command != Some(true) {
            return Ok(PairCommandPrepare::Done(conflicted_outcome(
                existing.as_ref().unwrap(),
                stored_receipt.clone(),
            )));
        }
        if revision_stale {
            return Err(field_policy_stale().into());
        }
    } else if let Some(existing_intent) = &existing {
        if same_command != Some(true) {
            let mut outcome = conflicted_outcome(existing_intent, stored_receipt.clone());
            outcome.held = held;
            return Ok(PairCommandPrepare::Done(outcome));
        }
        if let Some(receipt) = &stored_receipt {
            let mut outcome = receipt_outcome(existing_intent, receipt.clone());
            outcome.held = held;
            return Ok(PairCommandPrepare::Done(outcome));
        }
        let mut outcome = CommandTransportOutcome {
            command_id: existing_intent.command_id.clone(),
            status: existing_intent.status_without_receipt(),
            payload_hash: existing_intent.payload_hash.clone(),
            receipt: None,
            held: None,
        };
        outcome.held = held;
        return Ok(PairCommandPrepare::Done(outcome));
    } else if let Some(receipt) = &stored_receipt {
        let status = match &payload_hash {
            Some(payload_hash) => {
                if receipt.command_id == input.command_id
                    && receipt.pair_id == pair.id
                    && receipt.package_id == input.package_id
                    && receipt.kind == input.kind
                    && receipt.payload_hash == *payload_hash
                {
                    receipt.status()
                } else {
                    CommandStatus::Conflicted
                }
            }
            None => {
                if receipt.command_id == input.command_id
                    && receipt.pair_id == pair.id
                    && receipt.package_id == input.package_id
                    && receipt.kind == input.kind
                {
                    receipt.status()
                } else {
                    CommandStatus::Conflicted
                }
            }
        };
        let mut outcome = CommandTransportOutcome {
            command_id: input.command_id.clone(),
            status,
            payload_hash: payload_hash
                .clone()
                .unwrap_or_else(|| receipt.payload_hash.clone()),
            receipt: Some(receipt.clone()),
            held: None,
        };
        outcome.held = held;
        return Ok(PairCommandPrepare::Done(outcome));
    }
    let projected = projected.ok_or_else(transport_invalid)?;
    let payload_hash = payload_hash.ok_or_else(transport_invalid)?;
    let is_new = existing.is_none();
    let mut intent = existing.unwrap_or(CommandIntent {
        command_id: input.command_id.clone(),
        pair_id: pair.id.clone(),
        company_id: pair.company_id.clone(),
        package_id: input.package_id.clone(),
        kind: input.kind.clone(),
        purpose: input.purpose.clone(),
        payload_hash: payload_hash.clone(),
        grant_revision: pair.grant_revision.clone(),
        prepared_at: now,
        sent_at: None,
        fields: projected,
        target: input.target.clone(),
    });
    if is_new {
        repository.save_command_intent(&intent).await?;
    }
    let stored = repository.load_command_intent(&intent.command_id).await?;
    if !stored
        .as_ref()
        .is_some_and(|row| intent_identity_matches(row, &intent))
    {
        let receipt = repository.load_command_receipt(&intent.command_id).await?;
        return Ok(PairCommandPrepare::Done(conflicted_outcome(
            stored.as_ref().unwrap_or(&intent),
            receipt,
        )));
    }
    let envelope = intent.envelope();
    envelope.validate()?;
    if intent.sent_at.is_none() {
        intent.sent_at = Some(now);
    }
    repository.save_command_intent(&intent).await?;
    let stored = repository.load_command_intent(&intent.command_id).await?;
    if !stored
        .as_ref()
        .is_some_and(|row| intent_identity_matches(row, &intent))
    {
        let receipt = repository.load_command_receipt(&intent.command_id).await?;
        return Ok(PairCommandPrepare::Done(conflicted_outcome(
            stored.as_ref().unwrap_or(&intent),
            receipt,
        )));
    }
    Ok(PairCommandPrepare::Ready { intent, envelope })
}

pub async fn prepare_pair_command_offline<R>(
    repository: &mut R,
    input: &CommandInput,
    grant: Option<&WorkflowOfflineGrant>,
    context: &AuthorizedWorkContext,
    now: i64,
) -> Result<PairCommandPrepare, R::Error>
where
    R: PairCommandRepository,
{
    input.validate()?;
    let pair = repository
        .load_pair(input.pair_id.as_str())
        .await?
        .ok_or_else(pair_not_found)?;
    if pair.id != input.pair_id {
        return Err(pair_not_found().into());
    }
    require_offline_grant(&pair, grant, context, now)?;
    prepare_pair_command(repository, input, now).await
}

pub async fn record_pair_command_reply<R>(
    repository: &mut R,
    intent: &CommandIntent,
    reply: TransportReply,
) -> Result<CommandTransportOutcome, R::Error>
where
    R: PairCommandRepository,
{
    match reply {
        TransportReply::Unknown => {
            let stored = repository.load_command_intent(&intent.command_id).await?;
            if stored
                .as_ref()
                .is_some_and(|row| intent_identity_matches(row, intent))
            {
                Ok(CommandTransportOutcome {
                    command_id: intent.command_id.clone(),
                    status: intent.status_without_receipt(),
                    payload_hash: intent.payload_hash.clone(),
                    receipt: None,
                    held: None,
                })
            } else {
                Ok(conflicted_outcome(stored.as_ref().unwrap_or(intent), None))
            }
        }
        TransportReply::Receipt(receipt) => {
            if !receipt_matches(intent, &receipt) {
                Ok(conflicted_outcome(intent, Some(receipt)))
            } else {
                let stored = repository.load_command_intent(&intent.command_id).await?;
                if stored
                    .as_ref()
                    .is_some_and(|row| intent_identity_matches(row, intent))
                {
                    if !intent_hash_ok(intent) {
                        return Ok(conflicted_outcome(intent, Some(receipt)));
                    }
                    let existing = repository
                        .load_command_receipt(&intent.command_id)
                        .await?;
                    if let Some(existing) = existing {
                        if receipt_matches(intent, &existing) {
                            Ok(receipt_outcome(intent, existing))
                        } else {
                            Ok(conflicted_outcome(intent, Some(existing)))
                        }
                    } else {
                        repository.save_command_receipt(&receipt).await?;
                        Ok(receipt_outcome(intent, receipt))
                    }
                } else {
                    Ok(conflicted_outcome(
                        stored.as_ref().unwrap_or(intent),
                        Some(receipt),
                    ))
                }
            }
        }
    }
}

pub async fn prepare_and_send_pair_command<R, T>(
    repository: &mut R,
    transport: &mut T,
    input: &CommandInput,
    now: i64,
) -> Result<CommandTransportOutcome, R::Error>
where
    R: PairCommandRepository,
    T: PairCommandTransport<Error = R::Error>,
{
    match prepare_pair_command(repository, input, now).await? {
        PairCommandPrepare::Done(outcome) => Ok(outcome),
        PairCommandPrepare::Ready { intent, envelope } => {
            let reply = match transport.send(&envelope).await {
                Ok(reply) => reply,
                Err(_) => TransportReply::Unknown,
            };
            record_pair_command_reply(repository, &intent, reply).await
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairCommandLookup {
    Found(CommandReceipt),
    NotFound,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedPairVerify {
    pub intent: CommandIntent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairVerifyPrepare {
    Done(CommandTransportOutcome),
    Ready(PreparedPairVerify),
}

pub async fn prepare_verify_pair_command<R>(
    repository: &mut R,
    command_id: &str,
    now: i64,
) -> Result<PairVerifyPrepare, R::Error>
where
    R: PairCommandRepository,
{
    let intent = repository
        .load_command_intent(command_id)
        .await?
        .ok_or_else(transport_command_not_found)?;
    let _pair = repository
        .load_pair(intent.pair_id.as_str())
        .await?
        .ok_or_else(pair_not_found)?;
    if let Some(receipt) = repository.load_command_receipt(command_id).await? {
        let matches = receipt_matches(&intent, &receipt);
        let mut outcome = receipt_outcome(&intent, receipt);
        outcome.held = verify_held_current(repository, &intent, now)
            .await?
            .or_else(|| (!matches).then(|| transport_invalid().code.to_owned()));
        return Ok(PairVerifyPrepare::Done(outcome));
    }
    Ok(PairVerifyPrepare::Ready(PreparedPairVerify { intent }))
}

pub async fn lookup_prepared_pair_verify<T>(
    transport: &mut T,
    prepared: &PreparedPairVerify,
) -> PairCommandLookup
where
    T: PairCommandTransport,
{
    match transport
        .lookup_receipt(&prepared.intent.command_id)
        .await
    {
        Ok(Some(receipt)) => PairCommandLookup::Found(receipt),
        Ok(None) => PairCommandLookup::NotFound,
        Err(_) => PairCommandLookup::Unavailable,
    }
}

async fn verify_held_current<R>(
    repository: &mut R,
    intent: &CommandIntent,
    now: i64,
) -> Result<Option<String>, R::Error>
where
    R: PairCommandRepository,
{
    let Some(pair) = repository.load_pair(intent.pair_id.as_str()).await? else {
        return Ok(Some(pair_not_found().code.to_owned()));
    };
    let policies = repository.load_policies(pair.id.as_str()).await?;
    let tombstones = repository
        .load_revocation_tombstones(pair.id.as_str())
        .await?;
    if let Some(code) = require_intent_current(&pair, intent, &policies, &tombstones, now)
        .err()
        .map(|error| error.code.to_owned())
    {
        return Ok(Some(code));
    }
    let binding = repository
        .load_command_caller_binding(&intent.command_id)
        .await?;
    if let Err(error) = caller_binding_current(&pair, intent, binding.as_ref(), now) {
        return Ok(Some(error.code.to_owned()));
    }
    Ok(None)
}

async fn persist_scoped_conflicted_receipt<R>(
    repository: &mut R,
    intent: &CommandIntent,
    now: i64,
) -> Result<(), R::Error>
where
    R: PairCommandRepository,
{
    if !intent_hash_ok(intent) {
        return Ok(());
    }
    if repository
        .load_command_receipt(&intent.command_id)
        .await?
        .is_some()
    {
        return Ok(());
    }
    let stored = repository.load_command_intent(&intent.command_id).await?;
    if !stored
        .as_ref()
        .is_some_and(|row| intent_identity_matches(row, intent))
    {
        return Ok(());
    }
    let receipt = CommandReceipt {
        command_id: intent.command_id.clone(),
        pair_id: intent.pair_id.clone(),
        package_id: intent.package_id.clone(),
        kind: intent.kind.clone(),
        payload_hash: intent.payload_hash.clone(),
        outcome: ReceiptOutcome::Conflicted,
        reason: Some("PAIR_COMMAND_CONFLICTED".to_owned()),
        recorded_at: now,
        checked_at: now,
    };
    if receipt.validate().is_err() {
        return Ok(());
    }
    repository.save_command_receipt(&receipt).await
}

pub async fn finalize_verify_pair_command<R>(
    repository: &mut R,
    prepared: PreparedPairVerify,
    lookup: PairCommandLookup,
    now: i64,
) -> Result<CommandTransportOutcome, R::Error>
where
    R: PairCommandRepository,
{
    let intent = prepared.intent;
    match lookup {
        PairCommandLookup::Found(mut receipt) => {
            if !receipt_matches(&intent, &receipt) {
                persist_scoped_conflicted_receipt(repository, &intent, now).await?;
                let mut outcome = conflicted_outcome(&intent, Some(receipt));
                outcome.held = verify_held_current(repository, &intent, now).await?;
                Ok(outcome)
            } else {
                let stored = repository
                    .load_command_intent(&intent.command_id)
                    .await?;
                if !stored
                    .as_ref()
                    .is_some_and(|row| intent_identity_matches(row, &intent))
                {
                    let mut outcome = conflicted_outcome(&intent, Some(receipt));
                    outcome.held = verify_held_current(repository, &intent, now).await?;
                    Ok(outcome)
                } else {
                    if !intent_hash_ok(&intent) {
                        let mut outcome = conflicted_outcome(&intent, Some(receipt));
                        outcome.held = verify_held_current(repository, &intent, now)
                            .await?
                            .or_else(|| Some(transport_invalid().code.to_owned()));
                        return Ok(outcome);
                    }
                    if let Some(existing) = repository
                        .load_command_receipt(&intent.command_id)
                        .await?
                    {
                        let matches = receipt_matches(&intent, &existing);
                        let mut outcome = if matches {
                            receipt_outcome(&intent, existing)
                        } else {
                            conflicted_outcome(&intent, Some(existing))
                        };
                        outcome.held = verify_held_current(repository, &intent, now)
                            .await?
                            .or_else(|| (!matches).then(|| transport_invalid().code.to_owned()));
                        return Ok(outcome);
                    }
                    if receipt.checked_at < now {
                        receipt.checked_at = now;
                    }
                    repository.save_command_receipt(&receipt).await?;
                    let mut outcome = receipt_outcome(&intent, receipt);
                    outcome.held = verify_held_current(repository, &intent, now).await?;
                    Ok(outcome)
                }
            }
        }
        PairCommandLookup::NotFound | PairCommandLookup::Unavailable => {
            Ok(CommandTransportOutcome {
                command_id: intent.command_id.clone(),
                status: intent.status_without_receipt(),
                payload_hash: intent.payload_hash.clone(),
                receipt: None,
                held: verify_held_current(repository, &intent, now).await?,
            })
        }
    }
}

pub async fn verify_pair_command<R, T>(
    repository: &mut R,
    transport: &mut T,
    command_id: &str,
    now: i64,
) -> Result<CommandTransportOutcome, R::Error>
where
    R: PairCommandRepository,
    T: PairCommandTransport<Error = R::Error>,
{
    match prepare_verify_pair_command(repository, command_id, now).await? {
        PairVerifyPrepare::Done(outcome) => Ok(outcome),
        PairVerifyPrepare::Ready(prepared) => {
            let lookup = lookup_prepared_pair_verify(transport, &prepared).await;
            finalize_verify_pair_command(repository, prepared, lookup, now).await
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueuedReplayTrigger {
    NetworkRecovered,
    PolicyChanged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueuedReplayOutcome {
    pub command_id: String,
    pub status: CommandStatus,
    pub payload_hash: String,
    pub receipt: Option<CommandReceipt>,
    pub held: Option<String>,
    pub resent: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueuedReplayReport {
    pub trigger: QueuedReplayTrigger,
    pub outcomes: Vec<QueuedReplayOutcome>,
}

fn held_outcome(intent: &CommandIntent, code: &str) -> QueuedReplayOutcome {
    QueuedReplayOutcome {
        command_id: intent.command_id.clone(),
        status: intent.status_without_receipt(),
        payload_hash: intent.payload_hash.clone(),
        receipt: None,
        held: Some(code.to_owned()),
        resent: false,
    }
}

fn queued_outcome(
    outcome: CommandTransportOutcome,
    held: Option<String>,
    resent: bool,
) -> QueuedReplayOutcome {
    QueuedReplayOutcome {
        command_id: outcome.command_id,
        status: outcome.status,
        payload_hash: outcome.payload_hash,
        receipt: outcome.receipt,
        held,
        resent,
    }
}

fn require_package_scope(
    package_id: &str,
    fields: &[ProjectedField<i64>],
) -> Result<(), BusinessError> {
    if fields.iter().any(|field| field.key.app_id != package_id) {
        return Err(field_publication_invalid());
    }
    Ok(())
}

fn intent_hash_ok(intent: &CommandIntent) -> bool {
    command_payload_hash_targeted(
        &intent.pair_id,
        &intent.package_id,
        &intent.kind,
        &intent.purpose,
        &intent.fields,
        intent.target.as_ref(),
    )
    .is_ok_and(|hash| hash == intent.payload_hash)
}

fn receipt_matches(intent: &CommandIntent, receipt: &CommandReceipt) -> bool {
    receipt.command_id == intent.command_id
        && receipt.pair_id == intent.pair_id
        && receipt.package_id == intent.package_id
        && receipt.kind == intent.kind
        && receipt.payload_hash == intent.payload_hash
}

fn intent_identity_matches(left: &CommandIntent, right: &CommandIntent) -> bool {
    left.command_id == right.command_id
        && left.pair_id == right.pair_id
        && left.company_id == right.company_id
        && left.package_id == right.package_id
        && left.kind == right.kind
        && left.purpose == right.purpose
        && left.payload_hash == right.payload_hash
        && left.target == right.target
        && left.grant_revision == right.grant_revision
        && left.prepared_at == right.prepared_at
        && left.fields == right.fields
}

fn caller_binding_current(
    pair: &InstallationPair,
    intent: &CommandIntent,
    binding: Option<&CommandCallerBinding>,
    now: i64,
) -> Result<(), BusinessError> {
    let Some(binding) = binding else {
        return Err(caller_binding_required());
    };
    binding.validate()?;
    if binding.command_id != intent.command_id
        || binding.pair_id != intent.pair_id
        || binding.company_id != intent.company_id
        || binding.company_id != pair.company_id
        || binding.holding_id != pair.holding_id
        || binding.user_id.as_str().is_empty()
        || binding.branch_id.as_str().is_empty()
        || binding.submitted_at > now
    {
        return Err(caller_binding_required());
    }
    Ok(())
}

fn revalidate_queued_intent(
    pair: &InstallationPair,
    grants: &[PairAppGrant],
    registry: &PublicationRegistry,
    policies: &[FieldSharingPolicy],
    tombstones: &[FieldRevocationTombstone],
    access_grants: &[FieldAccessGrant],
    intent: &CommandIntent,
    now: i64,
) -> Result<(), BusinessError> {
    intent.validate()?;
    if intent.pair_id != pair.id || intent.company_id != pair.company_id {
        return Err(cross_company_forbidden());
    }
    if intent.grant_revision != pair.grant_revision {
        return Err(field_policy_stale());
    }
    admits(pair, grants, &intent.package_id, PairDirection::Transact, now)?;
    require_package_scope(&intent.package_id, &intent.fields)?;
    let input_fields: Vec<(FieldSharingKey, i64)> = intent
        .fields
        .iter()
        .map(|field| (field.key.clone(), field.value))
        .collect();
    let projected = project_publication(pair, registry, &intent.purpose, now, &input_fields)?;
    if projected != intent.fields {
        return Err(field_not_registered());
    }
    if command_payload_hash_targeted(
        &pair.id,
        &intent.package_id,
        &intent.kind,
        &intent.purpose,
        &intent.fields,
        intent.target.as_ref(),
    )? != intent.payload_hash
    {
        return Err(transport_invalid());
    }
    for field in &intent.fields {
        decide_field_sharing(
            pair,
            policies,
            &field.key,
            &intent.purpose,
            &pair.grant_revision,
            now,
        )?;
        admit_projected_write(
            pair,
            policies,
            tombstones,
            access_grants,
            &intent.purpose,
            field,
            now,
        )?;
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedReplayLookup {
    pub intent: CommandIntent,
    pub stored_freshness: Option<SnapshotFreshness>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairReplayPrepare {
    Done(QueuedReplayOutcome),
    Lookup(PreparedReplayLookup),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedReplaySend {
    pub intent: CommandIntent,
    pub sent_intent: CommandIntent,
    pub envelope: CommandEnvelope,
    pub registry: PublicationRegistry,
    pub(crate) send_base_now: i64,
    pub(crate) send_started_at: Instant,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairReplayAfterLookup {
    Done(QueuedReplayOutcome),
    Send(PreparedReplaySend),
}

pub async fn prepare_replay_lookup<R>(
    repository: &mut R,
    pair_id: &str,
    command_id: &str,
    now: i64,
) -> Result<PairReplayPrepare, R::Error>
where
    R: PairCommandRepository,
{
    let Some(intent) = repository.load_command_intent(command_id).await? else {
        return Ok(PairReplayPrepare::Done(QueuedReplayOutcome {
            command_id: command_id.to_owned(),
            status: CommandStatus::Conflicted,
            payload_hash: String::new(),
            receipt: None,
            held: Some(transport_command_not_found().code.to_owned()),
            resent: false,
        }));
    };
    if intent.pair_id.as_str() != pair_id {
        return Ok(PairReplayPrepare::Done(held_outcome(
            &intent,
            pair_not_found().code,
        )));
    }
    let Some(_pair) = repository.load_pair(intent.pair_id.as_str()).await? else {
        if let Some(receipt) = repository.load_command_receipt(command_id).await? {
            let outcome = receipt_outcome(&intent, receipt);
            return Ok(PairReplayPrepare::Done(queued_outcome(
                outcome,
                Some(pair_not_found().code.to_owned()),
                false,
            )));
        }
        return Ok(PairReplayPrepare::Done(held_outcome(
            &intent,
            pair_not_found().code,
        )));
    };
    if let Some(receipt) = repository.load_command_receipt(command_id).await? {
        let matches = receipt_matches(&intent, &receipt);
        let outcome = receipt_outcome(&intent, receipt);
        let held = verify_held_current(repository, &intent, now)
            .await?
            .or_else(|| (!matches).then(|| transport_invalid().code.to_owned()));
        return Ok(PairReplayPrepare::Done(queued_outcome(outcome, held, false)));
    }
    let stored_freshness = repository
        .load_publication_registry(intent.pair_id.as_str())
        .await?
        .map(|registry| registry.freshness);
    Ok(PairReplayPrepare::Lookup(PreparedReplayLookup {
        intent,
        stored_freshness,
    }))
}

pub async fn lookup_prepared_replay<T>(
    transport: &mut T,
    prepared: &PreparedReplayLookup,
) -> PairCommandLookup
where
    T: PairCommandTransport,
{
    match transport
        .lookup_receipt(&prepared.intent.command_id)
        .await
    {
        Ok(Some(receipt)) => PairCommandLookup::Found(receipt),
        Ok(None) => PairCommandLookup::NotFound,
        Err(_) => PairCommandLookup::Unavailable,
    }
}

pub async fn finalize_replay_lookup<R>(
    repository: &mut R,
    prepared: PreparedReplayLookup,
    lookup: PairCommandLookup,
    now: i64,
) -> Result<PairReplayAfterLookup, R::Error>
where
    R: PairCommandRepository,
{
    let intent = prepared.intent;
    let stored_freshness = prepared.stored_freshness;
    match lookup {
        PairCommandLookup::Unavailable => Ok(PairReplayAfterLookup::Done(held_outcome(
            &intent,
            "PAIR_TRANSPORT_UNAVAILABLE",
        ))),
        PairCommandLookup::Found(mut receipt) => {
            if !receipt_matches(&intent, &receipt) {
                persist_scoped_conflicted_receipt(repository, &intent, now).await?;
                let outcome = conflicted_outcome(&intent, Some(receipt));
                let held = verify_held_current(repository, &intent, now)
                    .await?
                    .or_else(|| Some(transport_invalid().code.to_owned()));
                Ok(PairReplayAfterLookup::Done(queued_outcome(
                    outcome, held, false,
                )))
            } else {
                let stored = repository
                    .load_command_intent(&intent.command_id)
                    .await?;
                if !stored
                    .as_ref()
                    .is_some_and(|row| intent_identity_matches(row, &intent))
                {
                    let outcome = conflicted_outcome(&intent, Some(receipt));
                    let held = verify_held_current(repository, &intent, now)
                        .await?
                        .or_else(|| Some(transport_invalid().code.to_owned()));
                    Ok(PairReplayAfterLookup::Done(queued_outcome(
                        outcome, held, false,
                    )))
                } else {
                    if !intent_hash_ok(&intent) {
                        let outcome = conflicted_outcome(&intent, Some(receipt));
                        let held = verify_held_current(repository, &intent, now)
                            .await?
                            .or_else(|| Some(transport_invalid().code.to_owned()));
                        return Ok(PairReplayAfterLookup::Done(queued_outcome(
                            outcome, held, false,
                        )));
                    }
                    if let Some(existing) = repository
                        .load_command_receipt(&intent.command_id)
                        .await?
                    {
                        let matches = receipt_matches(&intent, &existing);
                        let outcome = if matches {
                            receipt_outcome(&intent, existing)
                        } else {
                            conflicted_outcome(&intent, Some(existing))
                        };
                        let held = verify_held_current(repository, &intent, now)
                            .await?
                            .or_else(|| (!matches).then(|| transport_invalid().code.to_owned()));
                        return Ok(PairReplayAfterLookup::Done(queued_outcome(
                            outcome, held, false,
                        )));
                    }
                    if receipt.checked_at < now {
                        receipt.checked_at = now;
                    }
                    repository.save_command_receipt(&receipt).await?;
                    let held = verify_held_current(repository, &intent, now).await?;
                    let outcome = receipt_outcome(&intent, receipt);
                    Ok(PairReplayAfterLookup::Done(queued_outcome(
                        outcome, held, false,
                    )))
                }
            }
        }
        PairCommandLookup::NotFound => {
            let Some(pair) = repository.load_pair(intent.pair_id.as_str()).await? else {
                return Ok(PairReplayAfterLookup::Done(held_outcome(
                    &intent,
                    pair_not_found().code,
                )));
            };
            let binding = repository
                .load_command_caller_binding(&intent.command_id)
                .await?;
            if let Err(error) = caller_binding_current(&pair, &intent, binding.as_ref(), now) {
                return Ok(PairReplayAfterLookup::Done(held_outcome(&intent, error.code)));
            }
            let grants = repository.load_app_grants(pair.id.as_str()).await?;
            let Some(registry) = repository
                .load_publication_registry(pair.id.as_str())
                .await?
            else {
                return Ok(PairReplayAfterLookup::Done(held_outcome(
                    &intent,
                    field_not_registered().code,
                )));
            };
            if let Err(error) =
                assess_freshness(&pair, stored_freshness.as_ref(), &registry.freshness, now)
            {
                return Ok(PairReplayAfterLookup::Done(held_outcome(&intent, error.code)));
            }
            let policies = repository.load_policies(pair.id.as_str()).await?;
            let tombstones = repository
                .load_revocation_tombstones(pair.id.as_str())
                .await?;
            let access_grants = repository.load_field_access(pair.id.as_str()).await?;
            if let Err(error) = revalidate_queued_intent(
                &pair,
                &grants,
                &registry,
                &policies,
                &tombstones,
                &access_grants,
                &intent,
                now,
            ) {
                let mut outcome = held_outcome(&intent, error.code);
                if error.code == transport_invalid().code {
                    outcome.status = CommandStatus::Conflicted;
                }
                return Ok(PairReplayAfterLookup::Done(outcome));
            }
            let envelope = intent.envelope();
            if let Err(error) = envelope.validate() {
                let mut outcome = held_outcome(&intent, error.code);
                outcome.status = CommandStatus::Conflicted;
                return Ok(PairReplayAfterLookup::Done(outcome));
            }
            let stored = repository
                .load_command_intent(&intent.command_id)
                .await?;
            if !stored
                .as_ref()
                .is_some_and(|row| intent_identity_matches(row, &intent))
            {
                let mut outcome = held_outcome(
                    stored.as_ref().unwrap_or(&intent),
                    transport_invalid().code,
                );
                outcome.status = CommandStatus::Conflicted;
                return Ok(PairReplayAfterLookup::Done(outcome));
            }
            let mut sent_intent = intent.clone();
            if sent_intent.sent_at.is_none() {
                sent_intent.sent_at = Some(now);
            }
            repository.save_command_intent(&sent_intent).await?;
            let stored = repository
                .load_command_intent(&intent.command_id)
                .await?;
            if !stored
                .as_ref()
                .is_some_and(|row| intent_identity_matches(row, &intent))
            {
                let mut outcome = held_outcome(
                    stored.as_ref().unwrap_or(&intent),
                    transport_invalid().code,
                );
                outcome.status = CommandStatus::Conflicted;
                return Ok(PairReplayAfterLookup::Done(outcome));
            }
            Ok(PairReplayAfterLookup::Send(PreparedReplaySend {
                intent,
                sent_intent,
                envelope,
                registry,
                send_base_now: now,
                send_started_at: Instant::now(),
            }))
        }
    }
}

pub async fn send_prepared_replay<T>(
    transport: &mut T,
    prepared: &PreparedReplaySend,
) -> TransportReply
where
    T: PairCommandTransport,
{
    match transport.send(&prepared.envelope).await {
        Ok(reply) => reply,
        Err(_) => TransportReply::Unknown,
    }
}

pub async fn finalize_replay_send<R>(
    repository: &mut R,
    prepared: PreparedReplaySend,
    reply: TransportReply,
) -> Result<QueuedReplayOutcome, R::Error>
where
    R: PairCommandRepository,
{
    let PreparedReplaySend {
        intent,
        sent_intent,
        send_base_now,
        send_started_at,
        ..
    } = prepared;
    let now = replay_elapsed_now(send_base_now, send_started_at);
    match reply {
        TransportReply::Unknown => {
            let stored = repository
                .load_command_intent(&sent_intent.command_id)
                .await?;
            if stored
                .as_ref()
                .is_some_and(|row| intent_identity_matches(row, &sent_intent))
            {
                let held = verify_held_current(repository, &sent_intent, now).await?;
                Ok(QueuedReplayOutcome {
                    command_id: sent_intent.command_id.clone(),
                    status: sent_intent.status_without_receipt(),
                    payload_hash: sent_intent.payload_hash.clone(),
                    receipt: None,
                    held,
                    resent: true,
                })
            } else {
                let outcome = conflicted_outcome(
                    stored.as_ref().unwrap_or(&sent_intent),
                    None,
                );
                let held = verify_held_current(repository, &sent_intent, now)
                    .await?
                    .or_else(|| Some(transport_invalid().code.to_owned()));
                Ok(queued_outcome(outcome, held, true))
            }
        }
        TransportReply::Receipt(receipt) => {
            if !receipt_matches(&intent, &receipt) {
                persist_scoped_conflicted_receipt(repository, &intent, now).await?;
                let outcome = conflicted_outcome(&intent, Some(receipt));
                let held = verify_held_current(repository, &intent, now)
                    .await?
                    .or_else(|| Some(transport_invalid().code.to_owned()));
                Ok(queued_outcome(outcome, held, true))
            } else {
                let stored = repository
                    .load_command_intent(&intent.command_id)
                    .await?;
                if !stored
                    .as_ref()
                    .is_some_and(|row| intent_identity_matches(row, &sent_intent))
                {
                    let outcome = conflicted_outcome(&intent, Some(receipt));
                    let held = verify_held_current(repository, &intent, now)
                        .await?
                        .or_else(|| Some(transport_invalid().code.to_owned()));
                    Ok(queued_outcome(outcome, held, true))
                } else {
                    if !intent_hash_ok(&intent) {
                        let outcome = conflicted_outcome(&intent, Some(receipt));
                        let held = verify_held_current(repository, &intent, now)
                            .await?
                            .or_else(|| Some(transport_invalid().code.to_owned()));
                        return Ok(queued_outcome(outcome, held, true));
                    }
                    if let Some(existing) = repository
                        .load_command_receipt(&intent.command_id)
                        .await?
                    {
                        let matches = receipt_matches(&intent, &existing);
                        let outcome = if matches {
                            receipt_outcome(&intent, existing)
                        } else {
                            conflicted_outcome(&intent, Some(existing))
                        };
                        let held = verify_held_current(repository, &intent, now)
                            .await?
                            .or_else(|| (!matches).then(|| transport_invalid().code.to_owned()));
                        return Ok(queued_outcome(outcome, held, true));
                    }
                    repository.save_command_receipt(&receipt).await?;
                    let held = verify_held_current(repository, &intent, now).await?;
                    let outcome = receipt_outcome(&intent, receipt);
                    Ok(queued_outcome(outcome, held, true))
                }
            }
        }
    }
}

fn replay_elapsed_now(seeded_now: i64, started: Instant) -> i64 {
    seeded_now.saturating_add(started.elapsed().as_millis() as i64)
}

async fn reconcile_queued_command<R, T>(
    repository: &mut R,
    transport: &mut T,
    pair_id: &str,
    command_id: &str,
    now: i64,
    started: Instant,
) -> Result<QueuedReplayOutcome, R::Error>
where
    R: PairCommandRepository,
    T: PairCommandTransport<Error = R::Error>,
{
    let prepare_now = replay_elapsed_now(now, started);
    match prepare_replay_lookup(repository, pair_id, command_id, prepare_now).await? {
        PairReplayPrepare::Done(outcome) => Ok(outcome),
        PairReplayPrepare::Lookup(prepared) => {
            let lookup = lookup_prepared_replay(transport, &prepared).await;
            let lookup_now = replay_elapsed_now(now, started);
            match finalize_replay_lookup(repository, prepared, lookup, lookup_now).await? {
                PairReplayAfterLookup::Done(outcome) => Ok(outcome),
                PairReplayAfterLookup::Send(prepared_send) => {
                    let reply = send_prepared_replay(transport, &prepared_send).await;
                    finalize_replay_send(repository, prepared_send, reply).await
                }
            }
        }
    }
}

pub async fn reconcile_queued_pair_commands<R, T>(
    repository: &mut R,
    transport: &mut T,
    pair_id: &str,
    command_ids: &[String],
    trigger: QueuedReplayTrigger,
    now: i64,
) -> Result<QueuedReplayReport, R::Error>
where
    R: PairCommandRepository,
    T: PairCommandTransport<Error = R::Error>,
{
    let started = Instant::now();
    let mut outcomes = Vec::with_capacity(command_ids.len());
    for command_id in command_ids {
        outcomes.push(
            reconcile_queued_command(
                repository,
                transport,
                pair_id,
                command_id,
                now,
                started,
            )
            .await?,
        );
    }
    Ok(QueuedReplayReport { trigger, outcomes })
}

pub async fn drain_pair_command_queue<R, T>(
    repository: &mut R,
    transport: &mut T,
    pair_id: &str,
    trigger: QueuedReplayTrigger,
    now: i64,
) -> Result<QueuedReplayReport, R::Error>
where
    R: PairCommandRepository,
    T: PairCommandTransport<Error = R::Error>,
{
    let mut queued = repository.load_queued_command_intents(pair_id).await?;
    queued.retain(|intent| intent.pair_id.as_str() == pair_id);
    queued.sort_by(|left, right| {
        left.prepared_at
            .cmp(&right.prepared_at)
            .then_with(|| left.command_id.cmp(&right.command_id))
    });
    let command_ids: Vec<String> = queued
        .iter()
        .map(|intent| intent.command_id.clone())
        .collect();
    reconcile_queued_pair_commands(repository, transport, pair_id, &command_ids, trigger, now)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::field_sharing::{
        AppGrantChange, CentralCopyRetention, CommandEnvelope, CommandInput, CommandIntent,
        CommandReceipt, CommandStatus, CommandTarget, DetachApproval, DetachWorkDisposition,
        DetachWorkItem, DetachWorkKind, FieldAccess, FieldAccessGrant, FieldClass,
        FieldDisposition, FieldRevocationTombstone, FieldSharingPolicy, InstallationId,
        PairAppGrant, PairDirection, PairState, ProjectedField, PublicationRegistry,
        PublishedField, ReceiptOutcome, SharingDisposition, SnapshotFreshness, TransportReply,
        command_payload_hash, command_payload_hash_targeted, pair_app_grant_revision, propose_pair,
    };
    use crate::domain::permission_catalog::{
        PermissionAvailability, PermissionCatalog, PermissionEdition, PermissionMetadata,
        PermissionNamespace,
    };
    use erpx_platform_shared_server::public::{CompanyId, HoldingId, RecordId, UserId};

    fn revision() -> String {
        "a".repeat(64)
    }

    fn fingerprint() -> String {
        "b".repeat(64)
    }

    fn propose() -> ProposePair {
        ProposePair {
            id: RecordId::new("pair-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            initiator_company_id: CompanyId::new("company-1").unwrap(),
            peer_company_id: CompanyId::new("company-1").unwrap(),
            initiator_installation_id: InstallationId::new("install-a").unwrap(),
            peer_installation_id: InstallationId::new("install-b").unwrap(),
            peer_fingerprint: fingerprint(),
            confirmed_fingerprint: fingerprint(),
            agreement_ref: "agreement-1".to_owned(),
            grant_revision: revision(),
            initiator_person_id: "person-initiator".to_owned(),
            initiator_user_id: UserId::new("user-initiator").unwrap(),
            proposed_at: 100,
            effective_at: None,
            expires_at: Some(1_000),
        }
    }

    fn decide() -> DecidePair {
        DecidePair {
            approver_person_id: "person-peer".to_owned(),
            approver_user_id: UserId::new("user-peer").unwrap(),
            peer_fingerprint: fingerprint(),
            peer_grant_revision: revision(),
            expected_version: 1,
        }
    }

    fn key() -> FieldSharingKey {
        FieldSharingKey {
            app_id: "crm".to_owned(),
            module_id: "crm".to_owned(),
            record_type: "customer".to_owned(),
            field_id: "customer.phone".to_owned(),
        }
    }

    fn policy() -> FieldSharingPolicy {
        FieldSharingPolicy {
            pair_id: RecordId::new("pair-1").unwrap(),
            app_id: "crm".to_owned(),
            module_id: "crm".to_owned(),
            record_type: "customer".to_owned(),
            field_id: "customer.phone".to_owned(),
            sharing: SharingDisposition::Shareable,
            purpose: "contact".to_owned(),
            approver_person_id: "person-peer".to_owned(),
            effective_at: 150,
            grant_revision: revision(),
            version: 1,
            field_class: Some(FieldClass::Normal),
            fresh_until: Some(2_000_000),
        }
    }

    fn tombstone_for(candidate: &FieldSharingPolicy) -> FieldRevocationTombstone {
        FieldRevocationTombstone::for_field(
            candidate,
            "person-peer",
            "withdrawn",
            300,
            CentralCopyRetention::RevokeCentralCopy,
            false,
        )
        .unwrap()
    }

    #[derive(Default)]
    struct Fake {
        pair: Option<InstallationPair>,
        policies: Vec<FieldSharingPolicy>,
        tombstones: Vec<FieldRevocationTombstone>,
        saves: usize,
        detach_work: Option<Vec<DetachWorkItem>>,
        detach_proof: Option<DetachSuccessorProof>,
    }

    impl InstallationPairRepository for Fake {
        type Error = BusinessError;

        fn load_pair<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Option<InstallationPair>, Self::Error> {
            Box::pin(async move { Ok(self.pair.clone()) })
        }

        fn load_policies<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Vec<FieldSharingPolicy>, Self::Error> {
            Box::pin(async move { Ok(self.policies.clone()) })
        }

        fn load_revocation_tombstones<'a>(
            &'a mut self,
            pair_id: &'a str,
        ) -> PairFuture<'a, Vec<FieldRevocationTombstone>, Self::Error> {
            Box::pin(async move {
                Ok(self
                    .tombstones
                    .iter()
                    .filter(|row| row.pair_id.as_str() == pair_id)
                    .cloned()
                    .collect())
            })
        }

        fn load_detach_open_work<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Vec<DetachWorkItem>, Self::Error> {
            Box::pin(async move {
                self.detach_work
                    .clone()
                    .ok_or_else(detach_open_work_unsupported)
            })
        }

        fn load_detach_successor_proof<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, DetachSuccessorProof, Self::Error> {
            Box::pin(async move {
                self.detach_proof
                    .clone()
                    .ok_or_else(detach_successor_proof_unsupported)
            })
        }

        fn save_pair<'a>(
            &'a mut self,
            pair: &'a InstallationPair,
        ) -> PairFuture<'a, InstallationPair, Self::Error> {
            Box::pin(async move {
                self.saves += 1;
                self.pair = Some(pair.clone());
                Ok(pair.clone())
            })
        }
    }

    #[tokio::test]
    async fn propose_decide_and_share_round_trip() {
        let mut repo = Fake::default();
        let pair = propose_installation_pair(&mut repo, propose())
            .await
            .unwrap();
        assert_eq!(pair.state, PairState::Proposed);
        let pair = decide_installation_pair(&mut repo, "pair-1", &decide(), 200)
            .await
            .unwrap();
        assert_eq!(pair.state, PairState::Active);
        repo.policies = vec![policy()];
        let decision =
            field_sharing_decision(&mut repo, "pair-1", &key(), "contact", &revision(), 200)
                .await
                .unwrap();
        assert_eq!(decision, SharingDecision::Share);
        assert_eq!(repo.saves, 2);
    }

    #[tokio::test]
    async fn unclassified_field_never_shares() {
        let mut repo = Fake::default();
        propose_installation_pair(&mut repo, propose())
            .await
            .unwrap();
        decide_installation_pair(&mut repo, "pair-1", &decide(), 200)
            .await
            .unwrap();
        let mut row = policy();
        row.field_class = None;
        repo.policies = vec![row];
        let error = field_sharing_decision(&mut repo, "pair-1", &key(), "contact", &revision(), 200)
            .await
            .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
    }

    #[tokio::test]
    async fn cross_company_proposal_never_saves() {
        let mut repo = Fake::default();
        let mut input = propose();
        input.peer_company_id = CompanyId::new("company-2").unwrap();
        let error = propose_installation_pair(&mut repo, input)
            .await
            .unwrap_err();
        assert_eq!(error.code, "CROSS_COMPANY_PAIRING_FORBIDDEN");
        assert_eq!(repo.saves, 0);
        assert!(repo.pair.is_none());
    }

    #[tokio::test]
    async fn detach_through_repository_is_terminal() {
        let mut repo = Fake::default();
        propose_installation_pair(&mut repo, propose())
            .await
            .unwrap();
        decide_installation_pair(&mut repo, "pair-1", &decide(), 200)
            .await
            .unwrap();
        repo.detach_work = Some(detach_work());
        repo.detach_proof = Some(detach_proof());
        let outcome = detach_installation_pair_with_clearance(
            &mut repo,
            "pair-1",
            2,
            &detach_approval(),
            500,
        )
        .await
        .unwrap();
        assert_eq!(outcome.pair.state, PairState::Detached);
        assert_eq!(outcome.pair.terminal_at, Some(500));
        let error = resume_installation_pair(&mut repo, "pair-1", 3, 600)
            .await
            .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_TERMINAL");
        let error =
            field_sharing_decision(&mut repo, "pair-1", &key(), "contact", &revision(), 600)
                .await
                .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_DETACHED");
    }

    #[tokio::test]
    async fn expired_suspended_pair_resume_never_saves() {
        let mut repo = Fake::default();
        propose_installation_pair(&mut repo, propose())
            .await
            .unwrap();
        decide_installation_pair(&mut repo, "pair-1", &decide(), 200)
            .await
            .unwrap();
        suspend_installation_pair(&mut repo, "pair-1", 2)
            .await
            .unwrap();
        let saves = repo.saves;
        let error = resume_installation_pair(&mut repo, "pair-1", 3, 1_000)
            .await
            .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_EXPIRED");
        assert_eq!(repo.saves, saves);
        assert_eq!(repo.pair.as_ref().unwrap().state, PairState::Suspended);
        let resumed = resume_installation_pair(&mut repo, "pair-1", 3, 999)
            .await
            .unwrap();
        assert_eq!(resumed.state, PairState::Active);
        assert_eq!(resumed.version, 4);
    }

    fn detach_approval() -> DetachApproval {
        DetachApproval {
            branch_approver_person_id: "person-branch".to_owned(),
            branch_approver_user_id: UserId::new("user-branch").unwrap(),
            centre_approver_person_id: "person-centre".to_owned(),
            centre_approver_user_id: UserId::new("user-centre").unwrap(),
            grant_revision: revision(),
            manifest_ref: "manifest-1".to_owned(),
            rollback_plan_ref: "rollback-1".to_owned(),
            replacement_sign_in_approved: true,
        }
    }

    fn detach_proof() -> DetachSuccessorProof {
        DetachSuccessorProof {
            pair_id: RecordId::new("pair-1").unwrap(),
            pair_version: 2,
            agreement_ref: "agreement-1".to_owned(),
            grant_revision: revision(),
            branch_approver_person_id: "person-branch".to_owned(),
            branch_approver_user_id: UserId::new("user-branch").unwrap(),
            centre_approver_person_id: "person-centre".to_owned(),
            centre_approver_user_id: UserId::new("user-centre").unwrap(),
            manifest_ref: "manifest-1".to_owned(),
            rollback_plan_ref: "rollback-1".to_owned(),
            replacement_sign_in_approved: true,
            verified_at: 400,
        }
    }

    fn detach_work() -> Vec<DetachWorkItem> {
        vec![
            DetachWorkItem {
                item_id: "work-inventory".to_owned(),
                kind: DetachWorkKind::UnreconciledInventory,
                disposition: DetachWorkDisposition::Reconciled,
                owner_person_id: "person-owner".to_owned(),
                carried_amount: None,
                branch_approver_person_id: None,
                centre_approver_person_id: None,
                closure_at: None,
            },
            DetachWorkItem {
                item_id: "work-invoice".to_owned(),
                kind: DetachWorkKind::UnpaidInvoice,
                disposition: DetachWorkDisposition::CarriedOver,
                owner_person_id: "person-owner".to_owned(),
                carried_amount: Some(500),
                branch_approver_person_id: Some("person-branch".to_owned()),
                centre_approver_person_id: Some("person-centre".to_owned()),
                closure_at: Some(900),
            },
        ]
    }

    fn detach_repo() -> Fake {
        Fake {
            pair: Some(active_pair()),
            detach_work: Some(detach_work()),
            detach_proof: Some(detach_proof()),
            ..Fake::default()
        }
    }

    #[tokio::test]
    async fn detach_with_clearance_through_repository() {
        let mut repo = detach_repo();
        let outcome = detach_installation_pair_with_clearance(
            &mut repo,
            "pair-1",
            2,
            &detach_approval(),
            500,
        )
        .await
        .unwrap();
        assert_eq!(outcome.pair.state, PairState::Detached);
        assert_eq!(outcome.pair.terminal_at, Some(500));
        assert_eq!(outcome.clearance.reconciled_count, 1);
        assert_eq!(outcome.clearance.carried_count, 1);
        assert_eq!(outcome.clearance.manifest_ref, "manifest-1");
        assert_eq!(repo.saves, 1);
    }

    #[tokio::test]
    async fn detach_with_clearance_fails_closed_without_save() {
        let mut repo = Fake {
            pair: Some(active_pair()),
            ..Fake::default()
        };
        let error = detach_installation_pair_with_clearance(
            &mut repo,
            "pair-1",
            2,
            &detach_approval(),
            500,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "DETACH_OPEN_WORK_UNSUPPORTED");
        assert_eq!(repo.saves, 0);
        assert_eq!(repo.pair.as_ref().unwrap().state, PairState::Active);

        let mut repo = Fake {
            pair: Some(active_pair()),
            detach_work: Some(detach_work()),
            ..Fake::default()
        };
        let error = detach_installation_pair_with_clearance(
            &mut repo,
            "pair-1",
            2,
            &detach_approval(),
            500,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "DETACH_SUCCESSOR_PROOF_UNSUPPORTED");
        assert_eq!(repo.saves, 0);
        assert_eq!(repo.pair.as_ref().unwrap().state, PairState::Active);

        let mut repo = detach_repo();
        let mut unresolved = detach_work()[0].clone();
        unresolved.disposition = DetachWorkDisposition::Closed;
        repo.detach_work = Some(vec![unresolved]);
        let error = detach_installation_pair_with_clearance(
            &mut repo,
            "pair-1",
            2,
            &detach_approval(),
            500,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "DETACH_WORK_UNRESOLVED");
        assert_eq!(repo.saves, 0);

        let mut no_replacement = detach_proof();
        no_replacement.replacement_sign_in_approved = false;
        let mut wrong_approver = detach_proof();
        wrong_approver.branch_approver_person_id = "person-other".to_owned();
        let mut future_proof = detach_proof();
        future_proof.verified_at = 501;
        for proof in [no_replacement, wrong_approver, future_proof] {
            let mut repo = detach_repo();
            repo.detach_proof = Some(proof);
            let error = detach_installation_pair_with_clearance(
                &mut repo,
                "pair-1",
                2,
                &detach_approval(),
                500,
            )
            .await
            .unwrap_err();
            assert_eq!(error.code, "DETACH_SUCCESSOR_PROOF_INVALID");
            assert_eq!(repo.saves, 0);
            assert_eq!(repo.pair.as_ref().unwrap().state, PairState::Active);
        }

        let mut repo = detach_repo();
        let mut stale_proof = detach_proof();
        stale_proof.grant_revision = "d".repeat(64);
        repo.detach_proof = Some(stale_proof);
        let error = detach_installation_pair_with_clearance(
            &mut repo,
            "pair-1",
            2,
            &detach_approval(),
            500,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "DETACH_APPROVAL_STALE");
        assert_eq!(repo.saves, 0);

        let mut wrong_pair_proof = detach_proof();
        wrong_pair_proof.pair_id = RecordId::new("pair-2").unwrap();
        let mut mismatched_approval = detach_approval();
        mismatched_approval.grant_revision = "d".repeat(64);
        let mut self_proof = detach_proof();
        self_proof.branch_approver_person_id = "person-initiator".to_owned();
        let mut self_approval = detach_approval();
        self_approval.branch_approver_person_id = "person-initiator".to_owned();
        let mut early_proof = detach_proof();
        early_proof.verified_at = 50;
        let mut manifest_proof = detach_proof();
        manifest_proof.manifest_ref = "manifest-2".to_owned();
        let mut rollback_proof = detach_proof();
        rollback_proof.rollback_plan_ref = "rollback-2".to_owned();
        let mut agreement_proof = detach_proof();
        agreement_proof.agreement_ref = "agreement-2".to_owned();
        let mut version_proof = detach_proof();
        version_proof.pair_version = 1;
        let invalid_cases: Vec<(DetachSuccessorProof, DetachApproval, i64, &str)> = vec![
            (wrong_pair_proof, detach_approval(), 500, "DETACH_SUCCESSOR_PROOF_INVALID"),
            (detach_proof(), mismatched_approval, 500, "DETACH_APPROVAL_STALE"),
            (self_proof, self_approval, 500, "DETACH_SUCCESSOR_PROOF_INVALID"),
            (early_proof, detach_approval(), 500, "DETACH_SUCCESSOR_PROOF_INVALID"),
            (manifest_proof, detach_approval(), 500, "DETACH_SUCCESSOR_PROOF_INVALID"),
            (rollback_proof, detach_approval(), 500, "DETACH_SUCCESSOR_PROOF_INVALID"),
            (agreement_proof, detach_approval(), 500, "DETACH_SUCCESSOR_PROOF_INVALID"),
            (version_proof, detach_approval(), 500, "INSTALLATION_PAIR_REVISION_STALE"),
            (
                detach_proof(),
                detach_approval(),
                400 + DETACH_SUCCESSOR_PROOF_MAX_AGE_MS + 1,
                "DETACH_SUCCESSOR_PROOF_INVALID",
            ),
        ];
        for (proof, approval, now, code) in invalid_cases {
            let mut repo = detach_repo();
            repo.detach_proof = Some(proof);
            let error = detach_installation_pair_with_clearance(
                &mut repo,
                "pair-1",
                2,
                &approval,
                now,
            )
            .await
            .unwrap_err();
            assert_eq!(error.code, code);
            assert_eq!(repo.saves, 0);
            assert_eq!(repo.pair.as_ref().unwrap().state, PairState::Active);
        }

        let mut repo = detach_repo();
        let error = detach_installation_pair_with_clearance(
            &mut repo,
            "pair-1",
            99,
            &detach_approval(),
            500,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_REVISION_STALE");
        assert_eq!(repo.saves, 0);
        assert_eq!(repo.pair.as_ref().unwrap().state, PairState::Active);

        let mut repo = detach_repo();
        repo.pair.as_mut().unwrap().agreement_ref = String::new();
        let error = detach_installation_pair_with_clearance(
            &mut repo,
            "pair-1",
            2,
            &detach_approval(),
            500,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "DETACH_SUCCESSOR_PROOF_INVALID");
        assert_eq!(repo.saves, 0);
        assert_eq!(repo.pair.as_ref().unwrap().state, PairState::Active);
    }

    #[tokio::test]
    async fn detach_proof_at_max_age_boundary_still_detaches() {
        let now = 400 + DETACH_SUCCESSOR_PROOF_MAX_AGE_MS;
        let mut repo = detach_repo();
        let mut work = detach_work();
        for item in work.iter_mut() {
            if item.disposition == DetachWorkDisposition::CarriedOver {
                item.closure_at = Some(now + 1);
            }
        }
        repo.detach_work = Some(work);
        let outcome = detach_installation_pair_with_clearance(
            &mut repo,
            "pair-1",
            2,
            &detach_approval(),
            now,
        )
        .await
        .unwrap();
        assert_eq!(outcome.pair.state, PairState::Detached);
        assert_eq!(repo.saves, 1);
    }

    #[tokio::test]
    async fn missing_pair_is_not_found() {
        let mut repo = Fake::default();
        let error = decide_installation_pair(&mut repo, "pair-9", &decide(), 200)
            .await
            .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
    }

    fn active_pair() -> InstallationPair {
        let mut pair = propose_pair(propose()).unwrap();
        pair.activate(&decide(), 200).unwrap();
        pair
    }

    fn catalog() -> PermissionCatalog {
        PermissionCatalog::new(vec![PermissionMetadata {
            id: "module.crm.read".to_owned(),
            label: "module.crm.read".to_owned(),
            module: "crm".to_owned(),
            roles: Vec::new(),
            conditions: Vec::new(),
            risk: "normal".to_owned(),
            availability: PermissionAvailability::Live,
            namespace: PermissionNamespace::Customer,
            permitted_scopes: None,
            identity_based: false,
            edition: PermissionEdition::Community,
        }])
        .unwrap()
    }

    fn grant_batch(expected_revision: String, direction: PairDirection) -> AppGrantBatch {
        AppGrantBatch {
            pair_id: RecordId::new("pair-1").unwrap(),
            expected_revision,
            changes: vec![AppGrantChange::Upsert {
                package_id: "crm".to_owned(),
                directions: vec![direction],
                permission_ids: vec!["module.crm.read".to_owned()],
                expected_version: 0,
            }],
            idempotency_key: "app-grant-key-0001".to_owned(),
        }
    }

    #[derive(Default)]
    struct FakeGrants {
        pair: Option<InstallationPair>,
        grants: Vec<PairAppGrant>,
        receipts: Vec<AppGrantBatchReceipt>,
        tombstones: Vec<FieldRevocationTombstone>,
        fail_tombstones: bool,
        grant_saves: usize,
        receipt_saves: usize,
        skip_receipt_save: bool,
    }

    impl PairAppGrantRepository for FakeGrants {
        type Error = BusinessError;

        fn load_pair<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Option<InstallationPair>, Self::Error> {
            Box::pin(async move { Ok(self.pair.clone()) })
        }

        fn load_app_grants<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Vec<PairAppGrant>, Self::Error> {
            Box::pin(async move { Ok(self.grants.clone()) })
        }

        fn save_app_grants<'a>(
            &'a mut self,
            _pair_id: &'a str,
            grants: &'a [PairAppGrant],
        ) -> PairFuture<'a, (), Self::Error> {
            Box::pin(async move {
                self.grant_saves += 1;
                self.grants = grants.to_vec();
                Ok(())
            })
        }

        fn load_app_grant_receipt<'a>(
            &'a mut self,
            key: &'a str,
        ) -> PairFuture<'a, Option<AppGrantBatchReceipt>, Self::Error> {
            Box::pin(async move {
                Ok(self
                    .receipts
                    .iter()
                    .find(|receipt| receipt.key == key)
                    .cloned())
            })
        }

        fn save_app_grant_receipt<'a>(
            &'a mut self,
            receipt: &'a AppGrantBatchReceipt,
        ) -> PairFuture<'a, (), Self::Error> {
            Box::pin(async move {
                self.receipt_saves += 1;
                if !self.skip_receipt_save {
                    self.receipts.push(receipt.clone());
                }
                Ok(())
            })
        }

        fn load_revocation_tombstones<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Vec<FieldRevocationTombstone>, Self::Error> {
            Box::pin(async move {
                if self.fail_tombstones {
                    Err(revocation_register_unsupported())
                } else {
                    Ok(self.tombstones.clone())
                }
            })
        }
    }

    #[tokio::test]
    async fn app_grant_batch_applies_once_and_replays_without_reapplying() {
        let pair = active_pair();
        let empty = pair_app_grant_revision(&pair.id, &[]).unwrap();
        let mut repo = FakeGrants {
            pair: Some(pair),
            ..FakeGrants::default()
        };
        let input = grant_batch(empty, PairDirection::Send);
        let outcome = apply_pair_app_grant_batch(&mut repo, &catalog(), &input, 300)
            .await
            .unwrap();
        assert_eq!(outcome.grants.len(), 1);
        assert_eq!(outcome.grants[0].version, 1);
        assert_eq!(repo.grant_saves, 1);
        assert_eq!(repo.receipt_saves, 1);
        let replayed = apply_pair_app_grant_batch(&mut repo, &catalog(), &input, 300)
            .await
            .unwrap();
        assert_eq!(replayed, outcome);
        assert_eq!(repo.grant_saves, 1);
        assert_eq!(repo.receipt_saves, 1);
        assert_eq!(repo.grants[0].version, 1);
        admit_pair_app_traffic(&mut repo, "pair-1", "crm", PairDirection::Send, 300)
            .await
            .unwrap();
        let error =
            admit_pair_app_traffic(&mut repo, "pair-1", "crm", PairDirection::Transact, 300)
                .await
                .unwrap_err();
        assert_eq!(error.code, "PAIR_APP_DIRECTION_DENIED");
        let error = admit_pair_app_traffic(&mut repo, "pair-1", "pos", PairDirection::Send, 300)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PAIR_APP_GRANT_NOT_FOUND");
    }

    #[tokio::test]
    async fn expired_pair_denies_app_traffic_and_grant_batch() {
        let pair = active_pair();
        let empty = pair_app_grant_revision(&pair.id, &[]).unwrap();
        let mut repo = FakeGrants {
            pair: Some(pair),
            grants: admitted_grants(1),
            ..FakeGrants::default()
        };
        admit_pair_app_traffic(&mut repo, "pair-1", "crm", PairDirection::Send, 999)
            .await
            .unwrap();
        let error = admit_pair_app_traffic(&mut repo, "pair-1", "crm", PairDirection::Send, 1_000)
            .await
            .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_EXPIRED");
        let error = apply_pair_app_grant_batch(
            &mut repo,
            &catalog(),
            &grant_batch(empty, PairDirection::Send),
            1_000,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_EXPIRED");
        assert_eq!(repo.grant_saves, 0);
        assert_eq!(repo.receipt_saves, 0);
    }

    fn admitted_grants(version: i64) -> Vec<PairAppGrant> {
        vec![PairAppGrant {
            pair_id: RecordId::new("pair-1").unwrap(),
            package_id: "crm".to_owned(),
            directions: vec![PairDirection::Send],
            permission_ids: vec!["module.crm.read".to_owned()],
            grant_revision: revision(),
            state: crate::domain::field_sharing::PairAppGrantState::Active,
            version,
        }]
    }

    fn app_scope_tombstone(app_id: &str, field_version: i64) -> FieldRevocationTombstone {
        FieldRevocationTombstone {
            pair_id: RecordId::new("pair-1").unwrap(),
            scope: RevocationScope::App {
                app_id: app_id.to_owned(),
            },
            grant_revision: revision(),
            field_version: Some(field_version),
            revoked_at: 300,
            approver_person_id: "person-approver".to_owned(),
            reason: "agreement-ended".to_owned(),
            retention: CentralCopyRetention::Retain,
            evidence_under_hold: false,
        }
    }

    #[tokio::test]
    async fn app_tombstone_denies_pair_app_traffic() {
        let mut repo = FakeGrants {
            pair: Some(active_pair()),
            grants: admitted_grants(1),
            tombstones: vec![app_scope_tombstone("crm", 1)],
            ..FakeGrants::default()
        };
        let error = admit_pair_app_traffic(&mut repo, "pair-1", "crm", PairDirection::Send, 300)
            .await
            .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_REVOKED");
    }

    #[tokio::test]
    async fn pair_tombstone_denies_pair_app_traffic() {
        let tombstone = FieldRevocationTombstone {
            pair_id: RecordId::new("pair-1").unwrap(),
            scope: RevocationScope::Pair,
            grant_revision: revision(),
            field_version: None,
            revoked_at: 300,
            approver_person_id: "person-approver".to_owned(),
            reason: "agreement-ended".to_owned(),
            retention: CentralCopyRetention::Retain,
            evidence_under_hold: false,
        };
        let mut repo = FakeGrants {
            pair: Some(active_pair()),
            grants: admitted_grants(1),
            tombstones: vec![tombstone],
            ..FakeGrants::default()
        };
        let error = admit_pair_app_traffic(&mut repo, "pair-1", "crm", PairDirection::Send, 300)
            .await
            .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_REVOKED");
    }

    #[tokio::test]
    async fn successor_grant_above_app_tombstone_admits_traffic() {
        let mut repo = FakeGrants {
            pair: Some(active_pair()),
            grants: admitted_grants(2),
            tombstones: vec![app_scope_tombstone("crm", 1)],
            ..FakeGrants::default()
        };
        admit_pair_app_traffic(&mut repo, "pair-1", "crm", PairDirection::Send, 300)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn field_tombstone_does_not_deny_app_traffic() {
        let tombstone = FieldRevocationTombstone {
            pair_id: RecordId::new("pair-1").unwrap(),
            scope: RevocationScope::Field {
                key: cmd_key("room_charge.amount"),
            },
            grant_revision: revision(),
            field_version: Some(1),
            revoked_at: 300,
            approver_person_id: "person-approver".to_owned(),
            reason: "agreement-ended".to_owned(),
            retention: CentralCopyRetention::Retain,
            evidence_under_hold: false,
        };
        let mut repo = FakeGrants {
            pair: Some(active_pair()),
            grants: admitted_grants(1),
            tombstones: vec![tombstone],
            ..FakeGrants::default()
        };
        admit_pair_app_traffic(&mut repo, "pair-1", "crm", PairDirection::Send, 300)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn admit_fails_closed_when_tombstone_register_unavailable() {
        let mut repo = FakeGrants {
            pair: Some(active_pair()),
            grants: admitted_grants(1),
            fail_tombstones: true,
            ..FakeGrants::default()
        };
        let error = admit_pair_app_traffic(&mut repo, "pair-1", "crm", PairDirection::Send, 300)
            .await
            .unwrap_err();
        assert_eq!(error.code, "FIELD_REVOCATION_UNSUPPORTED");
    }

    #[tokio::test]
    async fn same_key_with_different_payload_conflicts_without_saving() {
        let pair = active_pair();
        let empty = pair_app_grant_revision(&pair.id, &[]).unwrap();
        let mut repo = FakeGrants {
            pair: Some(pair),
            ..FakeGrants::default()
        };
        apply_pair_app_grant_batch(
            &mut repo,
            &catalog(),
            &grant_batch(empty.clone(), PairDirection::Send),
            300,
        )
        .await
        .unwrap();
        let error = apply_pair_app_grant_batch(
            &mut repo,
            &catalog(),
            &grant_batch(empty, PairDirection::Transact),
            300,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PAIR_APP_GRANT_IDEMPOTENCY_CONFLICT");
        assert_eq!(repo.grant_saves, 1);
        assert_eq!(repo.receipt_saves, 1);
        assert_eq!(repo.grants[0].directions, [PairDirection::Send]);
    }

    #[tokio::test]
    async fn stale_app_grant_revision_never_saves() {
        let mut repo = FakeGrants {
            pair: Some(active_pair()),
            ..FakeGrants::default()
        };
        let error = apply_pair_app_grant_batch(
            &mut repo,
            &catalog(),
            &grant_batch("d".repeat(64), PairDirection::Send),
            300,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PAIR_APP_GRANT_REVISION_STALE");
        assert_eq!(repo.grant_saves, 0);
        assert_eq!(repo.receipt_saves, 0);
    }

    #[tokio::test]
    async fn app_grants_for_missing_pair_are_not_found() {
        let mut repo = FakeGrants::default();
        let error = apply_pair_app_grant_batch(
            &mut repo,
            &catalog(),
            &grant_batch("d".repeat(64), PairDirection::Send),
            300,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
        assert_eq!(repo.grant_saves, 0);
        assert_eq!(repo.receipt_saves, 0);
    }

    fn cmd_key(field_id: &str) -> FieldSharingKey {
        FieldSharingKey {
            app_id: "pos".to_owned(),
            module_id: "pos".to_owned(),
            record_type: "room_charge".to_owned(),
            field_id: field_id.to_owned(),
        }
    }

    fn cmd_grant(direction: PairDirection) -> PairAppGrant {
        PairAppGrant {
            pair_id: RecordId::new("pair-1").unwrap(),
            package_id: "pos".to_owned(),
            directions: vec![direction],
            permission_ids: vec!["pos.sell".to_owned()],
            grant_revision: revision(),
            state: crate::domain::field_sharing::PairAppGrantState::Active,
            version: 1,
        }
    }

    fn cmd_registry() -> PublicationRegistry {
        PublicationRegistry {
            pair_id: RecordId::new("pair-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            source_installation_id: InstallationId::new("install-a").unwrap(),
            target_installation_id: InstallationId::new("install-b").unwrap(),
            grant_revision: revision(),
            freshness: SnapshotFreshness {
                source_installation_id: InstallationId::new("install-a").unwrap(),
                version: 1,
                captured_at: 100,
                fresh_until: 1_000_000,
                digest: "e".repeat(64),
            },
            fields: vec![PublishedField {
                key: cmd_key("room_charge.amount"),
                sharing: SharingDisposition::Shareable,
                purpose: "charge".to_owned(),
                kind: FieldClass::Normal,
                effective_at: 150,
            }],
        }
    }

    fn cmd_policy() -> FieldSharingPolicy {
        FieldSharingPolicy {
            pair_id: RecordId::new("pair-1").unwrap(),
            app_id: "pos".to_owned(),
            module_id: "pos".to_owned(),
            record_type: "room_charge".to_owned(),
            field_id: "room_charge.amount".to_owned(),
            sharing: SharingDisposition::Shareable,
            purpose: "charge".to_owned(),
            approver_person_id: "person-peer".to_owned(),
            effective_at: 150,
            grant_revision: revision(),
            version: 1,
            field_class: Some(FieldClass::Normal),
            fresh_until: Some(2_000_000),
        }
    }

    fn cmd_access() -> FieldAccessGrant {
        FieldAccessGrant {
            key: cmd_key("room_charge.amount"),
            access: FieldAccess {
                disposition: FieldDisposition::Ranged {
                    min: 0,
                    max: 100_000,
                },
                can_read: true,
                can_write: true,
                can_export: true,
            },
        }
    }

    fn cmd_input(amount: i64) -> CommandInput {
        CommandInput {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            purpose: "charge".to_owned(),
            fields: vec![(cmd_key("room_charge.amount"), amount)],
            target: None,
        }
    }

    fn cmd_fields(amount: i64) -> Vec<ProjectedField<i64>> {
        vec![ProjectedField {
            key: cmd_key("room_charge.amount"),
            value: amount,
            masked: false,
        }]
    }

    fn cmd_intent(amount: i64, sent_at: Option<i64>) -> CommandIntent {
        let fields = cmd_fields(amount);
        CommandIntent {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            purpose: "charge".to_owned(),
            payload_hash: command_payload_hash(
                &RecordId::new("pair-1").unwrap(),
                "pos",
                "charge_to_room",
                "charge",
                &fields,
            )
            .unwrap(),
            grant_revision: revision(),
            prepared_at: 200,
            sent_at,
            fields,
            target: None,
        }
    }

    fn cmd_receipt(intent: &CommandIntent, outcome: ReceiptOutcome) -> CommandReceipt {
        CommandReceipt {
            command_id: intent.command_id.clone(),
            pair_id: intent.pair_id.clone(),
            package_id: intent.package_id.clone(),
            kind: intent.kind.clone(),
            payload_hash: intent.payload_hash.clone(),
            outcome,
            reason: None,
            recorded_at: 250,
            checked_at: 250,
        }
    }

    #[derive(Default)]
    struct FakeCommands {
        pair: Option<InstallationPair>,
        grants: Vec<PairAppGrant>,
        policies: Vec<FieldSharingPolicy>,
        tombstones: Vec<FieldRevocationTombstone>,
        registry: Option<PublicationRegistry>,
        access: Vec<FieldAccessGrant>,
        intents: Vec<CommandIntent>,
        receipts: Vec<CommandReceipt>,
        race_intent: Option<CommandIntent>,
        bindings: Vec<CommandCallerBinding>,
        no_binding: bool,
    }

    fn cmd_repo() -> FakeCommands {
        FakeCommands {
            pair: Some(active_pair()),
            grants: vec![cmd_grant(PairDirection::Transact)],
            policies: vec![cmd_policy()],
            registry: Some(cmd_registry()),
            access: vec![cmd_access()],
            ..FakeCommands::default()
        }
    }

    fn offline_context(expires_at: i64) -> AuthorizedWorkContext {
        use crate::domain::effective_authority::{
            CommandIamMetadata, WorkAuthorizationRequest, WorkPermissionRequirement,
        };
        use crate::domain::work_context::{
            CurrentWorkSelection, WorkAssignmentFact, WorkScopeKind, WorkspaceLineageFact,
        };
        use erpx_platform_shared_server::public::AssignmentId;
        use std::collections::BTreeSet;

        let user = UserId::new("user-initiator").unwrap();
        AuthorizedWorkContext {
            prepared_holding_token: None,
            admitted_access: WorkAuthorizationRequest {
                permission: WorkPermissionRequirement::Exact("module.crm.read".to_owned()),
                module: Some("crm".to_owned()),
                destination: "/crm".into(),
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
                    modules: vec!["crm".to_owned()],
                    scope_kind: WorkScopeKind::Holding,
                    scope_node_id: None,
                    version: 2,
                    valid_from: 100,
                    valid_until: 100_000,
                    revoked: false,
                },
                revision: 5,
                role_revision: 2,
                expires_at,
            },
            beta: false,
            edition: PermissionEdition::Community,
            permissions: BTreeSet::from(["module.crm.read".to_owned()]),
            grantable_permissions: vec![],
            modules: vec!["crm".to_owned()],
            person_user_ids: BTreeSet::from([user]),
            person_id: None,
            principal_id: "principal-1".to_owned(),
            identity_version: 3,
            hr_appointment_version: Some(2),
            emergency_until: None,
            expires_at,
            command_iam: CommandIamMetadata {
                person_user_ids: vec![],
                emergency_until: None,
                role_revision: 2,
                identity_version: 3,
                permissions: vec!["module.crm.read".to_owned()],
                hr_appointment_version: Some(2),
                grantable_permissions: vec![],
                principal_id: "principal-1".to_owned(),
                person_id: None,
                fresh_until: None,
            },
        }
    }

    #[tokio::test]
    async fn offline_prepare_without_grant_queues_nothing() {
        let mut repo = cmd_repo();
        let context = offline_context(300);
        let error = prepare_pair_command_offline(&mut repo, &cmd_input(1500), None, &context, 200)
            .await
            .unwrap_err();
        assert_eq!(error.code, "OFFLINE_GRANT_REQUIRED");
        assert!(repo.intents.is_empty());
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn offline_prepare_with_expired_grant_queues_nothing() {
        let mut repo = cmd_repo();
        let context = offline_context(300);
        let grant = WorkflowOfflineGrant::issue(&context);
        let error =
            prepare_pair_command_offline(&mut repo, &cmd_input(1500), Some(&grant), &context, 300)
                .await
                .unwrap_err();
        assert_eq!(error.code, "WORKFLOW_GRANT_EXPIRED");
        assert!(repo.intents.is_empty());
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn offline_prepare_with_unexpired_grant_queues_command() {
        let mut repo = cmd_repo();
        let context = offline_context(300);
        let grant = WorkflowOfflineGrant::issue(&context);
        let prepared =
            prepare_pair_command_offline(&mut repo, &cmd_input(1500), Some(&grant), &context, 200)
                .await
                .unwrap();
        assert!(matches!(prepared, PairCommandPrepare::Ready { .. }));
        assert_eq!(repo.intents.len(), 1);
    }

    impl PairCommandRepository for FakeCommands {
        type Error = BusinessError;

        fn load_pair<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Option<InstallationPair>, Self::Error> {
            Box::pin(async move { Ok(self.pair.clone()) })
        }

        fn load_app_grants<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Vec<PairAppGrant>, Self::Error> {
            Box::pin(async move { Ok(self.grants.clone()) })
        }

        fn load_policies<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Vec<FieldSharingPolicy>, Self::Error> {
            Box::pin(async move { Ok(self.policies.clone()) })
        }

        fn load_revocation_tombstones<'a>(
            &'a mut self,
            pair_id: &'a str,
        ) -> PairFuture<'a, Vec<FieldRevocationTombstone>, Self::Error> {
            Box::pin(async move {
                Ok(self
                    .tombstones
                    .iter()
                    .filter(|row| row.pair_id.as_str() == pair_id)
                    .cloned()
                    .collect())
            })
        }

        fn load_publication_registry<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Option<PublicationRegistry>, Self::Error> {
            Box::pin(async move { Ok(self.registry.clone()) })
        }

        fn load_field_access<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Vec<FieldAccessGrant>, Self::Error> {
            Box::pin(async move { Ok(self.access.clone()) })
        }

        fn load_command_intent<'a>(
            &'a mut self,
            command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandIntent>, Self::Error> {
            Box::pin(async move {
                Ok(self
                    .intents
                    .iter()
                    .find(|row| row.command_id == command_id)
                    .cloned())
            })
        }

        fn save_command_intent<'a>(
            &'a mut self,
            intent: &'a CommandIntent,
        ) -> PairFuture<'a, (), Self::Error> {
            Box::pin(async move {
                if let Some(race) = self.race_intent.take() {
                    match self
                        .intents
                        .iter_mut()
                        .find(|row| row.command_id == race.command_id)
                    {
                        Some(row) => *row = race,
                        None => self.intents.push(race),
                    }
                    return Ok(());
                }
                match self
                    .intents
                    .iter_mut()
                    .find(|row| row.command_id == intent.command_id)
                {
                    Some(row) if row.payload_hash == intent.payload_hash => *row = intent.clone(),
                    Some(_) => {}
                    None => self.intents.push(intent.clone()),
                }
                Ok(())
            })
        }

        fn load_command_caller_binding<'a>(
            &'a mut self,
            command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandCallerBinding>, Self::Error> {
            Box::pin(async move {
                if let Some(binding) = self
                    .bindings
                    .iter()
                    .find(|row| row.command_id == command_id)
                {
                    return Ok(Some(binding.clone()));
                }
                if self.no_binding {
                    return Ok(None);
                }
                let Some(intent) = self
                    .intents
                    .iter()
                    .find(|row| row.command_id == command_id)
                    .cloned()
                else {
                    return Ok(None);
                };
                let Some(pair) = self.pair.clone() else {
                    return Ok(None);
                };
                Ok(Some(CommandCallerBinding {
                    command_id: intent.command_id.clone(),
                    pair_id: intent.pair_id.clone(),
                    company_id: intent.company_id.clone(),
                    holding_id: pair.holding_id.clone(),
                    branch_id: RecordId::new("branch-1").unwrap(),
                    user_id: pair.initiator_user_id.clone(),
                    submitted_at: intent.prepared_at,
                }))
            })
        }

        fn save_command_caller_binding<'a>(
            &'a mut self,
            binding: &'a CommandCallerBinding,
        ) -> PairFuture<'a, (), Self::Error> {
            Box::pin(async move {
                match self
                    .bindings
                    .iter()
                    .find(|row| row.command_id == binding.command_id)
                {
                    Some(row) if row == binding => Ok(()),
                    Some(_) => Err(transport_invalid()),
                    None => {
                        self.bindings.push(binding.clone());
                        Ok(())
                    }
                }
            })
        }

        fn load_command_receipt<'a>(
            &'a mut self,
            command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
            Box::pin(async move {
                Ok(self
                    .receipts
                    .iter()
                    .find(|row| row.command_id == command_id)
                    .cloned())
            })
        }

        fn save_command_receipt<'a>(
            &'a mut self,
            receipt: &'a CommandReceipt,
        ) -> PairFuture<'a, (), Self::Error> {
            Box::pin(async move {
                if !self
                    .receipts
                    .iter()
                    .any(|row| row.command_id == receipt.command_id)
                {
                    self.receipts.push(receipt.clone());
                }
                Ok(())
            })
        }

        fn load_queued_command_intents<'a>(
            &'a mut self,
            pair_id: &'a str,
        ) -> PairFuture<'a, Vec<CommandIntent>, Self::Error> {
            Box::pin(async move {
                let done: Vec<String> = self
                    .receipts
                    .iter()
                    .map(|row| row.command_id.clone())
                    .collect();
                Ok(self
                    .intents
                    .iter()
                    .filter(|intent| {
                        intent.pair_id.as_str() == pair_id
                            && !done.contains(&intent.command_id)
                    })
                    .cloned()
                    .collect())
            })
        }
    }

    #[derive(Clone, Copy, PartialEq)]
    enum FakeMode {
        Confirm,
        Deny,
        Partial,
        LoseReceipt,
        Fail,
    }

    struct FakeTransport {
        mode: FakeMode,
        dest: Vec<CommandReceipt>,
        sent: Vec<CommandEnvelope>,
        lookups: usize,
        lookup_miss: bool,
        lookup_fail: bool,
        lookup_delay_ms: u64,
        send_delay_ms: u64,
        dest_company: CompanyId,
    }

    impl FakeTransport {
        fn new(mode: FakeMode) -> Self {
            Self {
                mode,
                dest: Vec::new(),
                sent: Vec::new(),
                lookups: 0,
                lookup_miss: false,
                lookup_fail: false,
                lookup_delay_ms: 0,
                send_delay_ms: 0,
                dest_company: CompanyId::new("company-1").unwrap(),
            }
        }

        fn record(
            &mut self,
            envelope: &CommandEnvelope,
            outcome: ReceiptOutcome,
            reason: Option<&str>,
        ) -> CommandReceipt {
            let receipt = CommandReceipt {
                command_id: envelope.command_id.clone(),
                pair_id: envelope.pair_id.clone(),
                package_id: envelope.package_id.clone(),
                kind: envelope.kind.clone(),
                payload_hash: envelope.payload_hash.clone(),
                outcome,
                reason: reason.map(str::to_owned),
                recorded_at: 250,
                checked_at: 250,
            };
            self.dest.push(receipt.clone());
            receipt
        }
    }

    impl PairCommandTransport for FakeTransport {
        type Error = BusinessError;

        fn send<'a>(
            &'a mut self,
            envelope: &'a CommandEnvelope,
        ) -> PairFuture<'a, TransportReply, Self::Error> {
            Box::pin(async move {
                if self.send_delay_ms > 0 {
                    tokio::time::sleep(std::time::Duration::from_millis(
                        self.send_delay_ms,
                    ))
                    .await;
                }
                self.sent.push(envelope.clone());
                if self.mode == FakeMode::Fail {
                    return Err(BusinessError::invalid(
                        "PAIR_TRANSPORT_UNAVAILABLE",
                        "The peer installation did not answer.",
                    ));
                }
                if let Some(existing) = self
                    .dest
                    .iter()
                    .find(|row| row.command_id == envelope.command_id)
                {
                    if existing.payload_hash != envelope.payload_hash {
                        return Ok(TransportReply::Receipt(CommandReceipt {
                            command_id: envelope.command_id.clone(),
                            pair_id: envelope.pair_id.clone(),
                            package_id: envelope.package_id.clone(),
                            kind: envelope.kind.clone(),
                            payload_hash: envelope.payload_hash.clone(),
                            outcome: ReceiptOutcome::Conflicted,
                            reason: Some("PAIR_COMMAND_CONFLICTED".to_owned()),
                            recorded_at: 250,
                            checked_at: 250,
                        }));
                    }
                    return Ok(TransportReply::Receipt(existing.clone()));
                }
                let (outcome, reason) = if envelope.company_id != self.dest_company {
                    (ReceiptOutcome::Denied, Some("foreign-company"))
                } else {
                    match self.mode {
                        FakeMode::Confirm | FakeMode::LoseReceipt => {
                            (ReceiptOutcome::Confirmed, None)
                        }
                        FakeMode::Deny => (ReceiptOutcome::Denied, Some("no-such-stay")),
                        FakeMode::Partial => (ReceiptOutcome::Partial, Some("pms-only")),
                        FakeMode::Fail => (ReceiptOutcome::Denied, Some("unreachable")),
                    }
                };
                let receipt = self.record(envelope, outcome, reason);
                if self.mode == FakeMode::LoseReceipt {
                    Ok(TransportReply::Unknown)
                } else {
                    Ok(TransportReply::Receipt(receipt))
                }
            })
        }

        fn lookup_receipt<'a>(
            &'a mut self,
            command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
            Box::pin(async move {
                self.lookups += 1;
                if self.lookup_delay_ms > 0 {
                    tokio::time::sleep(std::time::Duration::from_millis(
                        self.lookup_delay_ms,
                    ))
                    .await;
                }
                if self.lookup_fail {
                    return Err(BusinessError::invalid(
                        "PAIR_TRANSPORT_UNAVAILABLE",
                        "The peer installation did not answer.",
                    ));
                }
                if self.lookup_miss {
                    return Ok(None);
                }
                Ok(self
                    .dest
                    .iter()
                    .find(|row| row.command_id == command_id)
                    .cloned())
            })
        }
    }

    #[tokio::test]
    async fn prepare_stores_intent_and_confirms_exactly_once() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
                .await
                .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(
            outcome.receipt.as_ref().unwrap().outcome,
            ReceiptOutcome::Confirmed
        );
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.intents[0].sent_at, Some(200));
        assert_eq!(repo.intents[0].payload_hash, outcome.payload_hash);
        assert_eq!(repo.intents[0].fields, cmd_fields(1500));
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(transport.sent[0].fields, cmd_fields(1500));
        assert_eq!(transport.sent[0].payload_hash, outcome.payload_hash);
        assert_eq!(transport.dest.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].payload_hash, outcome.payload_hash);
    }

    #[tokio::test]
    async fn targeted_prepare_binds_target_in_intent_and_conflicts_on_change() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let target = CommandTarget {
            property_id: "property-1".to_owned(),
            account_id: "account-2".to_owned(),
            stay_id: "stay-1".to_owned(),
        };
        let mut targeted = cmd_input(1500);
        targeted.target = Some(target.clone());
        let outcome = prepare_and_send_pair_command(&mut repo, &mut transport, &targeted, 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.intents[0].target, Some(target.clone()));
        assert_eq!(
            repo.intents[0].payload_hash,
            command_payload_hash_targeted(
                &RecordId::new("pair-1").unwrap(),
                "pos",
                "charge_to_room",
                "charge",
                &cmd_fields(1500),
                Some(&target),
            )
            .unwrap()
        );
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(transport.sent[0].target, Some(target.clone()));
        let repeat = prepare_and_send_pair_command(&mut repo, &mut transport, &targeted, 300)
            .await
            .unwrap();
        assert_eq!(repeat.status, CommandStatus::Confirmed);
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
        let mut changed = targeted.clone();
        changed.target = Some(CommandTarget {
            account_id: "account-3".to_owned(),
            ..target
        });
        let conflicted = prepare_and_send_pair_command(&mut repo, &mut transport, &changed, 400)
            .await
            .unwrap();
        assert_eq!(conflicted.status, CommandStatus::Conflicted);
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].outcome, ReceiptOutcome::Confirmed);
    }

    #[tokio::test]
    async fn cross_company_pair_is_denied_before_any_send() {
        let mut repo = cmd_repo();
        let mut pair = repo.pair.take().unwrap();
        pair.peer_company_id = CompanyId::new("company-2").unwrap();
        repo.pair = Some(pair);
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
            .await
            .unwrap_err();
        assert_eq!(error.code, "CROSS_COMPANY_PAIRING_FORBIDDEN");
        assert_eq!(transport.sent.len(), 0);
        assert_eq!(transport.dest.len(), 0);
        assert!(repo.intents.is_empty());
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn missing_and_reporting_only_grants_deny_transact_before_send() {
        let mut repo = cmd_repo();
        repo.grants = Vec::new();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PAIR_APP_GRANT_NOT_FOUND");
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.intents.is_empty());

        let mut repo = cmd_repo();
        repo.grants = vec![cmd_grant(PairDirection::ReceiveReport)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PAIR_APP_DIRECTION_DENIED");
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.intents.is_empty());
    }

    #[tokio::test]
    async fn foreign_product_field_is_denied_before_first_send() {
        let mut repo = cmd_repo();
        repo.policies[0].app_id = "crm".to_owned();
        repo.registry.as_mut().unwrap().fields[0].key.app_id = "crm".to_owned();
        repo.access[0].key.app_id = "crm".to_owned();
        let mut input = cmd_input(1500);
        input.fields[0].0.app_id = "crm".to_owned();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error = prepare_and_send_pair_command(&mut repo, &mut transport, &input, 200)
            .await
            .unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.intents.is_empty());
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn foreign_pair_row_is_denied_before_first_send() {
        let mut repo = cmd_repo();
        repo.pair.as_mut().unwrap().id = RecordId::new("pair-2").unwrap();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
            .await
            .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.intents.is_empty());
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn unregistered_field_is_dropped_and_send_proceeds_without_it() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let mut input = cmd_input(1500);
        input.fields.push((cmd_key("room_charge.secret"), 999));
        let outcome = prepare_and_send_pair_command(&mut repo, &mut transport, &input, 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(transport.sent[0].fields, cmd_fields(1500));
        assert_eq!(repo.intents[0].fields, cmd_fields(1500));
        assert_eq!(outcome.payload_hash, cmd_intent(1500, None).payload_hash);

        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let mut input = cmd_input(1500);
        input.fields = vec![(cmd_key("room_charge.secret"), 999)];
        let error = prepare_and_send_pair_command(&mut repo, &mut transport, &input, 200)
            .await
            .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_REGISTERED");
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.intents.is_empty());
    }

    #[tokio::test]
    async fn locked_and_out_of_range_writes_are_denied_before_send() {
        let mut repo = cmd_repo();
        repo.access = vec![FieldAccessGrant {
            key: cmd_key("room_charge.amount"),
            access: FieldAccess {
                disposition: FieldDisposition::Locked,
                can_read: true,
                can_write: true,
                can_export: true,
            },
        }];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
            .await
            .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_LOCKED");
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.intents.is_empty());

        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(200_000), 200)
                .await
                .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_VALUE_OUT_OF_RANGE");
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.intents.is_empty());
    }

    fn acc(key: FieldSharingKey, disposition: FieldDisposition) -> FieldAccessGrant {
        FieldAccessGrant {
            key,
            access: FieldAccess {
                disposition,
                can_read: true,
                can_write: true,
                can_export: true,
            },
        }
    }

    fn fallback_policy() -> FieldSharingPolicy {
        let mut row = cmd_policy();
        row.field_id = "*".to_owned();
        row
    }

    #[tokio::test]
    async fn fallback_only_policy_and_access_admit_before_send() {
        let mut repo = cmd_repo();
        repo.policies = vec![fallback_policy()];
        repo.access = vec![acc(
            cmd_key("*"),
            FieldDisposition::Ranged {
                min: 0,
                max: 100_000,
            },
        )];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(transport.sent.len(), 1);
    }

    #[tokio::test]
    async fn exact_ranged_access_respects_hq_ceiling_before_send() {
        let ranged = || {
            vec![
                acc(
                    cmd_key("room_charge.amount"),
                    FieldDisposition::Ranged {
                        min: 3_000,
                        max: 4_000,
                    },
                ),
                acc(
                    cmd_key("*"),
                    FieldDisposition::Ranged {
                        min: 2_000,
                        max: 3_000,
                    },
                ),
            ]
        };
        let mut repo = cmd_repo();
        repo.policies = vec![cmd_policy(), fallback_policy()];
        repo.access = ranged();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(3_500), 200)
            .await
            .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_VALUE_OUT_OF_RANGE");
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.intents.is_empty());

        let mut repo = cmd_repo();
        repo.policies = vec![cmd_policy(), fallback_policy()];
        repo.access = ranged();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(3_000), 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(transport.sent.len(), 1);

        let mut repo = cmd_repo();
        repo.policies = vec![cmd_policy(), fallback_policy()];
        repo.access = ranged();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(2_500), 200)
            .await
            .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_VALUE_OUT_OF_RANGE");
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.intents.is_empty());
    }

    #[tokio::test]
    async fn delegated_exact_access_cannot_widen_hq_ceiling_before_send() {
        let delegated = || {
            vec![
                acc(
                    cmd_key("room_charge.amount"),
                    FieldDisposition::Delegated {
                        min: 3_000,
                        max: 4_000,
                    },
                ),
                acc(
                    cmd_key("*"),
                    FieldDisposition::Ranged {
                        min: 2_000,
                        max: 3_000,
                    },
                ),
            ]
        };
        let mut repo = cmd_repo();
        repo.policies = vec![cmd_policy(), fallback_policy()];
        repo.access = delegated();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(3_500), 200)
            .await
            .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_VALUE_OUT_OF_RANGE");
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.intents.is_empty());

        let mut repo = cmd_repo();
        repo.policies = vec![cmd_policy(), fallback_policy()];
        repo.access = delegated();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(3_000), 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(transport.sent.len(), 1);

        let mut repo = cmd_repo();
        repo.policies = vec![cmd_policy(), fallback_policy()];
        repo.access = vec![
            acc(
                cmd_key("room_charge.amount"),
                FieldDisposition::Delegated {
                    min: 3_000,
                    max: 4_000,
                },
            ),
            acc(cmd_key("*"), FieldDisposition::Locked),
        ];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(3_500), 200)
            .await
            .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_LOCKED");
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.intents.is_empty());

        let mut repo = cmd_repo();
        repo.policies = vec![cmd_policy(), fallback_policy()];
        repo.access = vec![
            acc(
                cmd_key("room_charge.amount"),
                FieldDisposition::Delegated {
                    min: 3_000,
                    max: 4_000,
                },
            ),
            acc(
                cmd_key("*"),
                FieldDisposition::Delegated {
                    min: 2_000,
                    max: 3_000,
                },
            ),
        ];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(3_500), 200)
            .await
            .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_VALUE_OUT_OF_RANGE");
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.intents.is_empty());
    }

    #[tokio::test]
    async fn stale_or_ambiguous_hq_ceiling_does_not_block_delegated_exact() {
        let mut stale = fallback_policy();
        stale.grant_revision = "d".repeat(64);
        let mut repo = cmd_repo();
        repo.policies = vec![cmd_policy(), stale];
        repo.access = vec![
            acc(
                cmd_key("room_charge.amount"),
                FieldDisposition::Delegated {
                    min: 3_000,
                    max: 4_000,
                },
            ),
            acc(
                cmd_key("*"),
                FieldDisposition::Ranged {
                    min: 2_000,
                    max: 3_000,
                },
            ),
        ];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(3_500), 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(transport.sent.len(), 1);

        let mut repo = cmd_repo();
        repo.policies = vec![cmd_policy(), fallback_policy()];
        repo.access = vec![
            acc(
                cmd_key("room_charge.amount"),
                FieldDisposition::Delegated {
                    min: 3_000,
                    max: 4_000,
                },
            ),
            acc(
                cmd_key("*"),
                FieldDisposition::Ranged {
                    min: 2_000,
                    max: 3_000,
                },
            ),
            acc(cmd_key("*"), FieldDisposition::Locked),
        ];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(3_500), 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(transport.sent.len(), 1);
    }

    #[tokio::test]
    async fn ineligible_hq_ceiling_does_not_block_delegated_exact_before_send() {
        let delegated = || {
            vec![
                acc(
                    cmd_key("room_charge.amount"),
                    FieldDisposition::Delegated {
                        min: 3_000,
                        max: 4_000,
                    },
                ),
                acc(
                    cmd_key("*"),
                    FieldDisposition::Ranged {
                        min: 2_000,
                        max: 3_000,
                    },
                ),
            ]
        };
        let mut not_shareable = fallback_policy();
        not_shareable.sharing = SharingDisposition::NotShareable;
        let mut repo = cmd_repo();
        repo.policies = vec![cmd_policy(), not_shareable];
        repo.access = delegated();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(3_500), 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(transport.sent.len(), 1);

        let mut other_purpose = fallback_policy();
        other_purpose.purpose = "other".to_owned();
        let mut repo = cmd_repo();
        repo.policies = vec![cmd_policy(), other_purpose];
        repo.access = delegated();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(3_500), 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(transport.sent.len(), 1);

        let mut exact = cmd_policy();
        exact.version = 2;
        let mut repo = cmd_repo();
        repo.policies = vec![exact, fallback_policy()];
        repo.tombstones = vec![FieldRevocationTombstone {
            pair_id: RecordId::new("pair-1").unwrap(),
            scope: RevocationScope::Field {
                key: cmd_key("room_charge.amount"),
            },
            grant_revision: revision(),
            field_version: Some(1),
            revoked_at: 100,
            approver_person_id: "person-approver".to_owned(),
            reason: "agreement-ended".to_owned(),
            retention: CentralCopyRetention::Retain,
            evidence_under_hold: false,
        }];
        repo.access = delegated();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(3_500), 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(transport.sent.len(), 1);

        let mut not_shareable = fallback_policy();
        not_shareable.sharing = SharingDisposition::NotShareable;
        let mut repo = cmd_repo();
        repo.policies = vec![cmd_policy(), not_shareable];
        repo.access = delegated();
        repo.intents = vec![cmd_intent(3_500, None)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::PolicyChanged,
            400,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes[0].status, CommandStatus::Confirmed);
        assert!(report.outcomes[0].resent);
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn queued_replay_delegated_exact_respects_hq_ceiling() {
        let delegated = || {
            vec![
                acc(
                    cmd_key("room_charge.amount"),
                    FieldDisposition::Delegated {
                        min: 3_000,
                        max: 4_000,
                    },
                ),
                acc(
                    cmd_key("*"),
                    FieldDisposition::Ranged {
                        min: 2_000,
                        max: 3_000,
                    },
                ),
            ]
        };
        let mut repo = cmd_repo();
        repo.policies = vec![cmd_policy(), fallback_policy()];
        repo.access = delegated();
        repo.intents = vec![cmd_intent(3_500, None)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::PolicyChanged,
            400,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes[0].status, CommandStatus::NotYetSent);
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("FIELD_SHARING_VALUE_OUT_OF_RANGE")
        );
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.receipts.is_empty());

        let mut repo = cmd_repo();
        repo.policies = vec![cmd_policy(), fallback_policy()];
        repo.access = delegated();
        repo.intents = vec![cmd_intent(3_000, None)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::PolicyChanged,
            400,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes[0].status, CommandStatus::Confirmed);
        assert!(report.outcomes[0].resent);
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(repo.receipts.len(), 1);

        let mut repo = cmd_repo();
        repo.policies = vec![cmd_policy(), fallback_policy()];
        repo.access = vec![
            acc(
                cmd_key("room_charge.amount"),
                FieldDisposition::Ranged {
                    min: 3_000,
                    max: 4_000,
                },
            ),
            acc(
                cmd_key("*"),
                FieldDisposition::Ranged {
                    min: 2_000,
                    max: 3_000,
                },
            ),
        ];
        repo.intents = vec![cmd_intent(3_500, None)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::PolicyChanged,
            400,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes[0].status, CommandStatus::NotYetSent);
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("FIELD_SHARING_VALUE_OUT_OF_RANGE")
        );
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn stale_grant_revision_is_denied_before_send() {
        let mut repo = cmd_repo();
        repo.registry.as_mut().unwrap().grant_revision = "d".repeat(64);
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
            .await
            .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_STALE");
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.intents.is_empty());
    }

    #[tokio::test]
    async fn retry_of_stale_revision_intent_is_denied_before_send() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        let rotated = "d".repeat(64);
        repo.pair.as_mut().unwrap().grant_revision = rotated.clone();
        repo.policies[0].grant_revision = rotated.clone();
        repo.registry.as_mut().unwrap().grant_revision = rotated;
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 400)
            .await
            .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_STALE");
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn lost_receipt_stays_awaiting_until_lookup_confirms_it() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::LoseReceipt);
        let outcome =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
                .await
                .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert!(outcome.receipt.is_none());
        assert!(repo.receipts.is_empty());
        assert_eq!(transport.dest.len(), 1);
        assert_eq!(repo.intents[0].sent_at, Some(200));

        transport.lookup_miss = true;
        let outcome = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 300)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert_ne!(outcome.status, CommandStatus::Confirmed);
        assert!(repo.receipts.is_empty());
        assert_eq!(transport.sent.len(), 1);

        transport.lookup_miss = false;
        let outcome = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 400)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].checked_at, 400);
        assert_eq!(transport.dest.len(), 1);
        assert_eq!(transport.sent.len(), 1);
    }

    #[tokio::test]
    async fn duplicate_prepare_after_confirmation_sends_nothing_more() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let first = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
            .await
            .unwrap();
        let second =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 300)
                .await
                .unwrap();
        assert_eq!(first.status, CommandStatus::Confirmed);
        assert_eq!(second.status, CommandStatus::Confirmed);
        assert_eq!(second.payload_hash, first.payload_hash);
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(transport.dest.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.intents.len(), 1);
    }

    #[tokio::test]
    async fn prepare_record_split_ready_then_record_confirms() {
        let mut repo = cmd_repo();
        let prepared = prepare_pair_command(&mut repo, &cmd_input(1500), 200)
            .await
            .unwrap();
        let (intent, envelope) = match prepared {
            PairCommandPrepare::Ready { intent, envelope } => (intent, envelope),
            PairCommandPrepare::Done(outcome) => panic!("expected ready, got {outcome:?}"),
        };
        assert_eq!(intent.sent_at, Some(200));
        assert_eq!(envelope.payload_hash, intent.payload_hash);
        assert_eq!(repo.intents.len(), 1);
        assert!(repo.receipts.is_empty());
        let receipt = cmd_receipt(&intent, ReceiptOutcome::Confirmed);
        let outcome = record_pair_command_reply(
            &mut repo,
            &intent,
            TransportReply::Receipt(receipt.clone()),
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(outcome.receipt, Some(receipt));
        assert_eq!(repo.receipts.len(), 1);
        let replay = prepare_pair_command(&mut repo, &cmd_input(1500), 300)
            .await
            .unwrap();
        match replay {
            PairCommandPrepare::Done(outcome) => {
                assert_eq!(outcome.status, CommandStatus::Confirmed);
                assert_eq!(outcome.held, None);
                assert!(outcome.receipt.is_some());
            }
            PairCommandPrepare::Ready { .. } => panic!("expected done replay"),
        }
    }

    #[tokio::test]
    async fn receipt_replay_with_revoked_app_grant_is_done_held() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let first =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
                .await
                .unwrap();
        assert_eq!(first.status, CommandStatus::Confirmed);
        repo.grants[0].state = crate::domain::field_sharing::PairAppGrantState::Revoked;
        let prepared = prepare_pair_command(&mut repo, &cmd_input(1500), 300)
            .await
            .unwrap();
        match prepared {
            PairCommandPrepare::Done(outcome) => {
                assert_eq!(outcome.status, CommandStatus::Confirmed);
                assert_eq!(outcome.held.as_deref(), Some("PAIR_APP_GRANT_REVOKED"));
                assert_eq!(
                    outcome.receipt.as_ref().unwrap().payload_hash,
                    first.payload_hash
                );
            }
            PairCommandPrepare::Ready { .. } => panic!("expected done replay"),
        }
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(repo.receipts.len(), 1);

        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, Some(210))];
        repo.grants[0].state = crate::domain::field_sharing::PairAppGrantState::Revoked;
        let prepared = prepare_pair_command(&mut repo, &cmd_input(1500), 300)
            .await
            .unwrap();
        match prepared {
            PairCommandPrepare::Done(outcome) => {
                assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
                assert_eq!(outcome.held.as_deref(), Some("PAIR_APP_GRANT_REVOKED"));
                assert!(outcome.receipt.is_none());
            }
            PairCommandPrepare::Ready { .. } => panic!("expected done sent replay"),
        }
    }

    #[tokio::test]
    async fn conflict_prepare_keeps_stored_receipt_and_hash() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let first =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
                .await
                .unwrap();
        assert_eq!(first.status, CommandStatus::Confirmed);
        let prepared = prepare_pair_command(&mut repo, &cmd_input(1400), 300)
            .await
            .unwrap();
        match prepared {
            PairCommandPrepare::Done(outcome) => {
                assert_eq!(outcome.status, CommandStatus::Conflicted);
                assert_eq!(outcome.held, None);
                assert_eq!(outcome.payload_hash, first.payload_hash);
                assert_eq!(
                    outcome.receipt.as_ref().unwrap().payload_hash,
                    first.payload_hash
                );
            }
            PairCommandPrepare::Ready { .. } => panic!("expected done conflict"),
        }
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.intents[0].fields, cmd_fields(1500));
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn restart_with_stored_receipt_resumes_without_resending() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.receipts = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        repo.intents = vec![intent];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 300)
                .await
                .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(transport.sent.len(), 0);
        assert_eq!(transport.dest.len(), 0);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn crash_after_prepare_resumes_with_one_send_and_one_receipt() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
                .await
                .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(transport.dest.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.intents[0].sent_at, Some(200));
    }

    #[tokio::test]
    async fn crash_after_send_never_resends_and_lookup_recovers_receipt() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let outcome =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 300)
                .await
                .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert!(outcome.receipt.is_none());
        assert_eq!(transport.sent.len(), 0);
        assert_eq!(transport.dest.len(), 1);
        assert!(repo.receipts.is_empty());
        assert_eq!(repo.intents[0].sent_at, Some(210));
        let verified = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 400)
            .await
            .unwrap();
        assert_eq!(verified.status, CommandStatus::Confirmed);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].checked_at, 400);
        assert_eq!(transport.sent.len(), 0);
        assert_eq!(transport.dest.len(), 1);
    }

    #[tokio::test]
    async fn same_id_with_different_payload_is_conflicted_and_never_forwarded() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let first = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
            .await
            .unwrap();
        assert_eq!(first.status, CommandStatus::Confirmed);
        let conflicted =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1400), 300)
                .await
                .unwrap();
        assert_eq!(conflicted.status, CommandStatus::Conflicted);
        assert_eq!(conflicted.payload_hash, first.payload_hash);
        assert_eq!(
            conflicted.receipt.as_ref().unwrap().payload_hash,
            first.payload_hash
        );
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(transport.dest.len(), 1);
        assert_eq!(repo.intents[0].fields, cmd_fields(1500));
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].outcome, ReceiptOutcome::Confirmed);
    }

    #[tokio::test]
    async fn destination_denial_is_denied_distinct_from_awaiting() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Deny);
        let outcome =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
                .await
                .unwrap();
        assert_eq!(outcome.status, CommandStatus::Denied);
        assert_ne!(outcome.status, CommandStatus::AwaitingOutcome);
        let receipt = outcome.receipt.as_ref().unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Denied);
        assert_eq!(receipt.reason.as_deref(), Some("no-such-stay"));
        let verified = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 300)
            .await
            .unwrap();
        assert_eq!(verified.status, CommandStatus::Denied);
        assert_eq!(transport.dest.len(), 1);
    }

    #[tokio::test]
    async fn foreign_company_destination_denial_maps_to_denied() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest_company = CompanyId::new("company-2").unwrap();
        let outcome =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
                .await
                .unwrap();
        assert_eq!(outcome.status, CommandStatus::Denied);
        assert_ne!(outcome.status, CommandStatus::AwaitingOutcome);
        assert_eq!(
            outcome.receipt.as_ref().unwrap().reason.as_deref(),
            Some("foreign-company")
        );
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn partial_outcome_stays_partial() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Partial);
        let outcome =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
                .await
                .unwrap();
        assert_eq!(outcome.status, CommandStatus::Partial);
        assert_eq!(
            outcome.receipt.as_ref().unwrap().outcome,
            ReceiptOutcome::Partial
        );
        let verified = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 300)
            .await
            .unwrap();
        assert_eq!(verified.status, CommandStatus::Partial);
    }

    #[tokio::test]
    async fn unreachable_peer_is_awaiting_and_retry_never_resends_until_drain() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Fail);
        let outcome =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
                .await
                .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert!(outcome.receipt.is_none());
        assert_eq!(repo.intents[0].sent_at, Some(200));
        assert!(repo.receipts.is_empty());
        assert!(transport.dest.is_empty());

        transport.mode = FakeMode::Confirm;
        transport.lookup_miss = true;
        let verified = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 300)
            .await
            .unwrap();
        assert_eq!(verified.status, CommandStatus::AwaitingOutcome);

        let retried =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 400)
                .await
                .unwrap();
        assert_eq!(retried.status, CommandStatus::AwaitingOutcome);
        assert_eq!(retried.payload_hash, outcome.payload_hash);
        assert_eq!(transport.sent.len(), 1);
        assert!(transport.dest.is_empty());
        assert!(repo.receipts.is_empty());

        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            500,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes.len(), 1);
        assert_eq!(report.outcomes[0].status, CommandStatus::Confirmed);
        assert!(report.outcomes[0].resent);
        assert_eq!(report.outcomes[0].held, None);
        assert_eq!(transport.sent.len(), 2);
        assert_eq!(transport.dest.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.intents[0].sent_at, Some(200));
    }

    #[tokio::test]
    async fn verify_unknown_id_never_creates_a_command() {
        let mut repo = cmd_repo();
        repo.intents = Vec::new();
        repo.receipts = Vec::new();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error = verify_pair_command(&mut repo, &mut transport, "cmd-unknown", 300)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PAIR_COMMAND_NOT_FOUND");
        assert!(repo.intents.is_empty());
        assert!(repo.receipts.is_empty());
        assert_eq!(transport.sent.len(), 0);
        assert_eq!(transport.lookups, 0);
    }

    #[tokio::test]
    async fn verify_before_any_send_is_not_yet_sent() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.lookup_miss = true;
        let outcome = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 300)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::NotYetSent);
        assert!(outcome.receipt.is_none());
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn verify_destination_receipt_with_different_hash_is_conflicted() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let mut foreign = cmd_receipt(&intent, ReceiptOutcome::Confirmed);
        foreign.payload_hash = "f".repeat(64);
        transport.dest = vec![foreign.clone()];
        let outcome = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 300)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Conflicted);
        assert_ne!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(outcome.payload_hash, intent.payload_hash);
        assert_eq!(
            outcome.receipt.as_ref().unwrap().payload_hash,
            foreign.payload_hash
        );
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].payload_hash, intent.payload_hash);
        assert_eq!(repo.receipts[0].pair_id, intent.pair_id);
        assert_eq!(repo.receipts[0].outcome, ReceiptOutcome::Conflicted);
        assert_eq!(
            repo.receipts[0].reason.as_deref(),
            Some("PAIR_COMMAND_CONFLICTED")
        );
        assert_eq!(repo.receipts[0].recorded_at, 300);
        assert_eq!(repo.receipts[0].checked_at, 300);
        assert_eq!(transport.sent.len(), 0);
    }

    #[tokio::test]
    async fn split_verify_confirms_remote_receipt_between_phases() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let prepared = match prepare_verify_pair_command(&mut repo, "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairVerifyPrepare::Ready(prepared) => prepared,
            PairVerifyPrepare::Done(_) => panic!("expected ready verify"),
        };
        let lookup = lookup_prepared_pair_verify(&mut transport, &prepared).await;
        assert!(matches!(lookup, PairCommandLookup::Found(_)));
        let outcome = finalize_verify_pair_command(&mut repo, prepared, lookup, 300)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].checked_at, 300);
        assert_eq!(transport.sent.len(), 0);
    }

    #[tokio::test]
    async fn split_verify_unavailable_and_unknown_id_never_create() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.lookup_fail = true;
        let prepared = match prepare_verify_pair_command(&mut repo, "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairVerifyPrepare::Ready(prepared) => prepared,
            PairVerifyPrepare::Done(_) => panic!("expected ready verify"),
        };
        let lookup = lookup_prepared_pair_verify(&mut transport, &prepared).await;
        assert_eq!(lookup, PairCommandLookup::Unavailable);
        let outcome = finalize_verify_pair_command(&mut repo, prepared, lookup, 300)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert!(outcome.receipt.is_none());
        assert!(repo.receipts.is_empty());
        let error = prepare_verify_pair_command(&mut repo, "cmd-unknown", 300)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PAIR_COMMAND_NOT_FOUND");
        assert_eq!(transport.lookups, 1);
    }

    #[tokio::test]
    async fn split_verify_finalize_conflicts_when_intent_changes_between_phases() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let prepared = match prepare_verify_pair_command(&mut repo, "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairVerifyPrepare::Ready(prepared) => prepared,
            PairVerifyPrepare::Done(_) => panic!("expected ready verify"),
        };
        repo.intents[0].payload_hash = "f".repeat(64);
        let lookup = lookup_prepared_pair_verify(&mut transport, &prepared).await;
        let outcome = finalize_verify_pair_command(&mut repo, prepared, lookup, 300)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Conflicted);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn split_verify_finalize_never_saves_receipt_for_tampered_payload_hash() {
        let mut repo = cmd_repo();
        let mut intent = cmd_intent(1500, Some(210));
        intent.payload_hash = cmd_intent(9999, Some(210)).payload_hash;
        repo.intents = vec![intent.clone()];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let prepared = match prepare_verify_pair_command(&mut repo, "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairVerifyPrepare::Ready(prepared) => prepared,
            PairVerifyPrepare::Done(_) => panic!("expected ready verify"),
        };
        let lookup = lookup_prepared_pair_verify(&mut transport, &prepared).await;
        let outcome = finalize_verify_pair_command(&mut repo, prepared, lookup, 300)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Conflicted);
        assert_eq!(
            outcome.held.as_deref(),
            Some("PAIR_COMMAND_INVALID")
        );
        assert!(repo.receipts.is_empty());
        assert_eq!(transport.sent.len(), 0);
    }

    #[tokio::test]
    async fn split_verify_finalize_holds_receipt_revoked_while_awaiting() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let prepared = match prepare_verify_pair_command(&mut repo, "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairVerifyPrepare::Ready(prepared) => prepared,
            PairVerifyPrepare::Done(_) => panic!("expected ready verify"),
        };
        repo.tombstones = vec![tombstone_for(&cmd_policy())];
        let lookup = lookup_prepared_pair_verify(&mut transport, &prepared).await;
        let outcome = finalize_verify_pair_command(&mut repo, prepared, lookup, 300)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(outcome.held.as_deref(), Some("FIELD_SHARING_REVOKED"));
        assert!(outcome.receipt.is_some());
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(transport.sent.len(), 0);
    }

    #[tokio::test]
    async fn split_verify_finalize_holds_receipt_expired_while_awaiting() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let prepared = match prepare_verify_pair_command(&mut repo, "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairVerifyPrepare::Ready(prepared) => prepared,
            PairVerifyPrepare::Done(_) => panic!("expected ready verify"),
        };
        let lookup = lookup_prepared_pair_verify(&mut transport, &prepared).await;
        let outcome = finalize_verify_pair_command(&mut repo, prepared, lookup, 1_000)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(outcome.held.as_deref(), Some("INSTALLATION_PAIR_EXPIRED"));
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].checked_at, 1_000);
    }

    #[tokio::test]
    async fn split_verify_finalize_holds_receipt_when_grant_revision_rotates_while_awaiting() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let prepared = match prepare_verify_pair_command(&mut repo, "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairVerifyPrepare::Ready(prepared) => prepared,
            PairVerifyPrepare::Done(_) => panic!("expected ready verify"),
        };
        repo.pair.as_mut().unwrap().grant_revision = "d".repeat(64);
        let lookup = lookup_prepared_pair_verify(&mut transport, &prepared).await;
        let outcome = finalize_verify_pair_command(&mut repo, prepared, lookup, 300)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(
            outcome.held.as_deref(),
            Some("FIELD_SHARING_POLICY_STALE")
        );
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn split_verify_finalize_holds_receipt_when_pair_revoked_while_awaiting() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let prepared = match prepare_verify_pair_command(&mut repo, "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairVerifyPrepare::Ready(prepared) => prepared,
            PairVerifyPrepare::Done(_) => panic!("expected ready verify"),
        };
        repo.pair.as_mut().unwrap().state = PairState::Revoked;
        let lookup = lookup_prepared_pair_verify(&mut transport, &prepared).await;
        let outcome = finalize_verify_pair_command(&mut repo, prepared, lookup, 300)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(
            outcome.held.as_deref(),
            Some("INSTALLATION_PAIR_REVOKED")
        );
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn split_verify_finalize_holds_receipt_when_caller_binding_changes_while_awaiting() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let prepared = match prepare_verify_pair_command(&mut repo, "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairVerifyPrepare::Ready(prepared) => prepared,
            PairVerifyPrepare::Done(_) => panic!("expected ready verify"),
        };
        repo.bindings = vec![CommandCallerBinding {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            company_id: CompanyId::new("company-2").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            branch_id: RecordId::new("branch-1").unwrap(),
            user_id: UserId::new("user-initiator").unwrap(),
            submitted_at: 200,
        }];
        let lookup = lookup_prepared_pair_verify(&mut transport, &prepared).await;
        let outcome = finalize_verify_pair_command(&mut repo, prepared, lookup, 300)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(
            outcome.held.as_deref(),
            Some("PAIR_CALLER_BINDING_REQUIRED")
        );
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn split_verify_finalize_holds_receipt_when_pair_missing_while_awaiting() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let prepared = match prepare_verify_pair_command(&mut repo, "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairVerifyPrepare::Ready(prepared) => prepared,
            PairVerifyPrepare::Done(_) => panic!("expected ready verify"),
        };
        repo.pair = None;
        let lookup = lookup_prepared_pair_verify(&mut transport, &prepared).await;
        let outcome = finalize_verify_pair_command(&mut repo, prepared, lookup, 300)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(
            outcome.held.as_deref(),
            Some("INSTALLATION_PAIR_NOT_FOUND")
        );
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn split_verify_finalize_recomputes_held_for_missing_lookup() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.lookup_miss = true;
        let prepared = match prepare_verify_pair_command(&mut repo, "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairVerifyPrepare::Ready(prepared) => prepared,
            PairVerifyPrepare::Done(_) => panic!("expected ready verify"),
        };
        repo.tombstones = vec![tombstone_for(&cmd_policy())];
        let lookup = lookup_prepared_pair_verify(&mut transport, &prepared).await;
        let outcome = finalize_verify_pair_command(&mut repo, prepared, lookup, 300)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert_eq!(outcome.held.as_deref(), Some("FIELD_SHARING_REVOKED"));
        assert!(outcome.receipt.is_none());
        assert!(repo.receipts.is_empty());
        assert_eq!(transport.sent.len(), 0);
    }

    #[tokio::test]
    async fn split_verify_finalize_clears_held_restored_while_awaiting() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        repo.tombstones = vec![tombstone_for(&cmd_policy())];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let prepared = match prepare_verify_pair_command(&mut repo, "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairVerifyPrepare::Ready(prepared) => prepared,
            PairVerifyPrepare::Done(_) => panic!("expected ready verify"),
        };
        repo.tombstones = Vec::new();
        let lookup = lookup_prepared_pair_verify(&mut transport, &prepared).await;
        let outcome = finalize_verify_pair_command(&mut repo, prepared, lookup, 300)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(outcome.held, None);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn split_replay_lookup_found_confirms_without_resend() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let prepared = match prepare_replay_lookup(&mut repo, "pair-1", "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairReplayPrepare::Lookup(prepared) => prepared,
            PairReplayPrepare::Done(_) => panic!("expected replay lookup"),
        };
        let lookup = lookup_prepared_replay(&mut transport, &prepared).await;
        let after = finalize_replay_lookup(&mut repo, prepared, lookup, 300)
            .await
            .unwrap();
        match after {
            PairReplayAfterLookup::Done(outcome) => {
                assert_eq!(outcome.status, CommandStatus::Confirmed);
                assert!(!outcome.resent);
                assert_eq!(outcome.held, None);
            }
            PairReplayAfterLookup::Send(_) => panic!("expected done replay"),
        }
        assert_eq!(transport.sent.len(), 0);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].checked_at, 300);
    }

    #[tokio::test]
    async fn split_replay_miss_marks_sent_before_send_then_confirms() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.lookup_miss = true;
        let prepared = match prepare_replay_lookup(&mut repo, "pair-1", "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairReplayPrepare::Lookup(prepared) => prepared,
            PairReplayPrepare::Done(_) => panic!("expected replay lookup"),
        };
        let lookup = lookup_prepared_replay(&mut transport, &prepared).await;
        assert_eq!(lookup, PairCommandLookup::NotFound);
        let prepared_send = match finalize_replay_lookup(&mut repo, prepared, lookup, 300)
            .await
            .unwrap()
        {
            PairReplayAfterLookup::Send(prepared) => prepared,
            PairReplayAfterLookup::Done(_) => panic!("expected replay send"),
        };
        assert_eq!(prepared_send.sent_intent.sent_at, Some(300));
        assert_eq!(repo.intents[0].sent_at, Some(300));
        assert_eq!(prepared_send.envelope.fields, cmd_fields(1500));
        assert_eq!(transport.sent.len(), 0);
        let reply = send_prepared_replay(&mut transport, &prepared_send).await;
        let outcome = finalize_replay_send(&mut repo, prepared_send, reply)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert!(outcome.resent);
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(transport.dest.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn split_replay_unknown_outcome_stays_awaiting() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        let mut transport = FakeTransport::new(FakeMode::LoseReceipt);
        transport.lookup_miss = true;
        let prepared = match prepare_replay_lookup(&mut repo, "pair-1", "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairReplayPrepare::Lookup(prepared) => prepared,
            PairReplayPrepare::Done(_) => panic!("expected replay lookup"),
        };
        let lookup = lookup_prepared_replay(&mut transport, &prepared).await;
        let prepared_send = match finalize_replay_lookup(&mut repo, prepared, lookup, 300)
            .await
            .unwrap()
        {
            PairReplayAfterLookup::Send(prepared) => prepared,
            PairReplayAfterLookup::Done(_) => panic!("expected replay send"),
        };
        let reply = send_prepared_replay(&mut transport, &prepared_send).await;
        assert_eq!(reply, TransportReply::Unknown);
        let outcome = finalize_replay_send(&mut repo, prepared_send, reply)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert!(outcome.resent);
        assert!(outcome.receipt.is_none());
        assert!(repo.receipts.is_empty());
        assert_eq!(repo.intents[0].sent_at, Some(300));
    }

    #[tokio::test]
    async fn split_replay_unavailable_lookup_is_held_without_send() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.lookup_fail = true;
        let prepared = match prepare_replay_lookup(&mut repo, "pair-1", "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairReplayPrepare::Lookup(prepared) => prepared,
            PairReplayPrepare::Done(_) => panic!("expected replay lookup"),
        };
        let lookup = lookup_prepared_replay(&mut transport, &prepared).await;
        assert_eq!(lookup, PairCommandLookup::Unavailable);
        let after = finalize_replay_lookup(&mut repo, prepared, lookup, 300)
            .await
            .unwrap();
        match after {
            PairReplayAfterLookup::Done(outcome) => {
                assert_eq!(outcome.status, CommandStatus::NotYetSent);
                assert_eq!(outcome.held.as_deref(), Some("PAIR_TRANSPORT_UNAVAILABLE"));
                assert!(!outcome.resent);
            }
            PairReplayAfterLookup::Send(_) => panic!("expected done replay"),
        }
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.receipts.is_empty());
        assert_eq!(repo.intents[0].sent_at, None);
    }

    async fn replay_send_prepared(
        repo: &mut FakeCommands,
        transport: &mut FakeTransport,
    ) -> PreparedReplaySend {
        let prepared = match prepare_replay_lookup(repo, "pair-1", "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairReplayPrepare::Lookup(prepared) => prepared,
            PairReplayPrepare::Done(_) => panic!("expected replay lookup"),
        };
        let lookup = lookup_prepared_replay(transport, &prepared).await;
        match finalize_replay_lookup(repo, prepared, lookup, 300)
            .await
            .unwrap()
        {
            PairReplayAfterLookup::Send(prepared) => prepared,
            PairReplayAfterLookup::Done(_) => panic!("expected replay send"),
        }
    }

    #[tokio::test]
    async fn split_verify_finalize_holds_receipt_when_caller_binding_missing_while_awaiting() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let prepared = match prepare_verify_pair_command(&mut repo, "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairVerifyPrepare::Ready(prepared) => prepared,
            PairVerifyPrepare::Done(_) => panic!("expected ready verify"),
        };
        repo.no_binding = true;
        let lookup = lookup_prepared_pair_verify(&mut transport, &prepared).await;
        let outcome = finalize_verify_pair_command(&mut repo, prepared, lookup, 300)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(
            outcome.held.as_deref(),
            Some("PAIR_CALLER_BINDING_REQUIRED")
        );
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn split_replay_lookup_found_conflicts_when_intent_changes_between_phases() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let prepared = match prepare_replay_lookup(&mut repo, "pair-1", "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairReplayPrepare::Lookup(prepared) => prepared,
            PairReplayPrepare::Done(_) => panic!("expected replay lookup"),
        };
        repo.intents[0].payload_hash = "f".repeat(64);
        let lookup = lookup_prepared_replay(&mut transport, &prepared).await;
        let after = finalize_replay_lookup(&mut repo, prepared, lookup, 300)
            .await
            .unwrap();
        match after {
            PairReplayAfterLookup::Done(outcome) => {
                assert_eq!(outcome.status, CommandStatus::Conflicted);
                assert_eq!(
                    outcome.held.as_deref(),
                    Some("PAIR_COMMAND_INVALID")
                );
                assert!(!outcome.resent);
            }
            PairReplayAfterLookup::Send(_) => panic!("expected done replay"),
        }
        assert!(repo.receipts.is_empty());
        assert_eq!(transport.sent.len(), 0);
    }

    #[tokio::test]
    async fn split_replay_lookup_found_never_saves_receipt_for_tampered_payload_hash() {
        let mut repo = cmd_repo();
        let mut intent = cmd_intent(1500, Some(210));
        intent.payload_hash = cmd_intent(9999, Some(210)).payload_hash;
        repo.intents = vec![intent.clone()];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let prepared = match prepare_replay_lookup(&mut repo, "pair-1", "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairReplayPrepare::Lookup(prepared) => prepared,
            PairReplayPrepare::Done(_) => panic!("expected replay lookup"),
        };
        let lookup = lookup_prepared_replay(&mut transport, &prepared).await;
        let after = finalize_replay_lookup(&mut repo, prepared, lookup, 300)
            .await
            .unwrap();
        match after {
            PairReplayAfterLookup::Done(outcome) => {
                assert_eq!(outcome.status, CommandStatus::Conflicted);
                assert_eq!(
                    outcome.held.as_deref(),
                    Some("PAIR_COMMAND_INVALID")
                );
                assert!(!outcome.resent);
            }
            PairReplayAfterLookup::Send(_) => panic!("expected done replay"),
        }
        assert!(repo.receipts.is_empty());
        assert_eq!(transport.sent.len(), 0);
    }

    #[tokio::test]
    async fn split_replay_miss_holds_foreign_product_intent_without_send() {
        let mut repo = cmd_repo();
        repo.policies[0].app_id = "crm".to_owned();
        repo.registry.as_mut().unwrap().fields[0].key.app_id = "crm".to_owned();
        repo.access[0].key.app_id = "crm".to_owned();
        let mut intent = cmd_intent(1500, None);
        intent.fields[0].key.app_id = "crm".to_owned();
        intent.payload_hash = command_payload_hash_targeted(
            &intent.pair_id,
            &intent.package_id,
            &intent.kind,
            &intent.purpose,
            &intent.fields,
            intent.target.as_ref(),
        )
        .unwrap();
        repo.intents = vec![intent];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.lookup_miss = true;
        let prepared = match prepare_replay_lookup(&mut repo, "pair-1", "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairReplayPrepare::Lookup(prepared) => prepared,
            PairReplayPrepare::Done(_) => panic!("expected replay lookup"),
        };
        let lookup = lookup_prepared_replay(&mut transport, &prepared).await;
        let after = finalize_replay_lookup(&mut repo, prepared, lookup, 300)
            .await
            .unwrap();
        match after {
            PairReplayAfterLookup::Done(outcome) => {
                assert_eq!(outcome.held.as_deref(), Some("FIELD_PUBLICATION_INVALID"));
                assert!(!outcome.resent);
            }
            PairReplayAfterLookup::Send(_) => panic!("expected held replay"),
        }
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn split_replay_lookup_found_holds_when_caller_binding_changes_while_awaiting() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let prepared = match prepare_replay_lookup(&mut repo, "pair-1", "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairReplayPrepare::Lookup(prepared) => prepared,
            PairReplayPrepare::Done(_) => panic!("expected replay lookup"),
        };
        repo.bindings = vec![CommandCallerBinding {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            company_id: CompanyId::new("company-2").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            branch_id: RecordId::new("branch-1").unwrap(),
            user_id: UserId::new("user-initiator").unwrap(),
            submitted_at: 200,
        }];
        let lookup = lookup_prepared_replay(&mut transport, &prepared).await;
        let after = finalize_replay_lookup(&mut repo, prepared, lookup, 300)
            .await
            .unwrap();
        match after {
            PairReplayAfterLookup::Done(outcome) => {
                assert_eq!(outcome.status, CommandStatus::Confirmed);
                assert_eq!(
                    outcome.held.as_deref(),
                    Some("PAIR_CALLER_BINDING_REQUIRED")
                );
                assert!(!outcome.resent);
            }
            PairReplayAfterLookup::Send(_) => panic!("expected done replay"),
        }
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(transport.sent.len(), 0);
    }

    #[tokio::test]
    async fn split_replay_send_holds_receipt_revoked_while_awaiting() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.lookup_miss = true;
        let prepared_send = replay_send_prepared(&mut repo, &mut transport).await;
        repo.tombstones = vec![tombstone_for(&cmd_policy())];
        let reply = send_prepared_replay(&mut transport, &prepared_send).await;
        let outcome = finalize_replay_send(&mut repo, prepared_send, reply)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(outcome.held.as_deref(), Some("FIELD_SHARING_REVOKED"));
        assert!(outcome.resent);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn split_replay_send_holds_receipt_expired_while_awaiting() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.lookup_miss = true;
        transport.send_delay_ms = 10;
        let prepared = match prepare_replay_lookup(&mut repo, "pair-1", "cmd-0001", 999)
            .await
            .unwrap()
        {
            PairReplayPrepare::Lookup(prepared) => prepared,
            PairReplayPrepare::Done(_) => panic!("expected replay lookup"),
        };
        let lookup = lookup_prepared_replay(&mut transport, &prepared).await;
        let prepared_send = match finalize_replay_lookup(&mut repo, prepared, lookup, 999)
            .await
            .unwrap()
        {
            PairReplayAfterLookup::Send(prepared) => prepared,
            PairReplayAfterLookup::Done(_) => panic!("expected replay send"),
        };
        let reply = send_prepared_replay(&mut transport, &prepared_send).await;
        let outcome = finalize_replay_send(&mut repo, prepared_send, reply)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(
            outcome.held.as_deref(),
            Some("INSTALLATION_PAIR_EXPIRED")
        );
        assert!(outcome.resent);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn split_replay_send_holds_receipt_when_grant_revision_rotates_while_awaiting() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.lookup_miss = true;
        let prepared_send = replay_send_prepared(&mut repo, &mut transport).await;
        repo.pair.as_mut().unwrap().grant_revision = "d".repeat(64);
        let reply = send_prepared_replay(&mut transport, &prepared_send).await;
        let outcome = finalize_replay_send(&mut repo, prepared_send, reply)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(
            outcome.held.as_deref(),
            Some("FIELD_SHARING_POLICY_STALE")
        );
        assert!(outcome.resent);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn split_replay_send_unknown_holds_when_revoked_while_awaiting() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        let mut transport = FakeTransport::new(FakeMode::LoseReceipt);
        transport.lookup_miss = true;
        let prepared_send = replay_send_prepared(&mut repo, &mut transport).await;
        repo.tombstones = vec![tombstone_for(&cmd_policy())];
        let reply = send_prepared_replay(&mut transport, &prepared_send).await;
        assert_eq!(reply, TransportReply::Unknown);
        let outcome = finalize_replay_send(&mut repo, prepared_send, reply)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert_eq!(outcome.held.as_deref(), Some("FIELD_SHARING_REVOKED"));
        assert!(outcome.resent);
        assert!(outcome.receipt.is_none());
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn split_replay_send_unknown_conflicts_when_intent_changes_while_awaiting() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        let mut transport = FakeTransport::new(FakeMode::LoseReceipt);
        transport.lookup_miss = true;
        let prepared_send = replay_send_prepared(&mut repo, &mut transport).await;
        repo.intents[0].payload_hash = "f".repeat(64);
        let reply = send_prepared_replay(&mut transport, &prepared_send).await;
        assert_eq!(reply, TransportReply::Unknown);
        let outcome = finalize_replay_send(&mut repo, prepared_send, reply)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Conflicted);
        assert_eq!(
            outcome.held.as_deref(),
            Some("PAIR_COMMAND_INVALID")
        );
        assert!(outcome.resent);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn queued_replay_lookup_wait_past_expiry_holds_without_send() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.lookup_miss = true;
        transport.lookup_delay_ms = 10;
        let report = reconcile_queued_pair_commands(
            &mut repo,
            &mut transport,
            "pair-1",
            &["cmd-0001".to_owned()],
            QueuedReplayTrigger::NetworkRecovered,
            999,
        )
        .await
        .unwrap();
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("INSTALLATION_PAIR_EXPIRED")
        );
        assert!(!report.outcomes[0].resent);
        assert_eq!(transport.sent.len(), 0);
        assert_eq!(repo.intents[0].sent_at, None);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn expired_field_policy_never_shares_through_repository() {
        let mut repo = Fake {
            pair: Some(active_pair()),
            policies: vec![policy()],
            ..Fake::default()
        };
        repo.policies[0].fresh_until = Some(500);
        let decision = field_sharing_decision(
            &mut repo,
            "pair-1",
            &key(),
            "contact",
            &revision(),
            499,
        )
        .await
        .unwrap();
        assert_eq!(decision, SharingDecision::Share);
        for now in [500, 501] {
            let error = field_sharing_decision(
                &mut repo,
                "pair-1",
                &key(),
                "contact",
                &revision(),
                now,
            )
            .await
            .unwrap_err();
            assert_eq!(error.code, "FIELD_SHARING_POLICY_EXPIRED");
        }
    }

    #[tokio::test]
    async fn expired_field_policy_blocks_queued_command_before_send() {
        let mut repo = cmd_repo();
        repo.policies[0].fresh_until = Some(300);
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 300)
                .await
                .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_EXPIRED");
        assert_eq!(transport.sent.len(), 0);
        assert!(transport.dest.is_empty());
        assert!(repo.intents.is_empty());
        assert!(repo.receipts.is_empty());
    }
    #[tokio::test]
    async fn queued_replay_resends_unsent_once_and_never_after_receipt() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            400,
        )
        .await
        .unwrap();
        assert_eq!(report.trigger, QueuedReplayTrigger::NetworkRecovered);
        assert_eq!(report.outcomes.len(), 1);
        let outcome = &report.outcomes[0];
        assert_eq!(outcome.command_id, "cmd-0001");
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert!(outcome.resent);
        assert_eq!(outcome.held, None);
        assert_eq!(repo.intents[0].sent_at, Some(400));
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(transport.dest.len(), 1);
        assert_eq!(repo.receipts.len(), 1);

        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            500,
        )
        .await
        .unwrap();
        assert!(report.outcomes.is_empty());
        let report = reconcile_queued_pair_commands(
            &mut repo,
            &mut transport,
            "pair-1",
            &["cmd-0001".to_owned()],
            QueuedReplayTrigger::PolicyChanged,
            600,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes[0].status, CommandStatus::Confirmed);
        assert!(!report.outcomes[0].resent);
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(transport.dest.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn queued_replay_without_caller_binding_holds_without_resend() {
        let mut repo = cmd_repo();
        repo.no_binding = true;
        repo.intents = vec![cmd_intent(1500, None)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            400,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes.len(), 1);
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("PAIR_CALLER_BINDING_REQUIRED")
        );
        assert!(!report.outcomes[0].resent);
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn queued_replay_with_mismatched_caller_binding_holds_without_resend() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        repo.bindings = vec![CommandCallerBinding {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            company_id: CompanyId::new("company-2").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            branch_id: RecordId::new("branch-1").unwrap(),
            user_id: UserId::new("user-initiator").unwrap(),
            submitted_at: 200,
        }];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            400,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes.len(), 1);
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("PAIR_CALLER_BINDING_REQUIRED")
        );
        assert!(!report.outcomes[0].resent);
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn queued_replay_with_stale_snapshot_holds_without_resend() {
        let mut repo = cmd_repo();
        repo.registry.as_mut().unwrap().freshness.fresh_until = 300;
        repo.intents = vec![cmd_intent(1500, None)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            400,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes.len(), 1);
        assert_eq!(report.outcomes[0].held.as_deref(), Some("SNAPSHOT_STALE"));
        assert!(!report.outcomes[0].resent);
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn split_replay_conflicting_snapshot_holds_without_resend() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.lookup_miss = true;
        let prepared = match prepare_replay_lookup(&mut repo, "pair-1", "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairReplayPrepare::Lookup(prepared) => prepared,
            PairReplayPrepare::Done(_) => panic!("expected replay lookup"),
        };
        repo.registry.as_mut().unwrap().freshness.digest = "f".repeat(64);
        let lookup = lookup_prepared_replay(&mut transport, &prepared).await;
        assert_eq!(lookup, PairCommandLookup::NotFound);
        let after = finalize_replay_lookup(&mut repo, prepared, lookup, 300)
            .await
            .unwrap();
        match after {
            PairReplayAfterLookup::Done(outcome) => {
                assert_eq!(outcome.held.as_deref(), Some("SNAPSHOT_CONFLICT"));
                assert!(!outcome.resent);
            }
            PairReplayAfterLookup::Send(_) => panic!("expected held replay"),
        }
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.receipts.is_empty());
        assert_eq!(repo.intents[0].sent_at, None);
    }

    #[tokio::test]
    async fn split_replay_duplicate_snapshot_is_accepted_for_resend() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.lookup_miss = true;
        let prepared = match prepare_replay_lookup(&mut repo, "pair-1", "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairReplayPrepare::Lookup(prepared) => prepared,
            PairReplayPrepare::Done(_) => panic!("expected replay lookup"),
        };
        let duplicate = repo.registry.as_ref().unwrap().freshness.clone();
        repo.registry.as_mut().unwrap().freshness = duplicate;
        let lookup = lookup_prepared_replay(&mut transport, &prepared).await;
        assert_eq!(lookup, PairCommandLookup::NotFound);
        match finalize_replay_lookup(&mut repo, prepared, lookup, 300)
            .await
            .unwrap()
        {
            PairReplayAfterLookup::Send(prepared_send) => {
                assert_eq!(prepared_send.intent.command_id, "cmd-0001");
            }
            PairReplayAfterLookup::Done(_) => panic!("expected replay send"),
        }
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn branch_disconnect_queues_restart_replays_in_order_with_per_field_conflict() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Fail);
        let first =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(2_100), 300)
                .await
                .unwrap();
        assert_eq!(first.command_id, "cmd-0001");
        assert_eq!(first.status, CommandStatus::AwaitingOutcome);
        assert!(first.receipt.is_none());
        let mut second_input = cmd_input(2_400);
        second_input.command_id = "cmd-0002".to_owned();
        let second =
            prepare_and_send_pair_command(&mut repo, &mut transport, &second_input, 310)
                .await
                .unwrap();
        assert_eq!(second.command_id, "cmd-0002");
        assert_eq!(second.status, CommandStatus::AwaitingOutcome);
        assert!(second.receipt.is_none());
        assert_eq!(repo.intents.len(), 2);
        assert_eq!(repo.intents[0].command_id, "cmd-0001");
        assert_eq!(repo.intents[0].prepared_at, 300);
        assert_eq!(repo.intents[1].command_id, "cmd-0002");
        assert_eq!(repo.intents[1].prepared_at, 310);
        assert!(repo.receipts.is_empty());
        drop(transport);
        repo.access[0].access.disposition = FieldDisposition::Ranged {
            min: 2_300,
            max: 3_000,
        };
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            500,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes.len(), 2);
        assert_eq!(report.outcomes[0].command_id, "cmd-0001");
        assert_eq!(report.outcomes[0].status, CommandStatus::AwaitingOutcome);
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("FIELD_SHARING_VALUE_OUT_OF_RANGE")
        );
        assert!(!report.outcomes[0].resent);
        assert!(report.outcomes[0].receipt.is_none());
        assert_eq!(report.outcomes[1].command_id, "cmd-0002");
        assert_eq!(report.outcomes[1].status, CommandStatus::Confirmed);
        assert_eq!(report.outcomes[1].held, None);
        assert!(report.outcomes[1].resent);
        assert!(report.outcomes[1].receipt.is_some());
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(transport.sent[0].command_id, "cmd-0002");
        assert_eq!(repo.receipts.len(), 1);
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            600,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes.len(), 1);
        assert_eq!(report.outcomes[0].command_id, "cmd-0001");
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("FIELD_SHARING_VALUE_OUT_OF_RANGE")
        );
        assert!(!report.outcomes[0].resent);
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn queued_replay_reconciles_remote_receipt_without_resending() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, None);
        repo.intents = vec![intent.clone()];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            400,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes[0].status, CommandStatus::Confirmed);
        assert!(!report.outcomes[0].resent);
        assert_eq!(report.outcomes[0].held, None);
        assert_eq!(transport.sent.len(), 0);
        assert_eq!(transport.dest.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].checked_at, 400);
        assert_eq!(repo.intents[0].sent_at, None);

        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, Some(210))];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            400,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes[0].status, CommandStatus::Confirmed);
        assert!(report.outcomes[0].resent);
        assert_eq!(repo.intents[0].sent_at, Some(210));
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(transport.dest.len(), 1);
    }

    #[tokio::test]
    async fn queued_replay_lookup_failure_holds_without_sending() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.lookup_fail = true;
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            400,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes[0].status, CommandStatus::NotYetSent);
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("PAIR_TRANSPORT_UNAVAILABLE")
        );
        assert!(!report.outcomes[0].resent);
        assert_eq!(transport.sent.len(), 0);
        assert!(transport.dest.is_empty());
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn policy_change_holds_revoked_stale_expired_and_masked_without_sending() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, Some(210))];
        repo.policies[0].sharing = SharingDisposition::NotShareable;
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::PolicyChanged,
            400,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes[0].status, CommandStatus::AwaitingOutcome);
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("FIELD_SHARING_NOT_SHAREABLE")
        );
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.receipts.is_empty());

        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        repo.pair.as_mut().unwrap().grant_revision = "d".repeat(64);
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::PolicyChanged,
            400,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes[0].status, CommandStatus::NotYetSent);
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("FIELD_SHARING_POLICY_STALE")
        );
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.receipts.is_empty());

        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        repo.policies[0].fresh_until = Some(300);
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::PolicyChanged,
            400,
        )
        .await
        .unwrap();
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("FIELD_SHARING_POLICY_EXPIRED")
        );
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.receipts.is_empty());

        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        repo.registry.as_mut().unwrap().fields[0].sharing =
            SharingDisposition::ShareableMasked;
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::PolicyChanged,
            400,
        )
        .await
        .unwrap();
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("FIELD_SHARING_NOT_REGISTERED")
        );
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn queued_replay_isolates_missing_pair_conflict_and_tampered_intents() {
        let mut repo = cmd_repo();
        repo.pair = None;
        repo.intents = vec![cmd_intent(1500, None)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            400,
        )
        .await
        .unwrap();
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("INSTALLATION_PAIR_NOT_FOUND")
        );
        assert_eq!(transport.lookups, 0);
        assert_eq!(transport.sent.len(), 0);

        let mut repo = cmd_repo();
        let mut tampered = cmd_intent(1500, None);
        tampered.command_id = "cmd-0002".to_owned();
        tampered.payload_hash = "f".repeat(64);
        repo.intents = vec![cmd_intent(1500, None), tampered];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = reconcile_queued_pair_commands(
            &mut repo,
            &mut transport,
            "pair-1",
            &[
                "cmd-unknown".to_owned(),
                "cmd-0002".to_owned(),
                "cmd-0001".to_owned(),
            ],
            QueuedReplayTrigger::PolicyChanged,
            400,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes.len(), 3);
        assert_eq!(report.outcomes[0].command_id, "cmd-unknown");
        assert_eq!(report.outcomes[0].status, CommandStatus::Conflicted);
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("PAIR_COMMAND_NOT_FOUND")
        );
        assert!(report.outcomes[0].payload_hash.is_empty());
        assert_eq!(report.outcomes[1].command_id, "cmd-0002");
        assert_eq!(report.outcomes[1].status, CommandStatus::Conflicted);
        assert_eq!(
            report.outcomes[1].held.as_deref(),
            Some("PAIR_COMMAND_INVALID")
        );
        assert!(!report.outcomes[1].resent);
        assert_eq!(report.outcomes[2].command_id, "cmd-0001");
        assert_eq!(report.outcomes[2].status, CommandStatus::Confirmed);
        assert!(report.outcomes[2].resent);
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(transport.sent[0].command_id, "cmd-0001");
        assert_eq!(transport.dest.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    struct UnsupportedPairRepo {
        pair: Option<InstallationPair>,
        policies: Vec<FieldSharingPolicy>,
    }

    impl InstallationPairRepository for UnsupportedPairRepo {
        type Error = BusinessError;

        fn load_pair<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Option<InstallationPair>, Self::Error> {
            Box::pin(async move { Ok(self.pair.clone()) })
        }

        fn load_policies<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Vec<FieldSharingPolicy>, Self::Error> {
            Box::pin(async move { Ok(self.policies.clone()) })
        }

        fn save_pair<'a>(
            &'a mut self,
            pair: &'a InstallationPair,
        ) -> PairFuture<'a, InstallationPair, Self::Error> {
            Box::pin(async move { Ok(pair.clone()) })
        }
    }

    #[tokio::test]
    async fn revoke_register_unsupported_fails_closed() {
        let mut repo = UnsupportedPairRepo {
            pair: Some(active_pair()),
            policies: vec![policy()],
        };
        let error =
            field_sharing_decision(&mut repo, "pair-1", &key(), "contact", &revision(), 200)
                .await
                .unwrap_err();
        assert_eq!(error.code, "FIELD_REVOCATION_UNSUPPORTED");
    }

    #[tokio::test]
    async fn revoke_tombstone_denies_read_decision_and_write_before_send() {
        let mut repo = Fake {
            pair: Some(active_pair()),
            policies: vec![policy()],
            tombstones: vec![tombstone_for(&policy())],
            ..Fake::default()
        };
        let error =
            field_sharing_decision(&mut repo, "pair-1", &key(), "contact", &revision(), 200)
                .await
                .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_REVOKED");

        let mut successor = policy();
        successor.version = 2;
        successor.effective_at = 400;
        repo.policies = vec![successor];
        let decision =
            field_sharing_decision(&mut repo, "pair-1", &key(), "contact", &revision(), 400)
                .await
                .unwrap();
        assert_eq!(decision, SharingDecision::Share);

        let mut repo = cmd_repo();
        repo.tombstones = vec![tombstone_for(&cmd_policy())];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 400)
            .await
            .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_REVOKED");
        assert_eq!(transport.sent.len(), 0);
        assert!(transport.dest.is_empty());
        assert!(repo.intents.is_empty());
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn fallback_decision_holds_exact_tombstone_for_successor() {
        let mut fallback = policy();
        fallback.field_id = "*".to_owned();
        let mut repo = Fake {
            pair: Some(active_pair()),
            policies: vec![fallback.clone(), policy(), fallback.clone()],
            tombstones: vec![],
            ..Fake::default()
        };
        let decision =
            field_sharing_decision(&mut repo, "pair-1", &key(), "contact", &revision(), 200)
                .await
                .unwrap();
        assert_eq!(decision, SharingDecision::Share);

        repo.policies = vec![fallback.clone()];
        let decision =
            field_sharing_decision(&mut repo, "pair-1", &key(), "contact", &revision(), 200)
                .await
                .unwrap();
        assert_eq!(decision, SharingDecision::Share);

        repo.tombstones = vec![tombstone_for(&policy())];
        let error =
            field_sharing_decision(&mut repo, "pair-1", &key(), "contact", &revision(), 200)
                .await
                .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_REVOKED");

        let mut successor = fallback;
        successor.version = 2;
        successor.effective_at = 400;
        repo.policies = vec![successor];
        let error =
            field_sharing_decision(&mut repo, "pair-1", &key(), "contact", &revision(), 400)
                .await
                .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_REVOKED");
    }

    #[tokio::test]
    async fn revoke_tombstone_holds_queued_replay_and_receipt_paths() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        repo.tombstones = vec![tombstone_for(&cmd_policy())];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::PolicyChanged,
            400,
        )
        .await
        .unwrap();
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("FIELD_SHARING_REVOKED")
        );
        assert_eq!(report.outcomes[0].status, CommandStatus::NotYetSent);
        assert!(!report.outcomes[0].resent);
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.receipts.is_empty());

        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        repo.receipts = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        repo.tombstones = vec![tombstone_for(&cmd_policy())];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = reconcile_queued_pair_commands(
            &mut repo,
            &mut transport,
            "pair-1",
            &["cmd-0001".to_owned()],
            QueuedReplayTrigger::PolicyChanged,
            400,
        )
        .await
        .unwrap();
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("FIELD_SHARING_REVOKED")
        );
        assert_eq!(report.outcomes[0].status, CommandStatus::Confirmed);
        assert!(report.outcomes[0].receipt.is_some());
        assert!(!report.outcomes[0].resent);
        assert_eq!(transport.sent.len(), 0);

        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, None);
        repo.intents = vec![intent.clone()];
        repo.tombstones = vec![tombstone_for(&cmd_policy())];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            400,
        )
        .await
        .unwrap();
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("FIELD_SHARING_REVOKED")
        );
        assert_eq!(report.outcomes[0].status, CommandStatus::Confirmed);
        assert!(!report.outcomes[0].resent);
        assert_eq!(transport.sent.len(), 0);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn revoke_tombstone_blocks_verify_receipts() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        repo.receipts = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        repo.tombstones = vec![tombstone_for(&cmd_policy())];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 400)
            .await
            .unwrap();
        assert_eq!(outcome.held.as_deref(), Some("FIELD_SHARING_REVOKED"));
        assert_eq!(transport.sent.len(), 0);

        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        repo.tombstones = vec![tombstone_for(&cmd_policy())];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let outcome = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 400)
            .await
            .unwrap();
        assert_eq!(outcome.held.as_deref(), Some("FIELD_SHARING_REVOKED"));
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(transport.sent.len(), 0);
    }

    #[tokio::test]
    async fn revoke_successor_policy_allows_queued_replay() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        repo.tombstones = vec![tombstone_for(&cmd_policy())];
        repo.policies[0].version = 2;
        repo.policies[0].effective_at = 400;
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::PolicyChanged,
            400,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes[0].held, None);
        assert_eq!(report.outcomes[0].status, CommandStatus::Confirmed);
        assert!(report.outcomes[0].resent);
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    fn successor() -> FieldSharingPolicy {
        let mut row = policy();
        row.version = 2;
        row.effective_at = 400;
        row
    }

    async fn revoked_field_repo(row: FieldSharingPolicy) -> Fake {
        let mut repo = Fake::default();
        propose_installation_pair(&mut repo, propose())
            .await
            .unwrap();
        decide_installation_pair(&mut repo, "pair-1", &decide(), 200)
            .await
            .unwrap();
        repo.tombstones = vec![tombstone_for(&policy())];
        repo.policies = vec![row];
        repo
    }

    #[tokio::test]
    async fn current_successor_after_field_revocation_shares() {
        let mut repo = revoked_field_repo(successor()).await;
        let decision =
            field_sharing_decision(&mut repo, "pair-1", &key(), "contact", &revision(), 500)
                .await
                .unwrap();
        assert_eq!(decision, SharingDecision::Share);
    }

    #[tokio::test]
    async fn stale_successor_after_field_revocation_never_falls_back_to_share() {
        let mut row = successor();
        row.grant_revision = "c".repeat(64);
        let mut repo = revoked_field_repo(row).await;
        let error =
            field_sharing_decision(&mut repo, "pair-1", &key(), "contact", &revision(), 500)
                .await
                .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_STALE");
    }

    #[tokio::test]
    async fn wrong_purpose_successor_after_field_revocation_never_falls_back_to_share() {
        let mut row = successor();
        row.purpose = "other".to_owned();
        let mut repo = revoked_field_repo(row).await;
        let error =
            field_sharing_decision(&mut repo, "pair-1", &key(), "contact", &revision(), 500)
                .await
                .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_PURPOSE_DENIED");
    }

    #[tokio::test]
    async fn expired_successor_after_field_revocation_never_falls_back_to_share() {
        let mut row = successor();
        row.fresh_until = Some(450);
        let mut repo = revoked_field_repo(row).await;
        let error =
            field_sharing_decision(&mut repo, "pair-1", &key(), "contact", &revision(), 500)
                .await
                .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_EXPIRED");
    }

    #[tokio::test]
    async fn backdated_or_same_version_successor_stays_revoked() {
        let mut row = successor();
        row.effective_at = 250;
        let mut repo = revoked_field_repo(row).await;
        let error =
            field_sharing_decision(&mut repo, "pair-1", &key(), "contact", &revision(), 500)
                .await
                .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_REVOKED");

        let mut row = successor();
        row.version = 1;
        let mut repo = revoked_field_repo(row).await;
        let error =
            field_sharing_decision(&mut repo, "pair-1", &key(), "contact", &revision(), 500)
                .await
                .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_REVOKED");
    }

    #[tokio::test]
    async fn wrong_purpose_successor_holds_queued_replay_without_sending() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        repo.tombstones = vec![tombstone_for(&cmd_policy())];
        repo.policies[0].version = 2;
        repo.policies[0].effective_at = 400;
        repo.policies[0].purpose = "other".to_owned();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::PolicyChanged,
            400,
        )
        .await
        .unwrap();
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("FIELD_SHARING_PURPOSE_DENIED")
        );
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn prepare_stored_receipt_with_mismatched_pair_is_conflicted_without_resending() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        let mut receipt = cmd_receipt(&intent, ReceiptOutcome::Confirmed);
        receipt.pair_id = RecordId::new("pair-2").unwrap();
        repo.intents = vec![intent];
        repo.receipts = vec![receipt];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 300)
                .await
                .unwrap();
        assert_eq!(outcome.status, CommandStatus::Conflicted);
        assert_ne!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(outcome.receipt.as_ref().unwrap().pair_id.as_str(), "pair-2");
        assert_eq!(transport.sent.len(), 0);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn prepare_stale_revision_with_stored_receipt_is_held_not_adopted() {
        let mut repo = cmd_repo();
        let mut intent = cmd_intent(1500, Some(210));
        intent.grant_revision = "rev-stale".to_owned();
        repo.intents = vec![intent.clone()];
        repo.receipts = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 300)
                .await
                .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(outcome.held.as_deref(), Some("FIELD_SHARING_POLICY_STALE"));
        assert_eq!(outcome.payload_hash, intent.payload_hash);
        assert_eq!(
            outcome.receipt.as_ref().unwrap().payload_hash,
            intent.payload_hash
        );
        assert_eq!(transport.sent.len(), 0);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.intents.len(), 1);
    }

    #[tokio::test]
    async fn prepare_send_reply_with_mismatched_kind_is_conflicted_and_not_persisted() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, None);
        let mut receipt = cmd_receipt(&intent, ReceiptOutcome::Confirmed);
        receipt.kind = "other_kind".to_owned();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![receipt];
        let outcome =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
                .await
                .unwrap();
        assert_eq!(outcome.status, CommandStatus::Conflicted);
        assert_ne!(outcome.status, CommandStatus::Confirmed);
        assert!(outcome.receipt.is_some());
        assert!(repo.receipts.is_empty());
        assert_eq!(transport.sent.len(), 1);
    }

    #[tokio::test]
    async fn record_reply_replays_stored_receipt_and_conflicts_on_conflicting_stored_hash() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        let stored = cmd_receipt(&intent, ReceiptOutcome::Confirmed);
        repo.receipts = vec![stored.clone()];
        let incoming = cmd_receipt(&intent, ReceiptOutcome::Denied);
        let outcome = record_pair_command_reply(
            &mut repo,
            &intent,
            TransportReply::Receipt(incoming),
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(outcome.receipt, Some(stored.clone()));
        assert_eq!(repo.receipts, vec![stored]);

        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        let mut foreign = cmd_receipt(&intent, ReceiptOutcome::Confirmed);
        foreign.payload_hash = "f".repeat(64);
        repo.receipts = vec![foreign.clone()];
        let incoming = cmd_receipt(&intent, ReceiptOutcome::Confirmed);
        let outcome = record_pair_command_reply(
            &mut repo,
            &intent,
            TransportReply::Receipt(incoming),
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, CommandStatus::Conflicted);
        assert_eq!(outcome.receipt, Some(foreign.clone()));
        assert_eq!(repo.receipts, vec![foreign]);
    }

    #[tokio::test]
    async fn receiver_replays_same_hash_and_conflicts_on_different_hash() {
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let first = cmd_intent(1500, None);
        let first_envelope = first.envelope();
        let reply = transport.send(&first_envelope).await.unwrap();
        match reply {
            TransportReply::Receipt(receipt) => {
                assert_eq!(receipt.outcome, ReceiptOutcome::Confirmed);
                assert_eq!(receipt.payload_hash, first.payload_hash);
            }
            TransportReply::Unknown => panic!("expected receipt"),
        }
        assert_eq!(transport.dest.len(), 1);
        let reply = transport.send(&first_envelope).await.unwrap();
        match reply {
            TransportReply::Receipt(receipt) => {
                assert_eq!(receipt.outcome, ReceiptOutcome::Confirmed);
                assert_eq!(receipt.payload_hash, first.payload_hash);
            }
            TransportReply::Unknown => panic!("expected replayed receipt"),
        }
        assert_eq!(transport.dest.len(), 1);
        let other = cmd_intent(1400, None);
        let reply = transport.send(&other.envelope()).await.unwrap();
        match reply {
            TransportReply::Receipt(receipt) => {
                assert_eq!(receipt.outcome, ReceiptOutcome::Conflicted);
                assert_eq!(receipt.payload_hash, other.payload_hash);
            }
            TransportReply::Unknown => panic!("expected conflicted receipt"),
        }
        assert_eq!(transport.dest.len(), 1);
        assert_eq!(transport.dest[0].payload_hash, first.payload_hash);
        assert_eq!(transport.dest[0].outcome, ReceiptOutcome::Confirmed);
    }

    #[tokio::test]
    async fn verify_local_receipt_with_mismatched_package_is_conflicted_not_confirmed() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        let mut receipt = cmd_receipt(&intent, ReceiptOutcome::Confirmed);
        receipt.package_id = "other".to_owned();
        repo.intents = vec![intent];
        repo.receipts = vec![receipt];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 400)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Conflicted);
        assert_ne!(outcome.status, CommandStatus::Confirmed);
        assert!(outcome.receipt.is_some());
        assert_eq!(transport.sent.len(), 0);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn verify_remote_receipt_with_mismatched_pair_is_conflicted_and_scoped_persisted() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        let mut receipt = cmd_receipt(&intent, ReceiptOutcome::Confirmed);
        receipt.pair_id = RecordId::new("pair-2").unwrap();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![receipt];
        let outcome = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 400)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Conflicted);
        assert_ne!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(
            outcome.receipt.as_ref().unwrap().pair_id.as_str(),
            "pair-2"
        );
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].pair_id, intent.pair_id);
        assert_eq!(repo.receipts[0].payload_hash, intent.payload_hash);
        assert_eq!(repo.receipts[0].outcome, ReceiptOutcome::Conflicted);
        assert_eq!(
            repo.receipts[0].reason.as_deref(),
            Some("PAIR_COMMAND_CONFLICTED")
        );
        assert_eq!(repo.receipts[0].recorded_at, 400);
        assert_eq!(repo.receipts[0].checked_at, 400);
        assert_eq!(transport.sent.len(), 0);
        let mut repeat_transport = FakeTransport::new(FakeMode::Confirm);
        let repeated = verify_pair_command(&mut repo, &mut repeat_transport, "cmd-0001", 500)
            .await
            .unwrap();
        assert_eq!(repeated.status, CommandStatus::Conflicted);
        assert_eq!(
            repeated.receipt.as_ref().unwrap().payload_hash,
            intent.payload_hash
        );
        assert_eq!(repeat_transport.lookups, 0);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn verify_finalize_preserves_canonical_receipt_on_remote_mismatch() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        repo.receipts = vec![cmd_receipt(&intent, ReceiptOutcome::Denied)];
        let prepared = PreparedPairVerify {
            intent: intent.clone(),
        };
        let mut foreign = cmd_receipt(&intent, ReceiptOutcome::Confirmed);
        foreign.payload_hash = "f".repeat(64);
        let outcome = finalize_verify_pair_command(
            &mut repo,
            prepared,
            PairCommandLookup::Found(foreign),
            400,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, CommandStatus::Conflicted);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].outcome, ReceiptOutcome::Denied);
        assert_eq!(repo.receipts[0].payload_hash, intent.payload_hash);
        assert_eq!(repo.receipts[0].recorded_at, 250);
    }

    #[tokio::test]
    async fn verify_stored_receipt_holds_for_stale_binding_and_mismatch() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        repo.receipts = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        repo.bindings = vec![CommandCallerBinding {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            company_id: CompanyId::new("company-2").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            branch_id: RecordId::new("branch-1").unwrap(),
            user_id: UserId::new("user-initiator").unwrap(),
            submitted_at: 200,
        }];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 400)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(
            outcome.held.as_deref(),
            Some("PAIR_CALLER_BINDING_REQUIRED")
        );
        assert_eq!(transport.lookups, 0);

        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        let mut receipt = cmd_receipt(&intent, ReceiptOutcome::Confirmed);
        receipt.package_id = "other".to_owned();
        repo.intents = vec![intent];
        repo.receipts = vec![receipt];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 400)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Conflicted);
        assert_eq!(
            outcome.held.as_deref(),
            Some("PAIR_COMMAND_INVALID")
        );
        assert_eq!(transport.lookups, 0);
    }

    #[tokio::test]
    async fn replay_lookup_remote_mismatch_persists_scoped_conflict() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        let mut receipt = cmd_receipt(&intent, ReceiptOutcome::Confirmed);
        receipt.pair_id = RecordId::new("pair-2").unwrap();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![receipt];
        let prepared = match prepare_replay_lookup(&mut repo, "pair-1", "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairReplayPrepare::Lookup(prepared) => prepared,
            PairReplayPrepare::Done(_) => panic!("expected replay lookup"),
        };
        let lookup = lookup_prepared_replay(&mut transport, &prepared).await;
        let after = finalize_replay_lookup(&mut repo, prepared, lookup, 300)
            .await
            .unwrap();
        match after {
            PairReplayAfterLookup::Done(outcome) => {
                assert_eq!(outcome.status, CommandStatus::Conflicted);
                assert_eq!(
                    outcome.receipt.as_ref().unwrap().pair_id.as_str(),
                    "pair-2"
                );
                assert!(!outcome.resent);
            }
            PairReplayAfterLookup::Send(_) => panic!("expected done replay"),
        }
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].pair_id, intent.pair_id);
        assert_eq!(repo.receipts[0].payload_hash, intent.payload_hash);
        assert_eq!(repo.receipts[0].outcome, ReceiptOutcome::Conflicted);
        assert_eq!(repo.receipts[0].recorded_at, 300);
        assert_eq!(transport.sent.len(), 0);
    }

    #[tokio::test]
    async fn replay_send_remote_mismatch_persists_scoped_conflict() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, None);
        repo.intents = vec![intent.clone()];
        let mut receipt = cmd_receipt(&intent, ReceiptOutcome::Confirmed);
        receipt.pair_id = RecordId::new("pair-2").unwrap();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![receipt];
        transport.lookup_miss = true;
        let prepared_send = replay_send_prepared(&mut repo, &mut transport).await;
        let reply = send_prepared_replay(&mut transport, &prepared_send).await;
        let outcome = finalize_replay_send(&mut repo, prepared_send, reply)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Conflicted);
        assert!(outcome.resent);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].pair_id, intent.pair_id);
        assert_eq!(repo.receipts[0].payload_hash, intent.payload_hash);
        assert_eq!(repo.receipts[0].outcome, ReceiptOutcome::Conflicted);
        assert_eq!(transport.sent.len(), 1);
    }

    #[tokio::test]
    async fn queued_replay_prepare_uses_elapsed_clock_in_long_batch() {
        let mut repo = cmd_repo();
        let mut second = cmd_intent(1500, Some(210));
        second.command_id = "cmd-0002".to_owned();
        repo.receipts = vec![cmd_receipt(&second, ReceiptOutcome::Confirmed)];
        repo.intents = vec![cmd_intent(1500, None), second];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.lookup_delay_ms = 150;
        let report = reconcile_queued_pair_commands(
            &mut repo,
            &mut transport,
            "pair-1",
            &["cmd-0001".to_owned(), "cmd-0002".to_owned()],
            QueuedReplayTrigger::NetworkRecovered,
            900,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes[1].command_id, "cmd-0002");
        assert_eq!(report.outcomes[1].status, CommandStatus::Confirmed);
        assert_eq!(
            report.outcomes[1].held.as_deref(),
            Some("INSTALLATION_PAIR_EXPIRED")
        );
        assert!(!report.outcomes[1].resent);
    }

    #[tokio::test]
    async fn queued_local_receipt_mismatch_is_held_invalid_with_receipt_preserved() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        let mut receipt = cmd_receipt(&intent, ReceiptOutcome::Confirmed);
        receipt.package_id = "other".to_owned();
        repo.intents = vec![intent];
        repo.receipts = vec![receipt];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = reconcile_queued_pair_commands(
            &mut repo,
            &mut transport,
            "pair-1",
            &["cmd-0001".to_owned()],
            QueuedReplayTrigger::PolicyChanged,
            400,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes[0].status, CommandStatus::Conflicted);
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("PAIR_COMMAND_INVALID")
        );
        assert!(report.outcomes[0].receipt.is_some());
        assert!(!report.outcomes[0].resent);
        assert_eq!(transport.sent.len(), 0);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn prepare_readback_collision_is_conflicted_before_send() {
        let mut repo = cmd_repo();
        repo.race_intent = Some(cmd_intent(1600, None));
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
                .await
                .unwrap();
        assert_eq!(outcome.status, CommandStatus::Conflicted);
        assert_ne!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(outcome.payload_hash, cmd_intent(1600, None).payload_hash);
        assert_eq!(transport.sent.len(), 0);
        assert!(transport.dest.is_empty());
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn queued_replay_readback_collision_is_held_before_send() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        repo.race_intent = Some(cmd_intent(1600, None));
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            400,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes[0].status, CommandStatus::Conflicted);
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("PAIR_COMMAND_INVALID")
        );
        assert!(!report.outcomes[0].resent);
        assert_eq!(
            report.outcomes[0].payload_hash,
            cmd_intent(1600, None).payload_hash
        );
        assert_eq!(transport.sent.len(), 0);
        assert!(transport.dest.is_empty());
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn app_grant_batch_receipt_readback_mismatch_conflicts() {
        let pair = active_pair();
        let empty = pair_app_grant_revision(&pair.id, &[]).unwrap();
        let mut repo = FakeGrants {
            pair: Some(pair),
            skip_receipt_save: true,
            ..FakeGrants::default()
        };
        let error = apply_pair_app_grant_batch(
            &mut repo,
            &catalog(),
            &grant_batch(empty, PairDirection::Send),
            300,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PAIR_APP_GRANT_IDEMPOTENCY_CONFLICT");
    }

    #[derive(Default)]
    struct FakeRestore {
        pair: Option<InstallationPair>,
        policies: Vec<FieldSharingPolicy>,
        restored: Vec<FieldRevocationTombstone>,
        snapshot: Option<AuthoritativeRevocationSnapshot>,
        writes: usize,
        pair_saves: usize,
        drop_writes: bool,
    }

    impl RestoreBarrierRepository for FakeRestore {
        type Error = BusinessError;

        fn load_pair<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Option<InstallationPair>, Self::Error> {
            Box::pin(async move { Ok(self.pair.clone()) })
        }

        fn load_policies<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Vec<FieldSharingPolicy>, Self::Error> {
            Box::pin(async move { Ok(self.policies.clone()) })
        }

        fn load_restored_tombstones<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Vec<FieldRevocationTombstone>, Self::Error> {
            Box::pin(async move { Ok(self.restored.clone()) })
        }

        fn load_authoritative_snapshot<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, AuthoritativeRevocationSnapshot, Self::Error> {
            Box::pin(async move {
                self.snapshot.clone().ok_or_else(restore_incomplete)
            })
        }

        fn record_tombstone<'a>(
            &'a mut self,
            tombstone: &'a FieldRevocationTombstone,
        ) -> PairFuture<'a, FieldRevocationTombstone, Self::Error> {
            Box::pin(async move {
                self.writes += 1;
                if self.drop_writes {
                    return Ok(tombstone.clone());
                }
                if let Some(existing) = self
                    .restored
                    .iter()
                    .find(|row| tombstone_key(row) == tombstone_key(tombstone))
                {
                    if existing != tombstone {
                        return Err(restore_conflict());
                    }
                    return Ok(existing.clone());
                }
                self.restored.push(tombstone.clone());
                Ok(tombstone.clone())
            })
        }

        fn save_restored_pair<'a>(
            &'a mut self,
            pair: &'a InstallationPair,
        ) -> PairFuture<'a, InstallationPair, Self::Error> {
            Box::pin(async move {
                self.pair_saves += 1;
                self.pair = Some(pair.clone());
                Ok(pair.clone())
            })
        }
    }

    fn restore_request(backup_at: i64) -> RestoreBarrierRequest {
        RestoreBarrierRequest {
            pair_id: RecordId::new("pair-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            backup_at,
        }
    }

    fn restore_repo() -> FakeRestore {
        let pair = active_pair();
        let mut other = policy();
        other.field_id = "customer.email".to_owned();
        let old = FieldRevocationTombstone::for_field(
            &other,
            "person-peer",
            "old-withdrawal",
            150,
            CentralCopyRetention::Retain,
            false,
        )
        .unwrap();
        let pending = tombstone_for(&policy());
        FakeRestore {
            pair: Some(pair.clone()),
            policies: vec![policy()],
            restored: vec![old.clone()],
            snapshot: Some(AuthoritativeRevocationSnapshot {
                pair,
                complete_high_water_at: 400,
                tombstones: vec![old, pending],
            }),
            ..FakeRestore::default()
        }
    }

    #[tokio::test]
    async fn restore_guard_refuses_then_reapply_and_replay_is_idempotent() {
        let mut repo = restore_repo();
        let request = restore_request(200);
        let error = require_restored_state_current(&mut repo, &request, 600)
            .await
            .unwrap_err();
        assert_eq!(error.code, "RESTORE_BARRIER_PENDING");
        assert_eq!(repo.writes, 0);
        let receipt = reapply_pending_revocations_after_restore(&mut repo, &request, 600)
            .await
            .unwrap();
        assert_eq!(receipt.pending_count, 1);
        assert_eq!(receipt.applied_count, 1);
        assert_eq!(receipt.already_present_count, 0);
        assert!(!receipt.pair_reconciled);
        assert_eq!(receipt.source_high_water_at, 400);
        assert!(repo.restored.contains(&tombstone_for(&policy())));
        require_restored_state_current(&mut repo, &request, 600)
            .await
            .unwrap();
        let replay = reapply_pending_revocations_after_restore(&mut repo, &request, 600)
            .await
            .unwrap();
        assert_eq!(replay.applied_count, 0);
        assert_eq!(replay.already_present_count, 1);
        assert_eq!(repo.writes, 1);
        assert_eq!(repo.restored.len(), 2);
    }

    #[tokio::test]
    async fn restore_incomplete_high_water_refuses_without_writes() {
        let mut repo = restore_repo();
        repo.snapshot.as_mut().unwrap().complete_high_water_at = 150;
        let error =
            reapply_pending_revocations_after_restore(&mut repo, &restore_request(200), 600)
                .await
                .unwrap_err();
        assert_eq!(error.code, "RESTORE_BARRIER_INCOMPLETE");
        assert_eq!(repo.writes, 0);
        let mut repo = restore_repo();
        repo.snapshot.as_mut().unwrap().complete_high_water_at = 700;
        let receipt = reapply_pending_revocations_after_restore(&mut repo, &restore_request(200), 600)
            .await
            .unwrap();
        assert_eq!(receipt.source_high_water_at, 700);
        assert_eq!(receipt.applied_count, 1);
        let mut repo = restore_repo();
        repo.snapshot.as_mut().unwrap().complete_high_water_at = 250;
        let error =
            reapply_pending_revocations_after_restore(&mut repo, &restore_request(200), 600)
                .await
                .unwrap_err();
        assert_eq!(error.code, "RESTORE_BARRIER_INCOMPLETE");
        assert_eq!(repo.writes, 0);
        assert_eq!(repo.restored.len(), 1);
    }

    #[tokio::test]
    async fn restore_scope_mismatch_refuses_without_writes() {
        let mut repo = restore_repo();
        let mut request = restore_request(200);
        request.holding_id = HoldingId::new("holding-2").unwrap();
        let error = reapply_pending_revocations_after_restore(&mut repo, &request, 600)
            .await
            .unwrap_err();
        assert_eq!(error.code, "RESTORE_BARRIER_SCOPE_MISMATCH");
        assert_eq!(repo.writes, 0);
        let mut repo = restore_repo();
        let mut foreign = policy();
        foreign.pair_id = RecordId::new("pair-2").unwrap();
        let foreign_tombstone = tombstone_for(&foreign);
        repo.snapshot
            .as_mut()
            .unwrap()
            .tombstones
            .push(foreign_tombstone);
        let error =
            reapply_pending_revocations_after_restore(&mut repo, &restore_request(200), 600)
                .await
                .unwrap_err();
        assert_eq!(error.code, "RESTORE_BARRIER_SCOPE_MISMATCH");
        assert_eq!(repo.writes, 0);
    }

    #[tokio::test]
    async fn restore_conflicting_tombstone_aborts_without_overwrite() {
        let mut repo = restore_repo();
        let mut changed = tombstone_for(&policy());
        changed.reason = "changed-reason".to_owned();
        repo.restored = vec![changed.clone()];
        let error =
            reapply_pending_revocations_after_restore(&mut repo, &restore_request(200), 600)
                .await
                .unwrap_err();
        assert_eq!(error.code, "RESTORE_BARRIER_CONFLICT");
        assert_eq!(repo.writes, 0);
        assert_eq!(repo.restored, vec![changed]);
    }

    #[tokio::test]
    async fn restore_pair_revocation_reconciles_pair_before_recording() {
        let mut authoritative = active_pair();
        authoritative.revoke(2, 500).unwrap();
        let pair_tombstone = FieldRevocationTombstone::for_pair(
            &authoritative,
            "person-peer",
            "pair-ended",
            500,
            CentralCopyRetention::Retain,
            false,
        )
        .unwrap();
        let mut repo = FakeRestore {
            pair: Some(active_pair()),
            policies: vec![policy()],
            restored: Vec::new(),
            snapshot: Some(AuthoritativeRevocationSnapshot {
                pair: authoritative,
                complete_high_water_at: 600,
                tombstones: vec![pair_tombstone.clone()],
            }),
            ..FakeRestore::default()
        };
        let request = restore_request(200);
        let error = require_restored_state_current(&mut repo, &request, 700)
            .await
            .unwrap_err();
        assert_eq!(error.code, "RESTORE_BARRIER_PENDING");
        let receipt = reapply_pending_revocations_after_restore(&mut repo, &request, 700)
            .await
            .unwrap();
        assert!(receipt.pair_reconciled);
        assert_eq!(receipt.applied_count, 1);
        let saved = repo.pair.as_ref().unwrap();
        assert_eq!(saved.state, PairState::Revoked);
        assert_eq!(saved.terminal_at, Some(500));
        assert_eq!(saved.version, 3);
        assert!(repo.restored.contains(&pair_tombstone));
        require_restored_state_current(&mut repo, &request, 700)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn restore_readback_omission_fails_closed() {
        let mut repo = restore_repo();
        repo.drop_writes = true;
        let error =
            reapply_pending_revocations_after_restore(&mut repo, &restore_request(200), 600)
                .await
                .unwrap_err();
        assert_eq!(error.code, "RESTORE_BARRIER_INCOMPLETE");
        assert_eq!(repo.writes, 1);
        assert!(!repo.restored.contains(&tombstone_for(&policy())));
    }

    #[tokio::test]
    async fn revoked_pair_queued_intent_denied_on_replay() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        repo.pair.as_mut().unwrap().revoke(2, 500).unwrap();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::PolicyChanged,
            600,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes[0].status, CommandStatus::NotYetSent);
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("INSTALLATION_PAIR_REVOKED")
        );
        assert!(!report.outcomes[0].resent);
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.receipts.is_empty());

        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            1_000,
        )
        .await
        .unwrap();
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("INSTALLATION_PAIR_EXPIRED")
        );
        assert!(!report.outcomes[0].resent);
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn receipt_paths_held_after_pair_or_policy_expiry_without_resending() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        repo.receipts = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        repo.pair.as_mut().unwrap().revoke(2, 500).unwrap();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = reconcile_queued_pair_commands(
            &mut repo,
            &mut transport,
            "pair-1",
            &["cmd-0001".to_owned()],
            QueuedReplayTrigger::PolicyChanged,
            600,
        )
        .await
        .unwrap();
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("INSTALLATION_PAIR_REVOKED")
        );
        assert_eq!(report.outcomes[0].status, CommandStatus::Confirmed);
        assert!(!report.outcomes[0].resent);
        assert_eq!(transport.sent.len(), 0);

        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, None);
        repo.intents = vec![intent.clone()];
        repo.pair.as_mut().unwrap().revoke(2, 500).unwrap();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            600,
        )
        .await
        .unwrap();
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("INSTALLATION_PAIR_REVOKED")
        );
        assert!(!report.outcomes[0].resent);
        assert_eq!(transport.sent.len(), 0);
        assert_eq!(repo.receipts.len(), 1);

        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        repo.receipts = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        repo.policies[0].fresh_until = Some(300);
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = reconcile_queued_pair_commands(
            &mut repo,
            &mut transport,
            "pair-1",
            &["cmd-0001".to_owned()],
            QueuedReplayTrigger::PolicyChanged,
            400,
        )
        .await
        .unwrap();
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("FIELD_SHARING_POLICY_EXPIRED")
        );
        assert!(!report.outcomes[0].resent);
        assert_eq!(transport.sent.len(), 0);
    }

    #[tokio::test]
    async fn verify_denied_after_pair_revoked_or_policy_expired() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        repo.receipts = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        repo.pair.as_mut().unwrap().revoke(2, 500).unwrap();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 600)
            .await
            .unwrap();
        assert_eq!(
            outcome.held.as_deref(),
            Some("INSTALLATION_PAIR_REVOKED")
        );
        assert_eq!(transport.sent.len(), 0);

        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        repo.policies[0].fresh_until = Some(300);
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let outcome = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 400)
            .await
            .unwrap();
        assert_eq!(
            outcome.held.as_deref(),
            Some("FIELD_SHARING_POLICY_EXPIRED")
        );
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(transport.sent.len(), 0);
    }

    #[tokio::test]
    async fn drain_receipt_paths_held_on_stale_revision_not_effective_purpose_and_ambiguity() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        repo.receipts = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        repo.pair.as_mut().unwrap().grant_revision = "d".repeat(64);
        repo.policies[0].grant_revision = "d".repeat(64);
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = reconcile_queued_pair_commands(
            &mut repo,
            &mut transport,
            "pair-1",
            &["cmd-0001".to_owned()],
            QueuedReplayTrigger::PolicyChanged,
            400,
        )
        .await
        .unwrap();
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("FIELD_SHARING_POLICY_STALE")
        );
        assert_eq!(report.outcomes[0].status, CommandStatus::Confirmed);
        assert!(!report.outcomes[0].resent);
        assert_eq!(transport.sent.len(), 0);

        let mut repo = cmd_repo();
        let mut intent = cmd_intent(1500, Some(210));
        intent.grant_revision = "d".repeat(64);
        repo.intents = vec![intent.clone()];
        repo.receipts = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        repo.pair.as_mut().unwrap().grant_revision = "d".repeat(64);
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = reconcile_queued_pair_commands(
            &mut repo,
            &mut transport,
            "pair-1",
            &["cmd-0001".to_owned()],
            QueuedReplayTrigger::PolicyChanged,
            400,
        )
        .await
        .unwrap();
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("FIELD_SHARING_POLICY_STALE")
        );
        assert_eq!(report.outcomes[0].status, CommandStatus::Confirmed);
        assert_eq!(transport.sent.len(), 0);

        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        repo.receipts = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        repo.policies[0].effective_at = 500;
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = reconcile_queued_pair_commands(
            &mut repo,
            &mut transport,
            "pair-1",
            &["cmd-0001".to_owned()],
            QueuedReplayTrigger::PolicyChanged,
            400,
        )
        .await
        .unwrap();
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("FIELD_SHARING_POLICY_NOT_EFFECTIVE")
        );
        assert_eq!(report.outcomes[0].status, CommandStatus::Confirmed);
        assert_eq!(transport.sent.len(), 0);

        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        repo.receipts = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        repo.policies[0].purpose = "other".to_owned();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = reconcile_queued_pair_commands(
            &mut repo,
            &mut transport,
            "pair-1",
            &["cmd-0001".to_owned()],
            QueuedReplayTrigger::PolicyChanged,
            400,
        )
        .await
        .unwrap();
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("FIELD_SHARING_PURPOSE_DENIED")
        );
        assert_eq!(report.outcomes[0].status, CommandStatus::Confirmed);
        assert_eq!(transport.sent.len(), 0);

        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        repo.receipts = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let duplicate = repo.policies[0].clone();
        repo.policies.push(duplicate);
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = reconcile_queued_pair_commands(
            &mut repo,
            &mut transport,
            "pair-1",
            &["cmd-0001".to_owned()],
            QueuedReplayTrigger::PolicyChanged,
            400,
        )
        .await
        .unwrap();
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("FIELD_SHARING_POLICY_AMBIGUOUS")
        );
        assert_eq!(report.outcomes[0].status, CommandStatus::Confirmed);
        assert_eq!(transport.sent.len(), 0);

        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        repo.receipts = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        repo.policies[0].sharing = SharingDisposition::ShareableMasked;
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = reconcile_queued_pair_commands(
            &mut repo,
            &mut transport,
            "pair-1",
            &["cmd-0001".to_owned()],
            QueuedReplayTrigger::PolicyChanged,
            400,
        )
        .await
        .unwrap();
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("FIELD_SHARING_NOT_REGISTERED")
        );
        assert_eq!(report.outcomes[0].status, CommandStatus::Confirmed);
        assert_eq!(transport.sent.len(), 0);

        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        repo.pair.as_mut().unwrap().grant_revision = "d".repeat(64);
        repo.policies[0].grant_revision = "d".repeat(64);
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let outcome = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 400)
            .await
            .unwrap();
        assert_eq!(
            outcome.held.as_deref(),
            Some("FIELD_SHARING_POLICY_STALE")
        );
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(transport.sent.len(), 0);
    }

    #[tokio::test]
    async fn drain_receipt_currency_boundary_uses_trusted_now_and_protects_still_valid() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        repo.receipts = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        repo.policies[0].fresh_until = Some(300);
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = reconcile_queued_pair_commands(
            &mut repo,
            &mut transport,
            "pair-1",
            &["cmd-0001".to_owned()],
            QueuedReplayTrigger::NetworkRecovered,
            299,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes[0].held, None);
        assert_eq!(report.outcomes[0].status, CommandStatus::Confirmed);
        assert_eq!(transport.sent.len(), 0);

        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        repo.receipts = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        repo.policies[0].fresh_until = Some(300);
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = reconcile_queued_pair_commands(
            &mut repo,
            &mut transport,
            "pair-1",
            &["cmd-0001".to_owned()],
            QueuedReplayTrigger::NetworkRecovered,
            300,
        )
        .await
        .unwrap();
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("FIELD_SHARING_POLICY_EXPIRED")
        );
        assert_eq!(report.outcomes[0].status, CommandStatus::Confirmed);
        assert_eq!(transport.sent.len(), 0);

        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        repo.policies[0].fresh_until = Some(300);
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let report = drain_pair_command_queue(
            &mut repo,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            299,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes[0].held, None);
        assert_eq!(report.outcomes[0].status, CommandStatus::Confirmed);
        assert!(report.outcomes[0].resent);
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn backup_restored_expired_policy_denied_at_admit() {
        let mut repo = restore_repo();
        repo.policies[0].fresh_until = Some(300);
        validate_field_sharing_register(&repo.policies).unwrap();
        let request = restore_request(200);
        reapply_pending_revocations_after_restore(&mut repo, &request, 600)
            .await
            .unwrap();
        require_restored_state_current(&mut repo, &request, 600)
            .await
            .unwrap();
        let restored = repo.policies[0].clone();
        let mut repo = Fake {
            pair: Some(active_pair()),
            policies: vec![restored],
            ..Fake::default()
        };
        let decision =
            field_sharing_decision(&mut repo, "pair-1", &key(), "contact", &revision(), 299)
                .await
                .unwrap();
        assert_eq!(decision, SharingDecision::Share);
        let error =
            field_sharing_decision(&mut repo, "pair-1", &key(), "contact", &revision(), 300)
                .await
                .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_EXPIRED");
    }

    #[tokio::test]
    async fn app_grant_batch_receipt_replay_denied_after_pair_revoked_or_expired() {
        let pair = active_pair();
        let empty = pair_app_grant_revision(&pair.id, &[]).unwrap();
        let input = grant_batch(empty.clone(), PairDirection::Send);
        let mut repo = FakeGrants {
            pair: Some(pair),
            ..FakeGrants::default()
        };
        apply_pair_app_grant_batch(&mut repo, &catalog(), &input, 300)
            .await
            .unwrap();
        assert_eq!(repo.grant_saves, 1);
        assert_eq!(repo.receipt_saves, 1);
        repo.pair.as_mut().unwrap().revoke(2, 500).unwrap();
        let error = apply_pair_app_grant_batch(&mut repo, &catalog(), &input, 600)
            .await
            .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_REVOKED");
        assert_eq!(repo.grant_saves, 1);
        assert_eq!(repo.receipt_saves, 1);

        let pair = active_pair();
        let mut repo = FakeGrants {
            pair: Some(pair),
            ..FakeGrants::default()
        };
        apply_pair_app_grant_batch(&mut repo, &catalog(), &input, 300)
            .await
            .unwrap();
        let error = apply_pair_app_grant_batch(&mut repo, &catalog(), &input, 1_000)
            .await
            .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_EXPIRED");
        assert_eq!(repo.grant_saves, 1);
        assert_eq!(repo.receipt_saves, 1);
    }

    #[tokio::test]
    async fn fresh_transport_verify_confirms_lost_receipt_after_restart() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::LoseReceipt);
        let outcome =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
                .await
                .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert!(repo.receipts.is_empty());
        assert_eq!(transport.dest.len(), 1);

        let mut restarted = FakeTransport::new(FakeMode::Confirm);
        restarted.dest = transport.dest.clone();
        let verified = verify_pair_command(&mut repo, &mut restarted, "cmd-0001", 400)
            .await
            .unwrap();
        assert_eq!(verified.status, CommandStatus::Confirmed);
        assert_eq!(
            verified.receipt.as_ref().unwrap().outcome,
            ReceiptOutcome::Confirmed
        );
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].checked_at, 400);
        assert!(restarted.sent.is_empty());
        assert_eq!(restarted.lookups, 1);
        assert_eq!(restarted.dest.len(), 1);

        let again = verify_pair_command(&mut repo, &mut restarted, "cmd-0001", 500)
            .await
            .unwrap();
        assert_eq!(again.status, CommandStatus::Confirmed);
        assert_eq!(restarted.lookups, 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn verify_unreachable_peer_stays_awaiting_without_receipt() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::LoseReceipt);
        let outcome =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
                .await
                .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);

        transport.lookup_fail = true;
        let verified = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 300)
            .await
            .unwrap();
        assert_eq!(verified.status, CommandStatus::AwaitingOutcome);
        assert_ne!(verified.status, CommandStatus::Confirmed);
        assert_ne!(verified.status, CommandStatus::Denied);
        assert!(verified.receipt.is_none());
        assert!(repo.receipts.is_empty());
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(transport.lookups, 1);
    }
}
