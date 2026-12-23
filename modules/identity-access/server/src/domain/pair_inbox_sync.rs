#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InboxSyncSkip {
    NoCallerBinding,
    NoUniqueAssignment,
    FactsUnavailable { code: String },
    PolicyConflict,
    InvalidAtCreation,
    StaleReceipt,
}

impl InboxSyncSkip {
    pub fn code(&self) -> String {
        match self {
            Self::NoCallerBinding => "PAIR_INBOX_SYNC_SKIPPED_NO_CALLER_BINDING".to_owned(),
            Self::NoUniqueAssignment => "PAIR_INBOX_SYNC_SKIPPED_NO_UNIQUE_ASSIGNMENT".to_owned(),
            Self::FactsUnavailable { code } => code.clone(),
            Self::PolicyConflict => "PAIR_INBOX_SYNC_SKIPPED_POLICY_CONFLICT".to_owned(),
            Self::InvalidAtCreation => "PAIR_INBOX_SYNC_SKIPPED_INVALID_AT_CREATION".to_owned(),
            Self::StaleReceipt => "PAIR_INBOX_SYNC_SKIPPED_STALE_RECEIPT".to_owned(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RevocationFacts {
    pub revoked_at: i64,
    pub version: i64,
    pub known_version: i64,
    pub record_version: i64,
    pub record_effective_at: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OfflineSyncFacts {
    pub created_at: i64,
    pub authorized_from: i64,
    pub authorized_until: Option<i64>,
    pub current_allows: bool,
    pub known_current_from: Option<i64>,
    pub revocation: Option<RevocationFacts>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OfflineDisposition {
    Preserve,
    IsolateConflict,
    IsolateInvalid,
}

pub fn revocation_blocks(revocation: &RevocationFacts) -> bool {
    revocation.record_version <= revocation.version
        || revocation.record_effective_at <= revocation.revoked_at
}

pub fn offline_disposition(facts: &OfflineSyncFacts) -> OfflineDisposition {
    let valid_window = facts
        .authorized_until
        .is_some_and(|until| facts.authorized_from <= facts.created_at && facts.created_at < until);
    if !valid_window {
        return OfflineDisposition::IsolateInvalid;
    }
    if let Some(revocation) = &facts.revocation {
        if revocation_blocks(revocation) {
            return OfflineDisposition::IsolateConflict;
        }
    }
    let known_denial = facts
        .known_current_from
        .is_none_or(|known_at| known_at <= facts.created_at);
    if known_denial && !facts.current_allows {
        return OfflineDisposition::IsolateConflict;
    }
    OfflineDisposition::Preserve
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReceiptStamp {
    pub branch: String,
    pub pairing: String,
    pub generation: i64,
    pub version: i64,
}

pub fn receipt_is_stale(incoming: &ReceiptStamp, existing: &ReceiptStamp) -> bool {
    if incoming.branch != existing.branch {
        return false;
    }
    if incoming.generation < existing.generation {
        return true;
    }
    incoming.generation == existing.generation
        && (incoming.pairing != existing.pairing || incoming.version <= existing.version)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InboxSyncOutcome {
    Synced {
        command_id: String,
        case_opened: bool,
    },
    Skipped {
        command_id: String,
        skip: InboxSyncSkip,
    },
    Failed {
        command_id: String,
        code: String,
    },
    NotAttempted {
        command_id: String,
    },
}

impl InboxSyncOutcome {
    pub fn synced(command_id: &str, case_opened: bool) -> Self {
        Self::Synced {
            command_id: command_id.to_owned(),
            case_opened,
        }
    }

    pub fn skipped(command_id: &str, skip: InboxSyncSkip) -> Self {
        Self::Skipped {
            command_id: command_id.to_owned(),
            skip,
        }
    }

    pub fn skipped_no_caller_binding(command_id: &str) -> Self {
        Self::skipped(command_id, InboxSyncSkip::NoCallerBinding)
    }

    pub fn skipped_no_unique_assignment(command_id: &str) -> Self {
        Self::skipped(command_id, InboxSyncSkip::NoUniqueAssignment)
    }

    pub fn skipped_facts_unavailable(command_id: &str, code: &str) -> Self {
        Self::skipped(
            command_id,
            InboxSyncSkip::FactsUnavailable {
                code: code.to_owned(),
            },
        )
    }

    pub fn skipped_policy_conflict(command_id: &str) -> Self {
        Self::skipped(command_id, InboxSyncSkip::PolicyConflict)
    }

    pub fn skipped_invalid_at_creation(command_id: &str) -> Self {
        Self::skipped(command_id, InboxSyncSkip::InvalidAtCreation)
    }

    pub fn skipped_stale_receipt(command_id: &str) -> Self {
        Self::skipped(command_id, InboxSyncSkip::StaleReceipt)
    }

    pub fn is_isolated(&self) -> bool {
        matches!(
            self,
            Self::Skipped {
                skip: InboxSyncSkip::PolicyConflict | InboxSyncSkip::InvalidAtCreation,
                ..
            }
        )
    }

    pub fn failed(command_id: &str, code: &str) -> Self {
        Self::Failed {
            command_id: command_id.to_owned(),
            code: code.to_owned(),
        }
    }

    pub fn not_attempted(command_id: &str) -> Self {
        Self::NotAttempted {
            command_id: command_id.to_owned(),
        }
    }

    pub fn command_id(&self) -> &str {
        match self {
            Self::Synced { command_id, .. }
            | Self::Skipped { command_id, .. }
            | Self::Failed { command_id, .. }
            | Self::NotAttempted { command_id } => command_id,
        }
    }

    pub fn is_synced(&self) -> bool {
        matches!(self, Self::Synced { .. })
    }

    pub fn case_opened(&self) -> bool {
        match self {
            Self::Synced { case_opened, .. } => *case_opened,
            _ => false,
        }
    }

    pub fn outcome_str(&self) -> &'static str {
        match self {
            Self::Synced { .. } => "synced",
            Self::Skipped { .. } => "skipped",
            Self::Failed { .. } => "failed",
            Self::NotAttempted { .. } => "not_attempted",
        }
    }

    pub fn code(&self) -> String {
        match self {
            Self::Synced { .. } => "PAIR_INBOX_SYNCED".to_owned(),
            Self::Skipped { skip, .. } => skip.code(),
            Self::Failed { code, .. } => code.clone(),
            Self::NotAttempted { .. } => "PAIR_INBOX_SYNC_NOT_ATTEMPTED".to_owned(),
        }
    }
}

fn stale_skip(
    command_id: &str,
    incoming: Option<&ReceiptStamp>,
    existing: Option<&ReceiptStamp>,
) -> Option<InboxSyncOutcome> {
    match (incoming, existing) {
        (Some(incoming), Some(existing)) if receipt_is_stale(incoming, existing) => {
            Some(InboxSyncOutcome::skipped_stale_receipt(command_id))
        }
        _ => None,
    }
}

pub fn classify_inbox_sync(
    command_id: &str,
    binding_present: bool,
    assignment_present: bool,
    facts_error: Option<&str>,
    sync_error: Option<&str>,
    case_opened: bool,
) -> InboxSyncOutcome {
    classify_inbox_sync_guarded(
        command_id,
        binding_present,
        assignment_present,
        facts_error,
        sync_error,
        case_opened,
        None,
        None,
    )
}

pub fn classify_inbox_sync_guarded(
    command_id: &str,
    binding_present: bool,
    assignment_present: bool,
    facts_error: Option<&str>,
    sync_error: Option<&str>,
    case_opened: bool,
    incoming: Option<&ReceiptStamp>,
    existing: Option<&ReceiptStamp>,
) -> InboxSyncOutcome {
    if let Some(code) = facts_error {
        return InboxSyncOutcome::skipped_facts_unavailable(command_id, code);
    }
    if !binding_present {
        return InboxSyncOutcome::skipped_no_caller_binding(command_id);
    }
    if !assignment_present {
        return InboxSyncOutcome::skipped_no_unique_assignment(command_id);
    }
    if let Some(stale) = stale_skip(command_id, incoming, existing) {
        return stale;
    }
    if let Some(code) = sync_error {
        return InboxSyncOutcome::failed(command_id, code);
    }
    InboxSyncOutcome::synced(command_id, case_opened)
}

pub fn classify_offline_inbox_sync(
    command_id: &str,
    facts: &OfflineSyncFacts,
    binding_present: bool,
    assignment_present: bool,
    facts_error: Option<&str>,
    sync_error: Option<&str>,
    case_opened: bool,
) -> InboxSyncOutcome {
    classify_offline_inbox_sync_guarded(
        command_id,
        facts,
        binding_present,
        assignment_present,
        facts_error,
        sync_error,
        case_opened,
        None,
        None,
    )
}

pub fn classify_offline_inbox_sync_guarded(
    command_id: &str,
    facts: &OfflineSyncFacts,
    binding_present: bool,
    assignment_present: bool,
    facts_error: Option<&str>,
    sync_error: Option<&str>,
    case_opened: bool,
    incoming: Option<&ReceiptStamp>,
    existing: Option<&ReceiptStamp>,
) -> InboxSyncOutcome {
    if let Some(code) = facts_error {
        return InboxSyncOutcome::skipped_facts_unavailable(command_id, code);
    }
    if !binding_present {
        return InboxSyncOutcome::skipped_no_caller_binding(command_id);
    }
    if !assignment_present {
        return InboxSyncOutcome::skipped_no_unique_assignment(command_id);
    }
    if let Some(stale) = stale_skip(command_id, incoming, existing) {
        return stale;
    }
    match offline_disposition(facts) {
        OfflineDisposition::IsolateInvalid => {
            return InboxSyncOutcome::skipped_invalid_at_creation(command_id);
        }
        OfflineDisposition::IsolateConflict => {
            return InboxSyncOutcome::skipped_policy_conflict(command_id);
        }
        OfflineDisposition::Preserve => {}
    }
    if let Some(code) = sync_error {
        return InboxSyncOutcome::failed(command_id, code);
    }
    InboxSyncOutcome::synced(command_id, case_opened)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inbox_sync_outcome_codes_are_stable_and_distinct() {
        let synced = InboxSyncOutcome::synced("cmd-1", true);
        assert!(synced.is_synced());
        assert!(synced.case_opened());
        assert_eq!(synced.outcome_str(), "synced");
        assert_eq!(synced.code(), "PAIR_INBOX_SYNCED");
        assert_eq!(synced.command_id(), "cmd-1");
        let synced_no_case = InboxSyncOutcome::synced("cmd-1", false);
        assert!(synced_no_case.is_synced());
        assert!(!synced_no_case.case_opened());
        let no_binding = InboxSyncOutcome::skipped_no_caller_binding("cmd-2");
        assert!(!no_binding.is_synced());
        assert!(!no_binding.case_opened());
        assert_eq!(no_binding.outcome_str(), "skipped");
        assert_eq!(
            no_binding.code(),
            "PAIR_INBOX_SYNC_SKIPPED_NO_CALLER_BINDING"
        );
        let no_assignment = InboxSyncOutcome::skipped_no_unique_assignment("cmd-3");
        assert_eq!(no_assignment.outcome_str(), "skipped");
        assert_eq!(
            no_assignment.code(),
            "PAIR_INBOX_SYNC_SKIPPED_NO_UNIQUE_ASSIGNMENT"
        );
        let facts = InboxSyncOutcome::skipped_facts_unavailable("cmd-4", "PAIR_INBOX_UNAVAILABLE");
        assert_eq!(facts.outcome_str(), "skipped");
        assert_eq!(facts.code(), "PAIR_INBOX_UNAVAILABLE");
        assert_eq!(facts.command_id(), "cmd-4");
        let failed = InboxSyncOutcome::failed("cmd-5", "PAIR_OUTCOME_CASE_CONFLICT");
        assert!(!failed.is_synced());
        assert_eq!(failed.outcome_str(), "failed");
        assert_eq!(failed.code(), "PAIR_OUTCOME_CASE_CONFLICT");
        let not_attempted = InboxSyncOutcome::not_attempted("cmd-6");
        assert_eq!(not_attempted.outcome_str(), "not_attempted");
        assert_eq!(not_attempted.code(), "PAIR_INBOX_SYNC_NOT_ATTEMPTED");
        let codes = [
            synced.code(),
            no_binding.code(),
            no_assignment.code(),
            facts.code(),
            failed.code(),
            not_attempted.code(),
        ];
        for (index, code) in codes.iter().enumerate() {
            assert!(!codes[..index].contains(code), "{code}");
        }
        assert_eq!(
            InboxSyncSkip::NoCallerBinding.code(),
            "PAIR_INBOX_SYNC_SKIPPED_NO_CALLER_BINDING"
        );
        assert_eq!(
            InboxSyncSkip::NoUniqueAssignment.code(),
            "PAIR_INBOX_SYNC_SKIPPED_NO_UNIQUE_ASSIGNMENT"
        );
    }

    #[test]
    fn classify_inbox_sync_surfaces_every_skip() {
        let facts_first = classify_inbox_sync(
            "cmd-1",
            false,
            false,
            Some("PAIR_INBOX_UNAVAILABLE"),
            None,
            false,
        );
        assert_eq!(facts_first.outcome_str(), "skipped");
        assert_eq!(facts_first.code(), "PAIR_INBOX_UNAVAILABLE");
        assert_eq!(facts_first.command_id(), "cmd-1");
        let no_binding = classify_inbox_sync("cmd-2", false, false, None, None, false);
        assert_eq!(
            no_binding,
            InboxSyncOutcome::skipped_no_caller_binding("cmd-2")
        );
        let no_assignment = classify_inbox_sync("cmd-3", true, false, None, None, false);
        assert_eq!(
            no_assignment,
            InboxSyncOutcome::skipped_no_unique_assignment("cmd-3")
        );
        let failed = classify_inbox_sync(
            "cmd-4",
            true,
            true,
            None,
            Some("PAIR_OUTCOME_RECEIPT_CONFLICT"),
            false,
        );
        assert_eq!(
            failed,
            InboxSyncOutcome::failed("cmd-4", "PAIR_OUTCOME_RECEIPT_CONFLICT")
        );
        let synced_open = classify_inbox_sync("cmd-5", true, true, None, None, true);
        assert_eq!(synced_open, InboxSyncOutcome::synced("cmd-5", true));
        assert!(synced_open.case_opened());
        let synced_known = classify_inbox_sync("cmd-6", true, true, None, None, false);
        assert_eq!(synced_known, InboxSyncOutcome::synced("cmd-6", false));
        assert!(!synced_known.case_opened());
    }

    fn preserved_facts() -> OfflineSyncFacts {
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
    fn offline_preserves_record_valid_under_old_policy_after_expiry_and_narrowing() {
        let mut facts = preserved_facts();
        facts.current_allows = false;
        facts.known_current_from = Some(600);
        assert_eq!(offline_disposition(&facts), OfflineDisposition::Preserve);
        let outcome = classify_offline_inbox_sync("cmd-1", &facts, true, true, None, None, false);
        assert_eq!(outcome, InboxSyncOutcome::synced("cmd-1", false));
        assert!(!outcome.is_isolated());
    }

    #[test]
    fn offline_isolates_current_denial_with_unknown_since() {
        let mut unknown = preserved_facts();
        unknown.current_allows = false;
        unknown.known_current_from = None;
        assert_eq!(
            offline_disposition(&unknown),
            OfflineDisposition::IsolateConflict
        );
        let outcome = classify_offline_inbox_sync("cmd-u", &unknown, true, true, None, None, true);
        assert_eq!(outcome, InboxSyncOutcome::skipped_policy_conflict("cmd-u"));
        assert_eq!(outcome.code(), "PAIR_INBOX_SYNC_SKIPPED_POLICY_CONFLICT");
        assert!(outcome.is_isolated());
        assert!(!outcome.is_synced());
        assert!(!outcome.case_opened());
        let mut allowed_unknown = preserved_facts();
        allowed_unknown.known_current_from = None;
        assert_eq!(
            offline_disposition(&allowed_unknown),
            OfflineDisposition::Preserve
        );
    }

    #[test]
    fn offline_isolates_known_policy_conflict_for_inbox() {
        let mut facts = preserved_facts();
        facts.current_allows = false;
        facts.known_current_from = Some(100);
        assert_eq!(
            offline_disposition(&facts),
            OfflineDisposition::IsolateConflict
        );
        let outcome = classify_offline_inbox_sync("cmd-2", &facts, true, true, None, None, false);
        assert_eq!(outcome, InboxSyncOutcome::skipped_policy_conflict("cmd-2"));
        assert_eq!(outcome.outcome_str(), "skipped");
        assert_eq!(outcome.code(), "PAIR_INBOX_SYNC_SKIPPED_POLICY_CONFLICT");
        assert!(!outcome.is_synced());
        assert!(outcome.is_isolated());
    }

    #[test]
    fn offline_isolates_records_never_valid_at_creation() {
        let mut expired = preserved_facts();
        expired.created_at = 500;
        assert_eq!(
            offline_disposition(&expired),
            OfflineDisposition::IsolateInvalid
        );
        let mut no_window = preserved_facts();
        no_window.authorized_until = None;
        assert_eq!(
            offline_disposition(&no_window),
            OfflineDisposition::IsolateInvalid
        );
        let mut early = preserved_facts();
        early.created_at = 49;
        assert_eq!(
            offline_disposition(&early),
            OfflineDisposition::IsolateInvalid
        );
        let outcome = classify_offline_inbox_sync("cmd-3", &expired, true, true, None, None, false);
        assert_eq!(
            outcome,
            InboxSyncOutcome::skipped_invalid_at_creation("cmd-3")
        );
        assert_eq!(
            outcome.code(),
            "PAIR_INBOX_SYNC_SKIPPED_INVALID_AT_CREATION"
        );
        assert!(outcome.is_isolated());
        let mut last_valid = preserved_facts();
        last_valid.created_at = 499;
        assert_eq!(
            offline_disposition(&last_valid),
            OfflineDisposition::Preserve
        );
    }

    #[test]
    fn offline_rejects_stale_revocations_and_isolates_effective_ones() {
        let base = RevocationFacts {
            revoked_at: 300,
            version: 2,
            known_version: 2,
            record_version: 2,
            record_effective_at: 50,
        };
        assert!(revocation_blocks(&base));
        let mut successor = base.clone();
        successor.record_version = 3;
        successor.record_effective_at = 400;
        assert!(!revocation_blocks(&successor));
        let mut at_instant = successor.clone();
        at_instant.record_effective_at = 300;
        assert!(revocation_blocks(&at_instant));
        let mut regressed = base.clone();
        regressed.known_version = 3;
        assert!(revocation_blocks(&regressed));
        let mut facts = preserved_facts();
        facts.revocation = Some(successor);
        assert_eq!(offline_disposition(&facts), OfflineDisposition::Preserve);
        let mut facts = preserved_facts();
        facts.revocation = Some(base);
        assert_eq!(
            offline_disposition(&facts),
            OfflineDisposition::IsolateConflict
        );
        let outcome = classify_offline_inbox_sync("cmd-4", &facts, true, true, None, None, false);
        assert_eq!(outcome.code(), "PAIR_INBOX_SYNC_SKIPPED_POLICY_CONFLICT");
        assert!(outcome.is_isolated());
    }

    #[test]
    fn offline_revoked_before_creation_blocks_via_version_clause() {
        let mut facts = preserved_facts();
        facts.revocation = Some(RevocationFacts {
            revoked_at: 80,
            version: 2,
            known_version: 2,
            record_version: 2,
            record_effective_at: 90,
        });
        let revocation = facts.revocation.as_ref().unwrap();
        assert!(revocation_blocks(revocation));
        assert_eq!(
            offline_disposition(&facts),
            OfflineDisposition::IsolateConflict
        );
        let outcome = classify_offline_inbox_sync("cmd-rev", &facts, true, true, None, None, true);
        assert_eq!(outcome, InboxSyncOutcome::skipped_policy_conflict("cmd-rev"));
        assert_eq!(outcome.code(), "PAIR_INBOX_SYNC_SKIPPED_POLICY_CONFLICT");
        assert!(outcome.is_isolated());
        assert!(!outcome.is_synced());
        assert!(!outcome.case_opened());
        let mut at_creation = facts.clone();
        let revocation = at_creation.revocation.as_mut().unwrap();
        revocation.revoked_at = 100;
        revocation.record_effective_at = 101;
        assert!(revocation_blocks(revocation));
        assert_eq!(
            offline_disposition(&at_creation),
            OfflineDisposition::IsolateConflict
        );
        let mut successor = facts;
        let revocation = successor.revocation.as_mut().unwrap();
        revocation.record_version = 3;
        assert!(!revocation_blocks(revocation));
        assert_eq!(offline_disposition(&successor), OfflineDisposition::Preserve);
    }

    #[test]
    fn offline_classifier_keeps_existing_skip_precedence_over_isolation() {
        let mut facts = preserved_facts();
        facts.current_allows = false;
        facts.known_current_from = Some(50);
        let facts_first = classify_offline_inbox_sync(
            "cmd-5",
            &facts,
            false,
            false,
            Some("PAIR_INBOX_UNAVAILABLE"),
            None,
            false,
        );
        assert_eq!(facts_first.code(), "PAIR_INBOX_UNAVAILABLE");
        let no_binding =
            classify_offline_inbox_sync("cmd-6", &facts, false, false, None, None, false);
        assert_eq!(
            no_binding,
            InboxSyncOutcome::skipped_no_caller_binding("cmd-6")
        );
        let no_assignment =
            classify_offline_inbox_sync("cmd-7", &facts, true, false, None, None, false);
        assert_eq!(
            no_assignment,
            InboxSyncOutcome::skipped_no_unique_assignment("cmd-7")
        );
        let isolated_over_error = classify_offline_inbox_sync(
            "cmd-8",
            &facts,
            true,
            true,
            None,
            Some("PAIR_OUTCOME_CASE_CONFLICT"),
            false,
        );
        assert!(isolated_over_error.is_isolated());
        let failed = classify_offline_inbox_sync(
            "cmd-9",
            &preserved_facts(),
            true,
            true,
            None,
            Some("PAIR_OUTCOME_CASE_CONFLICT"),
            false,
        );
        assert_eq!(
            failed,
            InboxSyncOutcome::failed("cmd-9", "PAIR_OUTCOME_CASE_CONFLICT")
        );
        assert!(!failed.is_isolated());
        assert_ne!(
            InboxSyncSkip::PolicyConflict.code(),
            InboxSyncSkip::InvalidAtCreation.code()
        );
    }

    #[test]
    fn offline_replay_stays_conflict_as_known_version_grows() {
        let mut facts = preserved_facts();
        facts.revocation = Some(RevocationFacts {
            revoked_at: 300,
            version: 2,
            known_version: 2,
            record_version: 2,
            record_effective_at: 50,
        });
        let first = classify_offline_inbox_sync("cmd-r", &facts, true, true, None, None, true);
        assert_eq!(first, InboxSyncOutcome::skipped_policy_conflict("cmd-r"));
        facts.revocation.as_mut().unwrap().known_version = 3;
        assert_eq!(
            offline_disposition(&facts),
            OfflineDisposition::IsolateConflict
        );
        for _ in 0..2 {
            let replay = classify_offline_inbox_sync("cmd-r", &facts, true, true, None, None, true);
            assert_eq!(replay, first);
            assert!(!replay.is_synced());
            assert!(!replay.case_opened());
            assert!(replay.is_isolated());
        }
        let mut successor = preserved_facts();
        successor.revocation = Some(RevocationFacts {
            revoked_at: 300,
            version: 2,
            known_version: 3,
            record_version: 3,
            record_effective_at: 400,
        });
        assert_eq!(
            offline_disposition(&successor),
            OfflineDisposition::Preserve
        );
    }

    fn stamp(branch: &str, pairing: &str, generation: i64, version: i64) -> ReceiptStamp {
        ReceiptStamp {
            branch: branch.to_owned(),
            pairing: pairing.to_owned(),
            generation,
            version,
        }
    }

    #[test]
    fn stale_receipt_blocks_previous_pairing_overwrite_on_same_branch() {
        let existing = stamp("main", "pair-b", 2, 2);
        let previous = stamp("main", "pair-a", 1, 9);
        assert!(receipt_is_stale(&previous, &existing));
        let outcome = InboxSyncOutcome::skipped_stale_receipt("cmd-stale");
        assert_eq!(outcome.outcome_str(), "skipped");
        assert_eq!(outcome.code(), "PAIR_INBOX_SYNC_SKIPPED_STALE_RECEIPT");
        assert_eq!(InboxSyncSkip::StaleReceipt.code(), outcome.code());
        assert!(!outcome.is_synced());
        assert!(!outcome.is_isolated());
        assert!(!outcome.case_opened());
        assert!(receipt_is_stale(&stamp("main", "pair-b", 1, 99), &existing));
        assert!(receipt_is_stale(&stamp("main", "pair-b", 2, 1), &existing));
        assert!(receipt_is_stale(&existing.clone(), &existing));
        assert!(!receipt_is_stale(&stamp("main", "pair-b", 2, 3), &existing));
        assert!(!receipt_is_stale(&stamp("main", "pair-c", 3, 1), &existing));
        assert!(!receipt_is_stale(
            &stamp("other", "pair-a", 1, 9),
            &existing
        ));
        assert!(receipt_is_stale(
            &stamp("main", "pair-a", 2, 2),
            &existing
        ));
    }

    #[test]
    fn offline_reconnect_stale_duplicate_cannot_overwrite_newer_resolution() {
        let existing = stamp("main", "pair-b", 2, 2);
        for incoming in [
            stamp("main", "pair-a", 1, 9),
            stamp("main", "pair-b", 2, 1),
            existing.clone(),
        ] {
            for _ in 0..2 {
                let outcome = classify_offline_inbox_sync_guarded(
                    "cmd-off",
                    &preserved_facts(),
                    true,
                    true,
                    None,
                    None,
                    true,
                    Some(&incoming),
                    Some(&existing),
                );
                assert_eq!(outcome, InboxSyncOutcome::skipped_stale_receipt("cmd-off"));
                assert_eq!(outcome.code(), "PAIR_INBOX_SYNC_SKIPPED_STALE_RECEIPT");
                assert!(!outcome.is_synced());
                assert!(!outcome.case_opened());
                assert!(!outcome.is_isolated());
            }
        }
        for incoming in [stamp("main", "pair-b", 2, 3), stamp("main", "pair-c", 3, 1)] {
            let outcome = classify_offline_inbox_sync_guarded(
                "cmd-off",
                &preserved_facts(),
                true,
                true,
                None,
                None,
                true,
                Some(&incoming),
                Some(&existing),
            );
            assert_eq!(outcome, InboxSyncOutcome::synced("cmd-off", true));
        }
        let unstamped = classify_offline_inbox_sync_guarded(
            "cmd-off",
            &preserved_facts(),
            true,
            true,
            None,
            None,
            true,
            None,
            Some(&existing),
        );
        assert_eq!(unstamped, InboxSyncOutcome::synced("cmd-off", true));
        let stale = stamp("main", "pair-a", 1, 9);
        let facts_first = classify_offline_inbox_sync_guarded(
            "cmd-off",
            &preserved_facts(),
            true,
            true,
            Some("PAIR_INBOX_UNAVAILABLE"),
            None,
            true,
            Some(&stale),
            Some(&existing),
        );
        assert_eq!(facts_first.code(), "PAIR_INBOX_UNAVAILABLE");
        let mut conflict = preserved_facts();
        conflict.current_allows = false;
        conflict.known_current_from = Some(50);
        let stale_over_conflict = classify_offline_inbox_sync_guarded(
            "cmd-off",
            &conflict,
            true,
            true,
            None,
            Some("PAIR_OUTCOME_CASE_CONFLICT"),
            true,
            Some(&stale),
            Some(&existing),
        );
        assert_eq!(
            stale_over_conflict,
            InboxSyncOutcome::skipped_stale_receipt("cmd-off")
        );
    }

    #[test]
    fn online_guarded_classification_skips_stale_and_syncs_newer() {
        let existing = stamp("main", "pair-b", 2, 2);
        let stale = stamp("main", "pair-b", 2, 2);
        let skipped = classify_inbox_sync_guarded(
            "cmd-on",
            true,
            true,
            None,
            Some("PAIR_OUTCOME_CASE_CONFLICT"),
            true,
            Some(&stale),
            Some(&existing),
        );
        assert_eq!(skipped, InboxSyncOutcome::skipped_stale_receipt("cmd-on"));
        assert!(!skipped.is_synced());
        assert!(!skipped.case_opened());
        let newer = stamp("main", "pair-b", 2, 3);
        let synced = classify_inbox_sync_guarded(
            "cmd-on",
            true,
            true,
            None,
            None,
            false,
            Some(&newer),
            Some(&existing),
        );
        assert_eq!(synced, InboxSyncOutcome::synced("cmd-on", false));
    }
}
