//! Native Records-side fragment for the Manufacturing source list scope.
//! This ports the enforced-mode fragment of the TypeScript
//! former `manufacturingSourceReadScope` export in
//! `modules/manufacturing/server/src/adapters/record-purchases.ts` (deleted;
//! its consumers are rewired to the `records_frag_manufacturing_*`
//! kinds below afterwards). Records/Collaboration list, search and page
//! reads resolve one kind per surface and splice the returned fragment
//! exactly where the TypeScript fragment was spliced, before their `LIMIT`.
//! The expansion is byte-identical to the TS fragment: the four-branch
//! purchase-scoped production source union (specification, order, scenario,
//! recommendation — the same rows as the Manufacturing-native
//! `purchase-workspace-records` plan), the `production_source_clock` CTE,
//! the `records.read` assignment probe, the assignment-module probes and
//! the four history purchase predicates.
//!
//! Mode gating stays with the caller, exactly as in TS: the enforcement
//! mode check and the shadow-mode `readPurchasedAccess` telemetry read
//! (capability `manufacturing.execution`) are not rendered here. The
//! unenforced kinds return that TS answer directly
//! (`{where:"TRUE",args:[]}`); callers that gate mode themselves never
//! resolve them.

/// Purchase capabilities consulted by the scope, in TS definition order:
/// execution history, planning-basic history, BOM history, advanced-MRP.
pub const MANUFACTURING_SOURCE_CAPABILITIES: [&str; 4] = [
    "manufacturing.execution",
    "planning.basic",
    "manufacturing.bom",
    "planning.advanced-mrp",
];

/// Bind count of every enforced fragment below: department (scoped-rows
/// projection), branch twice, the assignment triple, the selected
/// assignment id and the actor modules JSON. Unenforced kinds bind nothing.
pub const MANUFACTURING_SOURCE_SCOPE_BIND_COUNT: usize = 8;

/// Command-plan fragment-producing kind for the Records surface, enforced.
pub const FRAG_MANUFACTURING_SOURCE_RECORDS: &str = "records_frag_manufacturing_source_records";
/// Records-surface fragment for a non-enforced actor (`TRUE` literal, no binds).
pub const FRAG_MANUFACTURING_SOURCE_RECORDS_UNENFORCED: &str =
    "records_frag_manufacturing_source_records_unenforced";
/// Staff-surface fragment for an enforced actor.
pub const FRAG_MANUFACTURING_SOURCE_STAFF: &str = "records_frag_manufacturing_source_staff";
/// Staff-surface fragment for a non-enforced actor (`TRUE` literal, no binds).
pub const FRAG_MANUFACTURING_SOURCE_STAFF_UNENFORCED: &str =
    "records_frag_manufacturing_source_staff_unenforced";
/// Inbox-surface fragment for an enforced actor.
pub const FRAG_MANUFACTURING_SOURCE_INBOX: &str = "records_frag_manufacturing_source_inbox";
/// Inbox-surface fragment for a non-enforced actor (`TRUE` literal, no binds).
pub const FRAG_MANUFACTURING_SOURCE_INBOX_UNENFORCED: &str =
    "records_frag_manufacturing_source_inbox_unenforced";

/// Resolve a fragment-producing kind to its `(surface, enforced)` pair.
/// `None` for every unregistered discriminator; fragment kinds are never
/// reported as reads or guards.
pub fn manufacturing_source_scope_fragment_kind(
    kind: &str,
) -> Option<(ManufacturingRecordScopeSurface, bool)> {
    Some(match kind {
        FRAG_MANUFACTURING_SOURCE_RECORDS => (ManufacturingRecordScopeSurface::Records, true),
        FRAG_MANUFACTURING_SOURCE_RECORDS_UNENFORCED => {
            (ManufacturingRecordScopeSurface::Records, false)
        }
        FRAG_MANUFACTURING_SOURCE_STAFF => (ManufacturingRecordScopeSurface::Staff, true),
        FRAG_MANUFACTURING_SOURCE_STAFF_UNENFORCED => {
            (ManufacturingRecordScopeSurface::Staff, false)
        }
        FRAG_MANUFACTURING_SOURCE_INBOX => (ManufacturingRecordScopeSurface::Inbox, true),
        FRAG_MANUFACTURING_SOURCE_INBOX_UNENFORCED => {
            (ManufacturingRecordScopeSurface::Inbox, false)
        }
        _ => return None,
    })
}

/// Render the fragment selected by a fragment-producing kind. `None` for
/// unregistered kinds.
pub fn manufacturing_source_scope_fragment(
    kind: &str,
    actor: &ManufacturingRecordScopeActor<'_>,
) -> Option<ManufacturingSourceReadScope> {
    let (surface, enforced) = manufacturing_source_scope_fragment_kind(kind)?;
    Some(manufacturing_source_read_scope(actor, surface, enforced))
}

/// Closed list surface a Manufacturing source id can be read through.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManufacturingRecordScopeSurface {
    /// `workspace_records.id` / `workspace_records.company_id`.
    Records,
    /// `staff_notifications.record_id` / `staff_notifications.company_id`.
    Staff,
    /// `e.source_id` / `e.company_id` (inbox notifications alias `e`).
    Inbox,
}

/// Actor facts bound by the enforced fragment, in the retained TS `args`
/// order: department, branch, branch, assignment triple, selected
/// assignment, modules JSON. There is no company bind: company comes from
/// the surface column. `modules_json` is the caller's
/// `JSON.stringify(actor.modules)` rendering.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ManufacturingRecordScopeActor<'a> {
    pub department_id: Option<&'a str>,
    pub branch_id: Option<&'a str>,
    pub assignment_id: &'a str,
    pub user_id: &'a str,
    pub role: &'a str,
    pub modules_json: &'a str,
}

/// Scope fragment: `?`-dialect predicate text plus its binds in TS `args`
/// order, ready to splice at the Records fragment marker.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManufacturingSourceReadScope {
    pub where_clause: String,
    pub args: Vec<Option<String>>,
}

/// Native identity probe for the Records surface (`nativeIds` in TS):
/// the four production identity tables, no company filter.
const MANUFACTURING_NATIVE_IDS_SQL: &str = "SELECT id FROM manufacturing_specifications UNION ALL SELECT id FROM manufacturing_orders UNION ALL SELECT id FROM planning_scenarios UNION ALL SELECT id FROM planning_recommendations";

/// `manufacturingClockCte("production_source_clock")` with the package
/// clock inlined.
const MANUFACTURING_SOURCE_CLOCK_CTE: &str = "production_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)";

/// Specification purchase rows (`manufacturingPurchaseSpecificationRows`).
const MANUFACTURING_SPECIFICATION_ROWS: &str = r#"SELECT s.id,s.company_id,NULL::text branch_id,false advanced,
 jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness
 FROM manufacturing_specifications s"#;

/// Planning scenario purchase rows (`planningPurchaseScenarioRows`).
const MANUFACTURING_SCENARIO_ROWS: &str = r#"SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,
 (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,
 jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness
 FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'
 AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id
 AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint
 WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL"#;

/// Planning recommendation purchase rows (`planningPurchaseRecommendationRows`).
fn manufacturing_recommendation_rows() -> String {
    format!(
        "SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN ({MANUFACTURING_SCENARIO_ROWS}) s ON s.id=r.scenario_id"
    )
}

/// Order purchase rows (`manufacturingPurchaseOrderRows`).
fn manufacturing_order_rows() -> String {
    format!(
        "SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,\n jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness\n FROM manufacturing_orders o JOIN ({}) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version\n JOIN ({MANUFACTURING_SPECIFICATION_ROWS}) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id\n JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id",
        manufacturing_recommendation_rows()
    )
}

/// Planning purchase rows wrapper (`planningRows` in TS `purchases.ts`).
fn manufacturing_planning_rows(source: &str) -> String {
    format!(
        "SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM ({source}) planning JOIN ({MANUFACTURING_SPECIFICATION_ROWS}) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id"
    )
}

/// The four-branch purchase record union (`manufacturingPurchaseRecordRows`).
fn manufacturing_record_rows() -> String {
    format!(
        "SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM ({MANUFACTURING_SPECIFICATION_ROWS}) spec\n UNION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,advanced,witness FROM ({}) production\n UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM ({}) scenario\n UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM ({}) recommendation",
        manufacturing_order_rows(),
        manufacturing_planning_rows(MANUFACTURING_SCENARIO_ROWS),
        manufacturing_planning_rows(&manufacturing_recommendation_rows()),
    )
}

/// History purchase sources for `production_source.company_id` at the
/// sampled clock: current non-inactive grants UNION retained history rights.
const MANUFACTURING_PURCHASE_SOURCES: &str = r#"(SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_source.company_id AND starts_at<=production_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_source.company_id AND retained_at<=production_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'')"#;

/// History-purpose purchase predicate for one capability's candidate
/// package v1, with its single dependency probe when present. The
/// package/dependency ids are closed internal constants, never caller SQL.
fn history_purchase_predicate(package_id: &str, dependency: Option<&str>) -> String {
    match dependency {
        None => format!(
            "((EXISTS(SELECT 1 FROM {MANUFACTURING_PURCHASE_SOURCES} purchase WHERE purchase.package_id='{package_id}' AND purchase.package_version=1)))"
        ),
        Some(parent_id) => format!(
            "((EXISTS(SELECT 1 FROM {MANUFACTURING_PURCHASE_SOURCES} purchase WHERE purchase.package_id='{package_id}' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM {MANUFACTURING_PURCHASE_SOURCES} parent WHERE parent.package_id='{parent_id}' AND parent.package_version IN (1))))"
        ),
    }
}

/// `assignmentReadSql("production_source", "records.read")` rendering.
fn assignment_read_sql() -> &'static str {
    r#"EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_source.department_id))"#
}

/// Render the Manufacturing source fragment for one surface. `enforced`
/// selects the TS mode arm: the full enforced fragment with the eight
/// `args` binds, or the non-enforced `{where:"TRUE",args:[]}` answer.
pub fn manufacturing_source_read_scope(
    actor: &ManufacturingRecordScopeActor<'_>,
    surface: ManufacturingRecordScopeSurface,
    enforced: bool,
) -> ManufacturingSourceReadScope {
    if !enforced {
        return ManufacturingSourceReadScope {
            where_clause: "TRUE".to_string(),
            args: Vec::new(),
        };
    }
    let (id, company, relevant) = match surface {
        ManufacturingRecordScopeSurface::Records => (
            "workspace_records.id",
            "workspace_records.company_id",
            format!(
                "EXISTS(SELECT 1 FROM ({MANUFACTURING_NATIVE_IDS_SQL}) native_production WHERE native_production.id=workspace_records.id)"
            ),
        ),
        ManufacturingRecordScopeSurface::Staff => (
            "staff_notifications.record_id",
            "staff_notifications.company_id",
            "staff_notifications.record_type IN ('manufacturing_spec','manufacturing_order','production_run','planning_scenario','planning_recommendation')".to_string(),
        ),
        ManufacturingRecordScopeSurface::Inbox => (
            "e.source_id",
            "e.company_id",
            "e.source_type IN ('manufacturing_spec','manufacturing_order','production_run','planning_scenario','planning_recommendation')".to_string(),
        ),
    };
    let execution = history_purchase_predicate("manufacturing", None);
    let basic = history_purchase_predicate("manufacturing", None);
    let bom = history_purchase_predicate("manufacturing", None);
    let advanced = history_purchase_predicate("manufacturing-mrp", Some("manufacturing"));
    let tail = format!(
        "CROSS JOIN production_source_clock WHERE production_source.id={id} AND production_source.company_id={company} AND (production_source.branch_id IS NULL OR ?::text IS NULL OR production_source.branch_id=?) AND {assignment} AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array(production_source.module_id))) AND ?::jsonb @> jsonb_build_array(production_source.module_id) AND CASE WHEN production_source.kind='specification' THEN {bom} WHEN production_source.kind='order' THEN {execution} ELSE {basic} END AND (NOT production_source.advanced OR {advanced})",
        assignment = assignment_read_sql(),
    );
    let visible = format!(
        "EXISTS(WITH {clock} SELECT 1 FROM (SELECT source.*,?::text department_id FROM ({rows}) source) production_source {tail})",
        clock = MANUFACTURING_SOURCE_CLOCK_CTE,
        rows = manufacturing_record_rows(),
    );
    let bind = |value: &str| Some(value.to_string());
    let args = vec![
        actor.department_id.map(str::to_string),
        actor.branch_id.map(str::to_string),
        actor.branch_id.map(str::to_string),
        bind(actor.assignment_id),
        bind(actor.user_id),
        bind(actor.role),
        bind(actor.assignment_id),
        bind(actor.modules_json),
    ];
    ManufacturingSourceReadScope {
        where_clause: format!("(NOT ({relevant}) OR {visible})"),
        args,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> ManufacturingRecordScopeActor<'static> {
        ManufacturingRecordScopeActor {
            department_id: Some("dept-1"),
            branch_id: None,
            assignment_id: "assignment-1",
            user_id: "user-1",
            role: "planner",
            modules_json: "[\"manufacturing\"]",
        }
    }

    #[test]
    fn binds_keep_the_retained_args_order() {
        let scope =
            manufacturing_source_read_scope(&actor(), ManufacturingRecordScopeSurface::Records, true);
        assert_eq!(
            scope.args,
            [
                Some("dept-1".to_string()),
                None,
                None,
                Some("assignment-1".to_string()),
                Some("user-1".to_string()),
                Some("planner".to_string()),
                Some("assignment-1".to_string()),
                Some("[\"manufacturing\"]".to_string()),
            ]
        );
        // Every `?` placeholder (department projection, branch pair,
        // assignment triple, selected assignment, modules JSON) is bound.
        assert_eq!(scope.where_clause.matches('?').count(), scope.args.len());
    }

    #[test]
    fn records_surface_keeps_the_native_identity_relevant_wrapper() {
        let scope =
            manufacturing_source_read_scope(&actor(), ManufacturingRecordScopeSurface::Records, true);
        assert!(scope.where_clause.starts_with(
            "(NOT (EXISTS(SELECT 1 FROM (SELECT id FROM manufacturing_specifications UNION ALL "
        ));
        assert!(scope
            .where_clause
            .contains("native_production.id=workspace_records.id"));
        assert!(scope
            .where_clause
            .contains("production_source.company_id=workspace_records.company_id"));
        assert!(!scope.where_clause.contains("record_type IN ("));
        // 3 UNION ALL in the identity probe + 3 between the record branches.
        assert_eq!(scope.where_clause.matches("UNION ALL").count(), 6);
    }

    #[test]
    fn staff_and_inbox_surfaces_keep_the_record_type_wrapper() {
        for (surface, id, company, record_type) in [
            (
                ManufacturingRecordScopeSurface::Staff,
                "staff_notifications.record_id",
                "staff_notifications.company_id",
                "staff_notifications.record_type",
            ),
            (
                ManufacturingRecordScopeSurface::Inbox,
                "e.source_id",
                "e.company_id",
                "e.source_type",
            ),
        ] {
            let scope = manufacturing_source_read_scope(&actor(), surface, true);
            assert!(scope.where_clause.starts_with(&format!(
                "(NOT ({record_type} IN ('manufacturing_spec','manufacturing_order','production_run','planning_scenario','planning_recommendation')) OR EXISTS(WITH production_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT source.*,?::text department_id FROM (SELECT 'specification'::text kind,"
            )));
            assert!(scope
                .where_clause
                .contains(&format!("production_source.id={id}")));
            assert!(scope
                .where_clause
                .contains(&format!("production_source.company_id={company}")));
            assert_eq!(scope.where_clause.matches("UNION ALL").count(), 3);
            assert_eq!(
                scope.where_clause.matches('?').count(),
                MANUFACTURING_SOURCE_SCOPE_BIND_COUNT
            );
        }
    }

    #[test]
    fn scope_keeps_the_four_branch_union_and_purchase_terms() {
        let scope =
            manufacturing_source_read_scope(&actor(), ManufacturingRecordScopeSurface::Records, true);
        for branch in [
            "'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text capability",
            "SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id",
            "SELECT 'scenario','planning_scenario','planning','planning.basic',id",
            "SELECT 'recommendation','planning_recommendation','planning','planning.basic',id",
        ] {
            assert!(scope.where_clause.contains(branch), "{branch}");
        }
        assert_eq!(
            scope
                .where_clause
                .matches("purchase.package_id='manufacturing' AND purchase.package_version=1")
                .count(),
            3
        );
        assert_eq!(
            scope
                .where_clause
                .matches("purchase.package_id='manufacturing-mrp' AND purchase.package_version=1")
                .count(),
            1
        );
        assert_eq!(
            scope
                .where_clause
                .matches("parent.package_id='manufacturing' AND parent.package_version IN (1)")
                .count(),
            1
        );
        // Two clock samples per predicate sources embedding (grants +
        // history rights); advanced embeds sources twice (purchase+parent).
        assert_eq!(
            scope.where_clause.matches("production_source_clock.now_ms").count(),
            10
        );
        assert_eq!(
            scope
                .where_clause
                .matches("iam_role_allows(g.role,g.company_id,'records.read')")
                .count(),
            1
        );
        assert!(scope.where_clause.contains(
            "CASE WHEN production_source.kind='specification' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_source.company_id AND starts_at<=production_source_clock.now_ms AND state<>'inactive'"
        ));
        assert!(scope
            .where_clause
            .contains("WHEN production_source.kind='order' THEN ((EXISTS("));
        assert!(scope
            .where_clause
            .contains("ELSE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version"));
        assert!(scope
            .where_clause
            .contains("AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=?"));
        assert!(scope.where_clause.contains(
            "selected.modules_json::jsonb @> jsonb_build_array(production_source.module_id)"
        ));
        assert!(scope
            .where_clause
            .contains("AND ?::jsonb @> jsonb_build_array(production_source.module_id)"));
        assert!(scope.where_clause.contains(
            "production_source.branch_id IS NULL OR ?::text IS NULL OR production_source.branch_id=?"
        ));
    }

    #[test]
    fn fragment_kinds_resolve_to_surface_and_mode() {
        for (kind, surface, enforced) in [
            (FRAG_MANUFACTURING_SOURCE_RECORDS, ManufacturingRecordScopeSurface::Records, true),
            (
                FRAG_MANUFACTURING_SOURCE_RECORDS_UNENFORCED,
                ManufacturingRecordScopeSurface::Records,
                false,
            ),
            (FRAG_MANUFACTURING_SOURCE_STAFF, ManufacturingRecordScopeSurface::Staff, true),
            (
                FRAG_MANUFACTURING_SOURCE_STAFF_UNENFORCED,
                ManufacturingRecordScopeSurface::Staff,
                false,
            ),
            (FRAG_MANUFACTURING_SOURCE_INBOX, ManufacturingRecordScopeSurface::Inbox, true),
            (
                FRAG_MANUFACTURING_SOURCE_INBOX_UNENFORCED,
                ManufacturingRecordScopeSurface::Inbox,
                false,
            ),
        ] {
            assert_eq!(
                manufacturing_source_scope_fragment_kind(kind),
                Some((surface, enforced)),
                "{kind}"
            );
            assert_eq!(
                manufacturing_source_scope_fragment(kind, &actor()),
                Some(manufacturing_source_read_scope(&actor(), surface, enforced)),
                "{kind}"
            );
            let scope = manufacturing_source_scope_fragment(kind, &actor()).expect("fragment kind");
            if enforced {
                assert_eq!(scope.args.len(), MANUFACTURING_SOURCE_SCOPE_BIND_COUNT, "{kind}");
                assert_eq!(
                    scope.where_clause.matches('?').count(),
                    MANUFACTURING_SOURCE_SCOPE_BIND_COUNT,
                    "{kind}"
                );
            } else {
                assert_eq!(scope.where_clause, "TRUE", "{kind}");
                assert!(scope.args.is_empty(), "{kind}");
            }
            assert!(!scope.where_clause.contains(';'), "{kind}");
        }
        assert_eq!(manufacturing_source_scope_fragment_kind("records_frag_unknown"), None);
        assert_eq!(manufacturing_source_scope_fragment_kind("records_rd_unknown"), None);
        assert_eq!(
            manufacturing_source_scope_fragment("records_guard_unknown", &actor()),
            None
        );
    }

    #[test]
    fn fragment_passes_the_records_fragment_planner_guards() {
        for surface in [
            ManufacturingRecordScopeSurface::Records,
            ManufacturingRecordScopeSurface::Staff,
            ManufacturingRecordScopeSurface::Inbox,
        ] {
            let scope = manufacturing_source_read_scope(&actor(), surface, true);
            assert!(!scope.where_clause.is_empty());
            assert!(!scope.where_clause.contains(';'));
            assert!(!scope.where_clause.contains("--"));
            assert!(!scope.where_clause.contains("/*"));
            assert!(!scope.where_clause.contains("*/"));
            assert!(scope.where_clause.chars().count() <= 512 * 1024);
        }
    }
}
