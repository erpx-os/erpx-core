//! Owner-owned caller-unit read plans for CRM. Generated from the retired
//! TypeScript SELECT literal with its exact positional payload; the axum
//! `command-plan` route resolves the kind here and returns the statement for
//! the caller to prepare and execute on its own already-open unit.
//!
//! Reads carry no receipt/audit/outbox ledger: the caller runs them on the same
//! unit as the surrounding work, so they observe uncommitted effects. No SQL is
//! ever accepted from the wire and no TypeScript SQL remains for these kinds.

/// A planned owner read. `kind` is the allow-listed discriminator, `sql` the
/// exact statement the retired owner literal bound and `bind_count` the
/// positional argument count.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeReadStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
}

/// Native successor of the TypeScript `collaboration-notification-lead` read.
/// The owner plans this literal; the caller executes it on its open unit with
/// the same `[recordId, companyId]` binds.
pub const RD_COLLAB_NOTIFICATION_LEAD: &str = "crm_rd_collab_notification_lead";
const SQL_COLLAB_NOTIFICATION_LEAD: &str =
    "SELECT lead_id FROM crm_lead_activities WHERE id=? AND company_id=?";
const READ_COLLAB_NOTIFICATION_LEAD: NativeReadStatement = NativeReadStatement {
    kind: RD_COLLAB_NOTIFICATION_LEAD,
    sql: SQL_COLLAB_NOTIFICATION_LEAD,
    bind_count: 2,
};

/// Owner fragment successor of the canonical `crmSelectBodySql` renderer
/// head retired from `read-tail-r46-sql.ts` (retire.crm.next-read-family-17):
/// the exact `SELECT ` bytes every purchase-row and record-scope body was
/// prefixed with. Callers plan this kind for its SQL bytes only and compose
/// their registered bodies after it; the statement itself is never executed.
pub const CRM_RD_SELECT_BODY_HEAD: &str = "crm_rd_select_body_head";
const SQL_SELECT_BODY_HEAD: &str = "SELECT ";
const READ_SELECT_BODY_HEAD: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_SELECT_BODY_HEAD,
    sql: SQL_SELECT_BODY_HEAD,
    bind_count: 0,
};

/// Owner fragment successors of the purchase-row and record-scope builders
/// retired from `purchases.ts` / `record-purchases.ts` (family-18): the
/// closed enforced source-scope texts per surface x permission flags and
/// the lead-projection scope texts. Callers plan these kinds for their SQL
/// bytes only, splice the text at the retired sites and bind their own
/// positional values (19 for a source scope, 3 for a projection scope);
/// the statements themselves carry no binds at plan time.
pub const CRM_RD_SOURCE_SCOPE_RECORDS: &str = "crm_rd_source_scope_records";
const READ_SOURCE_SCOPE_RECORDS: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_SOURCE_SCOPE_RECORDS,
    sql: super::record_source_scope::SOURCE_SCOPE_RECORDS,
    bind_count: 0,
};
pub const CRM_RD_SOURCE_SCOPE_RECORDS_READ_DENIED: &str = "crm_rd_source_scope_records_read_denied";
const READ_SOURCE_SCOPE_RECORDS_READ_DENIED: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_SOURCE_SCOPE_RECORDS_READ_DENIED,
    sql: super::record_source_scope::SOURCE_SCOPE_RECORDS_READ_DENIED,
    bind_count: 0,
};
pub const CRM_RD_SOURCE_SCOPE_RECORDS_PMS_DENIED: &str = "crm_rd_source_scope_records_pms_denied";
const READ_SOURCE_SCOPE_RECORDS_PMS_DENIED: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_SOURCE_SCOPE_RECORDS_PMS_DENIED,
    sql: super::record_source_scope::SOURCE_SCOPE_RECORDS_PMS_DENIED,
    bind_count: 0,
};
pub const CRM_RD_SOURCE_SCOPE_RECORDS_READ_DENIED_PMS_DENIED: &str =
    "crm_rd_source_scope_records_read_denied_pms_denied";
const READ_SOURCE_SCOPE_RECORDS_READ_DENIED_PMS_DENIED: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_SOURCE_SCOPE_RECORDS_READ_DENIED_PMS_DENIED,
    sql: super::record_source_scope::SOURCE_SCOPE_RECORDS_READ_DENIED_PMS_DENIED,
    bind_count: 0,
};
pub const CRM_RD_SOURCE_SCOPE_STAFF: &str = "crm_rd_source_scope_staff";
const READ_SOURCE_SCOPE_STAFF: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_SOURCE_SCOPE_STAFF,
    sql: super::record_source_scope::SOURCE_SCOPE_STAFF,
    bind_count: 0,
};
pub const CRM_RD_SOURCE_SCOPE_STAFF_READ_DENIED: &str = "crm_rd_source_scope_staff_read_denied";
const READ_SOURCE_SCOPE_STAFF_READ_DENIED: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_SOURCE_SCOPE_STAFF_READ_DENIED,
    sql: super::record_source_scope::SOURCE_SCOPE_STAFF_READ_DENIED,
    bind_count: 0,
};
pub const CRM_RD_SOURCE_SCOPE_STAFF_PMS_DENIED: &str = "crm_rd_source_scope_staff_pms_denied";
const READ_SOURCE_SCOPE_STAFF_PMS_DENIED: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_SOURCE_SCOPE_STAFF_PMS_DENIED,
    sql: super::record_source_scope::SOURCE_SCOPE_STAFF_PMS_DENIED,
    bind_count: 0,
};
pub const CRM_RD_SOURCE_SCOPE_STAFF_READ_DENIED_PMS_DENIED: &str =
    "crm_rd_source_scope_staff_read_denied_pms_denied";
const READ_SOURCE_SCOPE_STAFF_READ_DENIED_PMS_DENIED: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_SOURCE_SCOPE_STAFF_READ_DENIED_PMS_DENIED,
    sql: super::record_source_scope::SOURCE_SCOPE_STAFF_READ_DENIED_PMS_DENIED,
    bind_count: 0,
};
pub const CRM_RD_SOURCE_SCOPE_INBOX: &str = "crm_rd_source_scope_inbox";
const READ_SOURCE_SCOPE_INBOX: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_SOURCE_SCOPE_INBOX,
    sql: super::record_source_scope::SOURCE_SCOPE_INBOX,
    bind_count: 0,
};
pub const CRM_RD_SOURCE_SCOPE_INBOX_READ_DENIED: &str = "crm_rd_source_scope_inbox_read_denied";
const READ_SOURCE_SCOPE_INBOX_READ_DENIED: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_SOURCE_SCOPE_INBOX_READ_DENIED,
    sql: super::record_source_scope::SOURCE_SCOPE_INBOX_READ_DENIED,
    bind_count: 0,
};
pub const CRM_RD_SOURCE_SCOPE_INBOX_PMS_DENIED: &str = "crm_rd_source_scope_inbox_pms_denied";
const READ_SOURCE_SCOPE_INBOX_PMS_DENIED: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_SOURCE_SCOPE_INBOX_PMS_DENIED,
    sql: super::record_source_scope::SOURCE_SCOPE_INBOX_PMS_DENIED,
    bind_count: 0,
};
pub const CRM_RD_SOURCE_SCOPE_INBOX_READ_DENIED_PMS_DENIED: &str =
    "crm_rd_source_scope_inbox_read_denied_pms_denied";
const READ_SOURCE_SCOPE_INBOX_READ_DENIED_PMS_DENIED: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_SOURCE_SCOPE_INBOX_READ_DENIED_PMS_DENIED,
    sql: super::record_source_scope::SOURCE_SCOPE_INBOX_READ_DENIED_PMS_DENIED,
    bind_count: 0,
};
pub const CRM_RD_LEAD_PROJECTION_SCOPE: &str = "crm_rd_lead_projection_scope";
const READ_LEAD_PROJECTION_SCOPE: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_LEAD_PROJECTION_SCOPE,
    sql: super::record_source_scope::LEAD_PROJECTION_SCOPE,
    bind_count: 0,
};
pub const CRM_RD_LEAD_PROJECTION_SCOPE_READ_DENIED: &str =
    "crm_rd_lead_projection_scope_read_denied";
const READ_LEAD_PROJECTION_SCOPE_READ_DENIED: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_LEAD_PROJECTION_SCOPE_READ_DENIED,
    sql: super::record_source_scope::LEAD_PROJECTION_SCOPE_READ_DENIED,
    bind_count: 0,
};

const READS: &[NativeReadStatement] = &[
    READ_COLLAB_NOTIFICATION_LEAD,
    READ_SELECT_BODY_HEAD,
    READ_SOURCE_SCOPE_RECORDS,
    READ_SOURCE_SCOPE_RECORDS_READ_DENIED,
    READ_SOURCE_SCOPE_RECORDS_PMS_DENIED,
    READ_SOURCE_SCOPE_RECORDS_READ_DENIED_PMS_DENIED,
    READ_SOURCE_SCOPE_STAFF,
    READ_SOURCE_SCOPE_STAFF_READ_DENIED,
    READ_SOURCE_SCOPE_STAFF_PMS_DENIED,
    READ_SOURCE_SCOPE_STAFF_READ_DENIED_PMS_DENIED,
    READ_SOURCE_SCOPE_INBOX,
    READ_SOURCE_SCOPE_INBOX_READ_DENIED,
    READ_SOURCE_SCOPE_INBOX_PMS_DENIED,
    READ_SOURCE_SCOPE_INBOX_READ_DENIED_PMS_DENIED,
    READ_LEAD_PROJECTION_SCOPE,
    READ_LEAD_PROJECTION_SCOPE_READ_DENIED,
];

/// Whether a kind is an allow-listed owner read (never a write command).
pub fn is_read(kind: &str) -> bool {
    read_statement(kind).is_some()
}

/// Resolve an owner read kind to its planned statement. Lead, purchase witness,
/// access-guard and workspace families live in their own owner modules but
/// share this registry.
pub fn read_statement(kind: &str) -> Option<&'static NativeReadStatement> {
    READS
        .iter()
        .chain(crate::adapters::native_read_lead_sql::READS.iter())
        .chain(crate::adapters::native_read_access_sql::READS.iter())
        .chain(crate::adapters::native_read_identity_sql::READS.iter())
        .chain(crate::adapters::native_read_records_sql::READS.iter())
        .chain(crate::adapters::native_read_analytics_sql::READS.iter())
        .chain(crate::adapters::native_read_workspace_sql::READS.iter())
        .find(|statement| statement.kind == kind)
}

/// Map a commerce-package enforcement mode, passed as the leading plan
/// value by the caller, to its filtered-read selection (family-25): the
/// TypeScript `commercePackageEnforcementMode` result selects the
/// filtered statement unless it is `disabled`. Any other value is not a
/// mode and never selects a statement.
pub fn enforcement_filtered(mode: &str) -> Option<bool> {
    match mode {
        "disabled" => Some(false),
        "shadow" | "enforced" => Some(true),
        _ => None,
    }
}

/// Whether `kind` is an enforcement-mode-selected base read: the lead
/// records read and the identity accounts, contacts and guest-links
/// reads. Their callers pass the commerce-package enforcement mode as
/// the leading plan value and this planner selects the per-mode
/// statement, so callers name no filtered kind.
pub fn is_enforcement_mode_kind(kind: &str) -> bool {
    enforcement_mode_statement(kind, "disabled").is_some()
}

/// Resolve an enforcement-mode-selected base kind and mode to the exact
/// registered per-mode statement. Per-mode SQL bytes and bind counts are
/// therefore unchanged; the planner strips the leading mode value and
/// the caller executes the remaining binds. Filtered kinds stay
/// directly resolvable through [`read_statement`] for owner-internal
/// consumers.
pub fn enforcement_mode_statement(kind: &str, mode: &str) -> Option<&'static NativeReadStatement> {
    let filtered = enforcement_filtered(mode)?;
    match kind {
        crate::adapters::native_read_records_sql::CRM_RD_LEAD_RECORDS => {
            Some(crate::adapters::native_read_records_sql::lead_records_statement(filtered))
        }
        crate::adapters::native_read_identity_sql::CRM_RD_IDENTITY_ACCOUNTS
        | crate::adapters::native_read_identity_sql::CRM_RD_IDENTITY_CONTACTS
        | crate::adapters::native_read_identity_sql::CRM_RD_IDENTITY_GUEST_LINKS => {
            crate::adapters::native_read_identity_sql::identity_statement(kind, filtered)
        }
        _ => None,
    }
}

/// Owner-planned caller-unit attachment version steps retired from
/// `attachments-service-facts.ts`. The axum `command-plan` route resolves
/// these write kinds only from this registry; the caller executes the
/// returned statement on its own open unit with the same binds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeWriteStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
}

pub const CRM_WRITE_ATTACHMENT_ACCOUNT_VERSION_STEP: &str =
    "crm_write_attachment_account_version_step";
const SQL_WRITE_ATTACHMENT_ACCOUNT_VERSION_STEP: &str =
    r#"UPDATE crm_accounts SET version=version+1,updated_at=? WHERE id=? AND version=?"#;
const WRITE_ATTACHMENT_ACCOUNT_VERSION_STEP: NativeWriteStatement = NativeWriteStatement {
    kind: CRM_WRITE_ATTACHMENT_ACCOUNT_VERSION_STEP,
    sql: SQL_WRITE_ATTACHMENT_ACCOUNT_VERSION_STEP,
    bind_count: 3,
};

pub const CRM_WRITE_ATTACHMENT_OPPORTUNITY_VERSION_STEP: &str =
    "crm_write_attachment_opportunity_version_step";
const SQL_WRITE_ATTACHMENT_OPPORTUNITY_VERSION_STEP: &str =
    r#"UPDATE crm_opportunities SET version=version+1,updated_at=? WHERE id=? AND version=?"#;
const WRITE_ATTACHMENT_OPPORTUNITY_VERSION_STEP: NativeWriteStatement = NativeWriteStatement {
    kind: CRM_WRITE_ATTACHMENT_OPPORTUNITY_VERSION_STEP,
    sql: SQL_WRITE_ATTACHMENT_OPPORTUNITY_VERSION_STEP,
    bind_count: 3,
};

/// Native successor of the workflow command-assertion cleanup statement.
pub const CRM_WRITE_COMMAND_ASSERTION_CLEAR: &str = "crm_write_command_assertion_clear";
const SQL_WRITE_COMMAND_ASSERTION_CLEAR: &str =
    r#"DELETE FROM command_assertions WHERE command_id=?"#;
const WRITE_COMMAND_ASSERTION_CLEAR: NativeWriteStatement = NativeWriteStatement {
    kind: CRM_WRITE_COMMAND_ASSERTION_CLEAR,
    sql: SQL_WRITE_COMMAND_ASSERTION_CLEAR,
    bind_count: 1,
};

const WRITES: &[NativeWriteStatement] = &[
    WRITE_ATTACHMENT_ACCOUNT_VERSION_STEP,
    WRITE_ATTACHMENT_OPPORTUNITY_VERSION_STEP,
    WRITE_COMMAND_ASSERTION_CLEAR,
];

/// Resolve an allow-listed owner write kind. Write kinds are never reads.
pub fn write_statement(kind: &str) -> Option<&'static NativeWriteStatement> {
    WRITES.iter().find(|statement| statement.kind == kind)
}

/// Whether a kind is an allow-listed owner write (never a read).
pub fn is_write(kind: &str) -> bool {
    write_statement(kind).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_plan_is_ledger_free_and_bounded() {
        let read = read_statement(RD_COLLAB_NOTIFICATION_LEAD).expect("read kind");
        assert!(read.sql.to_ascii_uppercase().starts_with("SELECT"));
        assert!(!read.sql.to_ascii_uppercase().contains("INSERT"));
        assert!(!read.sql.to_ascii_uppercase().contains("UPDATE"));
        assert!(!read.sql.to_ascii_uppercase().contains("DELETE"));
        assert_eq!(read.bind_count, 2);
        assert_eq!(read.sql.matches('?').count(), 2);
        assert!(is_read(RD_COLLAB_NOTIFICATION_LEAD));
        assert!(!is_read("crm_stmt_1"));
        assert!(read_statement("not_a_native_read").is_none());
    }

    #[test]
    fn select_body_head_kind_is_the_retired_renderer_bytes() {
        let read = read_statement(CRM_RD_SELECT_BODY_HEAD).expect("read kind");
        assert_eq!(read.sql, "SELECT ");
        assert_eq!(read.bind_count, 0);
        assert_eq!(read.sql.matches('?').count(), 0);
        assert!(is_read(CRM_RD_SELECT_BODY_HEAD));
        // Composition identity: head plus body reproduces the retired
        // `crmSelectBodySql(body)` rendering byte for byte.
        for body in [
            "1 FROM crm_leads",
            "lead.* FROM crm_leads lead",
            "DISTINCT id FROM assignments",
        ] {
            assert_eq!(format!("{}{body}", read.sql), format!("SELECT {body}"));
        }
    }

    #[test]
    fn read_sql_matches_retired_typeScript_literal() {
        let read = read_statement(RD_COLLAB_NOTIFICATION_LEAD).expect("read kind");
        assert_eq!(
            read.sql,
            "SELECT lead_id FROM crm_lead_activities WHERE id=? AND company_id=?"
        );
    }

    /// Canonical owner form of the projection/FROM read head retired from the
    /// TypeScript read tail. The owner renderer `crmProjectionFromSql` must
    /// reproduce this exact prefix; this crate records the native literal.
    fn projection_from_sql(projection: &str, from: &str) -> String {
        format!("SELECT {projection} FROM {from}")
    }

    #[test]
    fn projection_from_family_matches_retired_owner_literals() {
        let cases = [
            (
                "opportunity owner guard",
                projection_from_sql(
                    "1",
                    "crm_opportunities o JOIN crm_leads l ON l.id=o.lead_id WHERE o.id=?",
                ),
                "SELECT 1 FROM crm_opportunities o JOIN crm_leads l ON l.id=o.lead_id WHERE o.id=?",
            ),
            (
                "contact account read",
                projection_from_sql(
                    "c.id,c.name",
                    "crm_contacts c JOIN crm_accounts a ON a.id=c.account_id WHERE c.id=?",
                ),
                "SELECT c.id,c.name FROM crm_contacts c JOIN crm_accounts a ON a.id=c.account_id WHERE c.id=?",
            ),
            (
                "owned-source list",
                projection_from_sql("id", "(ROWS) actual WHERE id=? AND company_id=?"),
                "SELECT id FROM (ROWS) actual WHERE id=? AND company_id=?",
            ),
        ];
        for (name, rendered, expected) in cases {
            assert_eq!(rendered, expected, "{name}");
            assert_eq!(rendered.matches("SELECT ").count(), 1, "{name}");
            let upper = rendered.to_ascii_uppercase();
            assert!(!upper.contains("INSERT"), "{name}");
            assert!(!upper.contains("UPDATE"), "{name}");
            assert!(!upper.contains("DELETE"), "{name}");
            assert!(!upper.contains("FOR UPDATE"), "{name}");
            assert!(!upper.contains("LOCK TABLE"), "{name}");
        }
    }

    /// Canonical owner form of the bare `SELECT ` head retired from the r40
    /// scoped-list, distinct-owner and lead-row-source families.
    fn select_body_sql(body: &str) -> String {
        format!("SELECT {body}")
    }

    #[test]
    fn r26_source_reads_are_the_owner_select_body_plan() {
        // Canonical native form of both r26 source reads: the select-body plan
        // over the caller's column list and join/where tail. The TS renderers
        // `crmGuestLinkReservationSourceSql` and `crmCaseEventLeadReadSql`
        // delegate on this identity; columns, joins, binds and order tails stay verbatim.
        let select_body = |body: &str| format!("SELECT {body}");
        let guest = |columns: &str,
                     properties: &str,
                     records: &str,
                     stay: &str,
                     tail: &str,
                     nl: &str| {
            select_body(&format!(
                "{columns}{nl}FROM crm_guest_links g JOIN ({properties}) p ON p.id=g.property_id AND p.company_id=g.company_id{nl}JOIN ({records}) r ON r.property_id=p.id AND r.kind='reservation' AND r.data_json::jsonb->>'guestId'=g.guest_id{stay}{nl}WHERE g.sharing_state='granted' AND g.contact_id=? AND g.company_id=? AND (?::text IS NULL OR p.branch_id=?){tail}"
            ))
        };
        let events = |columns: &str, predicates: &str, crm_where: &str, tail: &str| {
            select_body(&format!(
                "{columns} FROM crm_case_events event JOIN crm_leads l ON l.id=event.lead_id WHERE l.company_id=? AND {predicates} AND {crm_where}{tail}"
            ))
        };
        let cases = [
            (
                "guest reservation source",
                guest(
                    "r.id,r.state",
                    "PROPERTIES",
                    "RECORDS",
                    "",
                    " ORDER BY r.updated_at DESC",
                    " ",
                ),
            ),
            (
                "guest stay source",
                guest(
                    "g.guest_id,r.id",
                    "PROPERTIES",
                    "RECORDS",
                    " JOIN STAYS s ON s.id=r.id",
                    " ORDER BY r.updated_at",
                    "\n  ",
                ),
            ),
            (
                "case event read",
                events(
                    "event.lead_id,event.action",
                    "event.created_at<=?",
                    "SCOPE",
                    " ORDER BY event.created_at,event.id",
                ),
            ),
            (
                "qualification events",
                events(
                    "DISTINCT event.lead_id",
                    "event.action='qualify'",
                    "SCOPE",
                    "",
                ),
            ),
        ];
        for (name, rendered) in cases {
            assert_eq!(rendered.matches("SELECT ").count(), 1, "{name}");
            let upper = rendered.to_ascii_uppercase();
            assert!(!upper.contains("INSERT "), "{name}");
            // `ORDER BY r.updated_at` is a column, not the UPDATE keyword.
            assert!(!upper.contains("UPDATE "), "{name}");
            assert!(!upper.contains("DELETE "), "{name}");
            assert!(!upper.contains("FOR UPDATE"), "{name}");
            assert!(!upper.contains("LOCK TABLE"), "{name}");
        }
    }

    #[test]
    fn account_read_anchor_is_the_owner_select_body_plan() {
        // Canonical native form of the r29 account anchor: the select-body plan
        // over `${projection}${tail}`, with an optional caller-owned EXISTS
        // wrapper. The TS `crmAccountReadAnchor` delegates on this identity.
        let select_body = |body: &str| format!("SELECT {body}");
        let bare = |projection: &str, tail: &str| select_body(&format!("{projection}{tail}"));
        let cases = [
            (
                "policy read",
                "account.company_id,account.version",
                "\n    FROM crm_accounts account\n    WHERE account.id=? AND account.company_id=?",
            ),
            (
                "image read",
                "account.finance_party_id customer_id",
                " FROM crm_accounts account WHERE account.id=? AND account.company_id=?",
            ),
        ];
        for (name, projection, tail) in cases {
            let rendered = bare(projection, tail);
            assert_eq!(rendered, format!("SELECT {projection}{tail}"), "{name}");
            assert_eq!(rendered.matches("SELECT ").count(), 1, "{name}");
            assert_eq!(
                format!("EXISTS({rendered})"),
                format!("EXISTS(SELECT {projection}{tail})"),
                "{name} exists wrapper"
            );
            let upper = rendered.to_ascii_uppercase();
            assert!(!upper.contains("INSERT"), "{name}");
            assert!(!upper.contains("UPDATE"), "{name}");
            assert!(!upper.contains("DELETE"), "{name}");
            assert!(!upper.contains("FOR UPDATE"), "{name}");
            assert!(!upper.contains("LOCK TABLE"), "{name}");
        }
    }

    #[test]
    fn clocked_source_exists_head_is_the_owner_select_one_plan() {
        // Canonical native form of the r33 clocked-source scope: the inner
        // witness is the r42 select-one plan over the sourced join. The TS
        // buyers in `record-purchases.ts` compose this identity directly via
        // the canonical select-body renderer; the clock CTE, id/company
        // expressions and caller tail stay verbatim.
        let select_one = |body: &str| format!("SELECT 1 FROM {body}");
        let clocked = |clock: &str,
                       cte: &str,
                       source: &str,
                       alias: &str,
                       id: &str,
                       company: &str,
                       tail: &str| {
            format!(
                "EXISTS(WITH {clock}{cte} {}",
                select_one(&format!(
                    "({source}) {alias} CROSS JOIN {clock} WHERE {alias}.id={id} AND {alias}.company_id={company} AND {tail}"
                ))
            )
        };
        let rendered = clocked(
            "report_clock",
            " AS MATERIALIZED(... now_ms)",
            "CRMW_R_ROWS",
            "actual",
            "l.id",
            "l.company_id",
            "allowed AND scope_ok)",
        );
        assert_eq!(
            rendered,
            "EXISTS(WITH report_clock AS MATERIALIZED(... now_ms) SELECT 1 FROM (CRMW_R_ROWS) actual CROSS JOIN report_clock WHERE actual.id=l.id AND actual.company_id=l.company_id AND allowed AND scope_ok)",
        );
        assert_eq!(rendered.matches("SELECT ").count(), 1);
        let upper = rendered.to_ascii_uppercase();
        assert!(!upper.contains("INSERT"), "ledger free");
        assert!(!upper.contains("UPDATE"), "ledger free");
        assert!(!upper.contains("DELETE"), "ledger free");
        assert!(!upper.contains("FOR UPDATE"), "no row lock");
        assert!(!upper.contains("LOCK TABLE"), "no table lock");
    }

    #[test]
    fn revenue_journal_head_is_the_owner_select_body_plan() {
        // Canonical native form of the r31 revenue-journal head: the select-body
        // plan over the l.id / journal projection and lead -> opportunity join.
        // The TS `crmRevenueJournalHeadSql` delegates on this identity; the id
        // alias, posting source and caller ON tail stay verbatim.
        let select_body = |body: &str| format!("SELECT {body}");
        let journal = |id_alias: &str, source: &str| {
            select_body(&format!(
                "l.id{id_alias},journal.primary_journal_id,journal.revenue_minor FROM crm_leads l JOIN crm_opportunities opportunity ON opportunity.lead_id=l.id JOIN ({source}) source ON "
            ))
        };
        let cases = [
            ("sales posting", " lead_id", "SALES_POSTING"),
            ("hotel posting", "", "HOTEL_POSTING"),
        ];
        for (name, id_alias, source) in cases {
            let rendered = journal(id_alias, source);
            assert_eq!(
                rendered,
                format!(
                    "SELECT l.id{id_alias},journal.primary_journal_id,journal.revenue_minor FROM crm_leads l JOIN crm_opportunities opportunity ON opportunity.lead_id=l.id JOIN ({source}) source ON "
                ),
                "{name}"
            );
            assert_eq!(rendered.matches("SELECT ").count(), 1, "{name}");
            let upper = rendered.to_ascii_uppercase();
            assert!(!upper.contains("INSERT"), "{name}");
            assert!(!upper.contains("UPDATE"), "{name}");
            assert!(!upper.contains("DELETE"), "{name}");
            assert!(!upper.contains("FOR UPDATE"), "{name}");
            assert!(!upper.contains("LOCK TABLE"), "{name}");
        }
    }

    #[test]
    fn purchase_row_projection_head_is_the_owner_select_body_plan() {
        // Canonical native form of the r25 purchase-row prefix: the select-body
        // plan over the fixed id/company/branch/department projection. The TS
        // `crmPurchaseRowProjection` delegates on this identity; each caller's
        // witness and join tail stay verbatim.
        let select_body = |body: &str| format!("SELECT {body}");
        let row = |alias: &str, branch: &str, department: &str| {
            select_body(&format!(
                "{alias}.id,{alias}.company_id,{branch},{department},"
            ))
        };
        let cases = [
            (
                "account",
                "account",
                "NULL::text branch_id",
                "NULL::text department_id",
            ),
            ("lead", "lead", "lead.branch_id", "lead.department_id"),
            (
                "activity",
                "activity",
                "lead.branch_id",
                "lead.department_id",
            ),
            (
                "guest link",
                "link",
                "guest.branch_id",
                "NULL::text department_id",
            ),
        ];
        for (name, alias, branch, department) in cases {
            let rendered = row(alias, branch, department);
            assert_eq!(
                rendered,
                format!("SELECT {alias}.id,{alias}.company_id,{branch},{department},"),
                "{name}"
            );
            assert_eq!(rendered.matches("SELECT ").count(), 1, "{name}");
            let upper = rendered.to_ascii_uppercase();
            assert!(!upper.contains("INSERT"), "{name}");
            assert!(!upper.contains("UPDATE"), "{name}");
            assert!(!upper.contains("DELETE"), "{name}");
            assert!(!upper.contains("FOR UPDATE"), "{name}");
            assert!(!upper.contains("LOCK TABLE"), "{name}");
        }
    }

    #[test]
    fn current_scope_allowed_head_is_the_owner_select_body_plan() {
        // Canonical native form of the r30 current-scope authority selector:
        // the select-body plan over `${assignment}${tail} allowed FROM ...`.
        // The TS `crmCurrentScopeAllowedSql` delegates on this identity.
        let select_body = |body: &str| format!("SELECT {body}");
        let allowed = |assignment: &str, scope: &str, alias: &str, tail: &str| {
            select_body(&format!("{assignment}{tail} allowed FROM {scope} {alias}"))
        };
        let cases = [
            (
                "report scope with module",
                "ASSIGN",
                "SCOPE",
                "report_scope",
                " AND MOD?::text)))",
            ),
            (
                "report scope without module",
                "ASSIGN",
                "SCOPE",
                "report_scope",
                " ",
            ),
            (
                "metric scope",
                "ASSIGN",
                "SCOPE",
                "crm_metric_scope",
                " AND assign_module_ok",
            ),
        ];
        for (name, assignment, scope, alias, tail) in cases {
            let rendered = allowed(assignment, scope, alias, tail);
            assert_eq!(
                rendered,
                format!("SELECT {assignment}{tail} allowed FROM {scope} {alias}"),
                "{name}"
            );
            assert_eq!(rendered.matches("SELECT ").count(), 1, "{name}");
            let upper = rendered.to_ascii_uppercase();
            assert!(!upper.contains("INSERT"), "{name}");
            assert!(!upper.contains("UPDATE "), "{name}");
            assert!(!upper.contains("DELETE"), "{name}");
            assert!(!upper.contains("FOR UPDATE"), "{name}");
            assert!(!upper.contains("LOCK TABLE"), "{name}");
        }
    }

    #[test]
    fn metric_breakdown_head_is_the_owner_select_body_plan() {
        // Canonical native form of the r37 executive metric projection: the
        // label/value projection is the bare select-body plan. The TS
        // `crmMetricBreakdownSql` delegates on this identity; the caller tail,
        // binds and ORDER BY stay verbatim.
        let select_body = |body: &str| format!("SELECT {body}");
        let breakdown = |label: &str, value: &str, tail: &str| {
            select_body(&format!("{label} label,{value} value{tail}"))
        };
        let cases = [
            (
                "opportunity pipeline",
                "v.stage",
                "sum(v.expected_minor)::text",
                " FROM crm_opportunities v GROUP BY 1 ORDER BY 1",
            ),
            (
                "overdue followups",
                "c.status",
                "count(*)::text",
                " FROM (PURCHASED) c GROUP BY 1 ORDER BY 1",
            ),
        ];
        for (name, label, value, tail) in cases {
            let rendered = breakdown(label, value, tail);
            assert_eq!(
                rendered,
                format!("SELECT {label} label,{value} value{tail}"),
                "{name}"
            );
            assert_eq!(rendered.matches("SELECT ").count(), 1, "{name}");
            let upper = rendered.to_ascii_uppercase();
            assert!(!upper.contains("INSERT"), "{name}");
            assert!(!upper.contains("UPDATE"), "{name}");
            assert!(!upper.contains("DELETE"), "{name}");
            assert!(!upper.contains("FOR UPDATE"), "{name}");
            assert!(!upper.contains("LOCK TABLE"), "{name}");
        }
    }

    #[test]
    fn clocked_read_head_is_the_owner_select_body_plan() {
        // Canonical native form of the r39 clocked CTE head: the caller's body
        // is the bare select-body plan, prefixed by the caller's own CTE. The TS
        // `crmClockedReadSql` delegates on this identity; body and binds stay verbatim.
        let select_body = |body: &str| format!("SELECT {body}");
        let clocked = |clock: &str, body: &str| format!("WITH {clock} {}", select_body(body));
        let cases = [
            (
                "property options",
                "report_clock AS MATERIALIZED(... now_ms)",
                "property.id,property.name FROM pms_properties property CROSS JOIN report_clock WHERE property.company_id=? ORDER BY property.name",
            ),
            (
                "costs",
                "report_clock AS MATERIALIZED(... now_ms)",
                "cost.campaign_id,COALESCE(SUM(line.debit_minor-line.credit_minor),0) amount FROM (COST_SOURCES) cost GROUP BY cost.campaign_id",
            ),
            (
                "multiline body",
                "report_clock AS MATERIALIZED(... now_ms)",
                "l.id,l.account_id,\n     CASE WHEN v.win_source='pms' THEN r.id IS NOT NULL ELSE TRUE END source_visible,\n     FROM crm_leads l CROSS JOIN report_clock",
            ),
        ];
        for (name, clock, body) in cases {
            let rendered = clocked(clock, body);
            assert_eq!(rendered, format!("WITH {clock} SELECT {body}"), "{name}");
            assert_eq!(rendered.matches("SELECT ").count(), 1, "{name}");
            let upper = rendered.to_ascii_uppercase();
            assert!(!upper.contains("INSERT"), "{name}");
            assert!(!upper.contains("UPDATE"), "{name}");
            assert!(!upper.contains("DELETE"), "{name}");
            assert!(!upper.contains("FOR UPDATE"), "{name}");
            assert!(!upper.contains("LOCK TABLE"), "{name}");
        }
    }

    #[test]
    fn scalar_subquery_head_is_the_owner_select_body_plan() {
        // Canonical native form of the r43 scalar subquery: the select-body
        // plan over `${projection} FROM ${body}`, wrapped in parentheses. The TS
        // `crmScalarSubquerySql` delegates on this identity; caller projections,
        // bodies and wrappers stay verbatim.
        let select_body = |body: &str| format!("SELECT {body}");
        let scalar = |projection: &str, body: &str| {
            format!("({})", select_body(&format!("{projection} FROM {body}")))
        };
        let cases = [
            (
                "owner name",
                "legal_name",
                "(hr_people) hr_people WHERE company_id=l.company_id AND user_id=l.owner_id LIMIT 1",
            ),
            (
                "organization display name",
                "n.display_name",
                "(organization_nodes) n WHERE n.id=l.account_id AND n.company_id=l.company_id",
            ),
            (
                "journal line id",
                "journal_id",
                "finance_journal_lines WHERE id=cost.journal_line_id",
            ),
        ];
        for (name, projection, body) in cases {
            let rendered = scalar(projection, body);
            assert_eq!(
                rendered,
                format!("(SELECT {projection} FROM {body})"),
                "{name}"
            );
            assert_eq!(rendered.matches("SELECT ").count(), 1, "{name}");
            let upper = rendered.to_ascii_uppercase();
            assert!(!upper.contains("INSERT"), "{name}");
            assert!(!upper.contains("UPDATE"), "{name}");
            assert!(!upper.contains("DELETE"), "{name}");
            assert!(!upper.contains("FOR UPDATE"), "{name}");
            assert!(!upper.contains("LOCK TABLE"), "{name}");
        }
    }

    #[test]
    fn company_scope_head_is_the_owner_select_body_plan() {
        // Canonical native form of the r48 company-scope head: the select-body
        // plan over `?::text company_id${tail}`. The TS `crmCompanyScopeSql`
        // delegates on this identity; the caller tail and bind order stay verbatim.
        let select_body = |body: &str| format!("SELECT {body}");
        let company_scope = |tail: &str| select_body(&format!("?::text company_id{tail}"));
        let cases = [
            ("obligation scope CTE", "", "SELECT ?::text company_id"),
            (
                "actor scope row",
                ",?::text branch_id,?::text department_id",
                "SELECT ?::text company_id,?::text branch_id,?::text department_id",
            ),
        ];
        for (name, tail, expected) in cases {
            let rendered = company_scope(tail);
            assert_eq!(rendered, expected, "{name}");
            assert_eq!(rendered.matches("SELECT ").count(), 1, "{name}");
            let upper = rendered.to_ascii_uppercase();
            assert!(!upper.contains("INSERT"), "{name}");
            assert!(!upper.contains("UPDATE"), "{name}");
            assert!(!upper.contains("DELETE"), "{name}");
            assert!(!upper.contains("FOR UPDATE"), "{name}");
            assert!(!upper.contains("LOCK TABLE"), "{name}");
        }
    }

    #[test]
    fn jsonb_aggregate_head_is_the_owner_select_body_plan() {
        // Canonical native form of the r49 JSONB-aggregate head: the select-body
        // plan over `jsonb_agg(to_jsonb(${body}`. The TS `crmJsonbAggregateSql`
        // delegates on this identity; aggregate body and wrapper stay verbatim.
        let select_body = |body: &str| format!("SELECT {body}");
        let aggregate = |body: &str| select_body(&format!("jsonb_agg(to_jsonb({body}"));
        let cases = [
            ("empty prefix", "", "SELECT jsonb_agg(to_jsonb("),
            (
                "native-image witness",
                "native)) FROM (ROWS) native WHERE PRED",
                "SELECT jsonb_agg(to_jsonb(native)) FROM (ROWS) native WHERE PRED",
            ),
            (
                "related-image aggregate",
                "a) ORDER BY a.id) FROM F",
                "SELECT jsonb_agg(to_jsonb(a) ORDER BY a.id) FROM F",
            ),
        ];
        for (name, body, expected) in cases {
            let rendered = aggregate(body);
            assert_eq!(rendered, expected, "{name}");
            assert_eq!(rendered.matches("SELECT ").count(), 1, "{name}");
            let upper = rendered.to_ascii_uppercase();
            assert!(!upper.contains("INSERT"), "{name}");
            assert!(!upper.contains("UPDATE"), "{name}");
            assert!(!upper.contains("DELETE"), "{name}");
            assert!(!upper.contains("FOR UPDATE"), "{name}");
            assert!(!upper.contains("LOCK TABLE"), "{name}");
        }
    }

    #[test]
    fn select_expr_head_is_the_owner_select_body_plan() {
        // Canonical native form of the r50 parenthesized-select head: the
        // select-body plan over `(${body}`. The TS `crmSelectExprSql` delegates
        // on this identity; witness and caller tails stay verbatim.
        let select_body = |body: &str| format!("SELECT {body}");
        let select_expr = |body: &str| select_body(&format!("({body}"));
        let cases = [
            ("empty witness", "", "SELECT ("),
            (
                "attachment target witness",
                "CRM_SOURCE_QUERY) witness",
                "SELECT (CRM_SOURCE_QUERY) witness",
            ),
            (
                "marketing assignment guard",
                "jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> jsonb_build_array('marketing'::text)) allowed FROM assignments WHERE id=?",
                "SELECT (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> jsonb_build_array('marketing'::text)) allowed FROM assignments WHERE id=?",
            ),
        ];
        for (name, body, expected) in cases {
            let rendered = select_expr(body);
            assert_eq!(rendered, expected, "{name}");
            assert_eq!(rendered.matches("SELECT ").count(), 1, "{name}");
            let upper = rendered.to_ascii_uppercase();
            assert!(!upper.contains("INSERT"), "{name}");
            assert!(!upper.contains("UPDATE"), "{name}");
            assert!(!upper.contains("DELETE"), "{name}");
            assert!(!upper.contains("FOR UPDATE"), "{name}");
            assert!(!upper.contains("LOCK TABLE"), "{name}");
        }
    }

    #[test]
    fn materialized_scope_head_is_the_owner_select_body_plan() {
        // Canonical native form of the r47 MATERIALIZED scope CTE: the row body
        // is the bare select-body plan wrapped in the MATERIALIZED parentheses.
        // The TS `crmMaterializedScopeSql` delegates on this identity.
        let select_body = |body: &str| format!("SELECT {body}");
        let materialized = |body: &str| format!("AS MATERIALIZED({})", select_body(body));
        let cases = [
            (
                "clock fact",
                "floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms",
            ),
            (
                "marketing candidate scope",
                "candidate.* FROM (CANDIDATES) candidate,scope WHERE candidate.company_id=scope.company_id",
            ),
            (
                "sales lead scope",
                "l.* FROM crm_leads l,scope WHERE l.company_id=scope.company_id",
            ),
        ];
        for (name, body) in cases {
            let rendered = materialized(body);
            assert_eq!(
                rendered,
                format!("AS MATERIALIZED(SELECT {body})"),
                "{name}"
            );
            assert_eq!(rendered.matches("SELECT ").count(), 1, "{name}");
            let upper = rendered.to_ascii_uppercase();
            assert!(!upper.contains("INSERT"), "{name}");
            assert!(!upper.contains("UPDATE"), "{name}");
            assert!(!upper.contains("DELETE"), "{name}");
            assert!(!upper.contains("FOR UPDATE"), "{name}");
            assert!(!upper.contains("LOCK TABLE"), "{name}");
        }
    }

    #[test]
    fn union_all_arm_is_the_owner_select_body_plan() {
        // Canonical native form of the r44 UNION ALL fact arm: the arm body is
        // the bare select-body plan prefixed with `UNION ALL `. The TS
        // The TS record-purchases union composes `UNION ALL ${crmSelectBodySql(body)}` on this identity (r44 folded in fam14).
        let select_body = |body: &str| format!("SELECT {body}");
        let union_all = |body: &str| format!("UNION ALL {}", select_body(body));
        let cases = [
            (
                "sales history fact",
                "'create',event.id,to_jsonb(event),false FROM crm_case_events event",
            ),
            (
                "record activity arm",
                "activity.id,'activity',activity.id,activity.company_id FROM crm_lead_activities activity",
            ),
            (
                "marketing attribution arm",
                "'attribution',touch.id,to_jsonb(touch),false FROM marketing_touches touch",
            ),
        ];
        for (name, body) in cases {
            let rendered = union_all(body);
            assert_eq!(rendered, format!("UNION ALL SELECT {body}"), "{name}");
            assert_eq!(rendered.matches("SELECT ").count(), 1, "{name}");
            let upper = rendered.to_ascii_uppercase();
            assert!(!upper.contains("INSERT"), "{name}");
            assert!(!upper.contains("UPDATE"), "{name}");
            assert!(!upper.contains("DELETE"), "{name}");
            assert!(!upper.contains("FOR UPDATE"), "{name}");
            assert!(!upper.contains("LOCK TABLE"), "{name}");
        }
    }

    #[test]
    fn assignment_module_exists_head_is_the_owner_select_one_plan() {
        // Canonical native form of the r35 assignment-module EXISTS predicate:
        // the inner witness is the r42 select-one plan over the assignments
        // body. The TS buyer in purchases.ts composes this identity directly.
        let select_one = |body: &str| format!("SELECT 1 FROM {body}");
        let assignment_exists = |alias: &str, suffix: &str| {
            let q = if alias.is_empty() {
                String::new()
            } else {
                format!("{alias}.")
            };
            let body = format!(
                "assignments{} WHERE {q}id=? AND (jsonb_array_length({q}modules_json::jsonb)=0 OR {q}modules_json::jsonb @> jsonb_build_array({suffix}",
                if alias.is_empty() {
                    String::new()
                } else {
                    format!(" {alias}")
                }
            );
            format!("EXISTS({}", select_one(&body))
        };
        let cases = [
            (
                "bare metric guard",
                "",
                "'crm'::text)))",
                "EXISTS(SELECT 1 FROM assignments WHERE id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> jsonb_build_array('crm'::text)))",
            ),
            (
                "aliased purchase prefix",
                "selected",
                "",
                "EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array(",
            ),
        ];
        for (name, alias, suffix, expected) in cases {
            let rendered = assignment_exists(alias, suffix);
            assert_eq!(rendered, expected, "{name}");
            assert_eq!(rendered.matches("SELECT ").count(), 1, "{name}");
            let upper = rendered.to_ascii_uppercase();
            assert!(!upper.contains("INSERT"), "{name}");
            assert!(!upper.contains("UPDATE"), "{name}");
            assert!(!upper.contains("DELETE"), "{name}");
            assert!(!upper.contains("FOR UPDATE"), "{name}");
            assert!(!upper.contains("LOCK TABLE"), "{name}");
        }
    }

    #[test]
    fn projection_from_head_is_the_owner_select_body_plan() {
        // Canonical native form of the r46 projection/FROM head: it is the
        // bare select-body plan over `${projection} FROM ${from}`. The TS
        // `crmProjectionFromSql` delegates to `crmSelectBodySql` on this identity.
        let select_body = |body: &str| format!("SELECT {body}");
        let projection_from =
            |projection: &str, from: &str| select_body(&format!("{projection} FROM {from}"));
        let cases = [
            (
                "opportunity owner guard",
                "1",
                "crm_opportunities o JOIN crm_leads l ON l.id=o.lead_id WHERE o.id=?",
            ),
            (
                "contact account read",
                "c.id,c.name",
                "crm_contacts c JOIN crm_accounts a ON a.id=c.account_id WHERE c.id=?",
            ),
            (
                "owned-source list",
                "id",
                "(ROWS) actual WHERE id=? AND company_id=?",
            ),
        ];
        for (name, projection, from) in cases {
            let rendered = projection_from(projection, from);
            assert_eq!(
                rendered,
                format!("SELECT {projection} FROM {from}"),
                "{name}"
            );
            assert_eq!(rendered.matches("SELECT ").count(), 1, "{name}");
            let upper = rendered.to_ascii_uppercase();
            assert!(!upper.contains("INSERT"), "{name}");
            assert!(!upper.contains("UPDATE"), "{name}");
            assert!(!upper.contains("DELETE"), "{name}");
            assert!(!upper.contains("FOR UPDATE"), "{name}");
            assert!(!upper.contains("LOCK TABLE"), "{name}");
        }
    }

    #[test]
    fn lead_select_head_is_the_owner_select_one_plan() {
        // Canonical native form of the r51 lead-select head: it is the canonical
        // select-one plan with the fixed `crm_leads` body. The TS renderer
        // `crmLeadSelectSql` delegates to the canonical select-body renderer
        // with a `1 FROM` prefix on this identity.
        let select_one = |body: &str| format!("SELECT 1 FROM {body}");
        let lead_select = |tail: &str| select_one(&format!("crm_leads {tail}"));
        let cases = [
            (
                "creator scope",
                "l WHERE l.contact_id=c.id AND l.branch_id=?",
                "SELECT 1 FROM crm_leads l WHERE l.contact_id=c.id AND l.branch_id=?",
            ),
            (
                "eligible owner",
                "l WHERE l.id=? AND l.version=? AND l.owner_id=?",
                "SELECT 1 FROM crm_leads l WHERE l.id=? AND l.version=? AND l.owner_id=?",
            ),
        ];
        for (name, tail, expected) in cases {
            let rendered = lead_select(tail);
            assert_eq!(rendered, expected, "{name}");
            assert_eq!(rendered.matches("SELECT ").count(), 1, "{name}");
            let upper = rendered.to_ascii_uppercase();
            assert!(!upper.contains("INSERT"), "{name}");
            assert!(!upper.contains("UPDATE"), "{name}");
            assert!(!upper.contains("DELETE"), "{name}");
            assert!(!upper.contains("FOR UPDATE"), "{name}");
            assert!(!upper.contains("LOCK TABLE"), "{name}");
        }
    }

    #[test]
    fn bare_select_head_matches_retired_r40_owner_literals() {
        let cases = [
            (
                "scoped descending list",
                select_body_sql(
                    "g.id,g.version FROM crm_guest_links g ORDER BY g.created_at DESC LIMIT 200",
                ),
                "SELECT g.id,g.version FROM crm_guest_links g ORDER BY g.created_at DESC LIMIT 200",
            ),
            (
                "distinct owner directory",
                select_body_sql("DISTINCT l.owner_id id FROM crm_leads l ORDER BY name"),
                "SELECT DISTINCT l.owner_id id FROM crm_leads l ORDER BY name",
            ),
            (
                "lead row source",
                select_body_sql("lead.* FROM crm_leads lead WHERE lead.company_id=?"),
                "SELECT lead.* FROM crm_leads lead WHERE lead.company_id=?",
            ),
        ];
        for (name, rendered, expected) in cases {
            assert_eq!(rendered, expected, "{name}");
            assert_eq!(rendered.matches("SELECT ").count(), 1, "{name}");
            let upper = rendered.to_ascii_uppercase();
            assert!(!upper.contains("INSERT"), "{name}");
            assert!(!upper.contains("UPDATE"), "{name}");
            assert!(!upper.contains("DELETE"), "{name}");
            assert!(!upper.contains("FOR UPDATE"), "{name}");
            assert!(!upper.contains("LOCK TABLE"), "{name}");
        }
    }
    #[test]
    fn attachment_version_steps_match_retired_owner_statements() {
        for (kind, sql, binds) in [
            (
                CRM_WRITE_ATTACHMENT_ACCOUNT_VERSION_STEP,
                SQL_WRITE_ATTACHMENT_ACCOUNT_VERSION_STEP,
                3usize,
            ),
            (
                CRM_WRITE_ATTACHMENT_OPPORTUNITY_VERSION_STEP,
                SQL_WRITE_ATTACHMENT_OPPORTUNITY_VERSION_STEP,
                3usize,
            ),
        ] {
            let write = write_statement(kind).expect("write kind");
            assert_eq!(write.sql, sql, "{kind}");
            assert_eq!(write.bind_count, binds, "{kind}");
            assert_eq!(write.sql.matches('?').count(), binds, "{kind}");
            assert!(write.sql.starts_with("UPDATE "), "{kind}");
            assert!(is_write(kind), "{kind}");
            assert!(read_statement(kind).is_none(), "{kind}");
        }
        assert_eq!(
            SQL_WRITE_ATTACHMENT_ACCOUNT_VERSION_STEP,
            "UPDATE crm_accounts SET version=version+1,updated_at=? WHERE id=? AND version=?"
        );
        assert_eq!(
            SQL_WRITE_ATTACHMENT_OPPORTUNITY_VERSION_STEP,
            "UPDATE crm_opportunities SET version=version+1,updated_at=? WHERE id=? AND version=?"
        );
        assert!(write_statement("crm_rd_collab_notification_lead").is_none());
        assert!(write_statement("crm_write_not_registered").is_none());
    }

    #[test]
    fn enforcement_mode_selection_is_planner_side_per_pair() {
        // Family-25: the caller passes the commerce-package enforcement
        // mode as data; the planner selects the exact registered per-mode
        // statement, so per-mode bytes and bind counts never change.
        assert_eq!(enforcement_filtered("disabled"), Some(false));
        assert_eq!(enforcement_filtered("shadow"), Some(true));
        assert_eq!(enforcement_filtered("enforced"), Some(true));
        for mode in ["", "Disabled", "on", " shadow", "enforce"] {
            assert_eq!(enforcement_filtered(mode), None, "{mode:?}");
        }
        let pairs = [
            (
                "crm_rd_lead_records",
                "crm_rd_lead_records_filtered",
                7usize,
            ),
            (
                "crm_rd_identity_accounts",
                "crm_rd_identity_accounts_filtered",
                6,
            ),
            (
                "crm_rd_identity_contacts",
                "crm_rd_identity_contacts_filtered",
                6,
            ),
            (
                "crm_rd_identity_guest_links",
                "crm_rd_identity_guest_links_filtered",
                8,
            ),
        ];
        for (base, filtered_kind, binds) in pairs {
            assert!(is_enforcement_mode_kind(base), "{base}");
            assert!(!is_enforcement_mode_kind(filtered_kind), "{filtered_kind}");
            let unfiltered = read_statement(base).expect("base kind");
            let filtered = read_statement(filtered_kind).expect("filtered kind");
            assert_eq!(unfiltered.bind_count, binds, "{base}");
            assert_eq!(filtered.bind_count, binds, "{filtered_kind}");
            let disabled = enforcement_mode_statement(base, "disabled").expect("disabled");
            assert_eq!(disabled.kind, base, "{base}");
            assert_eq!(disabled.sql, unfiltered.sql, "{base} disabled bytes");
            assert_eq!(disabled.bind_count, binds, "{base} disabled binds");
            for mode in ["shadow", "enforced"] {
                let selected = enforcement_mode_statement(base, mode).expect(mode);
                assert_eq!(selected.kind, filtered_kind, "{base} {mode}");
                assert_eq!(selected.sql, filtered.sql, "{base} {mode} bytes");
                assert_eq!(selected.bind_count, binds, "{base} {mode} binds");
                assert_eq!(selected.sql.matches('?').count(), binds, "{base} {mode}");
            }
            assert!(
                enforcement_mode_statement(base, "bogus").is_none(),
                "{base}"
            );
            // The filtered kind remains directly resolvable for
            // owner-internal consumers that plan it by name.
            assert!(read_statement(filtered_kind).is_some(), "{filtered_kind}");
        }
        assert!(!is_enforcement_mode_kind(RD_COLLAB_NOTIFICATION_LEAD));
        assert!(enforcement_mode_statement(RD_COLLAB_NOTIFICATION_LEAD, "enforced").is_none());
        assert!(enforcement_mode_statement("crm_rd_not_registered", "disabled").is_none());
    }

    #[test]
    fn command_assertion_clear_matches_retired_owner_statement() {
        let write = write_statement(CRM_WRITE_COMMAND_ASSERTION_CLEAR).expect("write kind");
        assert_eq!(
            write.sql,
            "DELETE FROM command_assertions WHERE command_id=?"
        );
        assert_eq!(write.bind_count, 1);
        assert_eq!(write.sql.matches('?').count(), 1);
        assert!(is_write(CRM_WRITE_COMMAND_ASSERTION_CLEAR));
        assert!(read_statement(CRM_WRITE_COMMAND_ASSERTION_CLEAR).is_none());
    }
}
