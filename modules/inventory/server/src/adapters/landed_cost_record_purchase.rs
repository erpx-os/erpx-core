//! Records-surface enforced landed-cost-source read scope.
//!
//! Rust port of the records branch of the retained TypeScript
//! `landedCostSourceReadScope` (`adapters/landed-cost-record-purchases.ts:11-17`)
//! at enforced commerce mode, records surface only: a records row
//! passes when it is not a relevant native inventory landed cost, or
//! when the landed-cost purchase source exists under the
//! `landed_source` clock with branch and current-assignment
//! (`finance.read`) scope and ALL of the `supply.advanced-inventory`,
//! `supply.receiving` and `supply.stock` history purchase predicates.
//! A department actor, or an actor without `finance.read`, only ever
//! passes the `NOT (relevant)` term. Unlike the transfer/count
//! scopes, relevance carries NO module gate: any
//! `inventory_landed_costs` row backing `workspace_records.id` is
//! relevant.
//!
//! The commerce mode gate stays the caller's: this port assumes
//! enforced mode exactly like the retained `mode === 'enforced'`
//! shapes. Bind order is the retained
//! `[branchId, branchId, assignmentId, userId, role]`. Purchase
//! predicates render in-crate over the Commercial catalogue (the
//! same `packages.v1.json` the Commerce port loads): this crate
//! does not depend on the Commercial server crate, so the history
//! renderer is ported here byte-exact with the retained builder,
//! mirroring `count_record_purchase`. The source-row bodies below
//! are the rendered retained rows (`landedCostPurchaseSourceRows`
//! over `commerceLandedCostReceiptSources` with the shared child
//! aggregators expanded).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LandedCostRecordActor {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub assignment_id: String,
    pub user_id: String,
    pub role: String,
    pub permissions: Vec<String>,
}

impl LandedCostRecordActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    fn department_present(&self) -> bool {
        // Retained truthiness: an empty department id is absent.
        self.department_id
            .as_deref()
            .is_some_and(|value| !value.is_empty())
    }
}

const RECORD_ID: &str = "workspace_records.id";
const RECORD_COMPANY: &str = "workspace_records.company_id";
const PERMISSION: &str = "finance.read";
const CLOCK: &str = "landed_source_clock.now_ms";

/// Records-surface relevance, retained verbatim: a backing
/// `inventory_landed_costs` row, with NO module gate.
const RELEVANT: &str = "EXISTS(SELECT 1 FROM inventory_landed_costs actual_landed_cost WHERE actual_landed_cost.id=workspace_records.id)";

/// Retained `assignmentReadSql("landed_source", "finance.read")`
/// from the identity record-source-authority owner, byte-exact.
const ASSIGNMENT_READ_SQL: &str = concat!(
    "EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=landed_source.company_id\n",
    "    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n",
    "    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n",
    "    AND iam_role_allows(g.role,g.company_id,'finance.read')\n",
    "    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=landed_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=landed_source.department_id))"
);

/// Retained `commerceLandedCostReceiptSources` body byte-exact.
const RECEIPT_SOURCES: &str = r#"SELECT f.id,o.id order_id,o.company_id,o.branch_id,o.warehouse_id,f.journal_id,w.status='active' warehouse_active,
 jsonb_build_object('receipt',jsonb_build_array(f.id,f.order_id,f.fulfillment_date,f.journal_id,f.created_at),'order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.kind,o.currency),'lines',COALESCE((SELECT jsonb_agg(jsonb_build_object('id',fl.id,'orderLine',fl.order_line_id,'product',ol.product_id,'kind',ol.item_type,'quantity',fl.quantity_milli,'value',fl.value_minor,'lots',COALESCE((SELECT jsonb_agg(to_jsonb(a) ORDER BY a.id) FROM inventory_fulfillment_lot_allocations a WHERE a.fulfillment_line_id=fl.id),'[]'::jsonb)) ORDER BY fl.id) FROM commerce_fulfillment_lines fl JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id WHERE fl.fulfillment_id=f.id),'[]'::jsonb)) witness
 FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id AND o.kind='purchase' JOIN commerce_warehouses w ON w.id=o.warehouse_id AND w.company_id=o.company_id AND w.branch_id=o.branch_id
 WHERE EXISTS(SELECT 1 FROM commerce_fulfillment_lines fl JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND ol.item_type<>'service' WHERE fl.fulfillment_id=f.id)"#;

/// Retained `childJsonAggSql` expansion for the landed-cost lines.
const CHILD_LINES: &str = "(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM inventory_landed_cost_lines line WHERE line.landed_cost_id=c.id)";

/// Retained `childJoinJsonAggSql` expansion for the landed-cost lots.
const CHILD_LOTS: &str = "(SELECT jsonb_agg(to_jsonb(lot) ORDER BY lot.id) FROM inventory_landed_cost_lots lot JOIN inventory_landed_cost_lines line ON line.id=lot.landed_cost_line_id WHERE line.landed_cost_id=c.id)";

/// Retained `landedCostPurchaseSourceRows` body byte-exact.
fn purchase_source_rows() -> String {
    format!(
        "SELECT c.id,c.company_id,c.branch_id,receipt.warehouse_id,c.fulfillment_id,receipt.order_id,receipt.warehouse_active,\n jsonb_build_object('cost',to_jsonb(c)-'version'-'updated_at'-'status'-'approved_by'-'review_reason'-'journal_id','receipt',receipt.witness,'lines',COALESCE({CHILD_LINES},'[]'::jsonb),'lots',COALESCE({CHILD_LOTS},'[]'::jsonb)) witness\n FROM inventory_landed_costs c JOIN ({RECEIPT_SOURCES}) receipt ON receipt.id=c.fulfillment_id AND receipt.company_id=c.company_id AND receipt.branch_id=c.branch_id"
    )
}

/// Retained `sourceScopeRowsSql(landedCostPurchaseSourceRows, 's')`.
fn scoped_sources() -> String {
    format!(
        "SELECT s.*,NULL::text department_id FROM ({}) s",
        purchase_source_rows()
    )
}

/// One Commercial catalogue package definition (history rendering
/// needs only these fields).
struct CataloguePackage {
    id: String,
    version: i64,
    visible: Vec<String>,
    included: Vec<String>,
    dependencies: Vec<String>,
}

/// The Commercial catalogue contract, loaded exactly as the Commerce
/// port loads it (same checked-in `packages.v1.json`).
fn catalogue() -> &'static [CataloguePackage] {
    static CATALOGUE: std::sync::OnceLock<Vec<CataloguePackage>> = std::sync::OnceLock::new();
    CATALOGUE
        .get_or_init(|| {
            let document: serde_json::Value = serde_json::from_str(include_str!(
                "../../../../commercial/server/resources/packages.v1.json"
            ))
            .expect("commercial catalogue contract must be valid JSON");
            let strings = |value: &serde_json::Value| -> Vec<String> {
                value
                    .as_array()
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| item.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default()
            };
            document
                .get("packages")
                .and_then(serde_json::Value::as_array)
                .expect("commercial catalogue packages")
                .iter()
                .map(|package| CataloguePackage {
                    id: package
                        .get("id")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    version: package
                        .get("version")
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or_default(),
                    visible: package
                        .get("visibleCapabilities")
                        .map(strings)
                        .unwrap_or_default(),
                    included: package
                        .get("includedCapabilities")
                        .map(strings)
                        .unwrap_or_default(),
                    dependencies: package.get("dependencies").map(strings).unwrap_or_default(),
                })
                .collect()
        })
        .as_slice()
}

fn sql_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn source_probe(source: &str, alias: &str, clause: &str, version_predicate: &str) -> String {
    format!("EXISTS(SELECT 1 FROM {source} {alias} WHERE {clause}{version_predicate})")
}

fn source_projection(source: &str, company: &str, predicate: &str) -> String {
    format!(
        "SELECT package_id,package_version FROM {source} WHERE company_id={company} AND {predicate}"
    )
}

/// Retained `purchasedCapabilityPredicate(company, capability,
/// 'history', now)` byte-exact, in-crate: this crate does not depend
/// on `erpx-commercial-server`, and every retained call site here
/// uses the `history` purpose under the `landed_source` clock. The
/// fragment carries no binds; a capability outside the catalogue
/// renders `FALSE`, as retained. Company/now expressions are fixed
/// code-owned identifiers.
fn purchased(company: &str, capability: &str) -> String {
    let definitions = catalogue();
    let candidates: Vec<&CataloguePackage> = definitions
        .iter()
        .filter(|definition| {
            definition
                .visible
                .iter()
                .chain(definition.included.iter())
                .any(|value| value == capability)
        })
        .collect();
    if candidates.is_empty() {
        return "FALSE".to_owned();
    }
    let versions_of = |id: &str| -> String {
        definitions
            .iter()
            .filter(|definition| definition.id == id)
            .map(|definition| definition.version.to_string())
            .collect::<Vec<_>>()
            .join(",")
    };
    let sources = format!(
        "{}\n      UNION {}",
        source_projection(
            "company_package_grants",
            company,
            &format!("starts_at<={CLOCK} AND state<>'inactive'"),
        ),
        source_projection(
            "company_package_history_rights",
            company,
            &format!(
                "retained_at<={CLOCK}\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>''"
            ),
        ),
    );
    let render_candidate = |definition: &CataloguePackage| -> String {
        let mut out = String::from("(");
        out.push_str(&source_probe(
            &format!("({sources})"),
            "purchase",
            &format!(
                "purchase.package_id={} AND purchase.package_version",
                sql_literal(&definition.id)
            ),
            &format!("={}", definition.version),
        ));
        for dependency in &definition.dependencies {
            out.push_str(" AND ");
            out.push_str(&source_probe(
                &format!("({sources})"),
                "parent",
                &format!(
                    "parent.package_id={} AND parent.package_version",
                    sql_literal(dependency)
                ),
                &format!(" IN ({})", versions_of(dependency)),
            ));
        }
        out.push(')');
        out
    };
    format!(
        "({})",
        candidates
            .iter()
            .map(|definition| render_candidate(definition))
            .collect::<Vec<_>>()
            .join(" OR ")
    )
}

/// Retained landed-cost capabilities (`:15`) in retained order; ALL
/// three history predicates must hold.
pub const CAPABILITIES: [&str; 3] = [
    "supply.advanced-inventory",
    "supply.receiving",
    "supply.stock",
];

/// Retained `clockScopedPurchaseExistsSql('landed_source', ...)` at
/// the records surface (`:15`).
fn visible() -> String {
    let capability_predicate = CAPABILITIES
        .iter()
        .map(|capability| purchased("landed_source.company_id", capability))
        .collect::<Vec<_>>()
        .join(" AND ");
    format!(
        "EXISTS(WITH landed_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM ({}) landed_source CROSS JOIN landed_source_clock WHERE landed_source.id={RECORD_ID} AND landed_source.company_id={RECORD_COMPANY} AND (?::text IS NULL OR landed_source.branch_id=?) AND {ASSIGNMENT_READ_SQL} AND {capability_predicate})",
        scoped_sources()
    )
}

/// Enforced records landed-cost-source scope as `(where, binds)`;
/// the caller has already resolved enforced commerce mode (the
/// retained mode gate itself stays caller-side). Bind order is
/// `[branch_id, branch_id, assignment_id, user_id, role]` on the
/// permitted branch and empty when denied.
pub fn landed_cost_source_read_scope_records_enforced(
    actor: &LandedCostRecordActor,
) -> (String, Vec<Option<String>>) {
    if actor.department_present() || !actor.has_permission(PERMISSION) {
        return (format!("NOT ({RELEVANT})"), vec![]);
    }
    let binds = vec![
        actor.branch_id.clone(),
        actor.branch_id.clone(),
        Some(actor.assignment_id.clone()),
        Some(actor.user_id.clone()),
        Some(actor.role.clone()),
    ];
    (format!("(NOT ({RELEVANT}) OR {})", visible()), binds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn hash(sql: &str) -> String {
        format!("{:x}", Sha256::digest(sql.as_bytes()))
    }

    fn production() -> bool {
        std::env::var("NODE_ENV").ok().as_deref() == Some("production")
    }

    fn permitted() -> LandedCostRecordActor {
        LandedCostRecordActor {
            company_id: "company-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: None,
            assignment_id: "assignment-1".to_owned(),
            user_id: "user-1".to_owned(),
            role: "finance_operator".to_owned(),
            permissions: vec!["finance.read".to_owned()],
        }
    }

    const DENIED: &str = "NOT (EXISTS(SELECT 1 FROM inventory_landed_costs actual_landed_cost WHERE actual_landed_cost.id=workspace_records.id))";

    #[test]
    fn permitted_scope_binds_match_holes() {
        let actor = permitted();
        let (sql, binds) = landed_cost_source_read_scope_records_enforced(&actor);
        assert_eq!(sql.matches('?').count(), binds.len());
        assert_eq!(binds.len(), 5);
        assert_eq!(
            binds,
            vec![
                Some("branch-1".to_owned()),
                Some("branch-1".to_owned()),
                Some("assignment-1".to_owned()),
                Some("user-1".to_owned()),
                Some("finance_operator".to_owned()),
            ]
        );
        assert!(sql.starts_with("(NOT (EXISTS(SELECT 1 FROM inventory_landed_costs actual_landed_cost WHERE actual_landed_cost.id=workspace_records.id)) OR EXISTS(WITH landed_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT s.*,NULL::text department_id FROM (SELECT c.id,c.company_id,c.branch_id,receipt.warehouse_id,c.fulfillment_id,receipt.order_id,receipt.warehouse_active,"));
        assert!(sql.contains("iam_role_allows(g.role,g.company_id,'finance.read')"));
        assert!(
            sql.contains("purchase.package_id='supply-advanced' AND purchase.package_version=1")
        );
        assert!(sql.contains("parent.package_id='supply' AND parent.package_version IN (1)"));
        assert!(sql.contains("starts_at<=landed_source_clock.now_ms"));
        assert!(
            !sql.contains("module_id='inventory' AND (EXISTS(SELECT 1 FROM inventory_landed_costs")
        );
        if !production() {
            assert_eq!(
                hash(&sql),
                "f587bd6c191e3308f4ff5b424fc6ee57d8c3a31a10d109563d2b7ef91f7ab71c"
            );
        }
    }

    #[test]
    fn permitted_without_branch_binds_null_pair() {
        let mut actor = permitted();
        actor.branch_id = None;
        let (sql, binds) = landed_cost_source_read_scope_records_enforced(&actor);
        assert_eq!(sql.matches('?').count(), binds.len());
        assert_eq!(binds[..2], [None, None]);
    }

    #[test]
    fn denied_without_permission_is_not_relevant() {
        let mut actor = permitted();
        actor.permissions = vec!["inventory.read".to_owned()];
        let (sql, binds) = landed_cost_source_read_scope_records_enforced(&actor);
        assert_eq!(sql, DENIED);
        assert_eq!(sql.matches('?').count(), binds.len());
        assert!(binds.is_empty());
        assert_eq!(
            hash(&sql),
            "7f919da9637fb2839a49112786adb51be7a098c7d501fd3b4ac212d3905f4984"
        );
    }

    #[test]
    fn department_actor_is_denied_even_with_permission() {
        let mut actor = permitted();
        actor.department_id = Some("department-1".to_owned());
        let (sql, binds) = landed_cost_source_read_scope_records_enforced(&actor);
        assert_eq!(sql, DENIED);
        assert_eq!(sql.matches('?').count(), binds.len());
        assert!(binds.is_empty());
    }

    #[test]
    fn empty_department_is_absent() {
        let mut actor = permitted();
        actor.department_id = Some(String::new());
        let (sql, binds) = landed_cost_source_read_scope_records_enforced(&actor);
        assert_eq!(sql.matches('?').count(), binds.len());
        assert_eq!(binds.len(), 5);
    }
}
