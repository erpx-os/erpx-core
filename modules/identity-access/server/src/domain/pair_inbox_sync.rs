#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InboxSyncSkip {
    NoCallerBinding,
    NoUniqueAssignment,
    FactsUnavailable { code: String },
}

impl InboxSyncSkip {
    pub fn code(&self) -> String {
        match self {
            Self::NoCallerBinding => "PAIR_INBOX_SYNC_SKIPPED_NO_CALLER_BINDING".to_owned(),
            Self::NoUniqueAssignment => "PAIR_INBOX_SYNC_SKIPPED_NO_UNIQUE_ASSIGNMENT".to_owned(),
            Self::FactsUnavailable { code } => code.clone(),
        }
    }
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

pub fn classify_inbox_sync(
    command_id: &str,
    binding_present: bool,
    assignment_present: bool,
    facts_error: Option<&str>,
    sync_error: Option<&str>,
    case_opened: bool,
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
}
