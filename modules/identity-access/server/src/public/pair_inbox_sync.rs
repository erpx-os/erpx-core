pub use crate::domain::pair_inbox_sync::{
    classify_inbox_sync, classify_offline_inbox_sync, offline_disposition, revocation_blocks,
    InboxSyncOutcome, InboxSyncSkip, OfflineDisposition, OfflineSyncFacts, RevocationFacts,
};

pub fn classify_inbox_sync_code(command_id: &str, code: &str) -> InboxSyncOutcome {
    if code == InboxSyncSkip::InvalidAtCreation.code() {
        InboxSyncOutcome::skipped_invalid_at_creation(command_id)
    } else if code == InboxSyncSkip::PolicyConflict.code() {
        InboxSyncOutcome::skipped_policy_conflict(command_id)
    } else {
        InboxSyncOutcome::failed(command_id, code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preserved() -> OfflineSyncFacts {
        OfflineSyncFacts {
            created_at: 100,
            authorized_from: 50,
            authorized_until: Some(500),
            current_allows: true,
            known_current_from: Some(50),
            revocation: None,
        }
    }

    #[test]
    fn public_replay_classification_is_stable() {
        let offline_first =
            classify_offline_inbox_sync("cmd-1", &preserved(), true, true, None, None, true);
        let offline_second =
            classify_offline_inbox_sync("cmd-1", &preserved(), true, true, None, None, true);
        assert_eq!(offline_first, offline_second);
        assert_eq!(offline_first, InboxSyncOutcome::synced("cmd-1", true));
        assert_eq!(offline_first.code(), "PAIR_INBOX_SYNCED");
        assert!(offline_first.is_synced());
        assert!(offline_first.case_opened());
        assert!(!offline_first.is_isolated());
        let online_first = classify_inbox_sync("cmd-1", true, true, None, None, false);
        let online_second = classify_inbox_sync("cmd-1", true, true, None, None, false);
        assert_eq!(online_first, online_second);
        assert_eq!(online_first, InboxSyncOutcome::synced("cmd-1", false));
        assert!(!online_first.case_opened());
    }

    #[test]
    fn public_conflict_replay_never_replaces_history_with_synced() {
        let mut conflict = preserved();
        conflict.current_allows = false;
        conflict.known_current_from = Some(50);
        assert_eq!(
            offline_disposition(&conflict),
            OfflineDisposition::IsolateConflict
        );
        for _ in 0..2 {
            let outcome = classify_offline_inbox_sync(
                "cmd-2",
                &conflict,
                true,
                true,
                None,
                Some("PAIR_OUTCOME_CASE_CONFLICT"),
                true,
            );
            assert_eq!(
                outcome,
                InboxSyncOutcome::skipped_policy_conflict("cmd-2")
            );
            assert_eq!(outcome.command_id(), "cmd-2");
            assert_eq!(outcome.code(), "PAIR_INBOX_SYNC_SKIPPED_POLICY_CONFLICT");
            assert_eq!(outcome.outcome_str(), "skipped");
            assert!(outcome.is_isolated());
            assert!(!outcome.is_synced());
            assert!(!outcome.case_opened());
        }
        let mut invalid = preserved();
        invalid.created_at = 500;
        assert_eq!(
            offline_disposition(&invalid),
            OfflineDisposition::IsolateInvalid
        );
        let outcome = classify_offline_inbox_sync(
            "cmd-3",
            &invalid,
            true,
            true,
            None,
            Some("PAIR_OUTCOME_CASE_CONFLICT"),
            true,
        );
        assert_eq!(
            outcome,
            InboxSyncOutcome::skipped_invalid_at_creation("cmd-3")
        );
        assert_eq!(
            outcome.code(),
            "PAIR_INBOX_SYNC_SKIPPED_INVALID_AT_CREATION"
        );
        assert!(outcome.is_isolated());
        assert!(!outcome.is_synced());
        assert!(!outcome.case_opened());
    }

    #[test]
    fn public_sync_code_exposes_owner_conflict_classification() {
        let invalid = classify_inbox_sync_code(
            "cmd-4",
            "PAIR_INBOX_SYNC_SKIPPED_INVALID_AT_CREATION",
        );
        assert_eq!(
            invalid,
            InboxSyncOutcome::skipped_invalid_at_creation("cmd-4")
        );
        assert!(invalid.is_isolated());
        let conflict =
            classify_inbox_sync_code("cmd-5", "PAIR_INBOX_SYNC_SKIPPED_POLICY_CONFLICT");
        assert_eq!(
            conflict,
            InboxSyncOutcome::skipped_policy_conflict("cmd-5")
        );
        assert!(conflict.is_isolated());
        assert_ne!(invalid.code(), conflict.code());
        let failed = classify_inbox_sync_code("cmd-6", "PAIR_OUTCOME_CASE_CONFLICT");
        assert_eq!(
            failed,
            InboxSyncOutcome::failed("cmd-6", "PAIR_OUTCOME_CASE_CONFLICT")
        );
        assert_eq!(failed.outcome_str(), "failed");
        assert!(!failed.is_isolated());
        assert!(!failed.is_synced());
    }
}
