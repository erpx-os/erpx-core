//! Owner-owned caller-unit command-assertion conditions for Records.
//!
//! A guard is a fixed boolean SELECT condition, never a business write. The
//! axum `command-plan` route returns the condition for the caller to hand to
//! the unchanged Workflow assertion path on its already-open unit. No SQL is
//! accepted from the wire.

/// A fixed assertion condition and its exact positional bind count.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeGuardStatement {
    pub kind: &'static str,
    pub condition: &'static str,
    pub bind_count: usize,
}

/// Native successor of `requestVersionGuard` in `employee-requests.ts`.
pub const GUARD_EMPLOYEE_REQUEST_VERSION: &str = "records_guard_employee_request_version";
/// Native successor of the attachment owner-version guard in
/// `attachments-service-facts.ts`. Both keep the retired EXISTS literal.
pub const GUARD_EMPLOYEE_REQUEST_OWNER_VERSION: &str =
    "records_guard_employee_request_owner_version";

const SQL_GUARD_EMPLOYEE_REQUEST_VERSION: &str = "EXISTS(SELECT 1 FROM employee_requests WHERE id=? AND company_id=? AND version=? AND state=? AND evidence_version=?)";
const SQL_GUARD_EMPLOYEE_REQUEST_OWNER_VERSION: &str =
    "EXISTS(SELECT 1 FROM employee_requests WHERE id=? AND company_id=? AND version=?)";

/// Native successor of the `pmsGuard` condition in `source-record-policy.ts`.
/// The PMS-owned source union and readable predicate render to this single
/// fixed condition at that call site; binds stay
/// `[source.id, company_id, source.version, user_id, assignment_id]`.
pub const GUARD_SOURCE_POLICY_PMS_RECORD: &str = "records_guard_source_policy_pms_record";

const SQL_GUARD_SOURCE_POLICY_PMS_RECORD: &str = r#"EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) s WHERE s.id=? AND s.company_id=? AND s.version=? AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=?::text AND pa.company_id=s.company_id
    AND pa.id=?::text
    AND pa.revoked_at IS NULL AND iam_assignment_active(pa.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(pa.user_id,pa.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND pa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND pa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND (pa.scope_kind='holding' OR (pa.scope_kind='branch' AND pa.scope_node_id=s.branch_id))
    AND EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=s.branch_id AND pn.company_id=s.company_id AND pn.status='active')
    AND (iam_role_allows(pa.role,pa.company_id,'pms.read') OR (iam_role_allows(pa.role,pa.company_id,'finance.read') AND s.kind IN ('guest_account','transfer'))) AND (
      (s.kind IN ('room','task','block') AND (iam_role_allows(pa.role,pa.company_id,'pms.housekeeping') OR iam_role_allows(pa.role,pa.company_id,'pms.inspect') OR iam_role_allows(pa.role,pa.company_id,'pms.maintenance')))
      OR (s.kind IN ('stay','reservation') AND (iam_role_allows(pa.role,pa.company_id,'pms.frontdesk') OR iam_role_allows(pa.role,pa.company_id,'pms.reservations') OR iam_role_allows(pa.role,pa.company_id,'pms.cashier')))
      OR (s.kind='guest_account' AND (iam_role_allows(pa.role,pa.company_id,'pms.cashier') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))
      OR (s.kind IN ('refund','correction') AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND s.data->>'requestedBy'=pa.user_id)))
      OR (s.kind='transfer' AND (iam_role_allows(pa.role,pa.company_id,'finance.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND s.data->>'recordedBy'=pa.user_id)))
      OR (s.kind='shift' AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR iam_role_allows(pa.role,pa.company_id,'pms.audit') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND s.data->>'userId'=pa.user_id)))
      OR (s.kind='night' AND (iam_role_allows(pa.role,pa.company_id,'pms.audit') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))
    )))"#;

const GUARDS: &[NativeGuardStatement] = &[
    NativeGuardStatement {
        kind: GUARD_EMPLOYEE_REQUEST_VERSION,
        condition: SQL_GUARD_EMPLOYEE_REQUEST_VERSION,
        bind_count: 5,
    },
    NativeGuardStatement {
        kind: GUARD_EMPLOYEE_REQUEST_OWNER_VERSION,
        condition: SQL_GUARD_EMPLOYEE_REQUEST_OWNER_VERSION,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: GUARD_SOURCE_POLICY_PMS_RECORD,
        condition: SQL_GUARD_SOURCE_POLICY_PMS_RECORD,
        bind_count: 5,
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
        assert_eq!(GUARDS.len(), 3);
        for guard in GUARDS {
            let upper = guard.condition.to_ascii_uppercase();
            assert!(upper.contains("SELECT"), "{}", guard.kind);
            assert!(!upper.contains("INSERT"), "{}", guard.kind);
            assert!(!upper.contains(" UPDATE "), "{}", guard.kind);
            assert!(!upper.contains("DELETE"), "{}", guard.kind);
            assert!(!upper.contains("FOR UPDATE"), "{}", guard.kind);
            assert!(!upper.contains("FOR SHARE"), "{}", guard.kind);
            assert!(!upper.contains("LOCK TABLE"), "{}", guard.kind);
            assert!(!guard.condition.contains(';'), "{}", guard.kind);
            assert_eq!(
                guard.condition.matches('?').count(),
                guard.bind_count,
                "{}",
                guard.kind
            );
            assert_eq!(
                guard_statement(guard.kind).map(|item| item.kind),
                Some(guard.kind)
            );
        }
        assert!(is_guard(GUARD_EMPLOYEE_REQUEST_VERSION));
        assert!(!is_guard("records_rd_employee_request_row"));
        assert!(guard_statement("records_guard_unknown").is_none());
    }

    #[test]
    fn retired_guard_conditions_match_the_retired_literals() {
        assert_eq!(
            guard_statement(GUARD_EMPLOYEE_REQUEST_VERSION)
                .expect("version guard")
                .condition,
            "EXISTS(SELECT 1 FROM employee_requests WHERE id=? AND company_id=? AND version=? AND state=? AND evidence_version=?)"
        );
        assert_eq!(
            guard_statement(GUARD_EMPLOYEE_REQUEST_OWNER_VERSION)
                .expect("owner version guard")
                .condition,
            "EXISTS(SELECT 1 FROM employee_requests WHERE id=? AND company_id=? AND version=?)"
        );
    }

    #[test]
    fn source_policy_pms_guard_keeps_the_rendered_pms_condition() {
        let guard = guard_statement(GUARD_SOURCE_POLICY_PMS_RECORD).expect("pms guard");
        assert_eq!(guard.bind_count, 5);
        assert_eq!(guard.condition.matches('?').count(), 5);
        assert!(guard
            .condition
            .starts_with("EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind"));
        assert!(guard
            .condition
            .contains("FROM pms_transfer_requests t JOIN pms_properties p"));
        assert!(guard
            .condition
            .contains("FROM pms_charge_corrections c JOIN pms_properties p"));
        assert!(guard
            .condition
            .contains("WHERE s.id=? AND s.company_id=? AND s.version=? AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=?::text AND pa.company_id=s.company_id"));
        assert!(guard.condition.contains("AND pa.id=?::text"));
        assert!(guard
            .condition
            .contains("EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=s.branch_id"));
        assert!(guard.condition.contains("iam_role_allows(pa.role,pa.company_id,'pms.read')"));
        assert!(is_guard(GUARD_SOURCE_POLICY_PMS_RECORD));
    }
}
