//! sqlx execution of the five People-owned hire pay-group statements
//! verbatim with `$n` binds (retired `?` renumbered): the consumed
//! check (`people_payroll_rd_hire_handoff_consumed`), the
//! same-currency active groups read (`people_payroll_rd_hire_pay_groups`),
//! the command-receipt history read
//! (`people_payroll_rd_hire_command_receipt`), the created pay-group
//! image witness (`people_payroll_rd_hire_pay_group_image`) and the
//! pay-group insert (`people_payroll_stmt_16`). Each executor runs on
//! its own owner unit of work; composition's engine port owns the
//! surrounding authority, purchase, eligibility, replay/commit
//! transaction and source-witness guards.

#[cfg(test)]
use super::application::{HirePayGroupFuture, HirePayGroupStorePort};
#[cfg(test)]
use super::domain::{invalid, unavailable};
#[cfg(test)]
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
#[cfg(test)]
use erpx_platform_shared_server::public::BusinessError;
#[cfg(test)]
use serde_json::Value;

/// Consumed check, binds `[handoffId, companyId]`.
pub const SQL_HIRE_HANDOFF_CONSUMED: &str =
    "SELECT id FROM talent_hire_consumption_receipts WHERE handoff_id=$1 AND company_id=$2";
/// Same-currency active groups, binds `[companyId, currency]`.
pub const SQL_HIRE_PAY_GROUPS: &str = "SELECT id FROM hr_pay_groups WHERE company_id=$1 AND currency=$2 AND status='active' ORDER BY id";
/// Command-receipt history read, binds `[key]`.
#[cfg(test)]
pub const SQL_HIRE_COMMAND_RECEIPT: &str =
    "SELECT record_id FROM command_receipts WHERE command_id=$1";
/// Created-image witness, binds `[payGroupId, companyId]`.
pub const SQL_HIRE_PAY_GROUP_IMAGE: &str =
    "SELECT to_jsonb(p)::text image FROM hr_pay_groups p WHERE id=$1 AND company_id=$2";
/// Pay-group insert (`people_payroll_stmt_16`), binds `[groupId,
/// companyId, name, countryCode, currency, frequency, timezone,
/// overtimeMultiplierBps, prorationMethod, userId, now, now]`.
pub const SQL_PAY_GROUP_INSERT: &str = "INSERT INTO hr_pay_groups(id,company_id,name,country_code,currency,frequency,timezone,overtime_multiplier_bps,proration_method,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)";

#[cfg(test)]
pub const ALL_STATEMENTS: [&str; 5] = [
    SQL_HIRE_HANDOFF_CONSUMED,
    SQL_HIRE_PAY_GROUPS,
    SQL_HIRE_COMMAND_RECEIPT,
    SQL_HIRE_PAY_GROUP_IMAGE,
    SQL_PAY_GROUP_INSERT,
];

/// Retained `talent_rd_hire_source_row` plan projecting the eligibility
/// facts (binds `[handoffId, companyId]`). Date columns cast to text so
/// the DTO carries the retained `YYYY-MM-DD` strings.
pub const SQL_HIRE_SOURCE_ROW: &str = "SELECT h.id,h.offer_id,h.candidate_id,h.branch_id,h.department_id,h.source_offer_version,o.version offer_version,o.status offer_status,o.currency,c.version candidate_version,c.status candidate_status,c.retention_until::text retention_until,c.consent_evidence,o.accepted_evidence FROM talent_hire_handoffs h JOIN talent_offers o ON o.id=h.offer_id AND o.company_id=h.company_id JOIN talent_applications a ON a.id=o.application_id AND a.company_id=h.company_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=h.company_id AND r.branch_id=h.branch_id AND r.department_id IS NOT DISTINCT FROM h.department_id JOIN talent_candidates c ON c.id=h.candidate_id AND c.id=a.candidate_id AND c.company_id=h.company_id WHERE h.id=$1 AND h.company_id=$2";
/// Retained `talent_rd_handoff_source_image` witness (binds `[id,
/// companyId, branchId, branchId, departmentId, departmentId]`).
pub const SQL_HIRE_SOURCE_IMAGE: &str = "SELECT jsonb_build_object('record',to_jsonb(t),'application',to_jsonb(a),'requisition',to_jsonb(r),'candidate',to_jsonb(c),'ownerEligible',EXISTS(SELECT 1 FROM assignments owner_assignment WHERE owner_assignment.company_id=a.company_id AND owner_assignment.user_id=a.owner_id AND iam_assignment_active(owner_assignment.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(owner_assignment.user_id,owner_assignment.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (owner_assignment.scope_kind='holding' OR owner_assignment.scope_kind='branch' AND owner_assignment.scope_node_id=r.branch_id OR owner_assignment.scope_kind='department' AND owner_assignment.scope_node_id=r.department_id)),'offer',to_jsonb(o),'receipt',to_jsonb(receipt),'people',hired.image)::text image FROM talent_hire_handoffs t JOIN talent_offers o ON o.id=t.offer_id AND o.company_id=t.company_id JOIN talent_applications a ON a.id=o.application_id AND a.company_id=o.company_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id LEFT JOIN talent_hire_consumption_receipts receipt ON receipt.handoff_id=t.id AND receipt.company_id=t.company_id LEFT JOIN (SELECT receipt.company_id,receipt.handoff_id,jsonb_build_object('person',to_jsonb(person),'engagement',to_jsonb(engagement),'compensation',to_jsonb(compensation),'payGroup',to_jsonb(pay_group)) image FROM talent_hire_consumption_receipts receipt JOIN hr_people person ON person.id=receipt.person_id AND person.company_id=receipt.company_id JOIN hr_engagements engagement ON engagement.id=receipt.engagement_id AND engagement.person_id=person.id AND engagement.company_id=receipt.company_id JOIN hr_compensation_revisions compensation ON compensation.id=receipt.compensation_id AND compensation.engagement_id=engagement.id JOIN hr_pay_groups pay_group ON pay_group.id=engagement.pay_group_id AND pay_group.company_id=receipt.company_id) hired ON hired.handoff_id=t.id AND hired.company_id=t.company_id WHERE t.id=$1 AND r.company_id=$2 AND ($3::text IS NULL OR r.branch_id=$4) AND ($5::text IS NULL OR r.department_id=$6) AND t.candidate_id=c.id AND t.branch_id=r.branch_id AND t.department_id IS NOT DISTINCT FROM r.department_id AND t.source_offer_version<=o.version";
/// Workflow replay receipt read (binds `[key]`): the retained
/// `wf_native_command_receipt_replay` projection.
pub const SQL_HIRE_RECEIPT_REPLAY: &str = "SELECT record_id,request_hash,result_json,operation,actor_id,authority_json FROM command_receipts WHERE command_id=$1";
/// Retained `pc_queued_permission_authority` plan (binds
/// `[assignmentId, userId, role, permission, userId, sessionId?,
/// queuedAssignmentVersion?, assignmentId, queuedAssignmentVersion?,
/// companyId, branchId?, departmentId?]`).
pub const SQL_QUEUED_PERMISSION_AUTHORITY: &str = "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=queued_scope.company_id AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(g.role,g.company_id,$4) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=queued_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=queued_scope.department_id)) AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions r WHERE r.company_id=queued_scope.company_id AND r.user_id=$5 AND r.session_id=$6) AND ($7::bigint IS NULL OR EXISTS(SELECT 1 FROM assignments a WHERE a.id=$8 AND a.version=$9)) allowed FROM (SELECT $10::text company_id,$11::text branch_id,$12::text department_id) queued_scope";
/// Retained `pc_queued_assignment_version` plan (binds
/// `[assignmentId, companyId, userId, role]`).
pub const SQL_QUEUED_ASSIGNMENT_VERSION: &str =
    "SELECT version FROM assignments WHERE id=$1 AND company_id=$2 AND user_id=$3 AND role=$4";
/// Retained `talent_rd_scope_people_manage` plan (binds
/// `[assignmentId, userId, role, companyId, branchId?, departmentId?]`):
/// the strict workspace-read authority witness.
pub const SQL_HIRE_SCOPE_PEOPLE_MANAGE: &str = "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=talent_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'people.manage')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_scope.department_id)) allowed FROM (SELECT $4::text company_id,$5::text branch_id,$6::text department_id) talent_scope";
/// Retained `talent_rd_assignment_version` plan (binds
/// `[assignmentId, userId, companyId, role]` — Talent bind order, not
/// the queued-authority order above).
pub const SQL_HIRE_ASSIGNMENT_VERSION: &str =
    "SELECT version FROM assignments WHERE id=$1 AND user_id=$2 AND company_id=$3 AND role=$4";
/// Retained `talent_rd_product_hire_entry` plan (binds `[companyId,
/// handoffId, assignmentId, userId, role, assignmentId,
/// assignmentVersion]`): the strict purchased-source entry witness.
pub const SQL_HIRE_PRODUCT_ENTRY: &str = r#"WITH hire_entry_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
 SELECT h.id FROM talent_hire_handoffs h JOIN talent_offers o ON o.id=h.offer_id AND o.company_id=h.company_id
 JOIN talent_applications a ON a.id=o.application_id AND a.company_id=h.company_id
 JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=h.company_id AND r.branch_id=h.branch_id AND r.department_id IS NOT DISTINCT FROM h.department_id
 JOIN talent_candidates c ON c.id=h.candidate_id AND c.id=a.candidate_id AND c.company_id=h.company_id
 CROSS JOIN (SELECT $1::text company_id,NULL::text branch_id,NULL::text department_id) hire_entry CROSS JOIN hire_entry_clock
 WHERE h.id=$2 AND h.company_id=hire_entry.company_id AND o.status='accepted' AND h.source_offer_version<=o.version
 AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$3 AND g.user_id=$4 AND g.role=$5 AND g.company_id=hire_entry.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'people.manage')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=hire_entry.branch_id OR g.scope_kind='department' AND g.scope_node_id=hire_entry.department_id)) AND EXISTS(SELECT 1 FROM assignments WHERE id=$6 AND version=$7)
 AND TRUE AND TRUE
 AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=h.company_id AND starts_at<=hire_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=h.company_id AND retained_at<=hire_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))"#;

/// Production module-activation read (binds `[companyId, moduleId]`).
/// The full `PMS_RD_ROLLOUT_ACTIVE` release predicate and the
/// engineering-roster bypass stay with the lead's PMS wiring; this
/// owner read carries the Company rollout row only.
pub const SQL_MODULE_ACTIVE: &str = "SELECT 1 FROM company_feature_rollouts WHERE company_id=$1 AND module_id=$2 AND rollout_state IN ('pilot','available')";

/// Retained `leases()` fences, in retained order. Each pointer runs on
/// the engine's one serializable unit before the first snapshot.
pub const SQL_LOCK_PACKAGE_SETTLEMENT: &str =
    "LOCK TABLE company_package_grants IN SHARE ROW EXCLUSIVE MODE";
/// `pp_lock_hire_command_receipts_sre`.
pub const SQL_LOCK_HIRE_COMMAND_RECEIPTS: &str =
    "LOCK TABLE command_receipts,hr_command_receipts IN SHARE ROW EXCLUSIVE MODE";
/// `talent_rd_owner_source_locks`.
pub const SQL_LOCK_TALENT_OWNER_SOURCES: &str = "LOCK TABLE talent_requisitions,talent_candidates,talent_applications,talent_proposals,talent_offers,talent_hire_handoffs,talent_hire_consumption_receipts IN SHARE ROW EXCLUSIVE MODE";
/// `pp_lock_table_talent_hire_people_source`.
pub const SQL_LOCK_TALENT_HIRE_PEOPLE_SOURCE: &str = "LOCK TABLE hr_people,hr_engagements,hr_compensation_revisions,hr_pay_groups IN SHARE ROW EXCLUSIVE MODE";
/// `pc_lock_queued_authority_share`.
pub const SQL_LOCK_QUEUED_AUTHORITY_SHARE: &str = "LOCK TABLE assignments,iam_roles,iam_role_revisions,iam_members,iam_identities,iam_connections,iam_revoked_sessions,iam_emergency_sessions,active_work_contexts,iam_access_subjects,um_attributes,um_values,um_groups,um_memberships,um_policies,um_attachments,um_candidates IN SHARE MODE";
/// `org_lock_legacy_authority`.
pub const SQL_LOCK_QUEUED_ORGANIZATION: &str =
    "LOCK TABLE organization_nodes,authority_seats,organization_positions IN SHARE MODE";
/// `pp_lock_table_queued_authority`.
pub const SQL_LOCK_QUEUED_PEOPLE: &str = "LOCK TABLE hr_people,hr_engagements,people_access_cutoffs,people_lifecycle_cases,people_lifecycle_grants,people_package_revisions,people_applied_packages,people_provision_operations,people_provision_grants IN SHARE MODE";
/// `pms_lock_scheduled_feature_sources` (production leases only).
pub const SQL_LOCK_SCHEDULED_FEATURE_SOURCES: &str =
    "LOCK TABLE company_feature_rollouts IN SHARE MODE";
/// `pl_lock_scheduled_release_sources` (production leases only).
pub const SQL_LOCK_SCHEDULED_RELEASE_SOURCES: &str = "LOCK TABLE company_release_acceptances,company_release_gate_reviews,company_release_revisions,company_legal_release_revisions,engineering_verification_contexts IN SHARE MODE";
/// Commercial writer fence (`companyPurchaseReadLocks` first seat).
pub const SQL_LOCK_COMPANY_PACKAGE_GRANTS: &str =
    "LOCK TABLE company_package_grants IN ROW EXCLUSIVE MODE";
/// Commercial Company advisory fence (binds the fence key).
pub const SQL_LOCK_COMPANY_ADVISORY: &str = "SELECT pg_advisory_xact_lock(hashtextextended($1,0))";
/// Commercial Company grant-row fence (binds `[companyId]`).
pub const SQL_LOCK_COMPANY_GRANT_IDS: &str = "SELECT package_id FROM company_package_grants WHERE company_id=$1 ORDER BY package_id FOR SHARE";
/// Retained `flushFinanceDeferredEffects`, in retained order.
pub const SQL_FINANCE_FLUSH: [&str; 3] = [
    "SET CONSTRAINTS finance_book_projection IMMEDIATE",
    "SET CONSTRAINTS finance_book_projection DEFERRED",
    "SET CONSTRAINTS ALL IMMEDIATE",
];

/// SHA-256 of each executed statement, pinned in the owner contract test.
#[cfg(test)]
pub const SQL_ORACLE_SHA256: [&str; 5] = [
    "e2ef5ea6917622de7d987678ea03c1ca6876d1541957f946b5c94f2d5c01784d",
    "54ee17337eb63e1c962ea45ceff7e045af05508f8490f4c1a6458ed4e9078f85",
    "46c9decc8d7dc2278a2a042258942d509629f19bc56e3e58899a612634647d0f",
    "92d3f3befb531c80f2b254fac1c2252b3299d3afb9a7ccfcc360f3a063737968",
    "ea1ab0a55b2c1929a4b11998f76d01ccab90e3b0a793db20fa89280fa050a946",
];

#[cfg(test)]
fn map_err(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[cfg(test)]
fn bind_count(sql: &str) -> usize {
    let mut max = 0usize;
    let bytes = sql.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b'$' && bytes[i + 1].is_ascii_digit() {
            let mut j = i + 1;
            let mut n = 0usize;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                n = n * 10 + usize::from(bytes[j] - b'0');
                j += 1;
            }
            max = max.max(n);
            i = j;
        } else {
            i += 1;
        }
    }
    max
}

#[cfg(test)]
fn text_at(binds: &[Value], index: usize) -> Option<String> {
    match binds.get(index) {
        Some(Value::String(value)) => Some(value.clone()),
        Some(Value::Number(number)) => number.as_i64().map(|v| v.to_string()),
        _ => None,
    }
}

#[cfg(test)]
fn int_at(binds: &[Value], index: usize) -> Option<i64> {
    match binds.get(index) {
        Some(Value::Number(number)) => number.as_i64(),
        Some(Value::String(value)) => value.parse().ok(),
        _ => None,
    }
}

#[cfg(test)]
pub struct PgHirePayGroupStore {
    pool: DatabasePool,
}

#[cfg(test)]
impl PgHirePayGroupStore {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

#[cfg(test)]
impl HirePayGroupStorePort for PgHirePayGroupStore {
    fn execute<'a>(
        &'a self,
        statement: &'a str,
        binds: &'a [Value],
    ) -> HirePayGroupFuture<'a, u64> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let kind = ALL_STATEMENTS
            .iter()
            .position(|candidate| candidate == &statement)
            .filter(|_position| binds.len() == bind_count(statement))
            .map(|position| position + 1);
        let binds = binds.to_vec();
        Box::pin(async move {
            let Some(kind) = kind else {
                return Err(invalid(
                    "VALIDATION_FAILED",
                    "Unknown hire pay-group statement.",
                ));
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let binds = binds.clone();
                Box::pin(async move {
                    macro_rules! need {
                        ($value:expr) => {
                            $value.ok_or_else(|| {
                                PgTransactionError::Business(invalid(
                                    "VALIDATION_FAILED",
                                    "Invalid hire pay-group bind.",
                                ))
                            })
                        };
                    }
                    let result = match kind {
                        1 => {
                            sqlx::query(SQL_HIRE_HANDOFF_CONSUMED)
                                .bind(need!(text_at(&binds, 0))?)
                                .bind(need!(text_at(&binds, 1))?)
                                .execute(&mut *connection)
                                .await
                        }
                        2 => {
                            sqlx::query(SQL_HIRE_PAY_GROUPS)
                                .bind(need!(text_at(&binds, 0))?)
                                .bind(need!(text_at(&binds, 1))?)
                                .execute(&mut *connection)
                                .await
                        }
                        3 => {
                            sqlx::query(SQL_HIRE_COMMAND_RECEIPT)
                                .bind(need!(text_at(&binds, 0))?)
                                .execute(&mut *connection)
                                .await
                        }
                        4 => {
                            sqlx::query(SQL_HIRE_PAY_GROUP_IMAGE)
                                .bind(need!(text_at(&binds, 0))?)
                                .bind(need!(text_at(&binds, 1))?)
                                .execute(&mut *connection)
                                .await
                        }
                        _ => {
                            sqlx::query(SQL_PAY_GROUP_INSERT)
                                .bind(need!(text_at(&binds, 0))?)
                                .bind(need!(text_at(&binds, 1))?)
                                .bind(need!(text_at(&binds, 2))?)
                                .bind(need!(text_at(&binds, 3))?)
                                .bind(need!(text_at(&binds, 4))?)
                                .bind(need!(text_at(&binds, 5))?)
                                .bind(need!(text_at(&binds, 6))?)
                                .bind(need!(int_at(&binds, 7))?)
                                .bind(need!(text_at(&binds, 8))?)
                                .bind(need!(text_at(&binds, 9))?)
                                .bind(need!(int_at(&binds, 10))?)
                                .bind(need!(int_at(&binds, 11))?)
                                .execute(&mut *connection)
                                .await
                        }
                    };
                    result
                        .map(|done| done.rows_affected())
                        .map_err(|_| PgTransactionError::Business(unavailable()))
                })
            })
            .await
            .map_err(map_err)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::Digest;

    #[test]
    fn statements_keep_owner_scope_and_shape() {
        assert!(
            SQL_HIRE_HANDOFF_CONSUMED
                .contains("talent_hire_consumption_receipts WHERE handoff_id=$1 AND company_id=$2")
        );
        assert!(SQL_HIRE_PAY_GROUPS.contains(
            "FROM hr_pay_groups WHERE company_id=$1 AND currency=$2 AND status='active' ORDER BY id"
        ));
        assert!(SQL_HIRE_COMMAND_RECEIPT.contains("FROM command_receipts WHERE command_id=$1"));
        assert!(SQL_HIRE_PAY_GROUP_IMAGE.contains(
            "to_jsonb(p)::text image FROM hr_pay_groups p WHERE id=$1 AND company_id=$2"
        ));
        assert!(SQL_PAY_GROUP_INSERT.contains("INSERT INTO hr_pay_groups(id,company_id,name,country_code,currency,frequency,timezone,overtime_multiplier_bps,proration_method,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)"));
        for sql in ALL_STATEMENTS {
            assert!(!sql.contains('?'));
        }
        assert_eq!(bind_count(SQL_HIRE_HANDOFF_CONSUMED), 2);
        assert_eq!(bind_count(SQL_HIRE_PAY_GROUPS), 2);
        assert_eq!(bind_count(SQL_HIRE_COMMAND_RECEIPT), 1);
        assert_eq!(bind_count(SQL_HIRE_PAY_GROUP_IMAGE), 2);
        assert_eq!(bind_count(SQL_PAY_GROUP_INSERT), 12);
    }

    #[test]
    fn hire_engine_statements_keep_owner_scope_and_binds() {
        assert!(SQL_HIRE_SOURCE_ROW.contains("h.source_offer_version"));
        assert!(
            SQL_HIRE_SOURCE_ROW.contains("r.department_id IS NOT DISTINCT FROM h.department_id")
        );
        assert!(SQL_HIRE_SOURCE_ROW.contains("c.retention_until::text retention_until"));
        assert_eq!(bind_count(SQL_HIRE_SOURCE_ROW), 2);
        assert!(SQL_HIRE_SOURCE_IMAGE.contains("t.source_offer_version<=o.version"));
        assert!(SQL_HIRE_SOURCE_IMAGE.contains("($3::text IS NULL OR r.branch_id=$4)"));
        assert_eq!(bind_count(SQL_HIRE_SOURCE_IMAGE), 6);
        assert!(SQL_HIRE_RECEIPT_REPLAY.contains("FROM command_receipts WHERE command_id=$1"));
        assert_eq!(bind_count(SQL_HIRE_RECEIPT_REPLAY), 1);
        assert!(
            SQL_QUEUED_PERMISSION_AUTHORITY.contains("iam_role_allows(g.role,g.company_id,$4)")
        );
        assert_eq!(bind_count(SQL_QUEUED_PERMISSION_AUTHORITY), 12);
        assert_eq!(bind_count(SQL_QUEUED_ASSIGNMENT_VERSION), 4);
        assert_eq!(bind_count(SQL_MODULE_ACTIVE), 2);
        assert!(
            SQL_HIRE_SCOPE_PEOPLE_MANAGE
                .contains("iam_role_allows(g.role,g.company_id,'people.manage')")
        );
        assert_eq!(bind_count(SQL_HIRE_SCOPE_PEOPLE_MANAGE), 6);
        assert_eq!(
            SQL_HIRE_ASSIGNMENT_VERSION,
            "SELECT version FROM assignments WHERE id=$1 AND user_id=$2 AND company_id=$3 AND role=$4"
        );
        assert_eq!(bind_count(SQL_HIRE_PRODUCT_ENTRY), 7);
        assert!(SQL_HIRE_PRODUCT_ENTRY.contains("h.source_offer_version<=o.version"));
        assert!(
            SQL_HIRE_PRODUCT_ENTRY
                .contains("purchase.package_id='recruit' AND purchase.package_version=1")
        );
        for sql in [
            SQL_HIRE_SCOPE_PEOPLE_MANAGE,
            SQL_HIRE_ASSIGNMENT_VERSION,
            SQL_HIRE_PRODUCT_ENTRY,
        ] {
            assert!(!sql.contains('?'), "{sql}");
        }
        for sql in [
            SQL_HIRE_SOURCE_ROW,
            SQL_HIRE_SOURCE_IMAGE,
            SQL_HIRE_RECEIPT_REPLAY,
            SQL_QUEUED_PERMISSION_AUTHORITY,
            SQL_QUEUED_ASSIGNMENT_VERSION,
            SQL_MODULE_ACTIVE,
        ] {
            assert!(!sql.contains('?'), "{sql}");
        }
        assert_eq!(
            SQL_LOCK_PACKAGE_SETTLEMENT,
            "LOCK TABLE company_package_grants IN SHARE ROW EXCLUSIVE MODE"
        );
        assert_eq!(
            SQL_LOCK_HIRE_COMMAND_RECEIPTS,
            "LOCK TABLE command_receipts,hr_command_receipts IN SHARE ROW EXCLUSIVE MODE"
        );
        assert!(SQL_LOCK_TALENT_OWNER_SOURCES.contains("talent_hire_handoffs"));
        assert_eq!(
            SQL_LOCK_TALENT_HIRE_PEOPLE_SOURCE,
            "LOCK TABLE hr_people,hr_engagements,hr_compensation_revisions,hr_pay_groups IN SHARE ROW EXCLUSIVE MODE"
        );
        assert!(SQL_LOCK_QUEUED_AUTHORITY_SHARE.contains("assignments,iam_roles"));
        assert_eq!(
            SQL_LOCK_QUEUED_ORGANIZATION,
            "LOCK TABLE organization_nodes,authority_seats,organization_positions IN SHARE MODE"
        );
        assert!(SQL_LOCK_QUEUED_PEOPLE.contains("people_package_revisions"));
        assert_eq!(
            SQL_FINANCE_FLUSH[0],
            "SET CONSTRAINTS finance_book_projection IMMEDIATE"
        );
        assert_eq!(SQL_FINANCE_FLUSH[2], "SET CONSTRAINTS ALL IMMEDIATE");
    }

    #[test]
    fn sql_oracle_matches_the_owner_constants() {
        for (index, sql) in ALL_STATEMENTS.iter().enumerate() {
            let hex = sha2::Sha256::digest(sql.as_bytes())
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>();
            assert_eq!(hex, SQL_ORACLE_SHA256[index], "statement {index}");
        }
    }
}
