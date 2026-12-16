//! Pure path vocabulary and owner-owned SQL for the native follow-up detail.
//! Every fragment is a fixed owner literal; only scalar identities are bound.
use erpx_platform_shared_server::public::BusinessError;

pub const DETAIL_PATH: &str = "/api/v1/holdings/{holding_slug}/customer-followups/{followup_id}";

pub fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_FOLLOWUP_REQUEST_INVALID",
        "Use one bounded customer follow-up detail read.",
    )
}

/// Full follow-up row projection for one id: the workspace `items_sql`
/// single-row variant (`c.id=$4` in place of the order filter; the
/// quote/sales history booleans keep binds $5/$6).
pub fn row_sql() -> &'static str {
    "SELECT to_jsonb(x) value FROM (SELECT c.*, \
     (SELECT legal_name FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) hr_people WHERE company_id=c.company_id AND user_id=c.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name, \
     o.number order_number,o.branch_id,o.department_id,p.name customer_name, \
     CASE WHEN EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=o.company_id AND a.user_id=c.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role,a.company_id,'commerce.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=o.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=o.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) THEN 1 ELSE 0 END owner_eligible \
     FROM customer_followups c JOIN (SELECT * FROM commerce_orders WHERE kind IN ('quote','sales')) o ON o.id=c.order_id AND o.company_id=c.company_id \
     JOIN finance_parties p ON p.id=o.party_id AND p.company_id=o.company_id \
     WHERE o.company_id=$1 AND ($2::text IS NULL OR o.branch_id=$2) AND ($3::text IS NULL OR o.department_id=$3) AND c.id=$4 AND ((o.kind='quote' AND $5) OR (o.kind='sales' AND $6)) \
     ORDER BY c.due_date,c.id) x"
}

/// Handoff history in version-DESC order (the registered
/// `sales_rd_followup_events` order; `UNIQUE(followup_id, version)` is total)
/// for this follow-up only.
pub fn history_sql() -> &'static str {
    "SELECT to_jsonb(e) value FROM (SELECT * FROM customer_followup_events WHERE followup_id=$1 ORDER BY version DESC) e"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_is_the_detail_route() {
        assert_eq!(
            DETAIL_PATH,
            "/api/v1/holdings/{holding_slug}/customer-followups/{followup_id}"
        );
    }

    #[test]
    fn statements_are_fixed_owner_sql_with_bounded_placeholders() {
        assert!(!row_sql().contains('?'), "no caller SQL placeholders");
        assert!(row_sql().contains("c.id=$4"));
        assert!(row_sql().contains("o.kind='quote' AND $5"));
        assert!(row_sql().contains("o.kind='sales' AND $6"));
        assert!(history_sql().contains("ORDER BY version DESC"));
        assert!(history_sql().contains("followup_id=$1"));
    }
}
