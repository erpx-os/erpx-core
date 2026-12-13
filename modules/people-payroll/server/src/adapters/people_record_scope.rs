//! Owner-local People records-surface read scope (records B4).
//!
//! Rust port of the records-surface branch of the retained TypeScript
//! `peopleSourceReadScope` (`adapters/record-purchases.ts` lines
//! 109-111, over `baseSourceQuery` / `baseVisible` / `baseActual` at
//! lines 84-106 and the shared `authority` at lines 20-25):
//! `(NOT(module_id='people_payroll' AND ({baseActual})) OR
//! EXISTS({visible}))` where `baseActual` is the per-kind
//! source-exists OR-chain (`ppRd28SourceExistsByIdSql` over
//! hr_people / hr_engagements / hr_compensation_revisions /
//! people_lifecycle_cases / people_preparation_tasks, clearance
//! adding `s.clearance_type IS NOT NULL`, matching the registered
//! `RD_PEOPLE_RECORD_ACTUAL` kind) and `visible` is the
//! `people_source_clock`-clocked per-kind UNION ALL: person /
//! engagement / lifecycle under `people.manage`, compensation under
//! `people.compensation.read` OR `people.compensation.payroll`,
//! clearance under assignee-or-completed_by AND a per-clearance-type
//! authority (hr `people.manage`, handover/equipment permission-free,
//! directory `iam.directory.manage`, payroll `payroll.prepare`,
//! finance `finance.write`; the last three deny branch/department
//! scoped actors outright). Each arm is ANDed with its history
//! purchased-capability predicate (`people.directory`, or
//! `people.lifecycle` for lifecycle/clearance) rendered by the
//! Commercial owner (`plan_dynamic`
//! `purchase.capability-predicate-eval`).
//!
//! Scope limits: this renders only the enforced-mode records
//! fragment with the retained non-work policies (`work=false`). The
//! retained non-enforced `TRUE` branch (TS lines 110-111 head), the
//! staff/inbox clearance branch (lines 112-113), and the work-surface
//! clearance/lifecycle variants (lines 99-101 `work=true` arms) stay
//! with the caller. The `requirePeopleWorkspaceRecordRead` point
//! gate (lines 115-119) is rendered by [`people_record_read_frag`]:
//! the caller gates module/mode/actual and splices the returned
//! runtime predicate into the registered fragment template.

use crate::adapters::native_read_sql::{
    RD_PEOPLE_RECORD_ALLOWED_MANAGE_AUTH_ENFORCED_FRAG,
    RD_PEOPLE_RECORD_ALLOWED_MANAGE_AUTH_OTHER_FRAG,
    RD_PEOPLE_RECORD_ALLOWED_MANAGE_DENIED_ENFORCED_FRAG,
    RD_PEOPLE_RECORD_ALLOWED_MANAGE_DENIED_OTHER_FRAG,
};
use erpx_commercial_server::public::owner_read::{
    PURCHASE_CAPABILITY_PREDICATE_EVAL, plan_dynamic,
};
use serde_json::{Value, json};

const CLOCK_NOW_MS: &str =
    "(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)";
const CLOCK_SQL: &str = "floor(extract(epoch FROM clock_timestamp())*1000)::bigint";
const CLOCK_EXPR: &str = "people_source_clock.now_ms";
const RECORD_ID: &str = "workspace_records.id";
const RECORD_COMPANY: &str = "workspace_records.company_id";

/// The actor facts the retained scope binds (assignment triplet +
/// scope + permissions), projected by the binding from its authorized
/// work context. `company_id` is carried for the composition binding;
/// the rendered company expressions stay `workspace_records.company_id`
/// / the per-kind owner-company expression, exactly as retained.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeopleRecordScopeActor {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub assignment_id: String,
    pub user_id: String,
    pub role: String,
    pub permissions: Vec<String>,
}

impl PeopleRecordScopeActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    fn scoped(&self) -> bool {
        self.branch_id.is_some() || self.department_id.is_some()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Person,
    Engagement,
    Compensation,
    Lifecycle,
    Clearance,
}

const KINDS: [Kind; 5] = [
    Kind::Person,
    Kind::Engagement,
    Kind::Compensation,
    Kind::Lifecycle,
    Kind::Clearance,
];

impl Kind {
    fn table(self) -> &'static str {
        match self {
            Self::Person => "hr_people",
            Self::Engagement => "hr_engagements",
            Self::Compensation => "hr_compensation_revisions",
            Self::Lifecycle => "people_lifecycle_cases",
            Self::Clearance => "people_preparation_tasks",
        }
    }

    fn capability(self) -> &'static str {
        match self {
            Self::Lifecycle | Self::Clearance => "people.lifecycle",
            Self::Person | Self::Engagement | Self::Compensation => "people.directory",
        }
    }
}

/// Retained `baseActual(id)`: per-kind source-exists OR-chain in
/// tables-map insertion order, clearance adding its type predicate.
fn actual_source() -> String {
    KINDS
        .iter()
        .map(|kind| {
            let extra = if *kind == Kind::Clearance {
                " AND s.clearance_type IS NOT NULL"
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

/// `purchasedCapabilityPredicate(ownerCompany, capability, "history",
/// "people_source_clock.now_ms")` rendered by the Commercial owner
/// planner (byte-exact, no binds). The hardcoded code-owned
/// expressions always plan; the `FALSE` fallback fails closed if the
/// planner ever declines.
fn purchase_predicate(owner_company: &str, capability: &str) -> String {
    let values = [
        json!(owner_company),
        json!(capability),
        json!("history"),
        json!(CLOCK_EXPR),
    ];
    match plan_dynamic(PURCHASE_CAPABILITY_PREDICATE_EVAL, &values) {
        Some((sql, _)) => sql,
        None => "FALSE".to_owned(),
    }
}

/// Retained `authority(actor, company, branch, department,
/// permission)` render (TS lines 20-25, shared with the payroll
/// scope): `(SELECT <assignment> FROM (SELECT <company> company_id,
/// <branch> branch_id,<department> department_id)
/// payroll_actor_scope) AND (?::text IS NULL OR <branch>=?) AND
/// (?::text IS NULL OR <department>=?)` with binds `[assignment,
/// user, role, branch, branch, department, department]`, or literal
/// `FALSE` with no binds when the permission is mapped and not held.
/// A `None` permission renders the generic assignment-exists form
/// (any active role row), exactly as retained.
fn authority(
    actor: &PeopleRecordScopeActor,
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

/// Retained `baseSourceQuery(actor, kind, id, company, purchased,
/// false)` (TS lines 88-105): one clocked per-kind visible-source
/// SELECT with its policy and, when `purchased`, the history
/// purchase predicate over the owner company (`TRUE` otherwise).
fn base_source_query(
    actor: &PeopleRecordScopeActor,
    kind: Kind,
    id: &str,
    company: &str,
    purchased: bool,
) -> (String, Vec<Option<String>>) {
    let from = match kind {
        Kind::Person => format!(
            "{} s LEFT JOIN LATERAL(SELECT x.branch_id,x.department_id FROM hr_engagements x WHERE x.person_id=s.id AND x.company_id=s.company_id ORDER BY CASE WHEN x.status IN ('active','onboarding','suspended') THEN 0 ELSE 1 END,x.start_date DESC,x.id LIMIT 1) people_engagement ON TRUE",
            kind.table()
        ),
        Kind::Engagement => format!("{} s", kind.table()),
        Kind::Compensation => format!(
            "{} s JOIN hr_engagements people_engagement ON people_engagement.id=s.engagement_id",
            kind.table()
        ),
        Kind::Lifecycle => format!(
            "{} s JOIN hr_engagements people_engagement ON people_engagement.id=s.engagement_id AND people_engagement.company_id=s.company_id",
            kind.table()
        ),
        Kind::Clearance => format!(
            "{} s JOIN people_lifecycle_cases c ON c.id=s.case_id AND c.company_id=s.company_id JOIN hr_engagements people_engagement ON people_engagement.id=c.engagement_id AND people_engagement.company_id=c.company_id",
            kind.table()
        ),
    };
    let (branch, department) = if kind == Kind::Engagement {
        ("s.branch_id", "s.department_id")
    } else {
        (
            "people_engagement.branch_id",
            "people_engagement.department_id",
        )
    };
    let owner_company = if kind == Kind::Compensation {
        "people_engagement.company_id"
    } else {
        "s.company_id"
    };
    let (policy, binds) = match kind {
        Kind::Compensation => {
            let (reader_where, reader_binds) =
                authority(actor, owner_company, branch, department, Some("people.compensation.read"));
            let (payroll_where, payroll_binds) = authority(
                actor,
                owner_company,
                branch,
                department,
                Some("people.compensation.payroll"),
            );
            let mut binds = reader_binds;
            binds.extend(payroll_binds);
            (
                format!("(({reader_where}) OR ({payroll_where}))"),
                binds,
            )
        }
        Kind::Clearance => {
            const REQUIRED: [(&str, Option<&str>); 6] = [
                ("hr", Some("people.manage")),
                ("handover", None),
                ("equipment", None),
                ("directory", Some("iam.directory.manage")),
                ("payroll", Some("payroll.prepare")),
                ("finance", Some("finance.write")),
            ];
            let mut scope_wheres = Vec::new();
            let mut binds = vec![
                Some(actor.user_id.clone()),
                Some(actor.user_id.clone()),
            ];
            for (clearance_type, permission) in REQUIRED {
                let scoped_denied = actor.scoped()
                    && matches!(clearance_type, "payroll" | "finance" | "directory");
                let (access_where, access_binds) = if scoped_denied {
                    ("FALSE".to_owned(), Vec::new())
                } else {
                    authority(actor, owner_company, branch, department, permission)
                };
                scope_wheres.push(format!(
                    "(s.clearance_type='{clearance_type}' AND {access_where})"
                ));
                binds.extend(access_binds);
            }
            (
                format!(
                    "s.clearance_type IS NOT NULL AND (s.assignee_id=? OR s.completed_by=?) AND ({})",
                    scope_wheres.join(" OR ")
                ),
                binds,
            )
        }
        _ => authority(actor, owner_company, branch, department, Some("people.manage")),
    };
    let purchase = if purchased {
        purchase_predicate(owner_company, kind.capability())
    } else {
        "TRUE".to_owned()
    };
    let sql = format!(
        "SELECT s.id target_id FROM {from} CROSS JOIN people_source_clock WHERE s.id={id} AND {owner_company}={company} AND ({policy}) AND {purchase}"
    );
    (sql, binds)
}

/// Retained `baseVisible(actor, baseKinds, RECORD_ID, RECORD_COMPANY,
/// true)` (TS line 106): the materialized-clock CTE over the
/// per-kind UNION ALL, binds concatenated in kind order. The retained
/// template splices the clock with no space after `MATERIALIZED`.
fn visible(actor: &PeopleRecordScopeActor) -> (String, Vec<Option<String>>) {
    let mut queries = Vec::new();
    let mut binds = Vec::new();
    for kind in KINDS {
        let (sql, args) = base_source_query(actor, kind, RECORD_ID, RECORD_COMPANY, true);
        queries.push(sql);
        binds.extend(args);
    }
    (
        format!(
            "WITH people_source_clock AS MATERIALIZED{CLOCK_NOW_MS} {}",
            queries.join(" UNION ALL ")
        ),
        binds,
    )
}

/// Records-surface People read-scope fragment for `workspace_records`
/// rows: `(NOT(module_id='people_payroll' AND ({baseActual})) OR
/// EXISTS({visible}))`. Placeholder (`?`) order equals the returned
/// bind order: per kind (person, engagement, compensation,
/// lifecycle, clearance) the policy binds in source-query order.
pub fn people_source_read_scope_records(
    actor: &PeopleRecordScopeActor,
) -> (String, Vec<Option<String>>) {
    let (visible_sql, binds) = visible(actor);
    let sql = format!(
        "(NOT(module_id='people_payroll' AND ({})) OR EXISTS({visible_sql}))",
        actual_source()
    );
    (sql, binds)
}

/// Scope binds as read-envelope values (`None` branch/department
/// binds become JSON null, exactly as retained).
fn value_binds(binds: Vec<Option<String>>) -> Vec<Value> {
    binds
        .into_iter()
        .map(|bind| match bind {
            Some(bind) => Value::String(bind),
            None => Value::Null,
        })
        .collect()
}

/// Point-gate fragment for `requirePeopleWorkspaceRecordRead`
/// (TS lines 115-119): the registered kind for the (`people.manage`
/// held, `purchased_people`) dimensions, the exact retained bind
/// list `[record_id, company_id, ...person, ...engagement,
/// ...compensation, ...lifecycle, ...clearance]`, and the
/// compensation/lifecycle/clearance `UNION ALL` runtime predicate
/// over `people_input.id` / `people_input.company_id` with the
/// `work=false` policies. Person/engagement arms (and their binds)
/// are already baked into each registered template (16 binds
/// authorized, 2 denied); only their binds are returned here. The
/// caller splices the returned predicate via
/// `assembled_fragment_read` (native-read `runtimePredicate`).
pub fn people_record_read_frag(
    actor: &PeopleRecordScopeActor,
    record_id: &str,
    purchased_people: bool,
) -> (&'static str, Vec<Value>, String) {
    let kind = match (actor.has_permission("people.manage"), purchased_people) {
        (true, true) => RD_PEOPLE_RECORD_ALLOWED_MANAGE_AUTH_ENFORCED_FRAG,
        (true, false) => RD_PEOPLE_RECORD_ALLOWED_MANAGE_AUTH_OTHER_FRAG,
        (false, true) => RD_PEOPLE_RECORD_ALLOWED_MANAGE_DENIED_ENFORCED_FRAG,
        (false, false) => RD_PEOPLE_RECORD_ALLOWED_MANAGE_DENIED_OTHER_FRAG,
    };
    let input_id = "people_input.id";
    let input_company = "people_input.company_id";
    let mut values = vec![
        Value::String(record_id.to_owned()),
        Value::String(actor.company_id.clone()),
    ];
    // Template-baked arms: retained binds only, SQL discarded.
    for template_kind in [Kind::Person, Kind::Engagement] {
        let (_, binds) = base_source_query(
            actor,
            template_kind,
            input_id,
            input_company,
            purchased_people,
        );
        values.extend(value_binds(binds));
    }
    let mut fragments = Vec::new();
    for frag_kind in [Kind::Compensation, Kind::Lifecycle, Kind::Clearance] {
        let (sql, binds) = base_source_query(
            actor,
            frag_kind,
            input_id,
            input_company,
            purchased_people,
        );
        fragments.push(sql);
        values.extend(value_binds(binds));
    }
    (kind, values, fragments.join(" UNION ALL "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_read_sql::{
        RD_PEOPLE_RECORD_ALLOWED_MANAGE_AUTH_ENFORCED_FRAG as AUTH_ENFORCED,
        RD_PEOPLE_RECORD_ALLOWED_MANAGE_AUTH_OTHER_FRAG as AUTH_OTHER,
        RD_PEOPLE_RECORD_ALLOWED_MANAGE_DENIED_ENFORCED_FRAG as DENIED_ENFORCED,
        RD_PEOPLE_RECORD_ALLOWED_MANAGE_DENIED_OTHER_FRAG as DENIED_OTHER, assembled_fragment_read,
        read_statement,
    };
    use serde_json::Value;

    fn actor(permissions: &[&str], branch_id: Option<&str>) -> PeopleRecordScopeActor {
        PeopleRecordScopeActor {
            company_id: "company".into(),
            branch_id: branch_id.map(str::to_owned),
            department_id: None,
            assignment_id: "assignment-1".into(),
            user_id: "user-1".into(),
            role: "people_role".into(),
            permissions: permissions.iter().map(|value| (*value).to_owned()).collect(),
        }
    }

    const ALL: &[&str] = &[
        "people.manage",
        "people.compensation.read",
        "people.compensation.payroll",
        "iam.directory.manage",
        "payroll.prepare",
        "finance.write",
    ];

    fn full() -> PeopleRecordScopeActor {
        actor(ALL, None)
    }

    #[test]
    fn not_actual_shape_and_visible_clock() {
        let (sql, _) = people_source_read_scope_records(&full());
        assert!(
            sql.starts_with("(NOT(module_id='people_payroll' AND (EXISTS(SELECT 1 FROM hr_people s WHERE s.id=workspace_records.id) OR EXISTS(SELECT 1 FROM hr_engagements s WHERE s.id=workspace_records.id) OR EXISTS(SELECT 1 FROM hr_compensation_revisions s WHERE s.id=workspace_records.id) OR EXISTS(SELECT 1 FROM people_lifecycle_cases s WHERE s.id=workspace_records.id) OR EXISTS(SELECT 1 FROM people_preparation_tasks s WHERE s.id=workspace_records.id AND s.clearance_type IS NOT NULL))) OR EXISTS(WITH people_source_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT s.id target_id FROM hr_people s LEFT JOIN LATERAL(SELECT x.branch_id,x.department_id FROM hr_engagements x WHERE x.person_id=s.id AND x.company_id=s.company_id ORDER BY CASE WHEN x.status IN ('active','onboarding','suspended') THEN 0 ELSE 1 END,x.start_date DESC,x.id LIMIT 1) people_engagement ON TRUE CROSS JOIN people_source_clock WHERE s.id=workspace_records.id AND s.company_id=workspace_records.company_id AND ("),
            "shape: {}",
            &sql[..sql.len().min(300)]
        );
        assert!(sql.ends_with("))"));
        for needle in [
            "FROM hr_engagements s CROSS JOIN people_source_clock WHERE s.id=workspace_records.id AND s.company_id=workspace_records.company_id AND (",
            "(SELECT s.company_id company_id,s.branch_id branch_id,s.department_id department_id) payroll_actor_scope",
            "FROM hr_compensation_revisions s JOIN hr_engagements people_engagement ON people_engagement.id=s.engagement_id CROSS JOIN people_source_clock WHERE s.id=workspace_records.id AND people_engagement.company_id=workspace_records.company_id AND (",
            "FROM people_lifecycle_cases s JOIN hr_engagements people_engagement ON people_engagement.id=s.engagement_id AND people_engagement.company_id=s.company_id",
            "FROM people_preparation_tasks s JOIN people_lifecycle_cases c ON c.id=s.case_id AND c.company_id=s.company_id JOIN hr_engagements people_engagement ON people_engagement.id=c.engagement_id AND people_engagement.company_id=c.company_id CROSS JOIN people_source_clock WHERE s.id=workspace_records.id AND s.company_id=workspace_records.company_id AND (s.clearance_type IS NOT NULL AND (s.assignee_id=? OR s.completed_by=?) AND (",
            "(s.clearance_type='hr' AND ",
            "(s.clearance_type='handover' AND ",
            "(s.clearance_type='equipment' AND ",
            "(s.clearance_type='directory' AND ",
            "(s.clearance_type='payroll' AND ",
            "(s.clearance_type='finance' AND ",
            "company_package_history_rights",
            "people_source_clock.now_ms",
        ] {
            assert!(sql.contains(needle), "missing {needle}");
        }
        assert_eq!(sql.matches(" UNION ALL ").count(), 4);
        // One history purchase predicate per kind arm (5), rendered by
        // the Commercial planner (never the FALSE fallback).
        assert_eq!(sql.matches("company_package_history_rights").count(), 5);
        assert_eq!(
            sql.matches("people_engagement.company_id=workspace_records.company_id")
                .count(),
            1,
            "only the compensation arm switches owner company"
        );
        // Handover/equipment carry the permission-free generic form.
        assert!(sql.contains("FROM iam_roles role WHERE role.id=g.role"));
    }

    #[test]
    fn placeholders_match_binds_for_each_permission_branch() {
        // (actor, expected bind total, permission literals present)
        let cases: Vec<(PeopleRecordScopeActor, usize, Vec<&str>)> = vec![
            // person 7 + engagement 7 + comp (reader+payroll) 14 + lifecycle 7
            // + clearance 2 + 6 scopes*7
            (
                full(),
                79,
                vec![
                    "'people.manage'",
                    "'people.compensation.read'",
                    "'people.compensation.payroll'",
                    "'iam.directory.manage'",
                    "'payroll.prepare'",
                    "'finance.write'",
                ],
            ),
            // only the permission-free clearance scopes (handover,
            // equipment) bind: 2 assignee/completed + 2*7
            (actor(&[], None), 16, vec![]),
            // branch-scoped: directory/payroll/finance clearance scopes
            // deny FALSE; everything else binds as full minus 3*7
            (actor(ALL, Some("branch-1")), 58, vec!["'people.manage'"]),
            // manage only: + compensation reader 0 (both comp perms absent)
            (
                actor(&["people.manage"], None),
                44,
                vec!["'people.manage'"],
            ),
            // manage + compensation reader: 44 + reader 7
            (
                actor(&["people.manage", "people.compensation.read"], None),
                51,
                vec!["'people.manage'", "'people.compensation.read'"],
            ),
        ];
        for (who, expected, present) in &cases {
            let (sql, binds) = people_source_read_scope_records(who);
            assert_eq!(
                sql.matches('?').count(),
                binds.len(),
                "branch perms={:?} branch={:?}",
                who.permissions,
                who.branch_id
            );
            assert_eq!(binds.len(), *expected, "perms={:?}", who.permissions);
            for permission in present {
                assert!(sql.contains(permission), "missing {permission}");
            }
        }
        let (sql, _) = people_source_read_scope_records(&actor(&[], None));
        assert!(!sql.contains("'people.manage'"));
        assert!(!sql.contains("'people.compensation.read'"));
        let (sql, _) = people_source_read_scope_records(&actor(ALL, Some("branch-1")));
        for kind in ["directory", "payroll", "finance"] {
            assert!(
                sql.contains(&format!("(s.clearance_type='{kind}' AND FALSE)")),
                "scoped {kind} must deny FALSE"
            );
        }
        assert!(sql.contains("(s.clearance_type='hr' AND (SELECT EXISTS"));
    }

    #[test]
    fn bind_order_is_kind_then_policy_order() {
        let (sql, binds) = people_source_read_scope_records(&full());
        // Person authority: assignment, user, role, branch x2, dept x2.
        assert_eq!(binds[0], Some("assignment-1".to_owned()));
        assert_eq!(binds[1], Some("user-1".to_owned()));
        assert_eq!(binds[2], Some("people_role".to_owned()));
        assert_eq!(binds[3], None);
        // Engagement repeats at offset 7.
        assert_eq!(binds[7], Some("assignment-1".to_owned()));
        // Compensation reader at 14, payroll at 21.
        assert_eq!(binds[14], Some("assignment-1".to_owned()));
        assert_eq!(binds[21], Some("assignment-1".to_owned()));
        // Lifecycle at 28.
        assert_eq!(binds[28], Some("assignment-1".to_owned()));
        // Clearance at 35: assignee, completed_by, then scopes in
        // hr/handover/equipment/directory/payroll/finance order.
        assert_eq!(binds[35], Some("user-1".to_owned()));
        assert_eq!(binds[36], Some("user-1".to_owned()));
        assert_eq!(binds[37], Some("assignment-1".to_owned()));
        assert_eq!(binds[44], Some("assignment-1".to_owned()));
        assert_eq!(binds[51], Some("assignment-1".to_owned()));
        assert_eq!(binds[58], Some("assignment-1".to_owned()));
        assert_eq!(binds[65], Some("assignment-1".to_owned()));
        assert_eq!(binds[72], Some("assignment-1".to_owned()));
        assert_eq!(binds.len(), 79);
        assert_eq!(sql.matches('?').count(), 79);
        // No-permission actor: only assignee/completed_by plus the
        // handover scope bind, in that order.
        let (_, binds) = people_source_read_scope_records(&actor(&[], None));
        assert_eq!(binds[0], Some("user-1".to_owned()));
        assert_eq!(binds[1], Some("user-1".to_owned()));
        assert_eq!(binds[2], Some("assignment-1".to_owned()));
        assert_eq!(binds[9], Some("assignment-1".to_owned()));
        assert_eq!(binds.len(), 16);
        // Branch-scoped actor: person authority binds carry the branch.
        let scoped = actor(ALL, Some("branch-1"));
        let (_, binds) = people_source_read_scope_records(&scoped);
        assert_eq!(binds[3], Some("branch-1".to_owned()));
        assert_eq!(binds[4], Some("branch-1".to_owned()));
        assert_eq!(binds[5], None);
    }

    #[test]
    fn record_read_frag_kinds_bind_counts_and_assembled_arity() {
        let full_actor = full();
        let manage_denied = actor(
            &[
                "people.compensation.read",
                "people.compensation.payroll",
                "iam.directory.manage",
                "payroll.prepare",
                "finance.write",
            ],
            None,
        );
        let nobody = actor(&[], None);
        // (actor, purchased, kind, values, fragment binds, history arms)
        let cases: Vec<(&PeopleRecordScopeActor, bool, &str, usize, usize, usize)> = vec![
            // template 16 + comp 14 + lifecycle 7 + clearance 44
            (&full_actor, true, AUTH_ENFORCED, 81, 65, 3),
            (&full_actor, false, AUTH_OTHER, 81, 65, 0),
            // template 2 + comp 14 + lifecycle FALSE 0 + clearance 37
            (&manage_denied, true, DENIED_ENFORCED, 53, 51, 3),
            (&manage_denied, false, DENIED_OTHER, 53, 51, 0),
            // template 2 + clearance 2 assignee/completed + handover/equipment 14
            (&nobody, true, DENIED_ENFORCED, 18, 16, 3),
            (&nobody, false, DENIED_OTHER, 18, 16, 0),
        ];
        for (who, purchased, expected_kind, expected_values, expected_frag, history) in &cases {
            let (kind, values, predicate) = people_record_read_frag(who, "record-1", *purchased);
            assert_eq!(kind, *expected_kind);
            assert_eq!(values.len(), *expected_values, "kind={kind}");
            assert_eq!(predicate.matches('?').count(), *expected_frag, "kind={kind}");
            assert_eq!(values[0], Value::String("record-1".to_owned()));
            assert_eq!(values[1], Value::String("company".to_owned()));
            // Native-read envelope arity: template binds + fragment binds.
            let statement = read_statement(kind).expect("registered frag kind");
            assert_eq!(
                statement.bind_count + predicate.matches('?').count(),
                values.len(),
                "kind={kind}"
            );
            let assembled = assembled_fragment_read(kind, &predicate)
                .expect("registered frag kind")
                .expect("valid fragment");
            assert_eq!(assembled.matches('?').count(), values.len(), "kind={kind}");
            assert_eq!(
                predicate.matches("company_package_history_rights").count(),
                *history,
                "kind={kind}"
            );
        }
    }

    #[test]
    fn record_read_frag_predicate_arms_and_bind_order() {
        let (kind, values, predicate) = people_record_read_frag(&full(), "record-1", true);
        assert_eq!(kind, AUTH_ENFORCED);
        assert!(predicate.starts_with(
            "SELECT s.id target_id FROM hr_compensation_revisions s JOIN hr_engagements people_engagement ON people_engagement.id=s.engagement_id CROSS JOIN people_source_clock WHERE s.id=people_input.id AND people_engagement.company_id=people_input.company_id AND ("
        ));
        for needle in [
            "FROM people_lifecycle_cases s JOIN hr_engagements people_engagement ON people_engagement.id=s.engagement_id AND people_engagement.company_id=s.company_id CROSS JOIN people_source_clock WHERE s.id=people_input.id AND s.company_id=people_input.company_id AND (",
            "FROM people_preparation_tasks s JOIN people_lifecycle_cases c ON c.id=s.case_id AND c.company_id=s.company_id JOIN hr_engagements people_engagement ON people_engagement.id=c.engagement_id AND people_engagement.company_id=c.company_id CROSS JOIN people_source_clock WHERE s.id=people_input.id AND s.company_id=people_input.company_id AND (s.clearance_type IS NOT NULL AND (s.assignee_id=? OR s.completed_by=?) AND (",
            "'people.compensation.read'",
            "'people.compensation.payroll'",
            "(s.clearance_type='hr' AND ",
            "(s.clearance_type='handover' AND ",
            "(s.clearance_type='equipment' AND ",
            "(s.clearance_type='directory' AND ",
            "(s.clearance_type='payroll' AND ",
            "(s.clearance_type='finance' AND ",
        ] {
            assert!(predicate.contains(needle), "missing {needle}");
        }
        assert_eq!(predicate.matches(" UNION ALL ").count(), 2);
        assert!(!predicate.contains("workspace_records"));
        // Bind order: id, company, person 7, engagement 7, compensation
        // reader+payroll 14, lifecycle 7, clearance 2 + scopes.
        let assignment = Value::String("assignment-1".to_owned());
        let user = Value::String("user-1".to_owned());
        assert_eq!(values[2], assignment);
        assert_eq!(values[9], assignment);
        assert_eq!(values[16], assignment);
        assert_eq!(values[23], assignment);
        assert_eq!(values[30], assignment);
        assert_eq!(values[37], user);
        assert_eq!(values[38], user);
        assert_eq!(values[39], assignment);
        assert_eq!(values.len(), 81);
        // Other dimension: TRUE purchase per arm, same binds, no history.
        let (other_kind, other_values, other) = people_record_read_frag(&full(), "record-1", false);
        assert_eq!(other_kind, AUTH_OTHER);
        assert_eq!(other_values, values);
        assert_eq!(other.matches(" AND TRUE").count(), 3);
        assert!(!other.contains("company_package_history_rights"));
        // No-permission actor: denied template, FALSE policies, but the
        // permission-free handover/equipment scopes still bind.
        let nobody = actor(&[], None);
        let (kind, values, predicate) = people_record_read_frag(&nobody, "record-1", true);
        assert_eq!(kind, DENIED_ENFORCED);
        assert_eq!(values.len(), 18);
        assert!(predicate.contains("(FALSE)"));
        assert!(predicate.contains("FROM iam_roles role WHERE role.id=g.role"));
        assert_eq!(values[2], user);
        assert_eq!(values[3], user);
        assert_eq!(values[4], assignment);
        // Branch-scoped actor: directory/payroll/finance clearance deny.
        let scoped = actor(ALL, Some("branch-1"));
        let (_, _, predicate) = people_record_read_frag(&scoped, "record-1", true);
        for clearance_type in ["directory", "payroll", "finance"] {
            assert!(
                predicate.contains(&format!("(s.clearance_type='{clearance_type}' AND FALSE)")),
                "scoped {clearance_type} must deny FALSE"
            );
        }
    }
}
