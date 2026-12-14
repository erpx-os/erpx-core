//! Rust successor of the enforced source scopes in `record-purchases.ts`
//! (family-18): `(NOT relevant OR visible)` per surface, where `relevant`
//! is actual native identity in the six CRM tables (records arm) or the
//! typed relevance disjunction (staff/inbox arms), and `visible` is the
//! clocked `crm_source` EXISTS over the purchase record-row union. The
//! fragment consts below are registered zero-bind kinds in
//! `native_read_sql`; the TypeScript caller plans the closed variant for
//! its surface/permission flags, splices the text at the retired sites
//! and binds the returned values on its own unit, in order.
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

use crate::adapters::purchase_row_projection::{
    crm_account_rows, crm_activity_rows, crm_contact_rows, crm_guest_link_rows, crm_lead_rows,
    crm_opportunity_exists_head, crm_opportunity_lead_head, crm_opportunity_rows,
};

fn has(actor: &CrmRecordSourceActor, permission: &str) -> bool {
    actor.permissions.iter().any(|value| value == permission)
}

/// Owner-planned clock CTE head retired from `purchases.ts` (family-18).
macro_rules! crm_clock_cte { () => { r#" AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)"# }; }
pub const CLOCK_CTE: &str = crm_clock_cte!();

macro_rules! crm_assign_crm_authority { () => { r#"EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=crm_authority.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_authority.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_authority.department_id))"# }; }

macro_rules! crm_assign_crm_source { () => { r#"EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=crm_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'pms.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_source.department_id))"# }; }

macro_rules! crm_assign_projection { () => { r#"EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=crm_projection.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=crm_projection.branch_id OR g.scope_kind='department' AND g.scope_node_id=crm_projection.department_id))"# }; }

macro_rules! crm_history_crm_sales { () => { r#"((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=crm_source.company_id AND starts_at<=crm_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=crm_source.company_id AND retained_at<=crm_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))"# }; }

macro_rules! crm_history_crm_pms { () => { r#"((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=crm_source.company_id AND starts_at<=crm_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=crm_source.company_id AND retained_at<=crm_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1)))"# }; }

macro_rules! crm_history_projection_sales { () => { r#"((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=crm_projection.company_id AND starts_at<=crm_projection_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=crm_projection.company_id AND retained_at<=crm_projection_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)))"# }; }

/// Assignment-scoped EXISTS guard over the `crm_authority` projection,
/// retired from `purchases.ts` (family-18). Binds stay with the caller.
macro_rules! crm_assignment_scope_exists { () => { concat!("EXISTS(SELECT 1 FROM (SELECT crm_source.company_id,COALESCE(crm_source.branch_id,?::text) branch_id,COALESCE(crm_source.department_id,?::text) department_id) crm_authority WHERE ", crm_assign_crm_authority!(), ")") }; }
pub const ASSIGNMENT_SCOPE_EXISTS: &str = crm_assignment_scope_exists!();

/// Six-table native identity union retired from `record-purchases.ts`.
macro_rules! crm_native_ids { () => { r#"SELECT id FROM crm_leads UNION ALL SELECT id FROM crm_lead_activities UNION ALL SELECT id FROM crm_opportunities UNION ALL SELECT id FROM crm_accounts UNION ALL SELECT id FROM crm_contacts UNION ALL SELECT id FROM crm_guest_links"# }; }
pub const NATIVE_IDS: &str = crm_native_ids!();

/// Valid-lead projection retired from `record-purchases.ts` (family-18).
macro_rules! crm_valid_leads {
    () => {
        concat!(
            "SELECT lead.* FROM (",
            crm_lead_rows!(),
            ") lead WHERE NOT EXISTS(",
            crm_opportunity_lead_head!(),
            "lead.id) OR EXISTS(",
            crm_opportunity_exists_head!(),
            "opportunity.id=lead.id AND opportunity.company_id=lead.company_id)"
        )
    };
}
pub const VALID_LEADS: &str = crm_valid_leads!();

/// Six-arm record-row union retired from `record-purchases.ts` (family-18).
macro_rules! crm_record_rows { () => { concat!("SELECT lead.id,'lead' kind,lead.id target_id,lead.company_id,lead.branch_id,lead.department_id,NULL::text created_by,NULL::text account_id,NULL::text contact_id FROM (", crm_valid_leads!(), ") lead\n UNION ALL SELECT activity.id,'activity',activity.id,activity.company_id,activity.branch_id,activity.department_id,NULL,NULL,NULL FROM (", crm_activity_rows!(), ") activity JOIN (", crm_valid_leads!(), ") lead ON lead.id=(SELECT lead_id FROM crm_lead_activities WHERE id=activity.id) AND lead.company_id=activity.company_id\n UNION ALL SELECT opportunity.id,'lead',lead.id,lead.company_id,lead.branch_id,lead.department_id,NULL,NULL,NULL FROM crm_opportunities opportunity JOIN (", crm_valid_leads!(), ") lead ON lead.id=opportunity.lead_id\n UNION ALL SELECT account.id,'account',account.id,account.company_id,NULL,NULL,account.created_by,account.id,NULL FROM (", crm_account_rows!(), ") account\n UNION ALL SELECT contact.id,'contact',contact.id,contact.company_id,NULL,NULL,contact.created_by,NULL,contact.id FROM (", crm_contact_rows!(), ") contact\n UNION ALL SELECT link.id,'guest-link',link.id,link.company_id,link.branch_id,NULL,link.created_by,NULL,native.contact_id FROM (", crm_guest_link_rows!(), ") link JOIN crm_guest_links native ON native.id=link.id") }; }
pub const RECORD_ROWS: &str = crm_record_rows!();

macro_rules! crm_case_tail { () => { concat!("\n AND CASE WHEN crm_source.kind IN ('lead','activity') THEN (?::text IS NULL OR crm_source.branch_id=?) AND (?::text IS NULL OR crm_source.department_id=?) ELSE (?::text IS NULL OR crm_source.created_by=? OR EXISTS(SELECT 1 FROM (", crm_valid_leads!(), ") scoped_lead JOIN crm_leads native ON native.id=scoped_lead.id WHERE scoped_lead.company_id=crm_source.company_id AND (native.account_id=crm_source.account_id OR native.contact_id=crm_source.contact_id) AND scoped_lead.branch_id=? AND (?::text IS NULL OR scoped_lead.department_id=?))) END\n AND ", crm_assignment_scope_exists!(), "\n AND (crm_source.kind<>'guest-link' OR (") }; }

macro_rules! crm_guest_link_pms {
    () => {
        concat!(
            "TRUE AND (?::text IS NULL OR crm_source.branch_id=?) AND ",
            crm_history_crm_pms!(),
            " AND ",
            crm_assign_crm_source!(),
            ")))"
        )
    };
}

macro_rules! crm_guest_link_pms_denied {
    () => {
        concat!(
            "FALSE AND (?::text IS NULL OR crm_source.branch_id=?) AND ",
            crm_history_crm_pms!(),
            " AND ",
            crm_assign_crm_source!(),
            ")))"
        )
    };
}

macro_rules! crm_visible_records { () => { concat!("EXISTS(WITH crm_clock", crm_clock_cte!(), " SELECT 1 FROM (", crm_record_rows!(), ") crm_source CROSS JOIN crm_clock WHERE crm_source.id=workspace_records.id AND crm_source.company_id=workspace_records.company_id AND TRUE AND ", crm_history_crm_sales!(), crm_case_tail!(), crm_guest_link_pms!()) }; }

macro_rules! crm_visible_records_pms_denied { () => { concat!("EXISTS(WITH crm_clock", crm_clock_cte!(), " SELECT 1 FROM (", crm_record_rows!(), ") crm_source CROSS JOIN crm_clock WHERE crm_source.id=workspace_records.id AND crm_source.company_id=workspace_records.company_id AND TRUE AND ", crm_history_crm_sales!(), crm_case_tail!(), crm_guest_link_pms_denied!()) }; }

macro_rules! crm_visible_records_read_denied { () => { concat!("EXISTS(WITH crm_clock", crm_clock_cte!(), " SELECT 1 FROM (", crm_record_rows!(), ") crm_source CROSS JOIN crm_clock WHERE crm_source.id=workspace_records.id AND crm_source.company_id=workspace_records.company_id AND FALSE AND ", crm_history_crm_sales!(), crm_case_tail!(), crm_guest_link_pms!()) }; }

macro_rules! crm_visible_records_read_denied_pms_denied { () => { concat!("EXISTS(WITH crm_clock", crm_clock_cte!(), " SELECT 1 FROM (", crm_record_rows!(), ") crm_source CROSS JOIN crm_clock WHERE crm_source.id=workspace_records.id AND crm_source.company_id=workspace_records.company_id AND FALSE AND ", crm_history_crm_sales!(), crm_case_tail!(), crm_guest_link_pms_denied!()) }; }

macro_rules! crm_visible_staff { () => { concat!("EXISTS(WITH crm_clock", crm_clock_cte!(), " SELECT 1 FROM (", crm_record_rows!(), ") crm_source CROSS JOIN crm_clock WHERE crm_source.id=staff_notifications.record_id AND crm_source.company_id=staff_notifications.company_id AND TRUE AND ", crm_history_crm_sales!(), crm_case_tail!(), crm_guest_link_pms!()) }; }

macro_rules! crm_visible_staff_pms_denied { () => { concat!("EXISTS(WITH crm_clock", crm_clock_cte!(), " SELECT 1 FROM (", crm_record_rows!(), ") crm_source CROSS JOIN crm_clock WHERE crm_source.id=staff_notifications.record_id AND crm_source.company_id=staff_notifications.company_id AND TRUE AND ", crm_history_crm_sales!(), crm_case_tail!(), crm_guest_link_pms_denied!()) }; }

macro_rules! crm_visible_staff_read_denied { () => { concat!("EXISTS(WITH crm_clock", crm_clock_cte!(), " SELECT 1 FROM (", crm_record_rows!(), ") crm_source CROSS JOIN crm_clock WHERE crm_source.id=staff_notifications.record_id AND crm_source.company_id=staff_notifications.company_id AND FALSE AND ", crm_history_crm_sales!(), crm_case_tail!(), crm_guest_link_pms!()) }; }

macro_rules! crm_visible_staff_read_denied_pms_denied { () => { concat!("EXISTS(WITH crm_clock", crm_clock_cte!(), " SELECT 1 FROM (", crm_record_rows!(), ") crm_source CROSS JOIN crm_clock WHERE crm_source.id=staff_notifications.record_id AND crm_source.company_id=staff_notifications.company_id AND FALSE AND ", crm_history_crm_sales!(), crm_case_tail!(), crm_guest_link_pms_denied!()) }; }

macro_rules! crm_visible_inbox { () => { concat!("EXISTS(WITH crm_clock", crm_clock_cte!(), " SELECT 1 FROM (", crm_record_rows!(), ") crm_source CROSS JOIN crm_clock WHERE crm_source.id=e.source_id AND crm_source.company_id=e.company_id AND TRUE AND ", crm_history_crm_sales!(), crm_case_tail!(), crm_guest_link_pms!()) }; }

macro_rules! crm_visible_inbox_pms_denied { () => { concat!("EXISTS(WITH crm_clock", crm_clock_cte!(), " SELECT 1 FROM (", crm_record_rows!(), ") crm_source CROSS JOIN crm_clock WHERE crm_source.id=e.source_id AND crm_source.company_id=e.company_id AND TRUE AND ", crm_history_crm_sales!(), crm_case_tail!(), crm_guest_link_pms_denied!()) }; }

macro_rules! crm_visible_inbox_read_denied { () => { concat!("EXISTS(WITH crm_clock", crm_clock_cte!(), " SELECT 1 FROM (", crm_record_rows!(), ") crm_source CROSS JOIN crm_clock WHERE crm_source.id=e.source_id AND crm_source.company_id=e.company_id AND FALSE AND ", crm_history_crm_sales!(), crm_case_tail!(), crm_guest_link_pms!()) }; }

macro_rules! crm_visible_inbox_read_denied_pms_denied { () => { concat!("EXISTS(WITH crm_clock", crm_clock_cte!(), " SELECT 1 FROM (", crm_record_rows!(), ") crm_source CROSS JOIN crm_clock WHERE crm_source.id=e.source_id AND crm_source.company_id=e.company_id AND FALSE AND ", crm_history_crm_sales!(), crm_case_tail!(), crm_guest_link_pms_denied!()) }; }

macro_rules! crm_source_scope_records {
    () => {
        concat!(
            "(NOT EXISTS(SELECT 1 FROM (",
            crm_native_ids!(),
            ") native_crm WHERE native_crm.id=workspace_records.id) OR ",
            crm_visible_records!(),
            ")"
        )
    };
}
pub const SOURCE_SCOPE_RECORDS: &str = crm_source_scope_records!();
macro_rules! crm_source_scope_records_pms_denied {
    () => {
        concat!(
            "(NOT EXISTS(SELECT 1 FROM (",
            crm_native_ids!(),
            ") native_crm WHERE native_crm.id=workspace_records.id) OR ",
            crm_visible_records_pms_denied!(),
            ")"
        )
    };
}
pub const SOURCE_SCOPE_RECORDS_PMS_DENIED: &str = crm_source_scope_records_pms_denied!();
macro_rules! crm_source_scope_records_read_denied {
    () => {
        concat!(
            "(NOT EXISTS(SELECT 1 FROM (",
            crm_native_ids!(),
            ") native_crm WHERE native_crm.id=workspace_records.id) OR ",
            crm_visible_records_read_denied!(),
            ")"
        )
    };
}
pub const SOURCE_SCOPE_RECORDS_READ_DENIED: &str = crm_source_scope_records_read_denied!();
macro_rules! crm_source_scope_records_read_denied_pms_denied {
    () => {
        concat!(
            "(NOT EXISTS(SELECT 1 FROM (",
            crm_native_ids!(),
            ") native_crm WHERE native_crm.id=workspace_records.id) OR ",
            crm_visible_records_read_denied_pms_denied!(),
            ")"
        )
    };
}
pub const SOURCE_SCOPE_RECORDS_READ_DENIED_PMS_DENIED: &str =
    crm_source_scope_records_read_denied_pms_denied!();
macro_rules! crm_source_scope_staff { () => { concat!("(NOT (staff_notifications.record_type IN ('crm_lead','crm_activity','crm_account','crm_contact','crm_opportunity','crm_guest_link') OR EXISTS(SELECT 1 FROM (", crm_native_ids!(), ") native_crm WHERE native_crm.id=staff_notifications.record_id)) OR ", crm_visible_staff!(), ")") }; }
pub const SOURCE_SCOPE_STAFF: &str = crm_source_scope_staff!();
macro_rules! crm_source_scope_staff_pms_denied { () => { concat!("(NOT (staff_notifications.record_type IN ('crm_lead','crm_activity','crm_account','crm_contact','crm_opportunity','crm_guest_link') OR EXISTS(SELECT 1 FROM (", crm_native_ids!(), ") native_crm WHERE native_crm.id=staff_notifications.record_id)) OR ", crm_visible_staff_pms_denied!(), ")") }; }
pub const SOURCE_SCOPE_STAFF_PMS_DENIED: &str = crm_source_scope_staff_pms_denied!();
macro_rules! crm_source_scope_staff_read_denied { () => { concat!("(NOT (staff_notifications.record_type IN ('crm_lead','crm_activity','crm_account','crm_contact','crm_opportunity','crm_guest_link') OR EXISTS(SELECT 1 FROM (", crm_native_ids!(), ") native_crm WHERE native_crm.id=staff_notifications.record_id)) OR ", crm_visible_staff_read_denied!(), ")") }; }
pub const SOURCE_SCOPE_STAFF_READ_DENIED: &str = crm_source_scope_staff_read_denied!();
macro_rules! crm_source_scope_staff_read_denied_pms_denied { () => { concat!("(NOT (staff_notifications.record_type IN ('crm_lead','crm_activity','crm_account','crm_contact','crm_opportunity','crm_guest_link') OR EXISTS(SELECT 1 FROM (", crm_native_ids!(), ") native_crm WHERE native_crm.id=staff_notifications.record_id)) OR ", crm_visible_staff_read_denied_pms_denied!(), ")") }; }
pub const SOURCE_SCOPE_STAFF_READ_DENIED_PMS_DENIED: &str =
    crm_source_scope_staff_read_denied_pms_denied!();
macro_rules! crm_source_scope_inbox { () => { concat!("(NOT (e.source_type IN ('crm_lead','crm_activity','crm_account','crm_contact','crm_opportunity','crm_guest_link') OR EXISTS(SELECT 1 FROM (", crm_native_ids!(), ") native_crm WHERE native_crm.id=e.source_id)) OR ", crm_visible_inbox!(), ")") }; }
pub const SOURCE_SCOPE_INBOX: &str = crm_source_scope_inbox!();
macro_rules! crm_source_scope_inbox_pms_denied { () => { concat!("(NOT (e.source_type IN ('crm_lead','crm_activity','crm_account','crm_contact','crm_opportunity','crm_guest_link') OR EXISTS(SELECT 1 FROM (", crm_native_ids!(), ") native_crm WHERE native_crm.id=e.source_id)) OR ", crm_visible_inbox_pms_denied!(), ")") }; }
pub const SOURCE_SCOPE_INBOX_PMS_DENIED: &str = crm_source_scope_inbox_pms_denied!();
macro_rules! crm_source_scope_inbox_read_denied { () => { concat!("(NOT (e.source_type IN ('crm_lead','crm_activity','crm_account','crm_contact','crm_opportunity','crm_guest_link') OR EXISTS(SELECT 1 FROM (", crm_native_ids!(), ") native_crm WHERE native_crm.id=e.source_id)) OR ", crm_visible_inbox_read_denied!(), ")") }; }
pub const SOURCE_SCOPE_INBOX_READ_DENIED: &str = crm_source_scope_inbox_read_denied!();
macro_rules! crm_source_scope_inbox_read_denied_pms_denied { () => { concat!("(NOT (e.source_type IN ('crm_lead','crm_activity','crm_account','crm_contact','crm_opportunity','crm_guest_link') OR EXISTS(SELECT 1 FROM (", crm_native_ids!(), ") native_crm WHERE native_crm.id=e.source_id)) OR ", crm_visible_inbox_read_denied_pms_denied!(), ")") }; }
pub const SOURCE_SCOPE_INBOX_READ_DENIED_PMS_DENIED: &str =
    crm_source_scope_inbox_read_denied_pms_denied!();

macro_rules! crm_lead_projection_scope { () => { concat!("EXISTS(WITH crm_projection_clock", crm_clock_cte!(), " SELECT 1 FROM (", crm_valid_leads!(), ") crm_projection CROSS JOIN crm_projection_clock WHERE crm_projection.id=l.id AND crm_projection.company_id=l.company_id AND TRUE AND ", crm_assign_projection!(), " AND ", crm_history_projection_sales!(), ")") }; }
pub const LEAD_PROJECTION_SCOPE: &str = crm_lead_projection_scope!();
macro_rules! crm_lead_projection_scope_read_denied { () => { concat!("EXISTS(WITH crm_projection_clock", crm_clock_cte!(), " SELECT 1 FROM (", crm_valid_leads!(), ") crm_projection CROSS JOIN crm_projection_clock WHERE crm_projection.id=l.id AND crm_projection.company_id=l.company_id AND FALSE AND ", crm_assign_projection!(), " AND ", crm_history_projection_sales!(), ")") }; }
pub const LEAD_PROJECTION_SCOPE_READ_DENIED: &str = crm_lead_projection_scope_read_denied!();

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
    let read = has(actor, "commerce.read");
    let pms = has(actor, "pms.read");
    let where_sql = match (read, pms) {
        (true, true) => SOURCE_SCOPE_RECORDS,
        (true, false) => SOURCE_SCOPE_RECORDS_PMS_DENIED,
        (false, true) => SOURCE_SCOPE_RECORDS_READ_DENIED,
        (false, false) => SOURCE_SCOPE_RECORDS_READ_DENIED_PMS_DENIED,
    };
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
    (where_sql.to_string(), binds)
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
    fn family18_fragment_consts_are_registered_with_zero_binds() {
        let scopes = [
            (SOURCE_SCOPE_RECORDS, "workspace_records.id"),
            (SOURCE_SCOPE_RECORDS_READ_DENIED, "workspace_records.id"),
            (SOURCE_SCOPE_RECORDS_PMS_DENIED, "workspace_records.id"),
            (
                SOURCE_SCOPE_RECORDS_READ_DENIED_PMS_DENIED,
                "workspace_records.id",
            ),
            (SOURCE_SCOPE_STAFF, "staff_notifications.record_id"),
            (
                SOURCE_SCOPE_STAFF_READ_DENIED_PMS_DENIED,
                "staff_notifications.record_id",
            ),
            (SOURCE_SCOPE_INBOX, "e.source_id"),
            (SOURCE_SCOPE_INBOX_READ_DENIED, "e.source_id"),
            (SOURCE_SCOPE_INBOX_PMS_DENIED, "e.source_id"),
        ];
        for (sql, id_expr) in scopes {
            assert_eq!(sql.matches('?').count(), 19, "{id_expr}");
            assert!(
                sql.contains(&format!("crm_source.id={id_expr}")),
                "{id_expr}"
            );
            assert!(sql.starts_with("(NOT "), "{id_expr}");
            assert!(balanced(sql), "{id_expr}");
        }
        assert!(SOURCE_SCOPE_STAFF.contains("staff_notifications.record_type IN ('crm_lead'"));
        assert!(SOURCE_SCOPE_INBOX.contains("e.source_type IN ('crm_lead'"));
        assert!(SOURCE_SCOPE_RECORDS.contains("AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=crm_source.company_id"));
        assert!(SOURCE_SCOPE_RECORDS_READ_DENIED.contains("AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=crm_source.company_id"));
        assert!(SOURCE_SCOPE_RECORDS_PMS_DENIED.contains("(crm_source.kind<>'guest-link' OR (FALSE AND (?::text IS NULL OR crm_source.branch_id=?)"));
        assert_eq!(LEAD_PROJECTION_SCOPE.matches('?').count(), 3);
        assert_eq!(LEAD_PROJECTION_SCOPE_READ_DENIED.matches('?').count(), 3);
        assert!(LEAD_PROJECTION_SCOPE.contains("crm_projection.id=l.id AND crm_projection.company_id=l.company_id AND TRUE AND EXISTS(SELECT 1 FROM assignments g"));
        assert!(
            LEAD_PROJECTION_SCOPE_READ_DENIED
                .contains("AND FALSE AND EXISTS(SELECT 1 FROM assignments g")
        );
        assert!(balanced(LEAD_PROJECTION_SCOPE));
        assert_eq!(
            CLOCK_CTE,
            " AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)"
        );
        assert!(VALID_LEADS.starts_with(
            "SELECT lead.* FROM (SELECT lead.id,lead.company_id,lead.branch_id,lead.department_id,"
        ));
        assert!(RECORD_ROWS.contains("UNION ALL SELECT activity.id,'activity'"));
        assert_eq!(
            read_statement("crm_rd_source_scope_records")
                .expect("registered")
                .bind_count,
            0
        );
        assert_eq!(
            read_statement("crm_rd_source_scope_staff_read_denied_pms_denied")
                .expect("registered")
                .sql,
            SOURCE_SCOPE_STAFF_READ_DENIED_PMS_DENIED
        );
        assert_eq!(
            read_statement("crm_rd_source_scope_inbox")
                .expect("registered")
                .sql,
            SOURCE_SCOPE_INBOX
        );
        assert_eq!(
            read_statement("crm_rd_lead_projection_scope")
                .expect("registered")
                .sql,
            LEAD_PROJECTION_SCOPE
        );
        assert_eq!(
            read_statement("crm_rd_lead_projection_scope_read_denied")
                .expect("registered")
                .sql,
            LEAD_PROJECTION_SCOPE_READ_DENIED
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
