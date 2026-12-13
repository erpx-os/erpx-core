//! Records-surface enforced transfer-source read scope.
//!
//! Rust port of the records branch of the retained TypeScript
//! `transferSourceReadScope` (`adapters/transfer-record-purchases.ts:13-27`)
//! at enforced commerce mode, records surface only: a records row
//! passes when it is not a relevant native inventory transfer or
//! transit, or when the transfer/transit source exists under the
//! `transfer_source` clock with branch and current-assignment
//! (`inventory.read`) scope and the `supply.transfers` history
//! purchase predicate. A department actor, or an actor without
//! `inventory.read`, only ever passes the `NOT (relevant)` term.
//!
//! The commerce mode gate stays the caller's: this port assumes
//! enforced mode exactly like the retained `mode === 'enforced'`
//! shapes, and relevance is the records-surface form only
//! (`module_id='inventory'` with a backing `inventory_transfers` or
//! `inventory_transit` row for `workspace_records.id`). Bind order is
//! the retained `[branchId, branchId, assignmentId, userId, role]`.
//! Purchase predicates render in-crate over the Commercial catalogue
//! (the same `packages.v1.json` the Commerce port loads): this crate
//! does not depend on the Commercial server crate, so the history
//! renderer is ported here byte-exact with the retained builder,
//! mirroring `count_record_purchase`.

/// Actor facts the records scope reads. `permissions` is the resolved
/// permission list (`iam.permissions ?? actor.permissions` in the
/// retained context); the retained role fallback applies only when
/// that list is absent, which composition resolves before binding.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TransferRecordActor {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub assignment_id: String,
    pub user_id: String,
    pub role: String,
    pub permissions: Vec<String>,
}

impl TransferRecordActor {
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
const PERMISSION: &str = "inventory.read";
const CLOCK: &str = "transfer_source_clock.now_ms";

/// Records-surface relevance, retained verbatim: module gate over a
/// `inventory_transfers` OR `inventory_transit` backing row.
const RELEVANT: &str = "(module_id='inventory' AND (EXISTS(SELECT 1 FROM inventory_transfers native_transfer WHERE native_transfer.id=workspace_records.id) OR EXISTS(SELECT 1 FROM inventory_transit native_transit WHERE native_transit.id=workspace_records.id)))";

/// Retained `assignmentReadSql("transfer_source", "inventory.read")`
/// from the identity record-source-authority owner, byte-exact.
const ASSIGNMENT_READ_SQL: &str = concat!(
    "EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=transfer_source.company_id\n",
    "    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n",
    "    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n",
    "    AND iam_role_allows(g.role,g.company_id,'inventory.read')\n",
    "    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=transfer_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=transfer_source.department_id))"
);

/// Retained `transferDetailHeadSql` byte-exact.
const DETAIL_HEAD: &str = "SELECT d.id,d.company_id,d.source_branch_id,";

/// Retained `parent` (transfer-record-purchases.ts:23) byte-exact.
const PARENT: &str = "FROM inventory_transit d JOIN inventory_transfers t ON t.id=d.transfer_id AND t.company_id=d.company_id AND t.source_warehouse_id=d.source_warehouse_id AND t.target_warehouse_id=d.target_warehouse_id AND t.source_branch_id=d.source_branch_id AND t.target_branch_id=d.target_branch_id AND t.delivery_mode='transit'";

/// Retained transfer/transit branch source rows (`:24`) byte-exact:
/// both transfer branch projections, then both transit branch
/// projections over the parent join.
fn sources() -> String {
    format!(
        "SELECT id,company_id,source_branch_id branch_id,NULL::text department_id FROM inventory_transfers UNION ALL SELECT id,company_id,target_branch_id,NULL::text FROM inventory_transfers UNION ALL {DETAIL_HEAD}NULL::text {PARENT} UNION ALL SELECT d.id,d.company_id,d.target_branch_id,NULL::text {PARENT}"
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
/// on `erpx-commercial-server`, and the retained call site here uses
/// the `history` purpose under the `transfer_source` clock. The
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

/// Retained `clockScopedPurchaseExistsSql('transfer_source', ...)`
/// at the records surface (`:25`).
fn visible() -> String {
    format!(
        "EXISTS(WITH transfer_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM ({}) transfer_source CROSS JOIN transfer_source_clock WHERE transfer_source.id={RECORD_ID} AND transfer_source.company_id={RECORD_COMPANY} AND (?::text IS NULL OR transfer_source.branch_id=?) AND {ASSIGNMENT_READ_SQL} AND {})",
        sources(),
        purchased("transfer_source.company_id", "supply.transfers")
    )
}

/// Enforced records transfer-source scope as `(where, binds)`; the
/// caller has already resolved enforced commerce mode (the retained
/// mode gate itself stays caller-side). Bind order is
/// `[branch_id, branch_id, assignment_id, user_id, role]` on the
/// permitted branch and empty when denied.
pub fn transfer_source_read_scope_records_enforced(
    actor: &TransferRecordActor,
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

    fn permitted() -> TransferRecordActor {
        TransferRecordActor {
            company_id: "company-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: None,
            assignment_id: "assignment-1".to_owned(),
            user_id: "user-1".to_owned(),
            role: "warehouse_manager".to_owned(),
            permissions: vec!["inventory.read".to_owned()],
        }
    }

    const DENIED: &str = "NOT ((module_id='inventory' AND (EXISTS(SELECT 1 FROM inventory_transfers native_transfer WHERE native_transfer.id=workspace_records.id) OR EXISTS(SELECT 1 FROM inventory_transit native_transit WHERE native_transit.id=workspace_records.id))))";

    #[test]
    fn permitted_scope_binds_match_holes() {
        let actor = permitted();
        let (sql, binds) = transfer_source_read_scope_records_enforced(&actor);
        assert_eq!(sql.matches('?').count(), binds.len());
        assert_eq!(binds.len(), 5);
        assert_eq!(
            binds,
            vec![
                Some("branch-1".to_owned()),
                Some("branch-1".to_owned()),
                Some("assignment-1".to_owned()),
                Some("user-1".to_owned()),
                Some("warehouse_manager".to_owned()),
            ]
        );
        assert!(sql.starts_with("(NOT ((module_id='inventory' AND (EXISTS(SELECT 1 FROM inventory_transfers native_transfer WHERE native_transfer.id=workspace_records.id) OR EXISTS(SELECT 1 FROM inventory_transit native_transit WHERE native_transit.id=workspace_records.id)))) OR EXISTS(WITH transfer_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT id,company_id,source_branch_id branch_id,NULL::text department_id FROM inventory_transfers UNION ALL SELECT id,company_id,target_branch_id,NULL::text FROM inventory_transfers UNION ALL SELECT d.id,d.company_id,d.source_branch_id,NULL::text FROM inventory_transit d JOIN inventory_transfers t ON t.id=d.transfer_id AND t.company_id=d.company_id AND t.source_warehouse_id=d.source_warehouse_id AND t.target_warehouse_id=d.target_warehouse_id AND t.source_branch_id=d.source_branch_id AND t.target_branch_id=d.target_branch_id AND t.delivery_mode='transit' UNION ALL SELECT d.id,d.company_id,d.target_branch_id,NULL::text FROM inventory_transit d JOIN inventory_transfers t ON t.id=d.transfer_id AND t.company_id=d.company_id AND t.source_warehouse_id=d.source_warehouse_id AND t.target_warehouse_id=d.target_warehouse_id AND t.source_branch_id=d.source_branch_id AND t.target_branch_id=d.target_branch_id AND t.delivery_mode='transit') transfer_source CROSS JOIN transfer_source_clock WHERE transfer_source.id=workspace_records.id AND transfer_source.company_id=workspace_records.company_id AND (?::text IS NULL OR transfer_source.branch_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=transfer_source.company_id"));
        assert!(sql.contains("iam_role_allows(g.role,g.company_id,'inventory.read')"));
        assert!(sql.contains("purchase.package_id='supply' AND purchase.package_version=1"));
        assert!(sql.contains("starts_at<=transfer_source_clock.now_ms"));
        if !production() {
            assert_eq!(
                hash(&sql),
                "c985a42c2bfc26ea63827b4b0e7271210a3226959268a4de042e87a8ccee6597"
            );
        }
    }

    #[test]
    fn permitted_without_branch_binds_null_pair() {
        let mut actor = permitted();
        actor.branch_id = None;
        let (sql, binds) = transfer_source_read_scope_records_enforced(&actor);
        assert_eq!(sql.matches('?').count(), binds.len());
        assert_eq!(binds[..2], [None, None]);
    }

    #[test]
    fn denied_without_permission_is_not_relevant() {
        let mut actor = permitted();
        actor.permissions = vec!["inventory.write".to_owned()];
        let (sql, binds) = transfer_source_read_scope_records_enforced(&actor);
        assert_eq!(sql, DENIED);
        assert_eq!(sql.matches('?').count(), binds.len());
        assert!(binds.is_empty());
        assert_eq!(
            hash(&sql),
            "9506c5795cd39fda1a94578db8c34835a7ffad43806b1824382d481113aca218"
        );
    }

    #[test]
    fn department_actor_is_denied_even_with_permission() {
        let mut actor = permitted();
        actor.department_id = Some("department-1".to_owned());
        let (sql, binds) = transfer_source_read_scope_records_enforced(&actor);
        assert_eq!(sql, DENIED);
        assert_eq!(sql.matches('?').count(), binds.len());
        assert!(binds.is_empty());
    }

    #[test]
    fn empty_department_is_absent() {
        let mut actor = permitted();
        actor.department_id = Some(String::new());
        let (sql, binds) = transfer_source_read_scope_records_enforced(&actor);
        assert_eq!(sql.matches('?').count(), binds.len());
        assert_eq!(binds.len(), 5);
    }
}
