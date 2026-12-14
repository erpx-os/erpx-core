//! Owner-owned caller-unit command-assertion conditions for CRM. A guard is a
//! fixed boolean SELECT condition, never a business write. The axum
//! `command-plan` route returns the condition for the caller to hand to the
//! unchanged Workflow assertion path on its already-open unit. No SQL is
//! accepted from the wire.

/// A fixed assertion condition and its exact positional bind count.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeGuardStatement {
    pub kind: &'static str,
    pub condition: &'static str,
    pub bind_count: usize,
}

/// Native successor of the account attachment version guard.
pub const CRM_GUARD_ATTACHMENT_ACCOUNT_VERSION: &str = "crm_guard_attachment_account_version";

/// Native successor of the opportunity attachment version guard.
pub const CRM_GUARD_ATTACHMENT_OPPORTUNITY_VERSION: &str = "crm_guard_attachment_opportunity_version";

/// Native successor of the CRM file authority guard.
pub const CRM_GUARD_ATTACHMENT_FILE_AUTHORITY: &str = "crm_guard_attachment_file_authority";

/// Native successor of the account CRM file source witness guard.
pub const CRM_GUARD_ATTACHMENT_FILE_ACCOUNT_SOURCE: &str = "crm_guard_attachment_file_account_source";

/// Native successor of the opportunity CRM file source witness guard.
pub const CRM_GUARD_ATTACHMENT_FILE_OPPORTUNITY_SOURCE: &str = "crm_guard_attachment_file_opportunity_source";

/// Native successor of the identity workflow context guard.
pub const CRM_GUARD_WORKFLOW_CONTEXT: &str = "crm_guard_workflow_context";

/// Native successor of the identity workflow assignment-version guard.
pub const CRM_GUARD_WORKFLOW_ASSIGNMENT_VERSION: &str = "crm_guard_workflow_assignment_version";

/// Native successor of the identity IAM current-authority guard.
pub const CRM_GUARD_IAM_CURRENT_AUTHORITY: &str = "crm_guard_iam_current_authority";

/// Native successor of the identity HR appointment guard.
pub const CRM_GUARD_HR_APPOINTMENT: &str = "crm_guard_hr_appointment";

const GUARDS: &[NativeGuardStatement] = &[
    NativeGuardStatement {
        kind: CRM_GUARD_ATTACHMENT_ACCOUNT_VERSION,
        condition: r#"EXISTS(SELECT 1 FROM crm_accounts account
    WHERE account.id=? AND account.company_id=? AND account.version=? AND (?::text IS NULL OR account.created_by=? OR EXISTS(SELECT 1 FROM crm_leads lead WHERE lead.account_id=account.id AND lead.company_id=account.company_id AND lead.branch_id=? AND (?::text IS NULL OR lead.department_id=?))))"#,
        bind_count: 8,
    },
    NativeGuardStatement {
        kind: CRM_GUARD_ATTACHMENT_OPPORTUNITY_VERSION,
        condition: r#"EXISTS(SELECT 1 FROM crm_opportunities o JOIN crm_leads l ON l.id=o.lead_id
      WHERE o.id=? AND l.company_id=? AND o.version=? AND l.owner_id=?
        AND (?::text IS NULL OR l.branch_id=?) AND (?::text IS NULL OR l.department_id=?)
        AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=l.company_id AND a.user_id=l.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role,a.company_id,'commerce.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=l.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=l.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))))"#,
        bind_count: 8,
    },
    NativeGuardStatement {
        kind: CRM_GUARD_ATTACHMENT_FILE_AUTHORITY,
        condition: r#"(SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=crm_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.sales')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_file_scope.department_id)) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) crm_file_scope)"#,
        bind_count: 6,
    },
    NativeGuardStatement {
        kind: CRM_GUARD_ATTACHMENT_FILE_ACCOUNT_SOURCE,
        condition: r#"(SELECT jsonb_build_object('account',to_jsonb(account)-'version'-'updated_at','native',native.witness)::text
 FROM crm_accounts account JOIN (SELECT account.id,account.company_id,NULL::text branch_id,NULL::text department_id,account.created_by,jsonb_build_array(account.id,account.company_id,account.kind,account.created_by) witness FROM crm_accounts account LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=account.company_id AND customer.kind='customer' WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) native ON native.id=account.id AND native.company_id=account.company_id
 WHERE account.id=? AND account.company_id=? AND (?::text IS NULL OR account.created_by=? OR EXISTS(SELECT 1 FROM crm_leads lead WHERE lead.account_id=account.id AND lead.company_id=account.company_id AND lead.branch_id=? AND (?::text IS NULL OR lead.department_id=?))))::jsonb=?::jsonb"#,
        bind_count: 8,
    },
    NativeGuardStatement {
        kind: CRM_GUARD_ATTACHMENT_FILE_OPPORTUNITY_SOURCE,
        condition: r#"(SELECT jsonb_build_object('opportunity',to_jsonb(opportunity)-'version'-'updated_at','lead',to_jsonb(lead)-'version'-'updated_at','native',native.witness)::text
 FROM crm_opportunities opportunity JOIN crm_leads lead ON lead.id=opportunity.lead_id JOIN (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,jsonb_build_object('lead',lead.witness,'opportunity',jsonb_build_array(opportunity.id,opportunity.lead_id,opportunity.customer_id,opportunity.currency,opportunity.quote_id,opportunity.sales_id,opportunity.reservation_id),'quote',to_jsonb(quote),'sale',to_jsonb(sale),'reservation',to_jsonb(reservation)) witness
 FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,
 jsonb_build_object('lead',jsonb_build_array(lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by),'account',jsonb_build_array(account.id,account.company_id,account.kind,account.created_by),'contact',jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by),'customer',jsonb_build_array(customer.id,customer.company_id,customer.kind)) witness
 FROM crm_leads lead JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id
 JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id
 LEFT JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=account.finance_party_id AND customer.company_id=lead.company_id AND customer.kind='customer'
 WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL) lead JOIN crm_leads native ON native.id=lead.id JOIN crm_accounts account ON account.id=native.account_id
 JOIN crm_opportunities opportunity ON opportunity.lead_id=lead.id JOIN (SELECT id,company_id,kind,status FROM finance_parties) customer ON customer.id=opportunity.customer_id AND customer.company_id=lead.company_id AND customer.kind='customer' AND account.finance_party_id=customer.id AND account.reviewed_by IS NOT NULL
 LEFT JOIN (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) quote ON quote.id=opportunity.quote_id AND quote.company_id=lead.company_id AND quote.branch_id=lead.branch_id AND quote.department_id IS NOT DISTINCT FROM lead.department_id AND quote.party_id=customer.id AND quote.currency=opportunity.currency AND quote.kind='quote'
 LEFT JOIN (SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders) sale ON sale.id=opportunity.sales_id AND sale.company_id=lead.company_id AND sale.branch_id=lead.branch_id AND sale.department_id IS NOT DISTINCT FROM lead.department_id AND sale.party_id=customer.id AND sale.currency=opportunity.currency AND sale.kind='sales' AND sale.source_id=quote.id
 LEFT JOIN (SELECT reservation.id,property.company_id,property.branch_id,property.id property_id,reservation.data_json::jsonb->>'guestId' guest_id FROM pms_records reservation JOIN pms_properties property ON property.id=reservation.property_id WHERE reservation.kind='reservation') reservation ON reservation.id=opportunity.reservation_id AND reservation.company_id=lead.company_id AND reservation.branch_id=lead.branch_id AND EXISTS(SELECT 1 FROM crm_guest_links guest_link WHERE guest_link.contact_id=native.contact_id AND guest_link.company_id=lead.company_id AND guest_link.guest_id=reservation.guest_id AND guest_link.property_id=reservation.property_id)
 WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)) native ON native.id=lead.id AND native.company_id=lead.company_id
 WHERE opportunity.id=? AND lead.company_id=? AND (?::text IS NULL OR lead.branch_id=?) AND (?::text IS NULL OR lead.department_id=?))::jsonb=?::jsonb"#,
        bind_count: 7,
    },
    NativeGuardStatement {
        kind: CRM_GUARD_WORKFLOW_CONTEXT,
        condition: r#"EXISTS(SELECT 1 FROM active_work_contexts WHERE session_id=? AND company_id=? AND user_id=? AND assignment_id=? AND revision=? AND assignment_version=? AND expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#,
        bind_count: 6,
    },
    NativeGuardStatement {
        kind: CRM_GUARD_WORKFLOW_ASSIGNMENT_VERSION,
        condition: r#"EXISTS(SELECT 1 FROM assignments a WHERE a.id=? AND a.version=? AND a.user_id=? AND a.role=? AND a.company_id=?
         AND a.revoked_at IS NULL AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint
         AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=?) OR (a.scope_kind='department' AND a.scope_node_id=?))
         AND EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) c WHERE c.id=a.company_id AND c.status='active')
         AND (a.scope_kind='holding' OR EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.status='active'
           AND (n.branch_id IS NULL OR EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b WHERE b.id=n.branch_id AND b.company_id=a.company_id AND b.status='active')))))"#,
        bind_count: 7,
    },
    NativeGuardStatement {
        kind: CRM_GUARD_IAM_CURRENT_AUTHORITY,
        condition: r#"
 NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=?::text AND company_id=?::text AND user_id=?::text)
 AND (?::integer IS NULL OR EXISTS(SELECT 1 FROM assignments WHERE id=?::text AND version=?::bigint))
 AND iam_assignment_active(?::text,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
 AND NOT EXISTS(SELECT 1 FROM iam_members m LEFT JOIN iam_identities i ON i.id=m.identity_id LEFT JOIN iam_connections c ON c.id=m.connection_id WHERE m.company_id=?::text AND m.user_id=?::text AND (m.status!='active' OR (?::integer IS NOT NULL AND m.version!=?::bigint) OR (m.login_policy='directory' AND (i.enabled IS DISTINCT FROM true OR c.status IS DISTINCT FROM 'active' OR i.observed_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint-300000))))
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=?::text AND user_id=?::text),0)=?::bigint)
 AND EXISTS(SELECT 1 FROM iam_roles WHERE id=?::text AND company_id IN ('*',?::text) AND status='active' AND (?::integer IS NULL OR published_revision=?::bigint))
"#,
        bind_count: 21,
    },
    NativeGuardStatement {
        kind: CRM_GUARD_HR_APPOINTMENT,
        condition: r#" EXISTS(
      SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL
      JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active'
      WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint
      AND iam_same_person(p.user_id,?,s.company_id))"#,
        bind_count: 4,
    },
];

/// Resolve an owner guard condition. `None` for every unregistered
/// discriminator; guards are never reported as reads.
pub fn guard_statement(kind: &str) -> Option<&'static NativeGuardStatement> {
    GUARDS.iter().find(|guard| guard.kind == kind)
}

/// Whether a discriminator is an owner guard kind (never a read or write kind).
pub fn is_guard(kind: &str) -> bool {
    guard_statement(kind).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guards_are_bounded_select_conditions_only() {
        let mut kinds = std::collections::BTreeSet::new();
        for guard in GUARDS {
            assert!(kinds.insert(guard.kind), "{}", guard.kind);
            let upper = guard.condition.to_ascii_uppercase();
            assert!(upper.contains("SELECT"), "{}", guard.kind);
            assert!(!upper.contains("INSERT"), "{}", guard.kind);
            assert!(!upper.contains(" UPDATE "), "{}", guard.kind);
            assert!(!upper.contains("DELETE"), "{}", guard.kind);
            assert!(!upper.contains("FOR UPDATE"), "{}", guard.kind);
            assert!(!upper.contains("FOR SHARE"), "{}", guard.kind);
            assert!(!upper.contains("LOCK TABLE"), "{}", guard.kind);
            assert_eq!(guard.condition.matches('?').count(), guard.bind_count, "{}", guard.kind);
            assert_eq!(guard_statement(guard.kind).map(|item| item.kind), Some(guard.kind));
        }
        assert!(!is_guard("crm_rd_native_identity_exists"));
        assert!(guard_statement("crm_guard_not_registered").is_none());
    }

    #[test]
    fn authority_guards_pin_bind_counts() {
        let cases = [
            (CRM_GUARD_WORKFLOW_CONTEXT, 6usize),
            (CRM_GUARD_WORKFLOW_ASSIGNMENT_VERSION, 7usize),
            (CRM_GUARD_IAM_CURRENT_AUTHORITY, 21usize),
            (CRM_GUARD_HR_APPOINTMENT, 4usize),
        ];
        for (kind, bind_count) in cases {
            let guard = guard_statement(kind).expect(kind);
            assert_eq!(guard.bind_count, bind_count, "{kind}");
            assert_eq!(guard.condition.matches('?').count(), bind_count, "{kind}");
            assert!(is_guard(kind), "{kind}");
        }
    }
}
