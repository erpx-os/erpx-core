//! Owner-owned caller-unit write plans for Talent sensitive attachments and
//! the hire-consumption receipt.
//!
//! Separate from the read registry in `native_talent_read_sql.rs`: these are
//! the two retired `sensitiveAttachmentRecordVersionStep` UPDATE literals and
//! the retired `stageConsumeHireHandoffEffect6` INSERT literal, planned by
//! the mounted `talent/command-plan` route's write branch and executed by the
//! caller on its own already-open serializable unit at batch time (the Files
//! command batch ignores row counts, preserving the retired semantics
//! exactly; the People Payroll hire-consume batch executes the planned
//! receipt insert beside its person/engagement/compensation effects). No SQL
//! is ever accepted from the wire; an unknown kind or a bind-count mismatch
//! fails closed. All statements are holding-scoped (the route target is the
//! holding; the attachment binds carry no company predicate and the receipt
//! binds carry the company as a value, byte-identical to the retired
//! literals).

/// A planned owner write. `kind` is the allow-listed discriminator, `sql` the
/// exact statement the retired owner literal bound, `bind_count` the number
/// of positional arguments the caller must send (the attachment steps bind
/// `[now, target_id, expected_version]`; the receipt binds its 13 columns in
/// literal order) and `scope` the route holding scope.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeTalentWriteStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
    pub scope: &'static str,
}

/// Native successor of the TypeScript `sensitiveAttachmentRecordVersionStep`
/// candidate version step.
pub const WR_ATTACHMENT_VERSION_CANDIDATE: &str = "talent_write_attachment_version_candidate";
const SQL_WR_ATTACHMENT_VERSION_CANDIDATE: &str =
    "UPDATE talent_candidates SET version=version+1,updated_at=? WHERE id=? AND version=?";
const WRITE_ATTACHMENT_VERSION_CANDIDATE: NativeTalentWriteStatement = NativeTalentWriteStatement {
    kind: WR_ATTACHMENT_VERSION_CANDIDATE,
    sql: SQL_WR_ATTACHMENT_VERSION_CANDIDATE,
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the TypeScript `sensitiveAttachmentRecordVersionStep`
/// offer version step.
pub const WR_ATTACHMENT_VERSION_OFFER: &str = "talent_write_attachment_version_offer";
const SQL_WR_ATTACHMENT_VERSION_OFFER: &str =
    "UPDATE talent_offers SET version=version+1,updated_at=? WHERE id=? AND version=?";
const WRITE_ATTACHMENT_VERSION_OFFER: NativeTalentWriteStatement = NativeTalentWriteStatement {
    kind: WR_ATTACHMENT_VERSION_OFFER,
    sql: SQL_WR_ATTACHMENT_VERSION_OFFER,
    bind_count: 3,
    scope: "holding",
};

/// Native successor of the TypeScript `stageConsumeHireHandoffEffect6`
/// hire-consumption receipt insert. The binds are the retired literal's
/// `[id, handoff_id, company_id, person_id, engagement_id, compensation_id,
/// source_offer_version, source_candidate_version, source_digest, purpose,
/// actor_id, command_id, created_at]` in order, executed by the People
/// Payroll hire-consume caller on its own unit.
pub const WR_HIRE_CONSUMPTION_RECEIPT: &str = "talent_write_hire_consumption_receipt";
const SQL_WR_HIRE_CONSUMPTION_RECEIPT: &str = "INSERT INTO talent_hire_consumption_receipts(id,handoff_id,company_id,person_id,engagement_id,compensation_id,source_offer_version,source_candidate_version,source_digest,purpose,actor_id,command_id,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)";
const WRITE_HIRE_CONSUMPTION_RECEIPT: NativeTalentWriteStatement = NativeTalentWriteStatement {
    kind: WR_HIRE_CONSUMPTION_RECEIPT,
    sql: SQL_WR_HIRE_CONSUMPTION_RECEIPT,
    bind_count: 13,
    scope: "holding",
};

const WRITE_STATEMENTS: &[NativeTalentWriteStatement] = &[
    WRITE_ATTACHMENT_VERSION_CANDIDATE,
    WRITE_ATTACHMENT_VERSION_OFFER,
    WRITE_HIRE_CONSUMPTION_RECEIPT,
];

/// Resolve an allow-listed owner write kind. Any unregistered kind —
/// including every read/guard kind — fails closed.
pub fn write_statement(kind: &str) -> Option<&'static NativeTalentWriteStatement> {
    WRITE_STATEMENTS
        .iter()
        .find(|statement| statement.kind == kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attachment_version_writes_are_allowlisted_and_byte_exact() {
        let expected = [
            (
                WR_ATTACHMENT_VERSION_CANDIDATE,
                "UPDATE talent_candidates SET version=version+1,updated_at=? WHERE id=? AND version=?",
                3usize,
            ),
            (
                WR_ATTACHMENT_VERSION_OFFER,
                "UPDATE talent_offers SET version=version+1,updated_at=? WHERE id=? AND version=?",
                3usize,
            ),
            (
                WR_HIRE_CONSUMPTION_RECEIPT,
                "INSERT INTO talent_hire_consumption_receipts(id,handoff_id,company_id,person_id,engagement_id,compensation_id,source_offer_version,source_candidate_version,source_digest,purpose,actor_id,command_id,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
                13usize,
            ),
        ];
        assert_eq!(WRITE_STATEMENTS.len(), 3);
        for (kind, sql, binds) in expected {
            let statement = write_statement(kind).expect("registered owner write kind");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.sql, sql);
            assert_eq!(statement.bind_count, binds);
            assert_eq!(statement.scope, "holding");
            assert_eq!(sql.matches('?').count(), binds, "{kind}");
            assert!(
                sql.starts_with("UPDATE talent_") || sql.starts_with("INSERT INTO talent_"),
                "write must stay on its owner table: {sql}"
            );
            if kind == WR_HIRE_CONSUMPTION_RECEIPT {
                assert!(sql.contains("source_offer_version,source_candidate_version,source_digest,purpose,actor_id,command_id,created_at"));
            } else {
                assert!(
                    sql.contains("SET version=version+1,updated_at=? WHERE id=? AND version=?")
                );
                assert!(
                    !sql.contains("company_id"),
                    "attachment writes keep no company predicate"
                );
            }
            for forbidden in [
                "DELETE",
                "RETURNING",
                ";",
                "FOR UPDATE",
                "FOR SHARE",
                "LOCK TABLE",
            ] {
                assert!(
                    !sql.contains(forbidden),
                    "write must keep the retired shape: {forbidden}"
                );
            }
            assert_eq!(
                WRITE_STATEMENTS
                    .iter()
                    .filter(|entry| entry.kind == kind)
                    .count(),
                1,
                "write kind must resolve once: {kind}"
            );
            // The write kinds never resolve through the read registry, and the
            // read/guard kinds never resolve here: the registries stay disjoint.
            assert!(crate::native_talent_read_sql::adapters_native_talent_read_sql::read_statement(kind).is_none());
        }
        for forged in [
            "talent_write_attachment_version_missing",
            "talent_write_hire_consumption_receipt_missing",
            "talent_rd_sensitive_offer",
            "talent_gd_sensitive_offer_version",
            "UPDATE talent_offers SET version=version+1,updated_at=? WHERE id=? AND version=?",
            "",
        ] {
            assert!(
                write_statement(forged).is_none(),
                "forged write kind must fail closed: {forged}"
            );
        }
    }
}
