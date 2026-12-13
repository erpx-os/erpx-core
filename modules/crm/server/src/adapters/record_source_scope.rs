//! Rust successor of the records-surface enforced source scope in
//! `record-purchases.ts` (`scope` at lines 28-34, `crmSourceReadScope`
//! records arm at lines 35-39): `(NOT relevant OR visible)`, where
//! `relevant` is actual native identity in the six CRM tables for
//! `workspace_records.id`, and `visible` is the clocked `crm_source`
//! EXISTS over the purchase `recordRows` union. Pure renderer: the
//! caller binds the returned values on its own unit, in order.
//!
//! Purchase predicates are the commercial history renderer output for
//! the two closed candidates (`sales` v1 for `sales.crm`, `pms` v1 for
//! `pms.reservations`, no dependencies, per `packages.v1.json`); the
//! commercial crate is not a CRM dependency, so this module renders
//! the same bytes locally instead of calling `plan_dynamic`.

/// Actor for the records source scope. `company_id` and `modules` are
/// carried for the composition caller; the TS records scope binds
/// neither (company is `workspace_records.company_id`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CrmRecordSourceActor {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub assignment_id: String,
    pub user_id: String,
    pub role: String,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
}

fn has(actor: &CrmRecordSourceActor, permission: &str) -> bool {
    actor.permissions.iter().any(|value| value == permission)
}

/// Successor of `assignmentReadSql(alias, permission)`: current
/// assignment, principal activity and role permission over `alias`.
fn assignment_read_sql(alias: &str, permission: &str) -> String {
    format!(
        "EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id={alias}.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'{permission}')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id={alias}.branch_id OR g.scope_kind='department' AND g.scope_node_id={alias}.department_id))"
    )
}

/// History-purpose `purchasedCapabilityPredicate` bytes for one closed
/// package candidate over `crm_source.company_id` / `crm_clock.now_ms`.
fn history_predicate(package_id: &str) -> String {
    let sources = "SELECT package_id,package_version FROM company_package_grants WHERE company_id=crm_source.company_id AND starts_at<=crm_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=crm_source.company_id AND retained_at<=crm_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>''";
    format!(
        "((EXISTS(SELECT 1 FROM ({sources}) purchase WHERE purchase.package_id='{package_id}' AND purchase.package_version=1)))"
    )
}

const FINANCE_CUSTOMER: &str = "SELECT id,company_id,kind,status FROM finance_parties";
const COMMERCE_ORDERS: &str = "SELECT id,company_id,branch_id,department_id,kind,party_id,currency,source_id FROM commerce_orders";
const HOTEL_GUEST: &str = "SELECT guest.id,property.company_id,property.branch_id,property.id property_id FROM pms_records guest JOIN pms_properties property ON property.id=guest.property_id WHERE guest.kind='guest'";
const HOTEL_RESERVATION: &str = "SELECT reservation.id,property.company_id,property.branch_id,property.id property_id,reservation.data_json::jsonb->>'guestId' guest_id FROM pms_records reservation JOIN pms_properties property ON property.id=reservation.property_id WHERE reservation.kind='reservation'";
const ACCOUNT_IDENTITY: &str =
    "jsonb_build_array(account.id,account.company_id,account.kind,account.created_by)";
const CONTACT_IDENTITY: &str =
    "jsonb_build_array(contact.id,contact.company_id,contact.account_id,contact.created_by)";

fn account_rows() -> String {
    format!(
        "SELECT account.id,account.company_id,NULL::text branch_id,NULL::text department_id,account.created_by,{ACCOUNT_IDENTITY} witness FROM crm_accounts account LEFT JOIN ({FINANCE_CUSTOMER}) customer ON customer.id=account.finance_party_id AND customer.company_id=account.company_id AND customer.kind='customer' WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL"
    )
}

fn contact_rows() -> String {
    format!(
        "SELECT contact.id,contact.company_id,NULL::text branch_id,NULL::text department_id,account.created_by,{CONTACT_IDENTITY} witness FROM crm_contacts contact JOIN ({}) account ON account.id=contact.account_id AND account.company_id=contact.company_id",
        account_rows()
    )
}

fn lead_rows() -> String {
    format!(
        "SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,\n jsonb_build_object('lead',jsonb_build_array(lead.id,lead.company_id,lead.branch_id,lead.department_id,lead.account_id,lead.contact_id,lead.created_by),'account',{ACCOUNT_IDENTITY},'contact',{CONTACT_IDENTITY},'customer',jsonb_build_array(customer.id,customer.company_id,customer.kind)) witness\n FROM crm_leads lead JOIN crm_accounts account ON account.id=lead.account_id AND account.company_id=lead.company_id\n JOIN crm_contacts contact ON contact.id=lead.contact_id AND contact.account_id=account.id AND contact.company_id=lead.company_id\n LEFT JOIN ({FINANCE_CUSTOMER}) customer ON customer.id=account.finance_party_id AND customer.company_id=lead.company_id AND customer.kind='customer'\n WHERE account.finance_party_id IS NULL OR customer.id IS NOT NULL"
    )
}

fn opportunity_rows() -> String {
    format!(
        "SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,jsonb_build_object('lead',lead.witness,'opportunity',jsonb_build_array(opportunity.id,opportunity.lead_id,opportunity.customer_id,opportunity.currency,opportunity.quote_id,opportunity.sales_id,opportunity.reservation_id),'quote',to_jsonb(quote),'sale',to_jsonb(sale),'reservation',to_jsonb(reservation)) witness\n FROM ({}) lead JOIN crm_leads native ON native.id=lead.id JOIN crm_accounts account ON account.id=native.account_id\n JOIN crm_opportunities opportunity ON opportunity.lead_id=lead.id JOIN ({FINANCE_CUSTOMER}) customer ON customer.id=opportunity.customer_id AND customer.company_id=lead.company_id AND customer.kind='customer' AND account.finance_party_id=customer.id AND account.reviewed_by IS NOT NULL\n LEFT JOIN ({COMMERCE_ORDERS}) quote ON quote.id=opportunity.quote_id AND quote.company_id=lead.company_id AND quote.branch_id=lead.branch_id AND quote.department_id IS NOT DISTINCT FROM lead.department_id AND quote.party_id=customer.id AND quote.currency=opportunity.currency AND quote.kind='quote'\n LEFT JOIN ({COMMERCE_ORDERS}) sale ON sale.id=opportunity.sales_id AND sale.company_id=lead.company_id AND sale.branch_id=lead.branch_id AND sale.department_id IS NOT DISTINCT FROM lead.department_id AND sale.party_id=customer.id AND sale.currency=opportunity.currency AND sale.kind='sales' AND sale.source_id=quote.id\n LEFT JOIN ({HOTEL_RESERVATION}) reservation ON reservation.id=opportunity.reservation_id AND reservation.company_id=lead.company_id AND reservation.branch_id=lead.branch_id AND EXISTS(SELECT 1 FROM crm_guest_links guest_link WHERE guest_link.contact_id=native.contact_id AND guest_link.company_id=lead.company_id AND guest_link.guest_id=reservation.guest_id AND guest_link.property_id=reservation.property_id)\n WHERE (opportunity.quote_id IS NULL OR quote.id IS NOT NULL) AND (opportunity.sales_id IS NULL OR sale.id IS NOT NULL) AND (opportunity.reservation_id IS NULL OR reservation.id IS NOT NULL)",
        lead_rows()
    )
}

fn activity_rows() -> String {
    format!(
        "SELECT activity.id,activity.company_id,lead.branch_id,lead.department_id,jsonb_build_object('activity',jsonb_build_array(activity.id,activity.company_id,activity.lead_id,activity.created_by),'lead',lead.witness) witness FROM crm_lead_activities activity JOIN ({}) lead ON lead.id=activity.lead_id AND lead.company_id=activity.company_id",
        lead_rows()
    )
}

fn guest_link_rows() -> String {
    format!(
        "SELECT link.id,link.company_id,guest.branch_id,NULL::text department_id,account.created_by,\n jsonb_build_object('link',jsonb_build_array(link.id,link.company_id,link.contact_id,link.guest_id,link.property_id),'contact',{CONTACT_IDENTITY},'guest',to_jsonb(guest)) witness FROM crm_guest_links link\n JOIN crm_contacts contact ON contact.id=link.contact_id AND contact.company_id=link.company_id\n JOIN crm_accounts account ON account.id=contact.account_id AND account.company_id=link.company_id\n JOIN ({HOTEL_GUEST}) guest ON guest.id=link.guest_id AND guest.property_id=link.property_id AND guest.company_id=link.company_id"
    )
}

fn valid_leads() -> String {
    format!(
        "SELECT lead.* FROM ({}) lead WHERE NOT EXISTS(SELECT 1 FROM crm_opportunities opportunity WHERE opportunity.lead_id=lead.id) OR EXISTS(SELECT 1 FROM ({}) opportunity WHERE opportunity.id=lead.id AND opportunity.company_id=lead.company_id)",
        lead_rows(),
        opportunity_rows()
    )
}

fn record_rows() -> String {
    let valid = valid_leads();
    format!(
        "SELECT lead.id,'lead' kind,lead.id target_id,lead.company_id,lead.branch_id,lead.department_id,NULL::text created_by,NULL::text account_id,NULL::text contact_id FROM ({valid}) lead\n UNION ALL SELECT activity.id,'activity',activity.id,activity.company_id,activity.branch_id,activity.department_id,NULL,NULL,NULL FROM ({}) activity JOIN ({valid}) lead ON lead.id=(SELECT lead_id FROM crm_lead_activities WHERE id=activity.id) AND lead.company_id=activity.company_id\n UNION ALL SELECT opportunity.id,'lead',lead.id,lead.company_id,lead.branch_id,lead.department_id,NULL,NULL,NULL FROM crm_opportunities opportunity JOIN ({valid}) lead ON lead.id=opportunity.lead_id\n UNION ALL SELECT account.id,'account',account.id,account.company_id,NULL,NULL,account.created_by,account.id,NULL FROM ({}) account\n UNION ALL SELECT contact.id,'contact',contact.id,contact.company_id,NULL,NULL,contact.created_by,NULL,contact.id FROM ({}) contact\n UNION ALL SELECT link.id,'guest-link',link.id,link.company_id,link.branch_id,NULL,link.created_by,NULL,native.contact_id FROM ({}) link JOIN crm_guest_links native ON native.id=link.id",
        activity_rows(),
        account_rows(),
        contact_rows(),
        guest_link_rows()
    )
}

/// Records-surface enforced scope: `(NOT relevant OR visible)` for
/// `workspace_records.id` / `workspace_records.company_id`.
///
/// Bind order (19, TS `args` verbatim):
/// 1-2 branch (lead/activity guard+compare), 3-4 department (guard+
/// compare), 5 branch (else guard), 6 user (`created_by`), 7 branch
/// (scoped lead), 8-9 department (scoped guard+compare),
/// 10 department (`COALESCE(branch_id,?)`), 11 branch
/// (`COALESCE(department_id,?)`), 12-14 assignment/user/role
/// (`commerce.read`), 15-16 branch (guest-link guard+compare),
/// 17-19 assignment/user/role (`pms.read`).
pub fn crm_records_source_scope(actor: &CrmRecordSourceActor) -> (String, Vec<Option<String>>) {
    let branch = if has(actor, "commerce.read") {
        "TRUE"
    } else {
        "FALSE"
    };
    let pms = if has(actor, "pms.read") {
        "TRUE"
    } else {
        "FALSE"
    };
    let valid = valid_leads();
    let scope_exists = format!(
        "EXISTS(SELECT 1 FROM (SELECT crm_source.company_id,COALESCE(crm_source.branch_id,?::text) branch_id,COALESCE(crm_source.department_id,?::text) department_id) crm_authority WHERE {})",
        assignment_read_sql("crm_authority", "commerce.read")
    );
    let tail = format!(
        "{branch} AND {}\n AND CASE WHEN crm_source.kind IN ('lead','activity') THEN (?::text IS NULL OR crm_source.branch_id=?) AND (?::text IS NULL OR crm_source.department_id=?) ELSE (?::text IS NULL OR crm_source.created_by=? OR EXISTS(SELECT 1 FROM ({valid}) scoped_lead JOIN crm_leads native ON native.id=scoped_lead.id WHERE scoped_lead.company_id=crm_source.company_id AND (native.account_id=crm_source.account_id OR native.contact_id=crm_source.contact_id) AND scoped_lead.branch_id=? AND (?::text IS NULL OR scoped_lead.department_id=?))) END\n AND {scope_exists}\n AND (crm_source.kind<>'guest-link' OR ({pms} AND (?::text IS NULL OR crm_source.branch_id=?) AND {} AND {})))",
        history_predicate("sales"),
        history_predicate("pms"),
        assignment_read_sql("crm_source", "pms.read")
    );
    let relevant = "EXISTS(SELECT 1 FROM (SELECT id FROM crm_leads UNION ALL SELECT id FROM crm_lead_activities UNION ALL SELECT id FROM crm_opportunities UNION ALL SELECT id FROM crm_accounts UNION ALL SELECT id FROM crm_contacts UNION ALL SELECT id FROM crm_guest_links) native_crm WHERE native_crm.id=workspace_records.id)";
    let visible = format!(
        "EXISTS(WITH crm_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM ({}) crm_source CROSS JOIN crm_clock WHERE crm_source.id=workspace_records.id AND crm_source.company_id=workspace_records.company_id AND {tail}",
        record_rows()
    );
    let b = &actor.branch_id;
    let d = &actor.department_id;
    let u = || Some(actor.user_id.clone());
    let a = || Some(actor.assignment_id.clone());
    let r = || Some(actor.role.clone());
    let binds = vec![
        b.clone(),
        b.clone(),
        d.clone(),
        d.clone(),
        b.clone(),
        u(),
        b.clone(),
        d.clone(),
        d.clone(),
        d.clone(),
        b.clone(),
        a(),
        u(),
        r(),
        b.clone(),
        b.clone(),
        a(),
        u(),
        r(),
    ];
    (format!("(NOT {relevant} OR {visible})"), binds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_read_sql::read_statement;
    use crate::adapters::native_read_workspace_sql::CRM_RD_WORKSPACE_RECORD_SOURCE;

    fn actor(permissions: &[&str]) -> CrmRecordSourceActor {
        CrmRecordSourceActor {
            company_id: "company-1".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            assignment_id: "assignment-1".into(),
            user_id: "user-1".into(),
            role: "role-1".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
            modules: vec![],
        }
    }

    fn balanced(sql: &str) -> bool {
        let mut depth = 0i32;
        let mut chars = sql.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\'' => {
                    while let Some(next) = chars.next() {
                        if next == '\'' {
                            if chars.peek() == Some(&'\'') {
                                chars.next();
                            } else {
                                break;
                            }
                        }
                    }
                }
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth < 0 {
                        return false;
                    }
                }
                _ => {}
            }
        }
        depth == 0
    }

    const RELEVANT_NOT: &str = "(NOT EXISTS(SELECT 1 FROM (SELECT id FROM crm_leads UNION ALL SELECT id FROM crm_lead_activities UNION ALL SELECT id FROM crm_opportunities UNION ALL SELECT id FROM crm_accounts UNION ALL SELECT id FROM crm_contacts UNION ALL SELECT id FROM crm_guest_links) native_crm WHERE native_crm.id=workspace_records.id) OR EXISTS(WITH crm_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT lead.id,'lead' kind,lead.id target_id,lead.company_id,lead.branch_id,lead.department_id,NULL::text created_by,NULL::text account_id,NULL::text contact_id FROM (SELECT lead.* FROM (";

    #[test]
    fn lead_branch_placeholders_match_binds_and_relevant_shape() {
        let (sql, binds) = crm_records_source_scope(&actor(&["commerce.read", "pms.read"]));
        assert_eq!(sql.matches('?').count(), binds.len());
        assert_eq!(binds.len(), 19);
        assert!(sql.starts_with(RELEVANT_NOT), "relevant NOT shape");
        assert!(sql.contains("CASE WHEN crm_source.kind IN ('lead','activity') THEN (?::text IS NULL OR crm_source.branch_id=?) AND (?::text IS NULL OR crm_source.department_id=?) ELSE (?::text IS NULL OR crm_source.created_by=?"));
        assert!(sql.contains("AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=crm_source.company_id AND starts_at<=crm_clock.now_ms AND state<>'inactive'"));
        assert!(sql.contains("purchase.package_id='sales' AND purchase.package_version=1)))"));
        assert!(sql.contains("purchase.package_id='pms' AND purchase.package_version=1)))"));
        assert!(sql.contains("(crm_source.kind<>'guest-link' OR (TRUE AND (?::text IS NULL OR crm_source.branch_id=?)"));
        assert!(balanced(&sql));
        assert_eq!(binds[0].as_deref(), Some("branch-1"));
        assert_eq!(binds[5].as_deref(), Some("user-1"));
        assert_eq!(binds[9].as_deref(), Some("dept-1"));
        assert_eq!(binds[10].as_deref(), Some("branch-1"));
        assert_eq!(binds[11].as_deref(), Some("assignment-1"));
        assert_eq!(binds[18].as_deref(), Some("role-1"));
    }

    #[test]
    fn account_branch_denied_placeholders_match_binds() {
        let (sql, binds) = crm_records_source_scope(&actor(&[]));
        assert_eq!(sql.matches('?').count(), binds.len());
        assert_eq!(binds.len(), 19);
        assert!(sql.starts_with(RELEVANT_NOT));
        assert!(sql.contains("AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=crm_source.company_id"));
        assert!(sql.contains("(crm_source.kind<>'guest-link' OR (FALSE AND (?::text IS NULL OR crm_source.branch_id=?)"));
        assert!(sql.contains(
            "scoped_lead.branch_id=? AND (?::text IS NULL OR scoped_lead.department_id=?)"
        ));
        assert!(sql.contains("COALESCE(crm_source.branch_id,?::text) branch_id,COALESCE(crm_source.department_id,?::text) department_id) crm_authority WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=crm_authority.company_id"));
        assert!(balanced(&sql));
    }

    #[test]
    fn record_rows_match_frozen_workspace_statement() {
        let statement = read_statement(CRM_RD_WORKSPACE_RECORD_SOURCE).expect("registered");
        let inner = statement
            .sql
            .strip_prefix("SELECT kind,target_id FROM (")
            .and_then(|sql| sql.strip_suffix(") actual WHERE id=? AND company_id=?"))
            .expect("workspace record source shape");
        let (sql, _) = crm_records_source_scope(&actor(&["commerce.read"]));
        let start = sql.find("SELECT lead.id,'lead' kind").expect("record rows");
        let ours = &sql[start..start + inner.len()];
        let at = ours
            .bytes()
            .zip(inner.bytes())
            .position(|(a, b)| a != b)
            .unwrap_or(inner.len());
        assert_eq!(
            ours,
            inner,
            "recordRows byte parity at {at}: ours={:?} frozen={:?}",
            &ours[at.saturating_sub(40)..(at + 60).min(ours.len())],
            &inner[at.saturating_sub(40)..(at + 60).min(inner.len())]
        );
    }

    #[test]
    fn none_branch_and_department_still_bind_nineteen() {
        let mut value = actor(&["commerce.read"]);
        value.branch_id = None;
        value.department_id = None;
        let (sql, binds) = crm_records_source_scope(&value);
        assert_eq!(sql.matches('?').count(), binds.len());
        assert_eq!(binds[0], None);
        assert_eq!(binds[2], None);
        assert_eq!(binds[5].as_deref(), Some("user-1"));
    }
}
