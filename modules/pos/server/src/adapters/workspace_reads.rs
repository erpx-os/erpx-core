//! Native POS workspace read kinds (lane 895). These closed owner statements
//! replace the remaining inline TypeScript literals in `pos.ts`, `pos-core.ts`,
//! `pos-daily.ts` and `pos-stripe.ts`: the register-catalog product list, the
//! kitchen fulfillment list, the three PMS source/property lookups (closed
//! `pms_sources`/`pms_properties` projections inlined, as in
//! `day_control_reads`), the day-close and OAuth-state row-lock reads, the two
//! allocated-totals reports, and the sales-history page fragment consumed by
//! the Work list-page paginator. The bridge sends a typed kind and positional
//! values; this module selects the SQL. There is no TypeScript SQL, mirror or
//! fallback for this family. The `pg_advisory_xact_lock` context write in
//! `pos-core.ts` is a write, not a read: it retired in lane939 to the
//! `core_writecontext1_559` owner-write kind, not to this read registry.

pub const REGISTER_CATALOG: &str = "pos_workspace_register_catalog";
pub const KITCHEN_LINES: &str = "pos_workspace_kitchen_lines";
pub const PMS_SOURCE_REVERSAL: &str = "pos_workspace_pms_source_reversal";
pub const PMS_SOURCE: &str = "pos_workspace_pms_source";
pub const PMS_SOURCE_PROPERTY: &str = "pos_workspace_pms_source_property";
pub const PMS_PROPERTY: &str = "pos_workspace_pms_property";
pub const DAY_CLOSE_LOCK: &str = "pos_workspace_day_close_lock";
pub const OAUTH_STATE_LOCK: &str = "pos_workspace_oauth_state_lock";
pub const ALLOCATED_GROUPS: &str = "pos_workspace_allocated_groups";
pub const ALLOCATED_SOURCES: &str = "pos_workspace_allocated_sources";
pub const SALES_PAGE: &str = "pos_workspace_sales_page";

pub const KINDS: &[&str] = &[
    REGISTER_CATALOG,
    KITCHEN_LINES,
    PMS_SOURCE_REVERSAL,
    PMS_SOURCE,
    PMS_SOURCE_PROPERTY,
    PMS_PROPERTY,
    DAY_CLOSE_LOCK,
    OAUTH_STATE_LOCK,
    ALLOCATED_GROUPS,
    ALLOCATED_SOURCES,
    SALES_PAGE,
];

pub fn supported(kind: &str) -> bool {
    KINDS.contains(&kind)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkspaceReadMode {
    LegacyHolding,
    Split,
}

pub fn is_cross_owner(kind: &str) -> bool {
    matches!(
        kind,
        PMS_SOURCE_REVERSAL
            | PMS_SOURCE
            | PMS_SOURCE_PROPERTY
            | PMS_PROPERTY
            | ALLOCATED_GROUPS
            | ALLOCATED_SOURCES
    )
}

pub fn legacy_sql(kind: &str) -> Option<&'static str> {
    Some(match kind {
        REGISTER_CATALOG => "SELECT p.*,c.barcode,c.category,COALESCE(c.kind,'stock') kind,COALESCE(c.station,'Kitchen') station,COALESCE(c.recipe_json,'[]') recipe_json,COALESCE(c.modifiers_json,'[]') modifiers_json,COALESCE(c.tax_inclusive,false) tax_inclusive,COALESCE(c.version,0) catalog_version,c.enabled,c.image_id, COALESCE((SELECT json_agg(rc.register_id ORDER BY rc.register_id)::text FROM pos_register_catalog rc JOIN pos_registers r ON r.id=rc.register_id WHERE rc.product_id=p.id AND rc.enabled=true AND r.active=true AND (?::text IS NULL OR r.branch_id=?)),'[]') register_ids_json FROM (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\" FROM commerce_products) p LEFT JOIN pos_catalog c ON c.product_id=p.id AND c.company_id=p.company_id WHERE p.company_id=? AND p.status='active' AND (?=true OR c.enabled=true AND EXISTS(SELECT 1 FROM pos_register_catalog rc JOIN pos_registers r ON r.id=rc.register_id WHERE rc.product_id=p.id AND rc.enabled=true AND r.active=true AND (?::text IS NULL OR r.branch_id=?))) ORDER BY p.name",
        KITCHEN_LINES => "SELECT f.*,p.name product_name,(SELECT l.modifiers_json FROM pos_lines l WHERE l.fulfillment_id=f.id LIMIT 1) modifiers_json,(SELECT string_agg(DISTINCT s.number, ', ') FROM pos_lines l JOIN pos_sales s ON s.id=l.sale_id WHERE l.fulfillment_id=f.id) sale_numbers FROM pos_fulfillments f JOIN (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\" FROM commerce_products) p ON p.id=f.product_id WHERE f.company_id=? AND (?::text IS NULL OR f.branch_id=?) AND f.kind='recipe' AND f.state NOT IN ('delivered','cancelled') ORDER BY f.created_at",
        PMS_SOURCE_REVERSAL => "SELECT ps.property_id,ps.record_id guest_account_entry_id,p.version property_version,r.reversal_entry_id,r.reason reversal_reason,r.reversed_at FROM (SELECT \"property_id\",\"source_key\",\"record_id\" FROM pms_sources) ps JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"name\",\"business_date\",\"state\",\"config_json\",\"version\",\"created_by\",\"updated_at\" FROM pms_properties) p ON p.id=ps.property_id LEFT JOIN pos_room_charge_reversals r ON r.sale_id=? WHERE ps.source_key=? AND p.company_id=? AND p.branch_id=?",
        PMS_SOURCE => "SELECT property_id,record_id guest_account_entry_id FROM (SELECT \"property_id\",\"source_key\",\"record_id\" FROM pms_sources) pms_sources WHERE source_key=?",
        PMS_SOURCE_PROPERTY => "SELECT ps.property_id,ps.record_id FROM (SELECT \"property_id\",\"source_key\",\"record_id\" FROM pms_sources) ps JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"name\",\"business_date\",\"state\",\"config_json\",\"version\",\"created_by\",\"updated_at\" FROM pms_properties) p ON p.id=ps.property_id WHERE ps.source_key=? AND p.company_id=? AND p.branch_id=?",
        PMS_PROPERTY => "SELECT branch_id,business_date,version,state FROM (SELECT \"id\",\"company_id\",\"branch_id\",\"name\",\"business_date\",\"state\",\"config_json\",\"version\",\"created_by\",\"updated_at\" FROM pms_properties) pms_properties WHERE id=? AND company_id=?",
        DAY_CLOSE_LOCK => "SELECT * FROM pos_day_closes WHERE id=? FOR UPDATE",
        OAUTH_STATE_LOCK => "SELECT * FROM pos_oauth_states WHERE id=? AND company_id=? AND user_id=? AND used_at IS NULL AND expires_at>? FOR UPDATE",
        ALLOCATED_GROUPS => "WITH allocated AS ( SELECT l.*,f.state fulfillment_state, ROUND(f.cost_minor::numeric*SUM(l.quantity_milli) OVER(PARTITION BY f.id ORDER BY l.id)/f.quantity_milli) -ROUND(f.cost_minor::numeric*(SUM(l.quantity_milli) OVER(PARTITION BY f.id ORDER BY l.id)-l.quantity_milli)/f.quantity_milli) cost_share FROM pos_lines l JOIN pos_fulfillments f ON f.id=l.fulfillment_id WHERE f.company_id=? ), totals AS (SELECT sale_id,SUM(refunded_minor) refunds_minor,SUM(refunded_tax_minor) refunded_tax_minor, SUM(CASE WHEN fulfillment_state='delivered' THEN cost_share ELSE 0 END-returned_cost_minor) cost_minor FROM allocated GROUP BY sale_id) SELECT s.business_date,s.branch_id,s.register_id,s.shift_id,s.currency,COUNT(*) bills,SUM(s.subtotal_minor) subtotal_minor,SUM(s.tax_minor) tax_minor, SUM(s.discount_minor) discount_minor,SUM(s.total_minor) total_minor,SUM(t.refunds_minor) refunds_minor, SUM(t.cost_minor) cost_minor,SUM(s.subtotal_minor-t.refunds_minor+t.refunded_tax_minor-t.cost_minor) gross_profit_minor FROM pos_sales s JOIN totals t ON t.sale_id=s.id WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.state='completed' AND NOT EXISTS(SELECT 1 FROM (SELECT \"property_id\",\"source_key\",\"record_id\" FROM pms_sources) ps WHERE ps.source_key='pos:'||s.id||':'||s.id) GROUP BY s.business_date,s.branch_id,s.register_id,s.shift_id,s.currency ORDER BY s.business_date DESC LIMIT 90",
        ALLOCATED_SOURCES => "WITH allocated AS ( SELECT l.*,f.state fulfillment_state, ROUND(f.cost_minor::numeric*SUM(l.quantity_milli) OVER(PARTITION BY f.id ORDER BY l.id)/f.quantity_milli) -ROUND(f.cost_minor::numeric*(SUM(l.quantity_milli) OVER(PARTITION BY f.id ORDER BY l.id)-l.quantity_milli)/f.quantity_milli) cost_share FROM pos_lines l JOIN pos_fulfillments f ON f.id=l.fulfillment_id WHERE f.company_id=? ), totals AS (SELECT sale_id,SUM(refunded_minor) refunds_minor,SUM(refunded_tax_minor) refunded_tax_minor, SUM(CASE WHEN fulfillment_state='delivered' THEN cost_share ELSE 0 END-returned_cost_minor) cost_minor FROM allocated GROUP BY sale_id), sources AS ( SELECT s.*,t.refunds_minor,t.cost_minor,s.subtotal_minor-t.refunds_minor+t.refunded_tax_minor-t.cost_minor gross_profit_minor FROM pos_sales s JOIN totals t ON t.sale_id=s.id WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.state='completed' AND NOT EXISTS(SELECT 1 FROM (SELECT \"property_id\",\"source_key\",\"record_id\" FROM pms_sources) ps WHERE ps.source_key='pos:'||s.id||':'||s.id) AND s.business_date=? AND s.register_id=? AND s.shift_id=? AND s.currency=? ) SELECT *,SUM(total_minor) OVER() group_total_minor,COUNT(*) OVER() group_count FROM sources ORDER BY created_at DESC,id LIMIT 31 OFFSET ?",
        SALES_PAGE => "SELECT s.*,r.name register_name,s.created_at::text page_key FROM pos_sales s JOIN pos_registers r ON r.id=s.register_id WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND (?='' OR s.number ILIKE ?)",
        _ => return None,
    })
}

pub fn sql(kind: &str) -> Option<&'static str> {
    legacy_sql(kind)
}

pub fn sql_for_mode(kind: &str, mode: WorkspaceReadMode) -> Option<&'static str> {
    match mode {
        WorkspaceReadMode::LegacyHolding => legacy_sql(kind),
        WorkspaceReadMode::Split => {
            if is_cross_owner(kind) {
                None
            } else {
                legacy_sql(kind)
            }
        }
    }
}

pub fn linked_bind(sale_ids: &[String]) -> Option<String> {
    let mut seen: Vec<&str> = Vec::with_capacity(sale_ids.len());
    let mut out = String::from("[");
    for (index, sale_id) in sale_ids.iter().enumerate() {
        if sale_id.is_empty() || sale_id.chars().count() > 200 || seen.contains(&sale_id.as_str()) {
            return None;
        }
        seen.push(sale_id);
        if index > 0 {
            out.push(',');
        }
        out.push('"');
        for ch in sale_id.chars() {
            match ch {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                ch if ch < ' ' => out.push_str(&format!("\\u{:04x}", ch as u32)),
                ch => out.push(ch),
            }
        }
        out.push('"');
    }
    out.push(']');
    Some(out)
}

pub fn split_allocated_sql(
    kind: &str,
    linked_sale_ids: Option<&[String]>,
) -> Option<&'static str> {
    if linked_bind(linked_sale_ids?).is_none() {
        return None;
    }
    Some(match kind {
        ALLOCATED_GROUPS => "WITH allocated AS ( SELECT l.*,f.state fulfillment_state, ROUND(f.cost_minor::numeric*SUM(l.quantity_milli) OVER(PARTITION BY f.id ORDER BY l.id)/f.quantity_milli) -ROUND(f.cost_minor::numeric*(SUM(l.quantity_milli) OVER(PARTITION BY f.id ORDER BY l.id)-l.quantity_milli)/f.quantity_milli) cost_share FROM pos_lines l JOIN pos_fulfillments f ON f.id=l.fulfillment_id WHERE f.company_id=? ), totals AS (SELECT sale_id,SUM(refunded_minor) refunds_minor,SUM(refunded_tax_minor) refunded_tax_minor, SUM(CASE WHEN fulfillment_state='delivered' THEN cost_share ELSE 0 END-returned_cost_minor) cost_minor FROM allocated GROUP BY sale_id) SELECT s.business_date,s.branch_id,s.register_id,s.shift_id,s.currency,COUNT(*) bills,SUM(s.subtotal_minor) subtotal_minor,SUM(s.tax_minor) tax_minor, SUM(s.discount_minor) discount_minor,SUM(s.total_minor) total_minor,SUM(t.refunds_minor) refunds_minor, SUM(t.cost_minor) cost_minor,SUM(s.subtotal_minor-t.refunds_minor+t.refunded_tax_minor-t.cost_minor) gross_profit_minor FROM pos_sales s JOIN totals t ON t.sale_id=s.id WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.state='completed' AND NOT EXISTS(SELECT 1 FROM jsonb_array_elements_text(?::jsonb) linked(sale_id) WHERE linked.sale_id=s.id) GROUP BY s.business_date,s.branch_id,s.register_id,s.shift_id,s.currency ORDER BY s.business_date DESC LIMIT 90",
        ALLOCATED_SOURCES => "WITH allocated AS ( SELECT l.*,f.state fulfillment_state, ROUND(f.cost_minor::numeric*SUM(l.quantity_milli) OVER(PARTITION BY f.id ORDER BY l.id)/f.quantity_milli) -ROUND(f.cost_minor::numeric*(SUM(l.quantity_milli) OVER(PARTITION BY f.id ORDER BY l.id)-l.quantity_milli)/f.quantity_milli) cost_share FROM pos_lines l JOIN pos_fulfillments f ON f.id=l.fulfillment_id WHERE f.company_id=? ), totals AS (SELECT sale_id,SUM(refunded_minor) refunds_minor,SUM(refunded_tax_minor) refunded_tax_minor, SUM(CASE WHEN fulfillment_state='delivered' THEN cost_share ELSE 0 END-returned_cost_minor) cost_minor FROM allocated GROUP BY sale_id), sources AS ( SELECT s.*,t.refunds_minor,t.cost_minor,s.subtotal_minor-t.refunds_minor+t.refunded_tax_minor-t.cost_minor gross_profit_minor FROM pos_sales s JOIN totals t ON t.sale_id=s.id WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.state='completed' AND NOT EXISTS(SELECT 1 FROM jsonb_array_elements_text(?::jsonb) linked(sale_id) WHERE linked.sale_id=s.id) AND s.business_date=? AND s.register_id=? AND s.shift_id=? AND s.currency=? ) SELECT *,SUM(total_minor) OVER() group_total_minor,COUNT(*) OVER() group_count FROM sources ORDER BY created_at DESC,id LIMIT 31 OFFSET ?",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPECTED_BINDS: &[(&str, usize)] = &[
        (REGISTER_CATALOG, 6),
        (KITCHEN_LINES, 3),
        (PMS_SOURCE_REVERSAL, 4),
        (PMS_SOURCE, 1),
        (PMS_SOURCE_PROPERTY, 3),
        (PMS_PROPERTY, 2),
        (DAY_CLOSE_LOCK, 1),
        (OAUTH_STATE_LOCK, 4),
        (ALLOCATED_GROUPS, 4),
        (ALLOCATED_SOURCES, 9),
        (SALES_PAGE, 5),
    ];

    #[test]
    fn workspace_kinds_are_allow_listed_with_expected_binds() {
        assert_eq!(KINDS.len(), 11);
        assert_eq!(EXPECTED_BINDS.len(), 11);
        for (kind, binds) in EXPECTED_BINDS {
            assert!(supported(kind), "workspace-read kind must be allow listed: {kind}");
            let stmt = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert_eq!(stmt.matches('?').count(), *binds, "bind count drifted for {kind}");
        }
    }

    #[test]
    fn workspace_kinds_are_select_only_except_allow_listed_row_locks() {
        for kind in KINDS {
            let stmt = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert!(
                stmt.starts_with("SELECT ") || stmt.starts_with("WITH "),
                "kind must be a read: {kind}"
            );
            for forbidden in [
                "INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR SHARE",
                "FOR NO KEY UPDATE", "LOCK TABLE", "pg_advisory", "pg_try_advisory",
            ] {
                assert!(
                    !stmt.contains(forbidden),
                    "workspace-read kind must not mutate or lock tables: {kind} contains {forbidden}",
                );
            }
            if *kind != DAY_CLOSE_LOCK && *kind != OAUTH_STATE_LOCK {
                assert!(
                    !stmt.contains("FOR UPDATE"),
                    "only the day-close/OAuth kinds carry the caller row lock: {kind}",
                );
            }
        }
        assert!(sql(DAY_CLOSE_LOCK).unwrap().ends_with("FOR UPDATE"));
        assert!(sql(OAUTH_STATE_LOCK).unwrap().ends_with("FOR UPDATE"));
    }

    #[test]
    fn workspace_projections_are_the_closed_owner_columns() {
        // Cross-owner fragments are the closed column lists, never caller text.
        for kind in [PMS_SOURCE_REVERSAL, PMS_SOURCE, PMS_SOURCE_PROPERTY, ALLOCATED_GROUPS, ALLOCATED_SOURCES] {
            assert!(
                sql(kind).unwrap().contains("SELECT \"property_id\",\"source_key\",\"record_id\" FROM pms_sources"),
                "pms_sources projection drifted for {kind}",
            );
        }
        for kind in [REGISTER_CATALOG, KITCHEN_LINES] {
            assert!(
                sql(kind).unwrap().contains("SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\" FROM commerce_products"),
                "commerce_products projection drifted for {kind}",
            );
        }
    }

    #[test]
    fn unknown_workspace_kind_fails_closed() {
        assert!(!supported("pos_workspace_unlisted"));
        assert!(sql("pos_workspace_unlisted").is_none());
    }

    #[test]
    fn legacy_sql_preserves_current_api() {
        for kind in KINDS {
            assert_eq!(sql(kind), legacy_sql(kind), "legacy drift for {kind}");
            assert_eq!(
                sql_for_mode(kind, WorkspaceReadMode::LegacyHolding),
                legacy_sql(kind),
                "legacy mode drift for {kind}",
            );
        }
    }

    #[test]
    fn split_mode_never_emits_foreign_pms_sql() {
        for kind in KINDS {
            if is_cross_owner(kind) {
                assert!(
                    sql_for_mode(kind, WorkspaceReadMode::Split).is_none(),
                    "split mode must fail closed for cross-owner kind {kind}",
                );
            } else {
                let stmt = sql_for_mode(kind, WorkspaceReadMode::Split)
                    .unwrap_or_else(|| panic!("missing split SQL for {kind}"));
                assert_eq!(stmt, legacy_sql(kind).unwrap(), "split POS kind drift for {kind}");
                assert!(!stmt.contains("pms_sources"), "split POS kind has foreign SQL: {kind}");
                assert!(!stmt.contains("pms_properties"), "split POS kind has foreign SQL: {kind}");
            }
        }
        assert!(is_cross_owner(PMS_SOURCE_REVERSAL));
        assert!(is_cross_owner(PMS_SOURCE));
        assert!(is_cross_owner(PMS_SOURCE_PROPERTY));
        assert!(is_cross_owner(PMS_PROPERTY));
        assert!(is_cross_owner(ALLOCATED_GROUPS));
        assert!(is_cross_owner(ALLOCATED_SOURCES));
        assert!(!is_cross_owner(REGISTER_CATALOG));
        assert!(!is_cross_owner(SALES_PAGE));
    }

    #[test]
    fn split_allocated_sql_uses_supplied_linked_ids_only() {
        let linked = vec!["sale-1".to_owned(), "sale-2".to_owned()];
        let groups = split_allocated_sql(ALLOCATED_GROUPS, Some(&linked)).unwrap();
        assert_eq!(groups.matches('?').count(), 5);
        assert!(!groups.contains("pms_sources"));
        assert!(!groups.contains("pms_properties"));
        assert!(groups.contains("jsonb_array_elements_text(?::jsonb) linked(sale_id)"));
        let sources = split_allocated_sql(ALLOCATED_SOURCES, Some(&linked)).unwrap();
        assert_eq!(sources.matches('?').count(), 10);
        assert!(!sources.contains("pms_sources"));
        assert!(!sources.contains("pms_properties"));
        assert!(sources.contains("jsonb_array_elements_text(?::jsonb) linked(sale_id)"));
        assert!(split_allocated_sql(ALLOCATED_GROUPS, None).is_none());
        assert!(split_allocated_sql(ALLOCATED_SOURCES, None).is_none());
        assert!(split_allocated_sql(PMS_PROPERTY, Some(&linked)).is_none());
        assert!(split_allocated_sql(REGISTER_CATALOG, Some(&linked)).is_none());
        let empty: Vec<String> = Vec::new();
        assert!(split_allocated_sql(ALLOCATED_GROUPS, Some(&empty)).is_some());
    }

    #[test]
    fn linked_bind_validates_supplied_sale_ids() {
        assert_eq!(linked_bind(&[]), Some("[]".to_owned()));
        assert_eq!(
            linked_bind(&["sale-1".to_owned(), "sale-2".to_owned()]),
            Some("[\"sale-1\",\"sale-2\"]".to_owned()),
        );
        assert_eq!(
            linked_bind(&["a\"b\\c".to_owned()]),
            Some("[\"a\\\"b\\\\c\"]".to_owned()),
        );
        assert!(linked_bind(&[String::new()]).is_none());
        assert!(linked_bind(&["x".repeat(201)]).is_none());
        assert!(linked_bind(&["sale-1".to_owned(), "sale-1".to_owned()]).is_none());
        let bad = vec![String::new()];
        assert!(split_allocated_sql(ALLOCATED_GROUPS, Some(&bad)).is_none());
        let dup = vec!["sale-1".to_owned(), "sale-1".to_owned()];
        assert!(split_allocated_sql(ALLOCATED_SOURCES, Some(&dup)).is_none());
    }
}
