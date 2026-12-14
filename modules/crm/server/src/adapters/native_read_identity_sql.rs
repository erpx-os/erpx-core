//! Owner-owned caller-unit read plans for the CRM identity workspace. Each
//! kind resolves to the exact retired TypeScript SELECT literal and its
//! positional bind count; the caller executes the statement on its own
//! already-open unit. No SQL is accepted from the wire and no TypeScript SQL
//! remains for these kinds.

use super::native_read_sql::NativeReadStatement;

/// Native successor of the identity accounts read.
pub const CRM_RD_IDENTITY_ACCOUNTS: &str = "crm_rd_identity_accounts";
const SQL_IDENTITY_ACCOUNTS: &str = r#"SELECT a.id,a.kind,a.name,a.finance_party_id,a.review_evidence,a.version,p.name finance_customer_name FROM crm_accounts a LEFT JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=a.finance_party_id AND p.company_id=a.company_id WHERE a.company_id=? AND true AND (?::text IS NULL OR a.created_by=? OR EXISTS(SELECT 1 FROM crm_leads l WHERE l.account_id=a.id AND l.company_id=a.company_id AND l.branch_id=? AND (?::text IS NULL OR l.department_id=?))) ORDER BY a.updated_at DESC LIMIT 200"#;
const READ_IDENTITY_ACCOUNTS: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_IDENTITY_ACCOUNTS,
    sql: SQL_IDENTITY_ACCOUNTS,
    bind_count: 6,
};
/// Native successor of the identity accounts filtered read.
pub const CRM_RD_IDENTITY_ACCOUNTS_FILTERED: &str = "crm_rd_identity_accounts_filtered";
const SQL_IDENTITY_ACCOUNTS_FILTERED: &str = r#"SELECT a.id,a.kind,a.name,a.finance_party_id,a.review_evidence,a.version,p.name finance_customer_name FROM crm_accounts a LEFT JOIN (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) p ON p.id=a.finance_party_id AND p.company_id=a.company_id WHERE a.company_id=? AND EXISTS(SELECT 1 FROM (SELECT account.id,account.company_id,NULL::text branch_id,NULL::text department_id,account.created_by,jsonb_build_array(account.id,account.company_id,account.kind,account.created_by) witness FROM crm_accounts account LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=account.company_id AND customer.kind='customer' WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) crm_native WHERE crm_native.id=a.id AND crm_native.company_id=a.company_id) AND (?::text IS NULL OR a.created_by=? OR EXISTS(SELECT 1 FROM crm_leads l WHERE l.account_id=a.id AND l.company_id=a.company_id AND l.branch_id=? AND (?::text IS NULL OR l.department_id=?))) ORDER BY a.updated_at DESC LIMIT 200"#;
const READ_IDENTITY_ACCOUNTS_FILTERED: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_IDENTITY_ACCOUNTS_FILTERED,
    sql: SQL_IDENTITY_ACCOUNTS_FILTERED,
    bind_count: 6,
};
/// Native successor of the identity contacts read.
pub const CRM_RD_IDENTITY_CONTACTS: &str = "crm_rd_identity_contacts";
const SQL_IDENTITY_CONTACTS: &str = r#"SELECT c.id,c.account_id,c.name,c.detail,c.version FROM crm_contacts c JOIN crm_accounts a ON a.id=c.account_id WHERE c.company_id=? AND true AND (?::text IS NULL OR a.created_by=? OR EXISTS(SELECT 1 FROM crm_leads l WHERE l.contact_id=c.id AND l.company_id=c.company_id AND l.branch_id=? AND (?::text IS NULL OR l.department_id=?))) ORDER BY c.updated_at DESC LIMIT 300"#;
const READ_IDENTITY_CONTACTS: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_IDENTITY_CONTACTS,
    sql: SQL_IDENTITY_CONTACTS,
    bind_count: 6,
};
/// Native successor of the identity contacts filtered read.
pub const CRM_RD_IDENTITY_CONTACTS_FILTERED: &str = "crm_rd_identity_contacts_filtered";
const SQL_IDENTITY_CONTACTS_FILTERED: &str = r#"SELECT c.id,c.account_id,c.name,c.detail,c.version FROM crm_contacts c JOIN crm_accounts a ON a.id=c.account_id WHERE c.company_id=? AND EXISTS(SELECT 1 FROM (SELECT contact.id,contact.company_id,NULL::text branch_id,NULL::text department_id,account.created_by,jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by) witness FROM crm_contacts contact JOIN (SELECT account.id,account.company_id,NULL::text branch_id,NULL::text department_id,account.created_by,jsonb_build_array(account.id,account.company_id,account.kind,account.created_by) witness FROM crm_accounts account LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=account.company_id AND customer.kind='customer' WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) account ON account.id=contact.account_id AND account.company_id=contact.company_id) crm_native WHERE crm_native.id=c.id AND crm_native.company_id=c.company_id) AND (?::text IS NULL OR a.created_by=? OR EXISTS(SELECT 1 FROM crm_leads l WHERE l.contact_id=c.id AND l.company_id=c.company_id AND l.branch_id=? AND (?::text IS NULL OR l.department_id=?))) ORDER BY c.updated_at DESC LIMIT 300"#;
const READ_IDENTITY_CONTACTS_FILTERED: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_IDENTITY_CONTACTS_FILTERED,
    sql: SQL_IDENTITY_CONTACTS_FILTERED,
    bind_count: 6,
};
/// Native successor of the identity guest links read.
pub const CRM_RD_IDENTITY_GUEST_LINKS: &str = "crm_rd_identity_guest_links";
const SQL_IDENTITY_GUEST_LINKS: &str = r#"SELECT g.id,g.contact_id,g.guest_id,g.property_id,g.sharing_state,g.sharing_evidence,g.version,p.name property_name
  FROM crm_guest_links g JOIN (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) p ON p.id=g.property_id AND p.company_id=g.company_id
  JOIN crm_contacts c ON c.id=g.contact_id AND c.company_id=g.company_id JOIN crm_accounts acc ON acc.id=c.account_id
  WHERE g.company_id=? AND true AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR acc.created_by=? OR EXISTS(SELECT 1 FROM crm_leads l WHERE l.contact_id=c.id AND l.branch_id=? AND (?::text IS NULL OR l.department_id=?))) ORDER BY g.created_at DESC LIMIT 200"#;
const READ_IDENTITY_GUEST_LINKS: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_IDENTITY_GUEST_LINKS,
    sql: SQL_IDENTITY_GUEST_LINKS,
    bind_count: 8,
};
/// Native successor of the identity guest links filtered read.
pub const CRM_RD_IDENTITY_GUEST_LINKS_FILTERED: &str = "crm_rd_identity_guest_links_filtered";
const SQL_IDENTITY_GUEST_LINKS_FILTERED: &str = r#"SELECT g.id,g.contact_id,g.guest_id,g.property_id,g.sharing_state,g.sharing_evidence,g.version,p.name property_name
  FROM crm_guest_links g JOIN (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) p ON p.id=g.property_id AND p.company_id=g.company_id
  JOIN crm_contacts c ON c.id=g.contact_id AND c.company_id=g.company_id JOIN crm_accounts acc ON acc.id=c.account_id
  WHERE g.company_id=? AND EXISTS(SELECT 1 FROM (SELECT link.id,link.company_id,guest.branch_id,NULL::text department_id,account.created_by,
 jsonb_build_object('link',jsonb_build_array(link.id,link.company_id,link.contact_id,link.guest_id,link.property_id),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'guest',to_jsonb(guest)) witness FROM crm_guest_links link
 JOIN crm_contacts contact ON contact.id=link.contact_id AND contact.company_id=link.company_id
 JOIN crm_accounts account ON account.id=contact.account_id AND account.company_id=link.company_id
 JOIN (SELECT guest.id,property.company_id,property.branch_id,property.id property_id FROM pms_records guest JOIN pms_properties property ON property.id=guest.property_id WHERE guest.kind='guest') guest ON guest.id=link.guest_id AND guest.property_id=link.property_id AND guest.company_id=link.company_id) crm_native WHERE crm_native.id=g.id AND crm_native.company_id=g.company_id) AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR acc.created_by=? OR EXISTS(SELECT 1 FROM crm_leads l WHERE l.contact_id=c.id AND l.branch_id=? AND (?::text IS NULL OR l.department_id=?))) ORDER BY g.created_at DESC LIMIT 200"#;
const READ_IDENTITY_GUEST_LINKS_FILTERED: NativeReadStatement = NativeReadStatement {
    kind: CRM_RD_IDENTITY_GUEST_LINKS_FILTERED,
    sql: SQL_IDENTITY_GUEST_LINKS_FILTERED,
    bind_count: 8,
};

/// The identity statement for one enforcement selection (family-25): the
/// planner selects the filtered variant when the commerce-package mode
/// is not `disabled`, the unfiltered variant when it is. Both arms are
/// the registered entries above, so per-mode SQL bytes and bind counts
/// (6, 6 and 8) never change; the planner strips the leading mode plan
/// value.
pub fn identity_statement(kind: &str, filtered: bool) -> Option<&'static NativeReadStatement> {
    match (kind, filtered) {
        (CRM_RD_IDENTITY_ACCOUNTS, false) => Some(&READ_IDENTITY_ACCOUNTS),
        (CRM_RD_IDENTITY_ACCOUNTS, true) => Some(&READ_IDENTITY_ACCOUNTS_FILTERED),
        (CRM_RD_IDENTITY_CONTACTS, false) => Some(&READ_IDENTITY_CONTACTS),
        (CRM_RD_IDENTITY_CONTACTS, true) => Some(&READ_IDENTITY_CONTACTS_FILTERED),
        (CRM_RD_IDENTITY_GUEST_LINKS, false) => Some(&READ_IDENTITY_GUEST_LINKS),
        (CRM_RD_IDENTITY_GUEST_LINKS, true) => Some(&READ_IDENTITY_GUEST_LINKS_FILTERED),
        _ => None,
    }
}

/// Allow-listed fixed CRM identity reads. Callers supply the leading
/// enforcement-mode plan value followed by the positional values; the
/// planner selects the filtered or unfiltered variant and strips the mode.
pub const READS: &[NativeReadStatement] = &[
    READ_IDENTITY_ACCOUNTS,
    READ_IDENTITY_ACCOUNTS_FILTERED,
    READ_IDENTITY_CONTACTS,
    READ_IDENTITY_CONTACTS_FILTERED,
    READ_IDENTITY_GUEST_LINKS,
    READ_IDENTITY_GUEST_LINKS_FILTERED,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_declare_matching_placeholder_counts_and_stay_ledger_free() {
        for read in READS {
            assert_eq!(
                read.sql.matches('?').count(),
                read.bind_count,
                "{}",
                read.kind
            );
            assert!(
                read.sql.to_ascii_uppercase().starts_with("SELECT"),
                "{}",
                read.kind
            );
            let upper = read.sql.to_ascii_uppercase();
            assert!(!upper.contains("INSERT"), "{}", read.kind);
            assert!(!upper.contains("UPDATE "), "{}", read.kind);
            assert!(!upper.contains("DELETE "), "{}", read.kind);
            assert!(!upper.contains("FOR UPDATE"), "{}", read.kind);
            assert!(!upper.contains("LOCK TABLE"), "{}", read.kind);
        }
    }

    #[test]
    fn identity_mode_selection_keeps_per_mode_bytes_and_binds_per_pair() {
        // Family-25 per-pair cases: each base kind with each mode returns
        // the exact registered statement at its unchanged bind count.
        let pairs = [
            (
                CRM_RD_IDENTITY_ACCOUNTS,
                SQL_IDENTITY_ACCOUNTS,
                SQL_IDENTITY_ACCOUNTS_FILTERED,
                6usize,
            ),
            (
                CRM_RD_IDENTITY_CONTACTS,
                SQL_IDENTITY_CONTACTS,
                SQL_IDENTITY_CONTACTS_FILTERED,
                6,
            ),
            (
                CRM_RD_IDENTITY_GUEST_LINKS,
                SQL_IDENTITY_GUEST_LINKS,
                SQL_IDENTITY_GUEST_LINKS_FILTERED,
                8,
            ),
        ];
        for (base, unfiltered_sql, filtered_sql, binds) in pairs {
            assert_eq!(
                identity_statement(base, false).expect(base).sql,
                unfiltered_sql,
                "{base}"
            );
            assert_eq!(
                identity_statement(base, true).expect(base).sql,
                filtered_sql,
                "{base}"
            );
            let disabled =
                crate::adapters::native_read_sql::enforcement_mode_statement(base, "disabled")
                    .expect("disabled mode");
            assert_eq!(disabled.kind, base, "{base}");
            assert_eq!(disabled.sql, unfiltered_sql, "{base} disabled bytes");
            assert_eq!(disabled.bind_count, binds, "{base} disabled binds");
            for mode in ["shadow", "enforced"] {
                let selected =
                    crate::adapters::native_read_sql::enforcement_mode_statement(base, mode)
                        .expect(mode);
                assert!(selected.kind.ends_with("_filtered"), "{base} {mode}");
                assert_eq!(selected.sql, filtered_sql, "{base} {mode} bytes");
                assert_eq!(selected.bind_count, binds, "{base} {mode} binds");
                assert_eq!(selected.sql.matches('?').count(), binds, "{base} {mode}");
            }
            assert!(
                crate::adapters::native_read_sql::enforcement_mode_statement(base, "bogus")
                    .is_none(),
                "{base}"
            );
        }
        assert!(identity_statement("crm_rd_not_registered", true).is_none());
        assert!(identity_statement("crm_rd_not_registered", false).is_none());
    }

    #[test]
    fn duplicate_or_write_kinds_are_not_admitted() {
        let mut kinds = std::collections::BTreeSet::new();
        for read in READS {
            assert!(kinds.insert(read.kind), "{}", read.kind);
            assert!(
                crate::adapters::native_read_sql::read_statement(read.kind).is_some(),
                "{}",
                read.kind
            );
        }
        assert!(
            crate::adapters::native_read_sql::read_statement("crm_rd_not_registered").is_none()
        );
    }
}
