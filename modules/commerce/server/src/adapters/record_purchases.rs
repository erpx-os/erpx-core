//! Records-surface source read scope: byte-exact port of the enforced
//! branch of TS `commerceSourceReadScope` (`record-purchases.ts`) for
//! surface `records` only.
//!
//! The caller owns the commercial enforcement mode: `disabled`/`shadow`
//! plan `TRUE` themselves and never call this. When enforced, a record is
//! relevant only when its module is `sales`/`procurement` and a Commerce
//! order with `workspace_records.id` exists. Without `commerce.read` the
//! scope keeps only non-relevant records; with it, relevant records also
//! pass when the actual order is visible: purchased history by kind,
//! branch/department scope, and the current assignment read guard. The
//! owner lookup stays inside the predicate, before any caller LIMIT.

use crate::adapters::native_commerce_read_sql::capability_predicate_for;

/// Work-context facts for the records scope. `permissions` is the already
/// resolved permission set (TS `hasPermission(actor, "commerce.read")`
/// outcome); `company_id` is retained for caller parity — the SQL binds
/// company through `workspace_records.company_id`/`o.company_id`
/// correlation, never as a bind.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommerceRecordsSourceActor {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub assignment_id: String,
    pub user_id: String,
    pub role: String,
    pub permissions: Vec<String>,
}

impl CommerceRecordsSourceActor {
    fn can_read(&self) -> bool {
        self.permissions
            .iter()
            .any(|value| value == "commerce.read")
    }
}

/// TS `commerceKindCapability`: quote → `sales.quotes`, sales →
/// `sales.orders`, everything else → `supply.purchasing`.
fn kind_capability(kind: &str) -> &'static str {
    match kind {
        "quote" => "sales.quotes",
        "sales" => "sales.orders",
        _ => "supply.purchasing",
    }
}

/// TS records relevance: `(module_id IN ('sales','procurement') AND
/// EXISTS(SELECT 1 FROM commerce_orders o WHERE o.id=workspace_records.id))`.
const RELEVANT: &str = "(module_id IN ('sales','procurement') AND EXISTS(SELECT 1 FROM commerce_orders o WHERE o.id=workspace_records.id))";

/// TS `assignmentReadSql("o", "commerce.read")` byte-exact.
const ASSIGNMENT_SQL: &str = concat!(
    "EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=o.company_id\n",
    "    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n",
    "    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n",
    "    AND iam_role_allows(g.role,g.company_id,'commerce.read')\n",
    "    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=o.branch_id OR g.scope_kind='department' AND g.scope_node_id=o.department_id))",
);

/// Plan the enforced records-surface scope as `(where_sql, binds)` for the
/// caller to splice into its `workspace_records` read. Denied actors get
/// `NOT (relevant)` with no binds; permitted actors get
/// `(NOT (relevant) OR visible)` with binds `[branch, branch, department,
/// department, assignment, user, role]` in TS order.
pub fn commerce_records_source_scope(
    actor: &CommerceRecordsSourceActor,
) -> (String, Vec<Option<String>>) {
    if !actor.can_read() {
        return (format!("NOT ({RELEVANT})"), Vec::new());
    }
    let purchase = ["quote", "sales", "purchase"]
        .iter()
        .map(|kind| {
            format!(
                "(o.kind='{}' AND {})",
                kind,
                capability_predicate_for(
                    "o.company_id",
                    "commerce_source_clock.now_ms",
                    kind_capability(kind),
                    "history",
                )
            )
        })
        .collect::<Vec<_>>()
        .join(" OR ");
    let visible = format!(
        "EXISTS(WITH commerce_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM commerce_orders o CROSS JOIN commerce_source_clock WHERE o.id=workspace_records.id AND o.company_id=workspace_records.company_id AND ({purchase}) AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND {ASSIGNMENT_SQL})"
    );
    let binds = vec![
        actor.branch_id.clone(),
        actor.branch_id.clone(),
        actor.department_id.clone(),
        actor.department_id.clone(),
        Some(actor.assignment_id.clone()),
        Some(actor.user_id.clone()),
        Some(actor.role.clone()),
    ];
    (format!("(NOT ({RELEVANT}) OR {visible})"), binds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn actor(permissions: &[&str]) -> CommerceRecordsSourceActor {
        CommerceRecordsSourceActor {
            company_id: "company-1".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("department-1".into()),
            assignment_id: "assignment-1".into(),
            user_id: "user-1".into(),
            role: "sales_operator".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    #[test]
    fn permitted_scope_keeps_ts_binds_and_visible_shape() {
        let (sql, binds) = commerce_records_source_scope(&actor(&["commerce.read"]));
        assert_eq!(sql.matches('?').count(), binds.len());
        assert_eq!(
            binds,
            vec![
                Some("branch-1".to_owned()),
                Some("branch-1".to_owned()),
                Some("department-1".to_owned()),
                Some("department-1".to_owned()),
                Some("assignment-1".to_owned()),
                Some("user-1".to_owned()),
                Some("sales_operator".to_owned()),
            ]
        );
        assert!(
            sql.starts_with(&format!(
                "(NOT ({RELEVANT}) OR EXISTS(WITH commerce_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM commerce_orders o CROSS JOIN commerce_source_clock WHERE o.id=workspace_records.id AND o.company_id=workspace_records.company_id AND ((o.kind='quote' AND "
            )),
            "permitted head: {}",
            &sql[..sql.len().min(240)]
        );
        for kind in ["quote", "sales", "purchase"] {
            assert!(sql.contains(&format!("o.kind='{kind}' AND ")), "{kind}");
        }
        assert_eq!(sql.matches("purchase.package_id='sales'").count(), 2);
        assert_eq!(sql.matches("purchase.package_id='supply'").count(), 1);
        assert!(sql.contains("(?::text IS NULL OR o.branch_id=?)"));
        assert!(sql.contains("(?::text IS NULL OR o.department_id=?)"));
        assert!(sql.contains(ASSIGNMENT_SQL));
        assert!(sql.ends_with("department_id))))"));
        assert_eq!(
            format!("{:x}", Sha256::digest(sql.as_bytes())),
            "6e95ecd9c32a4bdf1288e8f31a16a0c509289636885fd2a098f4869e15110592"
        );
    }

    #[test]
    fn unscoped_branch_and_department_bind_nulls() {
        let mut scoped = actor(&["commerce.read"]);
        scoped.branch_id = None;
        scoped.department_id = None;
        let (sql, binds) = commerce_records_source_scope(&scoped);
        assert_eq!(sql.matches('?').count(), binds.len());
        assert_eq!(binds.len(), 7);
        assert_eq!(binds[..4], [None, None, None, None]);
        assert_eq!(binds[4], Some("assignment-1".to_owned()));
    }

    #[test]
    fn denied_actor_gets_not_relevant_without_binds() {
        for permissions in [&[][..], &["commerce.sales"][..]] {
            let (sql, binds) = commerce_records_source_scope(&actor(permissions));
            assert_eq!(
                sql,
                "NOT ((module_id IN ('sales','procurement') AND EXISTS(SELECT 1 FROM commerce_orders o WHERE o.id=workspace_records.id)))"
            );
            assert!(binds.is_empty());
            assert_eq!(sql.matches('?').count(), binds.len());
        }
    }

    #[test]
    fn kind_capabilities_and_unknown_capability_false() {
        assert_eq!(kind_capability("quote"), "sales.quotes");
        assert_eq!(kind_capability("sales"), "sales.orders");
        assert_eq!(kind_capability("purchase"), "supply.purchasing");
        // TS predicate layer: a capability outside the catalogue is FALSE.
        assert_eq!(
            capability_predicate_for(
                "o.company_id",
                "commerce_source_clock.now_ms",
                "bogus.capability",
                "history",
            ),
            "FALSE"
        );
        // Per-kind history predicates (quote/sales share the sales package).
        for (capability, sha) in [
            (
                "sales.quotes",
                "088413ecc400f449171de30da9d3c32bc94a244811c24e24dd47b95bf3f82c0f",
            ),
            (
                "sales.orders",
                "088413ecc400f449171de30da9d3c32bc94a244811c24e24dd47b95bf3f82c0f",
            ),
            (
                "supply.purchasing",
                "0e947d2368ce6b537b78fd49049f95c81e28f9ffa6189341c55fc08dd0996283",
            ),
        ] {
            let predicate = capability_predicate_for(
                "o.company_id",
                "commerce_source_clock.now_ms",
                capability,
                "history",
            );
            assert_eq!(
                format!("{:x}", Sha256::digest(predicate.as_bytes())),
                sha,
                "{capability}"
            );
        }
    }
}
