//! Native Records-side fragment for the Talent source list scope.
//! The former Talent TypeScript list-scope export in
//! `modules/talent/server/src/adapters/record-purchases.ts` is deleted;
//! Records/Collaboration list, search and page reads now resolve the
//! `records_frag_talent_source_*` kinds below and splice the returned
//! fragment before their `LIMIT`. This port renders the byte-identical
//! enforced-mode fragment from typed actor facts: the five-source Recruitment
//! union, the viewer scope CTE, the `records.read`/`records.review`
//! assignment probes and the histories of the four `recruit.*` capabilities.
//! The expansion matches the Talent-native `RD_WORKSPACE_RECORD_READ`
//! statement for the Records surface.
//!
//! Mode gating (`talentPackageEnforcementMode`, the shadow
//! `readPurchasedAccesses` call and the non-enforced `{where:"TRUE",args:[]}`
//! answer) and the module/permission computation stay with the caller, exactly
//! as the Talent-native point reads leave locks and commercial predicates in
//! TypeScript. `permitted` is that permission result (`talent` module access
//! plus `records.read` and `records.review`); no transport is invented here.
//!
//! The point-read kinds below are the Records-side successors of the two
//! Talent-native reads behind `requireTalentWorkspaceRecordRead` (mode gating
//! and the `checkPurchasedCapability` lock stay caller-side, as in TS): the
//! source probe binds `[id]` and returns `capability,company_id`; the scoped
//! read binds `[id, ...sourceArgs]` (10) and renders the same current-source
//! `EXISTS` expansion as the Records fragment above, gated by `module_id='talent'`.

/// Recruitment history capabilities admitted by the scope, in TS order.
pub const TALENT_SOURCE_CAPABILITIES: [&str; 4] = [
    "recruit.positions",
    "recruit.candidates",
    "recruit.applications",
    "recruit.offers",
];

/// Bind count of every fragment below: the nine `sourceArgs` values
/// (company, branch, department, then the assignment triple twice).
pub const TALENT_SOURCE_SCOPE_BIND_COUNT: usize = 9;

/// Command-plan fragment-producing kinds for this scope. Each kind resolves
/// to the [`talent_source_read_scope`] fragment for one surface and one
/// permission outcome; the caller supplies the nine actor binds and splices
/// the returned fragment exactly where the retired TypeScript fragment was
/// spliced. Mode gating stays with the caller (see the module docs).
pub const FRAG_TALENT_SOURCE_RECORDS: &str = "records_frag_talent_source_records";
/// Records-surface fragment for an actor without the Talent module /
/// `records.read` / `records.review` permission triple (`FALSE` literal).
pub const FRAG_TALENT_SOURCE_RECORDS_UNPERMITTED: &str =
    "records_frag_talent_source_records_unpermitted";
/// Staff-surface fragment for a permitted actor.
pub const FRAG_TALENT_SOURCE_STAFF: &str = "records_frag_talent_source_staff";
/// Staff-surface fragment for an unpermitted actor (`FALSE` literal).
pub const FRAG_TALENT_SOURCE_STAFF_UNPERMITTED: &str =
    "records_frag_talent_source_staff_unpermitted";
/// Inbox-surface fragment for a permitted actor.
pub const FRAG_TALENT_SOURCE_INBOX: &str = "records_frag_talent_source_inbox";
/// Inbox-surface fragment for an unpermitted actor (`FALSE` literal).
pub const FRAG_TALENT_SOURCE_INBOX_UNPERMITTED: &str =
    "records_frag_talent_source_inbox_unpermitted";

/// Records point-read successor of Talent `talent_rd_workspace_record_source`:
/// the actual-source probe behind `requireTalentWorkspaceRecordRead`. Binds `[id]`.
pub const RD_TALENT_WORKSPACE_RECORD_SOURCE: &str =
    "records_rd_talent_workspace_record_source";
/// Records point-read successor of Talent `talent_rd_workspace_record_read`.
/// Binds `[id, company, branch, department, assignment, user, role, assignment,
/// user, role]` for a permitted actor.
pub const RD_TALENT_WORKSPACE_RECORD_READ: &str =
    "records_rd_talent_workspace_record_read";
/// Unpermitted variant of [`RD_TALENT_WORKSPACE_RECORD_READ`] (`FALSE` literal).
pub const RD_TALENT_WORKSPACE_RECORD_READ_UNPERMITTED: &str =
    "records_rd_talent_workspace_record_read_unpermitted";
/// Bind count of the source probe: `[id]`.
pub const TALENT_WORKSPACE_RECORD_SOURCE_BIND_COUNT: usize = 1;
/// Bind count of the scoped read: `[id, ...sourceArgs]` (1 + 9).
pub const TALENT_WORKSPACE_RECORD_READ_BIND_COUNT: usize = 10;

/// Resolve a fragment-producing kind to its `(surface, permitted)` pair.
/// `None` for every unregistered discriminator; fragment kinds are never
/// reported as reads or guards.
pub fn talent_source_scope_fragment_kind(kind: &str) -> Option<(TalentRecordScopeSurface, bool)> {
    Some(match kind {
        FRAG_TALENT_SOURCE_RECORDS => (TalentRecordScopeSurface::Records, true),
        FRAG_TALENT_SOURCE_RECORDS_UNPERMITTED => (TalentRecordScopeSurface::Records, false),
        FRAG_TALENT_SOURCE_STAFF => (TalentRecordScopeSurface::Staff, true),
        FRAG_TALENT_SOURCE_STAFF_UNPERMITTED => (TalentRecordScopeSurface::Staff, false),
        FRAG_TALENT_SOURCE_INBOX => (TalentRecordScopeSurface::Inbox, true),
        FRAG_TALENT_SOURCE_INBOX_UNPERMITTED => (TalentRecordScopeSurface::Inbox, false),
        _ => return None,
    })
}

/// Render the enforced-mode fragment selected by a fragment-producing kind.
/// `None` for unregistered kinds.
pub fn talent_source_scope_fragment(
    kind: &str,
    actor: &TalentRecordScopeActor<'_>,
) -> Option<TalentSourceReadScope> {
    let (surface, permitted) = talent_source_scope_fragment_kind(kind)?;
    Some(talent_source_read_scope(actor, surface, permitted))
}

/// Resolve a scoped point-read kind to its permission outcome. `None` for
/// every other discriminator (including the source probe and fragment kinds).
pub fn talent_workspace_record_read_kind(kind: &str) -> Option<bool> {
    Some(match kind {
        RD_TALENT_WORKSPACE_RECORD_READ => true,
        RD_TALENT_WORKSPACE_RECORD_READ_UNPERMITTED => false,
        _ => return None,
    })
}

/// Render the source-probe statement: `SELECT capability,company_id` over the
/// five-source Recruitment union, binds `[id]`, `LIMIT 1`. Byte-identical to
/// the Talent-native `SQL_RD_WORKSPACE_RECORD_SOURCE` expansion.
pub fn talent_workspace_record_source_sql() -> String {
    format!(
        "SELECT capability,company_id FROM ({TALENT_SOURCES_SQL}) actual_talent_source WHERE id=? LIMIT 1"
    )
}

/// Render the scoped workspace-record point read for the Records surface.
/// The `EXISTS` expansion is the fragment's Records current-source clause
/// (same actor CTE, assignment probes and purchase terms); the caller binds
/// `[id, ...sourceArgs]` and `permitted` selects the `TRUE`/`FALSE` literal.
pub fn talent_workspace_record_read_sql(
    _actor: &TalentRecordScopeActor<'_>,
    permitted: bool,
) -> String {
    let scope_where = format!(
        "EXISTS({clock} SELECT 1 FROM ({sources}) talent_source CROSS JOIN {actor_cte} talent_viewer CROSS JOIN talent_source_clock WHERE talent_source.id=workspace_records.id AND talent_source.company_id=workspace_records.company_id AND talent_source.company_id=talent_viewer.company_id AND {permission} AND (talent_source.kind='candidate' OR (talent_viewer.branch_id IS NULL OR talent_source.branch_id=talent_viewer.branch_id) AND (talent_viewer.department_id IS NULL OR talent_source.department_id=talent_viewer.department_id)) AND {records_read} AND {records_review} AND ({purchase}))",
        clock = TALENT_SOURCE_CLOCK_CTE,
        sources = TALENT_SOURCES_SQL,
        actor_cte = TALENT_ACTOR_SCOPE_CTE,
        permission = if permitted { "TRUE" } else { "FALSE" },
        records_read = assignment_read_sql("records.read"),
        records_review = assignment_read_sql("records.review"),
        purchase = purchased_history_clause(),
    );
    format!(
        "SELECT 1 FROM workspace_records WHERE module_id='talent' AND id=? AND {scope_where}"
    )
}

/// Closed list surface a Talent source id can be read through.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TalentRecordScopeSurface {
    /// `workspace_records.id` / `workspace_records.company_id`.
    Records,
    /// `staff_notifications.record_id` / `staff_notifications.company_id`.
    Staff,
    /// `e.source_id` / `e.company_id` (inbox notifications alias `e`).
    Inbox,
}

/// Actor facts bound by the fragment, in the retained `sourceArgs` order:
/// company, branch, department, then the assignment triple twice.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TalentRecordScopeActor<'a> {
    pub company_id: Option<&'a str>,
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
    pub assignment_id: &'a str,
    pub user_id: &'a str,
    pub role: &'a str,
}

/// Enforced-mode scope fragment: `?`-dialect predicate text plus its binds in
/// `sourceArgs` order, ready to splice at the Records fragment marker.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TalentSourceReadScope {
    pub where_clause: String,
    pub args: Vec<Option<String>>,
}

/// The five-source Recruitment union rendered by the TS `sources` string.
const TALENT_SOURCES_SQL: &str = r#"SELECT r.id,r.company_id,r.branch_id,r.department_id,'requisition' kind,'recruit.positions' capability FROM talent_requisitions r
 UNION ALL SELECT c.id,c.company_id,NULL,NULL,'candidate','recruit.candidates' FROM talent_candidates c
 UNION ALL SELECT a.id,a.company_id,r.branch_id,r.department_id,'application','recruit.applications' FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id
 UNION ALL SELECT p.id,a.company_id,r.branch_id,r.department_id,'proposal','recruit.applications' FROM talent_proposals p JOIN talent_applications a ON a.id=p.application_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id
 UNION ALL SELECT o.id,o.company_id,r.branch_id,r.department_id,'offer','recruit.offers' FROM talent_offers o JOIN talent_applications a ON a.id=o.application_id AND a.company_id=o.company_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id"#;

/// `talentClockCte("talent_source_clock")` with the package clock inlined.
const TALENT_SOURCE_CLOCK_CTE: &str = "WITH talent_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)";

/// `talentActorScopeCte`: binds company, branch, department as `?::text`.
const TALENT_ACTOR_SCOPE_CTE: &str = "(SELECT ?::text company_id,?::text branch_id,?::text department_id)";

/// History-purpose purchase predicate for one `recruit.*` capability: the
/// `recruit` package v1 grants/history-rights probe at the sampled clock.
const TALENT_HISTORY_PREDICATE: &str = r#"((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_source.company_id AND starts_at<=talent_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_source.company_id AND retained_at<=talent_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))"#;

/// Closed `assignmentReadSql("talent_viewer", permission)` rendering; the
/// permission is one of the two internal constants below, never caller SQL.
fn assignment_read_sql(permission: &str) -> String {
    format!(
        r#"EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_viewer.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'{permission}')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_viewer.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_viewer.department_id))"#
    )
}

/// The four capability purchase terms joined as in TS `currentSource`.
fn purchased_history_clause() -> String {
    TALENT_SOURCE_CAPABILITIES
        .iter()
        .map(|capability| {
            format!("(talent_source.capability='{capability}' AND {TALENT_HISTORY_PREDICATE})")
        })
        .collect::<Vec<_>>()
        .join(" OR ")
}

/// Render the enforced-mode Talent list-scope fragment for one surface.
///
/// `permitted` selects the TS `TRUE`/`FALSE` permission literal. Binds are
/// always the nine `sourceArgs` values, branch/department nullable.
pub fn talent_source_read_scope(
    actor: &TalentRecordScopeActor<'_>,
    surface: TalentRecordScopeSurface,
    permitted: bool,
) -> TalentSourceReadScope {
    let (id, company, kind_clause, record_type) = match surface {
        TalentRecordScopeSurface::Records => ("workspace_records.id", "workspace_records.company_id", "", None),
        TalentRecordScopeSurface::Staff => (
            "staff_notifications.record_id",
            "staff_notifications.company_id",
            " AND talent_source.kind='application'",
            Some("staff_notifications.record_type"),
        ),
        TalentRecordScopeSurface::Inbox => (
            "e.source_id",
            "e.company_id",
            " AND talent_source.kind='application'",
            Some("e.source_type"),
        ),
    };
    let scope_where = format!(
        "EXISTS({clock} SELECT 1 FROM ({sources}) talent_source CROSS JOIN {actor_cte} talent_viewer CROSS JOIN talent_source_clock WHERE talent_source.id={id} AND talent_source.company_id={company} AND talent_source.company_id=talent_viewer.company_id AND {permission}{kind_clause} AND (talent_source.kind='candidate' OR (talent_viewer.branch_id IS NULL OR talent_source.branch_id=talent_viewer.branch_id) AND (talent_viewer.department_id IS NULL OR talent_source.department_id=talent_viewer.department_id)) AND {records_read} AND {records_review} AND ({purchase}))",
        clock = TALENT_SOURCE_CLOCK_CTE,
        sources = TALENT_SOURCES_SQL,
        actor_cte = TALENT_ACTOR_SCOPE_CTE,
        permission = if permitted { "TRUE" } else { "FALSE" },
        records_read = assignment_read_sql("records.read"),
        records_review = assignment_read_sql("records.review"),
        purchase = purchased_history_clause(),
    );
    let where_clause = match record_type {
        None => format!(
            "(NOT(module_id='talent' AND EXISTS(SELECT 1 FROM ({sources}) actual_talent_source WHERE actual_talent_source.id={id})) OR {scope_where})",
            sources = TALENT_SOURCES_SQL,
        ),
        Some(record_type) => {
            format!("({record_type}<>'talent_application' OR {scope_where})")
        }
    };
    let bind = |value: &str| Some(value.to_string());
    let args = vec![
        actor.company_id.map(str::to_string),
        actor.branch_id.map(str::to_string),
        actor.department_id.map(str::to_string),
        bind(actor.assignment_id),
        bind(actor.user_id),
        bind(actor.role),
        bind(actor.assignment_id),
        bind(actor.user_id),
        bind(actor.role),
    ];
    TalentSourceReadScope {
        where_clause,
        args,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> TalentRecordScopeActor<'static> {
        TalentRecordScopeActor {
            company_id: Some("company-1"),
            branch_id: None,
            department_id: Some("dept-1"),
            assignment_id: "assignment-1",
            user_id: "user-1",
            role: "recruiter",
        }
    }

    #[test]
    fn binds_keep_the_retained_source_args_order() {
        let scope = talent_source_read_scope(&actor(), TalentRecordScopeSurface::Records, true);
        assert_eq!(
            scope.args,
            [
                Some("company-1".to_string()),
                None,
                Some("dept-1".to_string()),
                Some("assignment-1".to_string()),
                Some("user-1".to_string()),
                Some("recruiter".to_string()),
                Some("assignment-1".to_string()),
                Some("user-1".to_string()),
                Some("recruiter".to_string()),
            ]
        );
        // Every `?` placeholder (3 actor CTE + 3 per assignment probe) is bound.
        assert_eq!(scope.where_clause.matches('?').count(), scope.args.len());
    }

    #[test]
    fn records_surface_keeps_the_actual_source_wrapper() {
        let scope = talent_source_read_scope(&actor(), TalentRecordScopeSurface::Records, true);
        assert!(scope.where_clause.starts_with(
            "(NOT(module_id='talent' AND EXISTS(SELECT 1 FROM (SELECT r.id,r.company_id,"
        ));
        assert!(scope
            .where_clause
            .contains("actual_talent_source.id=workspace_records.id"));
        assert!(scope
            .where_clause
            .contains("talent_source.company_id=workspace_records.company_id"));
        assert!(!scope.where_clause.contains("talent_source.kind='application'"));
        assert!(scope.where_clause.contains("AND TRUE AND"));
    }

    #[test]
    fn staff_and_inbox_surfaces_keep_the_application_wrapper() {
        for (surface, id, company, record_type) in [
            (
                TalentRecordScopeSurface::Staff,
                "staff_notifications.record_id",
                "staff_notifications.company_id",
                "staff_notifications.record_type",
            ),
            (
                TalentRecordScopeSurface::Inbox,
                "e.source_id",
                "e.company_id",
                "e.source_type",
            ),
        ] {
            let scope = talent_source_read_scope(&actor(), surface, false);
            assert!(scope
                .where_clause
                .starts_with(&format!("({record_type}<>'talent_application' OR EXISTS(")));
            assert!(scope.where_clause.contains(&format!("talent_source.id={id}")));
            assert!(scope
                .where_clause
                .contains(&format!("talent_source.company_id={company}")));
            assert!(scope
                .where_clause
                .contains("AND talent_source.kind='application' AND"));
            assert!(scope.where_clause.contains("AND FALSE AND"));
            assert_eq!(scope.where_clause.matches('?').count(), 9);
        }
    }

    #[test]
    fn scope_keeps_the_five_source_union_and_four_purchase_terms() {
        let scope = talent_source_read_scope(&actor(), TalentRecordScopeSurface::Records, true);
        // 4 UNION ALL joins in `sources`, rendered again by the Records wrapper.
        assert_eq!(scope.where_clause.matches("UNION ALL").count(), 8);
        for capability in TALENT_SOURCE_CAPABILITIES {
            assert_eq!(
                scope
                    .where_clause
                    .matches(&format!("talent_source.capability='{capability}'"))
                    .count(),
                1,
                "{capability}"
            );
        }
        assert_eq!(
            scope.where_clause.matches("purchase.package_id='recruit'").count(),
            4
        );
        assert_eq!(
            scope
                .where_clause
                .matches("iam_role_allows(g.role,g.company_id,'records.read')")
                .count(),
            1
        );
        assert_eq!(
            scope
                .where_clause
                .matches("iam_role_allows(g.role,g.company_id,'records.review')")
                .count(),
            1
        );
        assert!(scope
            .where_clause
            .contains("WITH talent_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)"));
        assert!(scope.where_clause.contains(
            "CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) talent_viewer"
        ));
    }

    #[test]
    fn fragment_kinds_resolve_to_surface_and_permission() {
        for (kind, surface, permitted) in [
            (FRAG_TALENT_SOURCE_RECORDS, TalentRecordScopeSurface::Records, true),
            (
                FRAG_TALENT_SOURCE_RECORDS_UNPERMITTED,
                TalentRecordScopeSurface::Records,
                false,
            ),
            (FRAG_TALENT_SOURCE_STAFF, TalentRecordScopeSurface::Staff, true),
            (
                FRAG_TALENT_SOURCE_STAFF_UNPERMITTED,
                TalentRecordScopeSurface::Staff,
                false,
            ),
            (FRAG_TALENT_SOURCE_INBOX, TalentRecordScopeSurface::Inbox, true),
            (
                FRAG_TALENT_SOURCE_INBOX_UNPERMITTED,
                TalentRecordScopeSurface::Inbox,
                false,
            ),
        ] {
            assert_eq!(
                talent_source_scope_fragment_kind(kind),
                Some((surface, permitted)),
                "{kind}"
            );
            assert_eq!(
                talent_source_scope_fragment(kind, &actor()),
                Some(talent_source_read_scope(&actor(), surface, permitted)),
                "{kind}"
            );
            let scope = talent_source_scope_fragment(kind, &actor()).expect("fragment kind");
            assert_eq!(scope.args.len(), TALENT_SOURCE_SCOPE_BIND_COUNT, "{kind}");
            assert_eq!(
                scope.where_clause.matches('?').count(),
                TALENT_SOURCE_SCOPE_BIND_COUNT,
                "{kind}"
            );
            assert!(!scope.where_clause.contains(';'), "{kind}");
        }
        assert_eq!(talent_source_scope_fragment_kind("records_frag_unknown"), None);
        assert_eq!(talent_source_scope_fragment_kind("records_rd_unknown"), None);
        assert_eq!(
            talent_source_scope_fragment("records_guard_unknown", &actor()),
            None
        );
    }

    #[test]
    fn talent_point_read_kinds_keep_the_talent_binds_and_heads() {
        assert_eq!(
            talent_workspace_record_read_kind(RD_TALENT_WORKSPACE_RECORD_READ),
            Some(true)
        );
        assert_eq!(
            talent_workspace_record_read_kind(RD_TALENT_WORKSPACE_RECORD_READ_UNPERMITTED),
            Some(false)
        );
        assert_eq!(
            talent_workspace_record_read_kind(RD_TALENT_WORKSPACE_RECORD_SOURCE),
            None
        );
        assert_eq!(talent_workspace_record_read_kind(FRAG_TALENT_SOURCE_RECORDS), None);
        let source = talent_workspace_record_source_sql();
        assert!(source.starts_with("SELECT capability,company_id FROM (SELECT r.id,r.company_id,"));
        assert!(source.ends_with("actual_talent_source WHERE id=? LIMIT 1"));
        assert_eq!(source.matches("UNION ALL").count(), 4);
        assert_eq!(source.matches('?').count(), TALENT_WORKSPACE_RECORD_SOURCE_BIND_COUNT);
        for (permitted, literal) in [(true, "AND TRUE AND"), (false, "AND FALSE AND")] {
            let sql = talent_workspace_record_read_sql(&actor(), permitted);
            assert!(sql.starts_with(
                "SELECT 1 FROM workspace_records WHERE module_id='talent' AND id=? AND EXISTS(WITH talent_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT r.id,"
            ));
            assert!(sql.contains(literal), "{sql}");
            assert!(sql.contains("talent_source.id=workspace_records.id"));
            assert!(sql.contains("talent_source.company_id=workspace_records.company_id"));
            assert_eq!(sql.matches("UNION ALL").count(), 4);
            assert_eq!(sql.matches('?').count(), TALENT_WORKSPACE_RECORD_READ_BIND_COUNT);
            assert!(!sql.contains(';'), "{sql}");
            for capability in TALENT_SOURCE_CAPABILITIES {
                assert_eq!(sql.matches(&format!("talent_source.capability='{capability}'")).count(), 1, "{capability}");
            }
        }
    }

    #[test]
    fn fragment_passes_the_records_fragment_planner_guards() {
        for surface in [
            TalentRecordScopeSurface::Records,
            TalentRecordScopeSurface::Staff,
            TalentRecordScopeSurface::Inbox,
        ] {
            let scope = talent_source_read_scope(&actor(), surface, true);
            assert!(!scope.where_clause.is_empty());
            assert!(!scope.where_clause.contains(';'));
            assert!(!scope.where_clause.contains("--"));
            assert!(!scope.where_clause.contains("/*"));
            assert!(!scope.where_clause.contains("*/"));
            assert!(scope.where_clause.chars().count() <= 512 * 1024);
        }
    }
}
