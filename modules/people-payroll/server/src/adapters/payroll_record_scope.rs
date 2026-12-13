//! Owner-local Payroll records-surface read scope (records B3).
//!
//! Rust port of the records-surface branch of the retained TypeScript
//! `payrollSourceReadScopeBase`
//! (`adapters/record-purchases.ts` lines 56-64, over `authority` /
//! `companyAuthority` / `sourceQuery` / `visible` at lines 20-52):
//! `(NOT (module_id='people_payroll' AND ({actualSource})) OR
//! EXISTS({visible}))` where `actualSource` is the per-kind
//! source-exists OR-chain (`ppRd28SourceExistsByIdSql` over the tables
//! map, payment adding `s.source_type='payroll'`, matching the
//! registered `RD_PAYROLL_RECORD_ACTUAL` kind) and `visible` is the
//! `payroll_source_clock`-clocked per-kind UNION ALL of company-only
//! authority policies (run/correction `payroll.read`, payment
//! `payroll.payment.read`, advance self-or-privileged, final-pay
//! preparer+documents), each ANDed with the `people.payroll` history
//! purchased-capability predicate rendered by the Commercial owner
//! (`plan_dynamic` `purchase.capability-predicate-eval`).
//!
//! Scope limits: this renders the enforced-mode records fragment and
//! the point-record gate fragment ([`payroll_record_read_frag`],
//! TS lines 74-79, purchased `false`).
//! The retained non-enforced `TRUE` branch (TS lines 57-60) stays with
//! the caller, which gates on enforcement mode. The Expense sub-fragment
//! the retained `payrollSourceReadScope` ANDs alongside this fragment
//! (TS lines 145-147) is out of scope here (B22) and is not rendered.

use crate::adapters::native_read_sql::{
    RD_PAYROLL_RECORD_ALLOWED_READ_AUTH_FRAG, RD_PAYROLL_RECORD_ALLOWED_READ_DENIED_FRAG,
};
use erpx_commercial_server::public::owner_read::{
    PURCHASE_CAPABILITY_PREDICATE_EVAL, plan_dynamic,
};
use serde_json::{Value, json};

const CLOCK_NOW_MS: &str =
    "(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)";
const CLOCK_SQL: &str = "floor(extract(epoch FROM clock_timestamp())*1000)::bigint";
const CLOCK_EXPR: &str = "payroll_source_clock.now_ms";
const RECORD_ID: &str = "workspace_records.id";
const RECORD_COMPANY: &str = "workspace_records.company_id";

/// The actor facts the retained scope binds (assignment triplet +
/// scope + permissions), projected by the binding from its authorized
/// work context. `company_id` is carried for the composition binding;
/// the rendered company expressions stay `workspace_records.company_id`
/// / `s.company_id`, exactly as retained.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PayrollRecordScopeActor {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub assignment_id: String,
    pub user_id: String,
    pub role: String,
    pub permissions: Vec<String>,
}

impl PayrollRecordScopeActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    fn scoped(&self) -> bool {
        self.branch_id.is_some() || self.department_id.is_some()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Run,
    Correction,
    Advance,
    FinalPay,
    Payment,
}

const KINDS: [Kind; 5] = [
    Kind::Run,
    Kind::Correction,
    Kind::Advance,
    Kind::FinalPay,
    Kind::Payment,
];

impl Kind {
    fn table(self) -> &'static str {
        match self {
            Self::Run => "hr_payroll_runs",
            Self::Correction => "hr_payroll_corrections",
            Self::Advance => "hr_payroll_advances",
            Self::FinalPay => "hr_payroll_final_pay_preparations",
            Self::Payment => "hr_payment_batches",
        }
    }
}

/// Retained `ppRd28SourceExistsByIdSql(table, id, extra)` per kind,
/// OR-chained over the tables map in insertion order.
fn actual_source() -> String {
    KINDS
        .iter()
        .map(|kind| {
            let extra = if *kind == Kind::Payment {
                " AND s.source_type='payroll'"
            } else {
                ""
            };
            format!(
                "EXISTS(SELECT 1 FROM {} s WHERE s.id={RECORD_ID}{extra})",
                kind.table()
            )
        })
        .collect::<Vec<_>>()
        .join(" OR ")
}

/// `purchasedCapabilityPredicate("s.company_id", "people.payroll",
/// "history", "payroll_source_clock.now_ms")` rendered by the
/// Commercial owner planner (byte-exact, no binds). The hardcoded
/// code-owned expressions always plan; the `FALSE` fallback fails
/// closed if the planner ever declines.
fn purchase_predicate() -> String {
    let values = [
        json!("s.company_id"),
        json!("people.payroll"),
        json!("history"),
        json!(CLOCK_EXPR),
    ];
    match plan_dynamic(PURCHASE_CAPABILITY_PREDICATE_EVAL, &values) {
        Some((sql, _)) => sql,
        None => "FALSE".to_owned(),
    }
}

/// Retained `authority(actor, company, branch, department, permission)`
/// render (TS lines 20-25): `(SELECT <assignment> FROM (SELECT
/// <company> company_id,<branch> branch_id,<department> department_id)
/// payroll_actor_scope) AND (?::text IS NULL OR <branch>=?) AND
/// (?::text IS NULL OR <department>=?)` with binds `[assignment, user,
/// role, branch, branch, department, department]`, or literal `FALSE`
/// with no binds when the permission is mapped and not held. A `None`
/// permission renders the generic assignment-exists form (any active
/// role row), exactly as the retained employee self-service branch.
fn authority(
    actor: &PayrollRecordScopeActor,
    company: &str,
    branch: &str,
    department: &str,
    permission: Option<&str>,
) -> (String, Vec<Option<String>>) {
    if let Some(permission) = permission {
        if !actor.has_permission(permission) {
            return ("FALSE".to_owned(), Vec::new());
        }
    }
    let assignment = match permission {
        Some(permission) => format!(
            "EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=payroll_actor_scope.company_id\n    AND iam_assignment_active(g.id,{CLOCK_SQL})\n    AND iam_principal_active(g.user_id,g.company_id,{CLOCK_SQL})\n    AND iam_role_allows(g.role,g.company_id,'{permission}')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=payroll_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=payroll_actor_scope.department_id))"
        ),
        None => format!(
            "EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=payroll_actor_scope.company_id AND iam_assignment_active(g.id,{CLOCK_SQL}) AND iam_principal_active(g.user_id,g.company_id,{CLOCK_SQL}) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active') AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=payroll_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=payroll_actor_scope.department_id))"
        ),
    };
    let where_sql = format!(
        "(SELECT {assignment} FROM (SELECT {company} company_id,{branch} branch_id,{department} department_id) payroll_actor_scope) AND (?::text IS NULL OR {branch}=?) AND (?::text IS NULL OR {department}=?)"
    );
    let binds = vec![
        Some(actor.assignment_id.clone()),
        Some(actor.user_id.clone()),
        Some(actor.role.clone()),
        actor.branch_id.clone(),
        actor.branch_id.clone(),
        actor.department_id.clone(),
        actor.department_id.clone(),
    ];
    (where_sql, binds)
}

/// Retained `companyAuthority` (TS lines 26-28): a branch- or
/// department-scoped actor gets literal `FALSE`; otherwise the
/// company-wide authority over `NULL::text` branch/department.
fn company_authority(
    actor: &PayrollRecordScopeActor,
    company: &str,
    permission: &str,
) -> (String, Vec<Option<String>>) {
    if actor.scoped() {
        return ("FALSE".to_owned(), Vec::new());
    }
    authority(actor, company, "NULL::text", "NULL::text", Some(permission))
}

/// Retained `sourceQuery(actor, kind, RECORD_ID, RECORD_COMPANY, true)`
/// (TS lines 29-46): one clocked per-kind visible-source SELECT with
/// its policy and the people.payroll history purchase predicate.
fn source_query(actor: &PayrollRecordScopeActor, kind: Kind) -> (String, Vec<Option<String>>) {
    source_query_at(actor, kind, RECORD_ID, RECORD_COMPANY, true)
}

/// Retained `sourceQuery(actor, kind, id, company, purchased)` (TS
/// lines 29-46): the per-kind visible-source SELECT over the given
/// id/company expressions, ending in the history purchase predicate
/// when `purchased`, else literal `TRUE` (the point-gate form).
fn source_query_at(
    actor: &PayrollRecordScopeActor,
    kind: Kind,
    id: &str,
    company: &str,
    purchased: bool,
) -> (String, Vec<Option<String>>) {
    let (from, target, extra, policy, binds) = match kind {
        Kind::Run => {
            let (policy, binds) = company_authority(actor, "s.company_id", "payroll.read");
            ("hr_payroll_runs s".to_owned(), "s.id", "", policy, binds)
        }
        Kind::Correction => {
            let (policy, binds) = company_authority(actor, "s.company_id", "payroll.read");
            (
                "hr_payroll_corrections s JOIN hr_payroll_runs r ON r.id=s.run_id AND r.company_id=s.company_id".to_owned(),
                "s.run_id",
                "",
                policy,
                binds,
            )
        }
        Kind::Advance => {
            let (self_where, self_binds) = authority(
                actor,
                "s.company_id",
                "payroll_engagement.branch_id",
                "payroll_engagement.department_id",
                None,
            );
            let (privileged_where, privileged_binds) =
                company_authority(actor, "s.company_id", "payroll.read");
            let mut binds = vec![Some(actor.user_id.clone())];
            binds.extend(self_binds);
            binds.extend(privileged_binds);
            (
                "hr_payroll_advances s JOIN hr_engagements payroll_engagement ON payroll_engagement.id=s.engagement_id AND payroll_engagement.company_id=s.company_id JOIN hr_people p ON p.id=s.person_id AND p.id=payroll_engagement.person_id AND p.company_id=s.company_id".to_owned(),
                "s.id",
                "",
                format!("((p.user_id=? AND {self_where}) OR ({privileged_where}))"),
                binds,
            )
        }
        Kind::FinalPay => {
            let (documents_where, documents_binds) =
                company_authority(actor, "s.company_id", "payroll.documents.read");
            let (preparer_where, preparer_binds) =
                company_authority(actor, "s.company_id", "payroll.prepare");
            let mut binds = vec![
                Some(actor.user_id.clone()),
                Some(actor.user_id.clone()),
            ];
            binds.extend(documents_binds);
            binds.extend(preparer_binds);
            (
                "hr_payroll_final_pay_preparations s JOIN people_preparation_tasks t ON t.id=s.task_id AND t.company_id=s.company_id JOIN hr_engagements e ON e.id=s.engagement_id AND e.company_id=s.company_id JOIN hr_payroll_runs r ON r.id=s.run_id AND r.company_id=s.company_id".to_owned(),
                "s.id",
                "",
                format!(
                    "t.clearance_type='payroll' AND (t.assignee_id=? OR t.completed_by=?) AND {documents_where} AND {preparer_where}"
                ),
                binds,
            )
        }
        Kind::Payment => {
            let (policy, binds) =
                company_authority(actor, "s.company_id", "payroll.payment.read");
            (
                "hr_payment_batches s JOIN hr_payroll_runs r ON r.id=s.source_id AND r.company_id=s.company_id".to_owned(),
                "s.id",
                " AND s.source_type='payroll'",
                policy,
                binds,
            )
        }
    };
    let purchase = if purchased {
        purchase_predicate()
    } else {
        "TRUE".to_owned()
    };
    let sql = format!(
        "SELECT {target} target_id FROM {from} CROSS JOIN payroll_source_clock WHERE s.id={id} AND s.company_id={company}{extra} AND ({policy}) AND {purchase}"
    );
    (sql, binds)
}

/// Retained `visible(actor, allKinds, RECORD_ID, RECORD_COMPANY, true)`
/// (TS lines 47-50): the materialized-clock CTE over the per-kind
/// UNION ALL, binds concatenated in kind order.
fn visible(actor: &PayrollRecordScopeActor) -> (String, Vec<Option<String>>) {
    let mut queries = Vec::new();
    let mut binds = Vec::new();
    for kind in KINDS {
        let (sql, args) = source_query(actor, kind);
        queries.push(sql);
        binds.extend(args);
    }
    (
        format!(
            "WITH payroll_source_clock AS MATERIALIZED {CLOCK_NOW_MS} {}",
            queries.join(" UNION ALL ")
        ),
        binds,
    )
}

/// Records-surface Payroll read-scope fragment for `workspace_records`
/// rows: `(NOT (module_id='people_payroll' AND ({actualSource})) OR
/// EXISTS({visible}))`. Placeholder (`?`) order equals the returned
/// bind order: per kind (run, correction, advance, final-pay, payment)
/// the policy binds in source-query order.
pub fn payroll_source_read_scope_base_records(
    actor: &PayrollRecordScopeActor,
) -> (String, Vec<Option<String>>) {
    let (visible_sql, binds) = visible(actor);
    let sql = format!(
        "(NOT (module_id='people_payroll' AND ({})) OR EXISTS({visible_sql}))",
        actual_source()
    );
    (sql, binds)
}

/// Point-record Payroll read fragment for `requirePayrollWorkspaceRecordRead`
/// (retained TS `adapters/record-purchases.ts` lines 74-79): the
/// `people_payroll_rd_payroll_record_allowed_read_{auth,denied}_frag`
/// kind, the full bind assembly `[id, company, ...run, ...correction,
/// ...advance, ...final-pay, ...payment]`, and the runtime predicate
/// (advance/final-pay/payment JOIN `UNION ALL`, purchased `false` so
/// each arm ends `AND TRUE`) the caller splices at
/// `__ERPX_PURCHASE_FRAGMENT__` via `assembled_fragment_read`.
///
/// `readAuth` is `!branchId && !departmentId && hasPermission(
/// "payroll.read")`. The run/correction binds are the companyAuthority
/// 7-bind forms under `readAuth` and empty otherwise — the exact
/// condition the auth/denied templates bake in — so concatenating the
/// `companyAuthority` binds yields the template placeholder count for
/// either variant. The Expense delegate probe
/// (`people_payroll_rd_expense_record_claim_id`) stays with the
/// caller, which runs it before this gate exactly as retained.
pub fn payroll_record_read_frag(
    actor: &PayrollRecordScopeActor,
    id: &str,
) -> (&'static str, Vec<Value>, String) {
    let read_auth = !actor.scoped() && actor.has_permission("payroll.read");
    let kind = if read_auth {
        RD_PAYROLL_RECORD_ALLOWED_READ_AUTH_FRAG
    } else {
        RD_PAYROLL_RECORD_ALLOWED_READ_DENIED_FRAG
    };
    let point_id = "payroll_input.id";
    let point_company = "payroll_input.company_id";
    let (_, run_binds) = source_query_at(actor, Kind::Run, point_id, point_company, false);
    let (_, correction_binds) =
        source_query_at(actor, Kind::Correction, point_id, point_company, false);
    let mut fragment_sqls = Vec::new();
    let mut fragment_binds = Vec::new();
    for fragment_kind in [Kind::Advance, Kind::FinalPay, Kind::Payment] {
        let (sql, binds) = source_query_at(actor, fragment_kind, point_id, point_company, false);
        fragment_sqls.push(sql);
        fragment_binds.extend(binds);
    }
    let mut binds = vec![Some(id.to_owned()), Some(actor.company_id.clone())];
    binds.extend(run_binds);
    binds.extend(correction_binds);
    binds.extend(fragment_binds);
    let values = binds
        .into_iter()
        .map(|bind| bind.map_or(Value::Null, Value::String))
        .collect();
    (kind, values, fragment_sqls.join(" UNION ALL "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(
        permissions: &[&str],
        branch_id: Option<&str>,
        department_id: Option<&str>,
    ) -> PayrollRecordScopeActor {
        PayrollRecordScopeActor {
            company_id: "company".into(),
            branch_id: branch_id.map(str::to_owned),
            department_id: department_id.map(str::to_owned),
            assignment_id: "assignment-1".into(),
            user_id: "user-1".into(),
            role: "payroll_role".into(),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    fn full() -> PayrollRecordScopeActor {
        actor(
            &[
                "payroll.read",
                "payroll.payment.read",
                "payroll.documents.read",
                "payroll.prepare",
            ],
            None,
            None,
        )
    }

    #[test]
    fn not_actual_shape_and_visible_clock() {
        let (sql, _) = payroll_source_read_scope_base_records(&full());
        assert!(
            sql.starts_with("(NOT (module_id='people_payroll' AND (EXISTS(SELECT 1 FROM hr_payroll_runs s WHERE s.id=workspace_records.id) OR EXISTS(SELECT 1 FROM hr_payroll_corrections s WHERE s.id=workspace_records.id) OR EXISTS(SELECT 1 FROM hr_payroll_advances s WHERE s.id=workspace_records.id) OR EXISTS(SELECT 1 FROM hr_payroll_final_pay_preparations s WHERE s.id=workspace_records.id) OR EXISTS(SELECT 1 FROM hr_payment_batches s WHERE s.id=workspace_records.id AND s.source_type='payroll'))) OR EXISTS(WITH payroll_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT s.id target_id FROM hr_payroll_runs s CROSS JOIN payroll_source_clock WHERE s.id=workspace_records.id AND s.company_id=workspace_records.company_id AND ("),
            "shape: {}",
            &sql[..sql.len().min(240)]
        );
        assert!(sql.ends_with("))"));
        for needle in [
            "SELECT s.run_id target_id FROM hr_payroll_corrections s JOIN hr_payroll_runs r ON r.id=s.run_id",
            "FROM hr_payroll_advances s JOIN hr_engagements payroll_engagement",
            "JOIN hr_people p ON p.id=s.person_id AND p.id=payroll_engagement.person_id",
            "FROM hr_payroll_final_pay_preparations s JOIN people_preparation_tasks t ON t.id=s.task_id",
            "t.clearance_type='payroll' AND (t.assignee_id=? OR t.completed_by=?)",
            "FROM hr_payment_batches s JOIN hr_payroll_runs r ON r.id=s.source_id",
            "s.company_id=workspace_records.company_id AND s.source_type='payroll'",
            "purchase.package_id='people-payroll'",
            "parent.package_id='people'",
            "company_package_history_rights",
        ] {
            assert!(sql.contains(needle), "missing {needle}");
        }
        assert_eq!(sql.matches(" UNION ALL ").count(), 4);
    }

    #[test]
    fn placeholders_match_binds_for_each_permission_branch() {
        // (actor, expected bind total, permission literals present)
        let cases: Vec<(PayrollRecordScopeActor, usize, Vec<&str>)> = vec![
            // run 7 + correction 7 + advance 1+7+7 + final-pay 2+7+7 + payment 7
            (full(), 52, vec![
                "'payroll.read'",
                "'payroll.payment.read'",
                "'payroll.documents.read'",
                "'payroll.prepare'",
            ]),
            // advance self 1+7 + final-pay assignee/completed_by 2; rest FALSE
            (actor(&[], None, None), 10, vec![]),
            // branch-scoped: company policies FALSE; advance self still binds
            (
                actor(
                    &[
                        "payroll.read",
                        "payroll.payment.read",
                        "payroll.documents.read",
                        "payroll.prepare",
                    ],
                    Some("branch-1"),
                    None,
                ),
                10,
                vec![],
            ),
            // department-scoped reads as scoped too
            (
                actor(&["payroll.read"], None, Some("dept-1")),
                10,
                vec![],
            ),
            // run 7 + correction 7 + advance 1+7+7 + final-pay 2 + payment 7
            (
                actor(&["payroll.read", "payroll.payment.read"], None, None),
                38,
                vec!["'payroll.read'", "'payroll.payment.read'"],
            ),
        ];
        for (who, expected, present) in &cases {
            let (sql, binds) = payroll_source_read_scope_base_records(who);
            assert_eq!(
                sql.matches('?').count(),
                binds.len(),
                "branch perms={:?} branch={:?} dept={:?}",
                who.permissions,
                who.branch_id,
                who.department_id
            );
            assert_eq!(binds.len(), *expected, "perms={:?}", who.permissions);
            for permission in present {
                assert!(sql.contains(permission), "missing {permission}");
            }
            // Advance self-service keeps the generic (permission-free) form.
            assert!(sql.contains("FROM iam_roles role WHERE role.id=g.role"));
        }
        // Denied branches render FALSE and carry no iam_role_allows calls
        // for the unheld permissions.
        let (sql, _) = payroll_source_read_scope_base_records(&actor(&[], None, None));
        assert!(sql.contains("AND (FALSE) AND"));
        assert!(!sql.contains("iam_role_allows"));
        let (sql, _) = payroll_source_read_scope_base_records(&actor(
            &["payroll.read", "payroll.payment.read"],
            None,
            None,
        ));
        assert!(!sql.contains("'payroll.documents.read'"));
        assert!(!sql.contains("'payroll.prepare'"));
        assert_eq!(
            sql.matches("iam_role_allows(g.role,g.company_id,'payroll.read')")
                .count(),
            3
        );
    }

    #[test]
    fn bind_order_is_kind_then_policy_order() {
        let (sql, binds) = payroll_source_read_scope_base_records(&full());
        // Run company authority: assignment, user, role, branch x2, dept x2.
        assert_eq!(binds[0], Some("assignment-1".to_owned()));
        assert_eq!(binds[1], Some("user-1".to_owned()));
        assert_eq!(binds[2], Some("payroll_role".to_owned()));
        assert_eq!(binds[3], None);
        assert_eq!(binds[6], None);
        // Correction repeats the same 7 at offset 7.
        assert_eq!(binds[7], Some("assignment-1".to_owned()));
        // Advance at offset 14: person user bind, then self authority.
        assert_eq!(binds[14], Some("user-1".to_owned()));
        assert_eq!(binds[15], Some("assignment-1".to_owned()));
        // Final-pay at offset 29 (14+15): assignee, completed_by, documents...
        assert_eq!(binds[29], Some("user-1".to_owned()));
        assert_eq!(binds[30], Some("user-1".to_owned()));
        assert_eq!(binds[31], Some("assignment-1".to_owned()));
        // Payment is the last 7.
        assert_eq!(binds[45], Some("assignment-1".to_owned()));
        assert_eq!(binds.len(), 52);
        assert_eq!(sql.matches('?').count(), 52);
        // Branch-scoped actor: advance self binds carry the branch twice.
        let scoped = actor(&[], Some("branch-1"), Some("dept-1"));
        let (_, binds) = payroll_source_read_scope_base_records(&scoped);
        assert_eq!(binds[0], Some("user-1".to_owned()));
        assert_eq!(binds[1], Some("assignment-1".to_owned()));
        assert_eq!(binds[4], Some("branch-1".to_owned()));
        assert_eq!(binds[5], Some("branch-1".to_owned()));
        assert_eq!(binds[6], Some("dept-1".to_owned()));
        assert_eq!(binds[7], Some("dept-1".to_owned()));
    }

    #[test]
    fn payroll_record_read_frag_auth_binds_and_predicate() {
        let (kind, values, predicate) = payroll_record_read_frag(&full(), "record-1");
        assert_eq!(kind, "people_payroll_rd_payroll_record_allowed_read_auth_frag");
        // id, company + run 7 + correction 7 + advance 15 + final-pay 16 + payment 7.
        assert_eq!(values.len(), 54);
        assert_eq!(values[0], Value::String("record-1".to_owned()));
        assert_eq!(values[1], Value::String("company".to_owned()));
        assert_eq!(values[2], Value::String("assignment-1".to_owned()));
        assert_eq!(values[9], Value::String("assignment-1".to_owned()));
        // Advance fragment starts at 16: person user, then self authority.
        assert_eq!(values[16], Value::String("user-1".to_owned()));
        assert_eq!(values[17], Value::String("assignment-1".to_owned()));
        // Final-pay at 31: assignee, completed_by, documents authority.
        assert_eq!(values[31], Value::String("user-1".to_owned()));
        assert_eq!(values[32], Value::String("user-1".to_owned()));
        assert_eq!(values[33], Value::String("assignment-1".to_owned()));
        // Payment is the last 7, starting at 47.
        assert_eq!(values[47], Value::String("assignment-1".to_owned()));
        assert_eq!(predicate.matches(" UNION ALL ").count(), 2);
        assert!(predicate.starts_with(
            "SELECT s.id target_id FROM hr_payroll_advances s JOIN hr_engagements payroll_engagement"
        ));
        for needle in [
            "JOIN hr_people p ON p.id=s.person_id AND p.id=payroll_engagement.person_id",
            "payroll_engagement.branch_id",
            "FROM hr_payroll_final_pay_preparations s JOIN people_preparation_tasks t ON t.id=s.task_id",
            "t.clearance_type='payroll' AND (t.assignee_id=? OR t.completed_by=?)",
            "FROM hr_payment_batches s JOIN hr_payroll_runs r ON r.id=s.source_id",
            "s.id=payroll_input.id AND s.company_id=payroll_input.company_id",
            "s.source_type='payroll'",
            "AND TRUE",
        ] {
            assert!(predicate.contains(needle), "missing {needle}");
        }
        assert!(!predicate.contains("workspace_records"));
        assert!(!predicate.contains("purchase.package_id"));
        let assembled = crate::public::native_read_sql::assembled_fragment_read(kind, &predicate)
            .expect("fragment kind")
            .expect("assemble");
        assert_eq!(assembled.matches('?').count(), values.len());
        assert!(!assembled.contains(crate::public::native_read_sql::FRAGMENT_MARKER));
    }

    #[test]
    fn payroll_record_read_frag_auth_minimal_perms() {
        let (kind, values, predicate) =
            payroll_record_read_frag(&actor(&["payroll.read"], None, None), "record-1");
        assert_eq!(kind, "people_payroll_rd_payroll_record_allowed_read_auth_frag");
        // id, company + run 7 + correction 7 + advance 15 + final-pay 2 + payment 0.
        assert_eq!(values.len(), 33);
        assert!(predicate.contains("AND FALSE AND FALSE"));
        assert_eq!(
            predicate
                .matches("iam_role_allows(g.role,g.company_id,'payroll.read')")
                .count(),
            1
        );
        let assembled = crate::adapters::native_read_sql::assembled_fragment_read(kind, &predicate)
            .expect("fragment kind")
            .expect("assemble");
        assert_eq!(assembled.matches('?').count(), values.len());
    }

    #[test]
    fn payroll_record_read_frag_denied_binds() {
        // No payroll.read: run/correction templates bake FALSE (no binds);
        // fragment binds remain: advance 1+7, final-pay 2, payment 0.
        let (kind, values, predicate) =
            payroll_record_read_frag(&actor(&[], None, None), "record-1");
        assert_eq!(kind, "people_payroll_rd_payroll_record_allowed_read_denied_frag");
        assert_eq!(values.len(), 12);
        assert_eq!(values[0], Value::String("record-1".to_owned()));
        assert_eq!(values[1], Value::String("company".to_owned()));
        assert_eq!(values[2], Value::String("user-1".to_owned()));
        assert_eq!(values[3], Value::String("assignment-1".to_owned()));
        assert!(predicate.contains("FROM iam_roles role WHERE role.id=g.role"));
        assert!(predicate.contains("AND FALSE AND FALSE"));
        let assembled = crate::adapters::native_read_sql::assembled_fragment_read(kind, &predicate)
            .expect("fragment kind")
            .expect("assemble");
        assert_eq!(assembled.matches('?').count(), values.len());

        // Branch-scoped full-permission actor is denied the same way, with
        // no permission-gated authority left in the predicate at all.
        let scoped = actor(
            &[
                "payroll.read",
                "payroll.payment.read",
                "payroll.documents.read",
                "payroll.prepare",
            ],
            Some("branch-1"),
            None,
        );
        let (kind, values, predicate) = payroll_record_read_frag(&scoped, "record-1");
        assert_eq!(kind, "people_payroll_rd_payroll_record_allowed_read_denied_frag");
        assert_eq!(values.len(), 12);
        assert!(!predicate.contains("iam_role_allows"));

        // Denied for payroll.read but holding the fragment permissions:
        // advance 8 + final-pay 16 + payment 7, still the denied template.
        let (kind, values, _) = payroll_record_read_frag(
            &actor(
                &["payroll.payment.read", "payroll.documents.read", "payroll.prepare"],
                None,
                None,
            ),
            "record-1",
        );
        assert_eq!(kind, "people_payroll_rd_payroll_record_allowed_read_denied_frag");
        assert_eq!(values.len(), 33);
    }

    #[test]
    fn payroll_record_read_frag_expense_claim_kind_public() {
        let statement =
            crate::public::native_read_sql::read_statement(
                crate::public::native_read_sql::RD_EXPENSE_RECORD_CLAIM_ID,
            )
            .expect("expense claim read kind");
        assert_eq!(statement.kind, "people_payroll_rd_expense_record_claim_id");
        assert_eq!(statement.bind_count, 2);
        assert!(statement.sql.contains("finance_expenses"));
    }
}
