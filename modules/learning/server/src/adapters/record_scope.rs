//! Enforced-mode Learning source scope for the Records surface.
//!
//! Byte port of `visible()` + the records branch of
//! `learningSourceReadScope` in the retained TypeScript
//! `adapters/record-purchases.ts` (lines 13-24): `relevant` is the actual
//! source existence probe over `workspace_records.id`; `visible` is the
//! clocked source `EXISTS` gated by module/permission, the courses-waived
//! branch/department scope, the assignment probe, the four per-capability
//! history terms and the scheduled-feature predicate; the generic gate
//! requires `learn.assignments` history for `module_id='learning'` rows.
//! Staff/inbox surfaces and the point-read kind dispatch behind
//! `requireLearningWorkspaceRecordRead` (`LEARNING_RD_RECORD_READ_*` and
//! `LEARNING_RD_NATIVE_SOURCE_IDENTITY` in `native_plan_sql`) stay in
//! TypeScript; this fragment only renders the records where-clause.
//!
//! Input contract for composition wiring:
//! - Enforced mode only. The caller checks
//!   `learningPackageEnforcementMode()==='enforced'`; in every other mode
//!   TS answers `{where:'TRUE',args:[]}` (with a shadow-mode side-effect
//!   read) and this fn must not be called.
//! - `company_id` is not bound by the fragment (TS interpolates the
//!   `*.company_id` columns and binds no company). It is carried for the
//!   caller's history reads below.
//! - `permissions` is the TS-resolved effective list for
//!   `hasPermission(actor,'records.read')`: `records.read` is `live` with
//!   no `permittedScopes` and not identity-based, so the result is list
//!   membership when the actor carries `iam.permissions ?? permissions`
//!   (an explicit empty list denies), otherwise role membership in the
//!   catalogue roles. When TS would take the role fallback, composition
//!   materializes it here (`["records.read"]` iff the role is eligible).
//! - The four `history_*` bools are the caller's
//!   `readPurchasedAccess(database,'enforced',{companyId,capability}).history`
//!   result per capability (`history_assignments` also drives the generic
//!   gate, exactly as the TS :22 read). Deviation: TS embeds one
//!   `purchasedCapabilityPredicate(..., 'history', ...)` SQL probe per
//!   capability; the commercial `plan_dynamic` renderer
//!   (`plan_capability_predicate` in commercial `owner_read`) is private
//!   to that crate and unreachable from this crate (no dependency edge),
//!   so the bools render as `TRUE`/`FALSE` literals. Equivalent because
//!   the predicate depends only on the company column, the sampled clock
//!   and the capability literal, never on other source-row fields; the
//!   caller must compute the bools on the same unit the fragment runs on.
//! - `scheduled` is the verbatim
//!   `scheduledFeaturePredicate('learning_source.company_id','learning')`
//!   render. Non-production renders `TRUE`. Production renders `FALSE`
//!   (learning is outside the pilot release scope) or the engineering
//!   wrap `(SELECT (FALSE OR (...)) FROM (SELECT
//!   learning_source.company_id::text company_id) engineering_subject)`.
//!   Only those three shapes are spliced; anything else renders the
//!   `FALSE` literal (fail closed). Identity-exact reconstruction of the
//!   engineering segment stays with the planner bridge on the
//!   kind-dispatched paths; this fn performs no kind dispatch.
//!
//! Bind order (9): branch, branch, department, department, scope branch,
//! scope department, assignment, user, role. Branch/department binds are
//! `None` (SQL NULL) for unscoped actors, matching TS `null` binds.

use crate::adapters::learning_native_sources::render_learning_native_source_probe;

/// Capabilities admitted by the scope, in TS order.
pub const LEARNING_SOURCE_CAPABILITIES: [&str; 4] = [
    "learn.courses",
    "learn.assignments",
    "learn.results",
    "learn.certificates",
];

/// Bind count of the records fragment (2 branch + 2 department + 2 scope
/// + 3 assignment triple).
pub const LEARNING_SOURCE_SCOPE_BIND_COUNT: usize = 9;

/// Actor facts and caller-computed decisions for
/// [`learning_source_read_scope`]. See the module docs for the exact
/// resolution contract of every field.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LearningRecordScopeActor {
    /// Owning company. Unused by the fragment itself; the caller uses it
    /// for the history reads behind the `history_*` bools.
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub assignment_id: String,
    pub user_id: String,
    pub role: String,
    /// TS-resolved effective permissions; see module docs.
    pub permissions: Vec<String>,
    /// Actor modules; `learning` membership is the module gate.
    pub modules: Vec<String>,
    /// `learn.courses` history (also waives branch/department scope).
    pub history_courses: bool,
    /// `learn.assignments` history; also drives the generic gate.
    pub history_assignments: bool,
    /// `learn.results` history.
    pub history_results: bool,
    /// `learn.certificates` history.
    pub history_certificates: bool,
    /// Verbatim `scheduledFeaturePredicate('learning_source.company_id',
    /// 'learning')` render; see module docs for the admitted shapes.
    pub scheduled: String,
}

/// `clockedSourceCte('learning_source_clock')` with the package clock
/// inlined (`packageClockSql`).
const CLOCK_CTE: &str = "WITH learning_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)";

/// `assignmentReadSql('learning_actor_scope','records.read')`, byte-exact.
const ASSIGNMENT_READ_SQL: &str = r#"EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=learning_actor_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=learning_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=learning_actor_scope.department_id))"#;

fn lit(value: bool) -> &'static str {
    if value {
        "TRUE"
    } else {
        "FALSE"
    }
}

/// Admitted scheduled segment: the exact `TRUE`/`FALSE` renders or the
/// engineering wrap for subject `learning_source.company_id` with the
/// same token bans as the planner's segment validation. Every other
/// shape fails closed to the `FALSE` literal.
fn scheduled_segment(scheduled: &str) -> &str {
    if scheduled == "TRUE" || scheduled == "FALSE" {
        return scheduled;
    }
    const FENCE: &str = "/*erpx-native-engineering-fence*/";
    if scheduled.is_empty() || scheduled.len() > 32768 || scheduled.matches(FENCE).count() > 1 {
        return "FALSE";
    }
    let checked = scheduled.replace(FENCE, "");
    if checked.contains(';')
        || checked.contains("--")
        || checked.contains("/*")
        || checked.contains("*/")
    {
        return "FALSE";
    }
    const PREFIX: &str = "(SELECT (FALSE OR (";
    const SUFFIX: &str =
        "FROM (SELECT learning_source.company_id::text company_id) engineering_subject)";
    if scheduled.starts_with(PREFIX) && scheduled.ends_with(SUFFIX) {
        scheduled
    } else {
        "FALSE"
    }
}

/// Render the enforced records-surface where-clause and its nine binds.
/// `permitted` is `hasModuleAccess(modules,'learning')` plus the
/// `records.read` membership, rendered as the TS `TRUE`/`FALSE` literal.
pub fn learning_source_read_scope(
    actor: &LearningRecordScopeActor,
) -> (String, Vec<Option<String>>) {
    let permitted = actor.modules.iter().any(|module| module == "learning")
        && actor
            .permissions
            .iter()
            .any(|permission| permission == "records.read");
    let histories = [
        actor.history_courses,
        actor.history_assignments,
        actor.history_results,
        actor.history_certificates,
    ];
    let capabilities = LEARNING_SOURCE_CAPABILITIES
        .iter()
        .zip(histories)
        .map(|(capability, history)| {
            format!(
                "(learning_source.capability='{capability}' AND {})",
                lit(history)
            )
        })
        .collect::<Vec<_>>()
        .join(" OR ");
    let visible = format!(
        "EXISTS({CLOCK_CTE} {probe} CROSS JOIN learning_source_clock WHERE learning_source.id=workspace_records.id AND learning_source.company_id=workspace_records.company_id AND {perm} AND (?::text IS NULL OR learning_source.capability='learn.courses' OR learning_source.branch_id=?) AND (?::text IS NULL OR learning_source.capability='learn.courses' OR learning_source.department_id=?) AND EXISTS(SELECT 1 FROM (SELECT learning_source.company_id,?::text branch_id,?::text department_id) learning_actor_scope WHERE {assignment}) AND ({capabilities}) AND {scheduled})",
        probe = render_learning_native_source_probe("learning_source"),
        perm = lit(permitted),
        assignment = ASSIGNMENT_READ_SQL,
        scheduled = scheduled_segment(&actor.scheduled),
    );
    let relevant = format!(
        "EXISTS({} WHERE actual_learning.id=workspace_records.id)",
        render_learning_native_source_probe("actual_learning")
    );
    let sql = format!(
        "(NOT ({relevant}) OR {visible}) AND (module_id<>'learning' OR {})",
        lit(actor.history_assignments)
    );
    let binds = vec![
        actor.branch_id.clone(),
        actor.branch_id.clone(),
        actor.department_id.clone(),
        actor.department_id.clone(),
        actor.branch_id.clone(),
        actor.department_id.clone(),
        Some(actor.assignment_id.clone()),
        Some(actor.user_id.clone()),
        Some(actor.role.clone()),
    ];
    (sql, binds)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> LearningRecordScopeActor {
        LearningRecordScopeActor {
            company_id: "company-1".to_string(),
            branch_id: Some("branch-1".to_string()),
            department_id: None,
            assignment_id: "assignment-1".to_string(),
            user_id: "user-1".to_string(),
            role: "employee".to_string(),
            permissions: vec!["records.read".to_string()],
            modules: vec!["learning".to_string()],
            history_courses: true,
            history_assignments: true,
            history_results: false,
            history_certificates: true,
            scheduled: "TRUE".to_string(),
        }
    }

    #[test]
    fn binds_keep_ts_order_and_count_matches_placeholders() {
        let (sql, binds) = learning_source_read_scope(&actor());
        assert_eq!(
            binds,
            [
                Some("branch-1".to_string()),
                Some("branch-1".to_string()),
                None,
                None,
                Some("branch-1".to_string()),
                None,
                Some("assignment-1".to_string()),
                Some("user-1".to_string()),
                Some("employee".to_string()),
            ]
        );
        assert_eq!(binds.len(), LEARNING_SOURCE_SCOPE_BIND_COUNT);
        assert_eq!(sql.matches('?').count(), binds.len());
        assert!(!binds.iter().any(|bind| bind.as_deref() == Some("company-1")));
        assert!(!sql.contains(';'));
    }

    #[test]
    fn generic_gate_renders_assignments_history_literal() {
        let (sql, _) = learning_source_read_scope(&actor());
        assert!(sql.ends_with("AND (module_id<>'learning' OR TRUE)"), "{sql}");
        let mut denied = actor();
        denied.history_assignments = false;
        let (sql, binds) = learning_source_read_scope(&denied);
        assert!(sql.ends_with("AND (module_id<>'learning' OR FALSE)"), "{sql}");
        assert_eq!(sql.matches('?').count(), binds.len());
    }

    #[test]
    fn permitted_literal_needs_module_and_records_read() {
        let (sql, _) = learning_source_read_scope(&actor());
        assert!(sql.contains("workspace_records.company_id AND TRUE AND (?::text"), "{sql}");
        let mut no_module = actor();
        no_module.modules = vec!["collaboration".to_string()];
        let (sql, binds) = learning_source_read_scope(&no_module);
        assert!(sql.contains("workspace_records.company_id AND FALSE AND (?::text"), "{sql}");
        assert_eq!(sql.matches('?').count(), binds.len());
        let mut no_permission = actor();
        no_permission.permissions = Vec::new();
        let (sql, binds) = learning_source_read_scope(&no_permission);
        assert!(sql.contains("workspace_records.company_id AND FALSE AND (?::text"), "{sql}");
        assert_eq!(sql.matches('?').count(), binds.len());
    }

    #[test]
    fn capability_terms_render_their_history_bools() {
        let (sql, _) = learning_source_read_scope(&actor());
        assert!(sql.contains("(learning_source.capability='learn.courses' AND TRUE)"), "{sql}");
        assert!(sql.contains("(learning_source.capability='learn.assignments' AND TRUE)"), "{sql}");
        assert!(sql.contains("(learning_source.capability='learn.results' AND FALSE)"), "{sql}");
        assert!(sql.contains("(learning_source.capability='learn.certificates' AND TRUE)"), "{sql}");
        // `learn.courses` also appears in both branch/department waivers.
        assert_eq!(
            sql.matches("learning_source.capability='learn.courses'").count(),
            3
        );
        for capability in &LEARNING_SOURCE_CAPABILITIES[1..] {
            assert_eq!(
                sql.matches(&format!("learning_source.capability='{capability}'"))
                    .count(),
                1,
                "{capability}"
            );
        }
    }

    #[test]
    fn scheduled_shapes_splice_or_fail_closed() {
        let (sql, _) = learning_source_read_scope(&actor());
        assert!(sql.contains("AND TRUE)) AND (module_id<>'learning'"), "{sql}");
        let mut prod = actor();
        prod.scheduled = "FALSE".to_string();
        let (sql, _) = learning_source_read_scope(&prod);
        assert!(sql.contains("AND FALSE)) AND (module_id<>'learning'"), "{sql}");
        let eng = "(SELECT (FALSE OR (EXISTS(SELECT 1))) FROM (SELECT learning_source.company_id::text company_id) engineering_subject)";
        let mut eng_actor = actor();
        eng_actor.scheduled = eng.to_string();
        let (sql, binds) = learning_source_read_scope(&eng_actor);
        assert!(sql.contains(eng), "{sql}");
        assert_eq!(sql.matches('?').count(), binds.len());
        for shape in [
            "",
            "true",
            "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=learning_source.company_id AND f.module_id='learning' AND TRUE)",
            "(SELECT (FALSE OR (TRUE); DROP TABLE x) FROM (SELECT learning_source.company_id::text company_id) engineering_subject)",
            "(SELECT (FALSE OR (TRUE)) FROM (SELECT other.company_id::text company_id) engineering_subject)",
        ] {
            let mut bad = actor();
            bad.scheduled = shape.to_string();
            let (sql, binds) = learning_source_read_scope(&bad);
            assert!(sql.contains("AND FALSE)) AND (module_id<>'learning'"), "{shape}: {sql}");
            assert_eq!(sql.matches('?').count(), binds.len(), "{shape}");
            assert!(shape.is_empty() || !sql.contains(shape), "{shape}");
        }
    }

    #[test]
    fn records_wrapper_keeps_actual_probe_and_clock() {
        let (sql, _) = learning_source_read_scope(&actor());
        assert!(sql.starts_with("(NOT (EXISTS(SELECT 1 FROM (SELECT id,company_id,"), "{sql}");
        assert!(sql.contains("actual_learning.id=workspace_records.id"), "{sql}");
        assert!(sql.contains("learning_source.id=workspace_records.id"), "{sql}");
        assert!(sql.contains("learning_source.company_id=workspace_records.company_id"), "{sql}");
        assert!(sql.contains(
            "WITH learning_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM ("
        ), "{sql}");
        assert!(sql.contains("CROSS JOIN learning_source_clock"), "{sql}");
        assert_eq!(sql.matches("UNION ALL").count(), 12);
        assert_eq!(sql.matches("iam_role_allows(g.role,g.company_id,'records.read')").count(), 1);
    }
}
