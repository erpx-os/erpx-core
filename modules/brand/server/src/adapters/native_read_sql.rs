//! Internal byte-parity oracle for the Brand residual SELECT tail.
//!
//! No wire ingress plans statements any more: the metric reads are executed
//! by the owner on the `branding/executive-metric` route and the evidence
//! search by workspace choices on its own route, so no SQL or bind array ever
//! crosses to a TypeScript caller. This planner remains only as the exact
//! statement oracle those owner-executed routes are pinned against in tests.
//! The canonical organization node projection is inlined verbatim from the
//! Organization owner's registered `ORG_NODES_SOURCE` so the planned SQL stays
//! byte-identical to the retired owner literals.

#[cfg(test)]
use erpx_platform_runtime_server::public::http_support::serde_json::Value;
#[cfg(test)]
use erpx_platform_shared_server::public::BusinessError;

/// Canonical active organization node projection (Organization owner source).
#[cfg(test)]
const ORG_NODES: &str = "SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes";

/// A planned owner read. `sql` is the exact statement the retired TypeScript
/// literal bound; `values` is the positional payload in bind order.
#[cfg(test)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BrandReadStatement {
    pub sql: String,
    pub values: Vec<Value>,
}

/// Discriminators shared with the TypeScript native read client.
pub const RD_METRIC_PROFILES_LABEL: &str = "brand_rd_metric_profiles_label";
pub const RD_METRIC_PROFILES_BRANCH: &str = "brand_rd_metric_profiles_branch";
pub const RD_METRIC_UPDATES_MONTH: &str = "brand_rd_metric_updates_month";
pub const RD_METRIC_UPDATES_BRANCH: &str = "brand_rd_metric_updates_branch";
#[cfg(test)]
pub const RD_EVIDENCE_SEARCH: &str = "brand_rd_evidence_search";

#[cfg(test)]
fn invalid() -> BusinessError {
    BusinessError::invalid(
        "BRAND_READ_PLAN_INVALID",
        "Use one bounded native Brand read plan.",
    )
}

/// Optional evidence predicates. The caller declares which predicate families
/// are active; the owner builds the matching SQL and consumes binds in order.
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default)]
pub struct EvidenceFlags {
    pub range: bool,
    pub query: bool,
    pub cursor: bool,
}

#[cfg(test)]
fn number(value: &Value) -> Result<i64, BusinessError> {
    value.as_i64().ok_or_else(invalid)
}

/// Plan one registered Brand read. `values` is the caller's positional payload;
/// `flags` only selects which owner-controlled predicate families are present.
#[cfg(test)]
pub fn plan_brand_read(
    kind: &str,
    values: &[Value],
    flags: EvidenceFlags,
) -> Result<BrandReadStatement, BusinessError> {
    match kind {
        RD_METRIC_PROFILES_LABEL
        | RD_METRIC_PROFILES_BRANCH
        | RD_METRIC_UPDATES_MONTH
        | RD_METRIC_UPDATES_BRANCH => {
            let updates = matches!(kind, RD_METRIC_UPDATES_MONTH | RD_METRIC_UPDATES_BRANCH);
            let expected = if updates { 5 } else { 3 };
            if values.len() != expected {
                return Err(invalid());
            }
            if updates {
                // Range binds are epoch millis; a non-numeric (e.g. NaN ->
                // JSON null from an unparseable filter date) fails at plan
                // time instead of erroring opaquely on the caller's unit.
                number(&values[3])?;
                number(&values[4])?;
            }
            let label = match kind {
                RD_METRIC_PROFILES_BRANCH | RD_METRIC_UPDATES_BRANCH => "b.display_name",
                RD_METRIC_UPDATES_MONTH => {
                    "to_char(to_timestamp(p.updated_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM')"
                }
                _ => "'Configured profiles'",
            };
            let extra = if updates {
                " AND p.updated_at>=? AND p.updated_at<?"
            } else {
                ""
            };
            Ok(BrandReadStatement {
                sql: format!(
                    "SELECT {label} label,count(*)::text value FROM organization_brand_profiles p \
JOIN ({ORG_NODES}) b ON b.id=p.scope_id AND b.company_id=p.company_id AND b.kind='branch' AND b.status='active' \
WHERE p.scope_kind='branch' AND p.company_id=? AND (?::text IS NULL OR p.scope_id=?){extra} GROUP BY 1 ORDER BY 1"
                ),
                values: values.to_vec(),
            })
        }
        RD_EVIDENCE_SEARCH => {
            if values.len() < 4 {
                return Err(invalid());
            }
            // [companyId, branchId, branchId, ...range, ...query, ...cursor, limit]
            let mut tail = 3usize;
            let mut conditions = vec![
                "p.scope_kind='branch'",
                "p.company_id=?",
                "b.kind='branch'",
                "b.status='active'",
                "(?::text IS NULL OR p.scope_id=?)",
            ];
            if flags.range {
                conditions.push("p.updated_at>=?");
                conditions.push("p.updated_at<?");
                tail += 2;
            }
            if flags.query {
                conditions.push("(position(lower(?) in lower(b.display_name))>0 \
OR position(lower(?) in lower(p.document_mode))>0 \
OR position(lower(?) in to_char(to_timestamp(p.updated_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD'))>0)");
                tail += 3;
            }
            if flags.cursor {
                conditions.push("(b.display_name>? OR (b.display_name=? AND p.scope_id>?))");
                tail += 3;
            }
            if values.len() != tail + 1 {
                return Err(invalid());
            }
            if flags.range {
                number(&values[3])?;
                number(&values[4])?;
            }
            // Mirror workspace choices' `evidence_domain::MAX_LIMIT`: the planner is the
            // byte-parity oracle for the owner-executed search, so an
            // out-of-range limit is refused here too.
            let limit = number(values.last().ok_or_else(invalid)?)?;
            if !(1..=51).contains(&limit) {
                return Err(invalid());
            }
            Ok(BrandReadStatement {
                sql: format!(
                    "SELECT p.scope_id id,b.display_name branch_name,p.document_mode,p.updated_at,\
p.primary_attachment_id,p.inverse_attachment_id FROM organization_brand_profiles p \
JOIN ({ORG_NODES}) b ON b.id=p.scope_id AND b.company_id=p.company_id \
WHERE {} ORDER BY b.display_name,p.scope_id LIMIT ?",
                    conditions.join(" AND ")
                ),
                values: values.to_vec(),
            })
        }
        // The workspace-choice read is owner-executed by workspace choices
        // (`workspace_choice_sql`); its former planner kind was dormant with
        // no live caller and is refused here rather than kept as dead SQL.
        _ => Err(invalid()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serde_json::json;

    fn v(items: Value) -> Vec<Value> {
        items.as_array().cloned().unwrap_or_default()
    }

    #[test]
    fn metric_kinds_plan_exact_sql_and_binds() {
        let p = plan_brand_read(RD_METRIC_PROFILES_LABEL, &v(json!(["co", "br", "br"])), Default::default()).unwrap();
        assert!(p.sql.contains("'Configured profiles' label,count(*)::text value"));
        assert!(p.sql.contains("p.updated_at") == false);
        assert_eq!(p.values.len(), 3);

        let b = plan_brand_read(RD_METRIC_PROFILES_BRANCH, &v(json!(["co", "br", "br"])), Default::default()).unwrap();
        assert!(b.sql.contains("b.display_name label"));

        let m = plan_brand_read(RD_METRIC_UPDATES_MONTH, &v(json!(["co", "br", "br", 1, 2])), Default::default()).unwrap();
        assert!(m.sql.contains("to_char(to_timestamp(p.updated_at/1000.0)"));
        assert!(m.sql.contains("AND p.updated_at>=? AND p.updated_at<?"));
        assert_eq!(m.values.len(), 5);

        let u = plan_brand_read(RD_METRIC_UPDATES_BRANCH, &v(json!(["co", "br", "br", 1, 2])), Default::default()).unwrap();
        assert!(u.sql.contains("b.display_name label"));
        assert!(u.sql.contains("AND p.updated_at>=? AND p.updated_at<?"));
    }

    #[test]
    fn evidence_search_plans_cursor_query_and_range() {
        let values = v(json!(["co", "br", "br", 1, 2, "q", "q", "q", "n", "n", "id", 26]));
        let p = plan_brand_read(
            RD_EVIDENCE_SEARCH,
            &values,
            EvidenceFlags { range: true, query: true, cursor: true },
        )
        .unwrap();
        assert!(p.sql.contains("p.updated_at>=?"));
        assert!(p.sql.contains("position(lower(?) in lower(b.display_name))>0"));
        assert!(p.sql.contains("(b.display_name>? OR (b.display_name=? AND p.scope_id>?))"));
        assert!(p.sql.contains("ORDER BY b.display_name,p.scope_id LIMIT ?"));
        assert_eq!(p.values.len(), 12);
        // Wrong arity for the declared families fails closed.
        assert!(plan_brand_read(RD_EVIDENCE_SEARCH, &v(json!(["co", "br", "br"])), Default::default()).is_err());
        // Non-numeric range binds and out-of-range limits fail closed.
        assert!(plan_brand_read(
            RD_EVIDENCE_SEARCH,
            &v(json!(["co", "br", "br", "x", 2, 26])),
            EvidenceFlags { range: true, ..Default::default() },
        )
        .is_err());
        assert!(plan_brand_read(RD_EVIDENCE_SEARCH, &v(json!(["co", "br", "br", 0])), Default::default()).is_err());
        assert!(plan_brand_read(RD_EVIDENCE_SEARCH, &v(json!(["co", "br", "br", 52])), Default::default()).is_err());
        // Metric update range binds must be numeric epoch millis.
        assert!(plan_brand_read(RD_METRIC_UPDATES_MONTH, &v(json!(["co", "br", "br", null, 2])), Default::default()).is_err());
        assert!(plan_brand_read(RD_METRIC_UPDATES_BRANCH, &v(json!(["co", "br", "br", 1, "x"])), Default::default()).is_err());
    }

    #[test]
    fn dormant_workspace_kind_is_refused() {
        // Workspace choice runs owner-executed on workspace choices; the retired
        // planner kind and any unknown discriminator fail closed.
        assert!(plan_brand_read("brand_rd_workspace_choice", &v(json!(["a", "b", "c"])), Default::default()).is_err());
        assert!(plan_brand_read("brand_rd_unknown", &[], Default::default()).is_err());
    }
}
