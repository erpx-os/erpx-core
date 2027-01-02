pub use crate::adapters::field_sharing_postgres::{
    FieldSharingAuthoritativeSource, FieldSharingError, PgFieldSharing,
};
pub use crate::adapters::field_sharing_postgres::approval::{
    ApproverAttestation, ApproverPin, ApproverPins, ApproverRole,
};
pub use crate::application::field_sharing::{
    AppGrantBatchReceipt, AuthoritativeRevocationSnapshot, CommandTransportOutcome,
    DetachSuccessorProof, DetachWithClearanceOutcome, InstallationPairRepository,
    PairAppGrantRepository, PairCommandLookup, PairCommandPrepare, PairCommandRepository,
    PairCommandTransport, PairFuture, PairReplayAfterLookup, PairReplayPrepare,
    PairVerifyPrepare, PreparedPairVerify, PreparedReplayLookup, PreparedReplaySend,
    QueuedReplayOutcome, QueuedReplayReport, QueuedReplayTrigger, RestoreBarrierReceipt,
    RestoreBarrierRepository, RestoreBarrierRequest, admit_pair_app_traffic,
    apply_pair_app_grant_batch, decide_installation_pair, detach_installation_pair_with_clearance,
    drain_pair_command_queue, field_sharing_decision, finalize_replay_lookup,
    finalize_replay_send, finalize_verify_pair_command, lookup_prepared_pair_verify,
    lookup_prepared_replay, prepare_and_send_pair_command, prepare_pair_command,
    prepare_pair_command_offline,
    prepare_replay_lookup, prepare_verify_pair_command, propose_installation_pair,
    reapply_pending_revocations_after_restore, reconcile_queued_pair_commands,
    record_pair_command_reply, require_intent_current, require_pair_current,
    require_restored_state_current, resume_installation_pair, revoke_installation_pair,
    send_prepared_replay, suspend_installation_pair, verify_pair_command,
};
pub use crate::domain::field_sharing::{
    AppGrantBatch, AppGrantBatchOutcome, AppGrantChange, CentralCopyRetention, CommandEnvelope,
    CommandInput, CommandCallerBinding, CommandIntent, CommandReceipt, CommandStatus, CommandTarget, DecidePair,
    DEFAULT_FIELD_ID, DelegatedAccess,
    DetachApproval, DetachClearance, DetachWorkDisposition, DetachWorkItem, DetachWorkKind,
    FieldAccess, FieldAccessGrant, FieldClass, FieldDisposition, FieldPublication,
    FieldRegistration, FieldRevocationTombstone, FieldSharingKey, FieldSharingPolicy,
    FreshnessDecision, InstallationId, InstallationPair, PAIR_APP_GRANT_MANAGE_PERMISSION,
    PAIR_FIELD_SHARING_MANAGE_PERMISSION, PAIR_MANAGE_PERMISSION, PairAppGrant, PairAppGrantState,
    PairDirection, PairState, ProjectedField, ProposePair, PublicationRegistry, PublishedField,
    ReceiptOutcome, RevocationScope, SharingDecision, SharingDisposition, SnapshotFreshness,
    TransportReply, admit_field_export, admit_field_export_with_tombstones, admit_field_read,
    admit_field_read_with_tombstones, admit_field_write, admit_field_write_most_recent_fresh,
    admit_field_write_with_tombstones, admits,
    app_grant_ambiguous, app_grant_batch_digest, app_grant_direction_denied,
    app_grant_idempotency_conflict, app_grant_invalid, app_grant_not_found,
    app_grant_revision_stale, app_grant_revoked, app_grant_version_stale, app_permission_unknown,
    apply_app_grant_batch, assess_freshness, caller_binding_required, command_payload_hash,
    command_payload_hash_targeted,
    cross_company_forbidden, decide_field_sharing, decide_field_sharing_with_tombstones,
    field_disposition_invalid, field_export_denied, field_locked, field_not_registered,
    field_not_shareable, field_policy_ambiguous, field_policy_expired, field_policy_invalid,
    field_policy_not_effective, field_policy_stale,
    field_publication_invalid, field_purpose_denied, field_read_denied, field_revoked,
    field_value_out_of_range, field_write_denied, fingerprint_mismatch, installation_fingerprint,
    installation_public_key, offline_grant_required, pair_app_grant_revision,
    pair_app_permission_ids, pair_detached, pair_expired, pair_management_permission_ids,
    pair_not_active, pair_request_invalid, pair_revoked, pair_state_invalid, pair_suspended,
    pair_terminal, pending_tombstones_since, project_publication, propose_pair,
    publication_binding_invalid, require_field_not_revoked, require_offline_grant,
    require_pair_manage,
    resolve_field_policy,
    revocation_tombstone_invalid, self_approval_forbidden, sign_installation_payload,
    snapshot_conflict, snapshot_invalid, snapshot_regressed, snapshot_source_mismatch,
    snapshot_stale, transport_command_not_found, transport_invalid, verify_installation_signature,
    validate_app_grant_batch, validate_field_publications, validate_field_sharing_register,
    validate_pair_app_permissions, validate_permission_refs, validate_revocation_tombstones,
};

#[cfg(test)]
mod tests {
    use super::{
        DEFAULT_FIELD_ID, FieldClass, FieldSharingKey, FieldSharingPolicy, SharingDisposition,
        resolve_field_policy,
    };
    use erpx_platform_shared_server::public::RecordId;

    fn policy(field_id: &str) -> FieldSharingPolicy {
        FieldSharingPolicy {
            pair_id: RecordId::new("pair-1").unwrap(),
            app_id: "crm".to_owned(),
            module_id: "crm".to_owned(),
            record_type: "customer".to_owned(),
            field_id: field_id.to_owned(),
            sharing: SharingDisposition::Shareable,
            purpose: "contact".to_owned(),
            approver_person_id: "person-peer".to_owned(),
            effective_at: 150,
            grant_revision: "a".repeat(64),
            version: 1,
            field_class: Some(FieldClass::Normal),
            fresh_until: Some(2_000_000),
        }
    }

    fn key(field_id: &str) -> FieldSharingKey {
        FieldSharingKey {
            app_id: "crm".to_owned(),
            module_id: "crm".to_owned(),
            record_type: "customer".to_owned(),
            field_id: field_id.to_owned(),
        }
    }

    #[test]
    fn exact_policy_wins_over_wildcard() {
        assert_eq!(DEFAULT_FIELD_ID, "*");
        let wildcard = policy(DEFAULT_FIELD_ID);
        let mut rival = wildcard.clone();
        rival.approver_person_id = "person-other".to_owned();
        let exact = policy("customer.phone");
        let pair_id = RecordId::new("pair-1").unwrap();
        let policies = [wildcard.clone(), rival, exact.clone()];
        let resolved = resolve_field_policy(&policies, &pair_id, &key("customer.phone")).unwrap();
        assert_eq!(resolved, Some(&exact));
        let policies = [exact.clone(), wildcard];
        let resolved = resolve_field_policy(&policies, &pair_id, &key("customer.phone")).unwrap();
        assert_eq!(resolved, Some(&exact));
    }

    #[test]
    fn wildcard_applies_only_without_exact_and_ambiguity_fails_closed() {
        let pair_id = RecordId::new("pair-1").unwrap();
        let wildcard = policy(DEFAULT_FIELD_ID);
        let policies = [wildcard.clone()];
        let resolved = resolve_field_policy(&policies, &pair_id, &key("customer.email")).unwrap();
        assert_eq!(resolved, Some(&wildcard));
        let mut rival = wildcard.clone();
        rival.approver_person_id = "person-other".to_owned();
        let error =
            resolve_field_policy(&[wildcard, rival], &pair_id, &key("customer.email")).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_AMBIGUOUS");
    }

    #[test]
    fn duplicate_exact_policies_fail_closed() {
        let pair_id = RecordId::new("pair-1").unwrap();
        let exact = policy("customer.phone");
        let mut rival = exact.clone();
        rival.approver_person_id = "person-other".to_owned();
        let error =
            resolve_field_policy(&[exact, rival], &pair_id, &key("customer.phone")).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_AMBIGUOUS");
    }
}
