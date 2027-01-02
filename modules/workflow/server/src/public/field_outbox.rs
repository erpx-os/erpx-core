//! Exact Workflow evidence for finite owner-scoped projection; no business writes.
pub const CONTRACT_VERSION: &str = "workflow.field-outbox-evidence.v1";
pub const COMMAND_EVIDENCE: &str = include_str!("field_outbox_command_evidence.sql");

pub const FILES_COMMAND_EVIDENCE: &str = include_str!("field_files_outbox_command_evidence.sql");

#[cfg(test)]
mod tests {
    use super::{COMMAND_EVIDENCE, FILES_COMMAND_EVIDENCE};

    #[test]
    fn evidence_requires_exactly_one_outbox_and_audit_per_command() {
        for evidence in [COMMAND_EVIDENCE, FILES_COMMAND_EVIDENCE] {
            assert!(evidence.contains("(SELECT count(*) FROM outbox_events all_events WHERE all_events.command_id=e.command_id)=1"));
            assert!(evidence.contains("(SELECT count(*) FROM audit_events a WHERE a.command_id=r.command_id)=1"));
        }
    }

    #[test]
    fn evidence_rejects_scope_mismatch_and_stale_version() {
        for evidence in [COMMAND_EVIDENCE, FILES_COMMAND_EVIDENCE] {
            assert!(evidence.contains("e.aggregate_version BETWEEN 1 AND 9007199254740991"));
            assert!(evidence.contains("e.payload_json::jsonb->>'id'=e.aggregate_id"));
            assert!(evidence.contains("->>'companyId'=e.payload_json::jsonb->>'companyId'"));
        }
        assert!(COMMAND_EVIDENCE.contains("->>'id'=e.aggregate_id"));
        assert!(FILES_COMMAND_EVIDENCE.contains("->'setId')='string'"));
    }

    #[test]
    fn evidence_never_mutates_delivery_state() {
        for evidence in [COMMAND_EVIDENCE, FILES_COMMAND_EVIDENCE] {
            assert!(!evidence.contains("INSERT"));
            assert!(!evidence.contains("UPDATE"));
            assert!(!evidence.contains("DELETE"));
        }
    }
}
