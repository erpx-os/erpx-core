//! Native POS read-tail round 34 owner statements.
//!
//! Closed, fixed statements retired from the POS TypeScript read tail:
//! the attachment owner version guard/read/step family, the POS package
//! obligation source lease, the product-image source read and lease, the
//! startup source-state image and the POS record-source row lease. The bridge
//! sends a typed kind and positional values; this module selects the SQL. No
//! TypeScript SQL, mirror or fallback remains for this family. Genuine
//! cross-owner projection builders stay in their POS adapters.

use serde_json::Value;
use std::sync::OnceLock;

pub const ATTACH_OWNER_SALE: &str = "pos_attachment_owner_sale";
pub const ATTACH_OWNER_REFUND: &str = "pos_attachment_owner_refund";
pub const ATTACH_OWNER_SHIFT: &str = "pos_attachment_owner_shift";
pub const ATTACH_GUARD_SALE: &str = "pos_attachment_guard_sale";
pub const ATTACH_GUARD_REFUND: &str = "pos_attachment_guard_refund";
pub const ATTACH_GUARD_SHIFT: &str = "pos_attachment_guard_shift";
pub const ATTACH_STEP_SALE: &str = "pos_attachment_version_step_sale";
pub const ATTACH_STEP_REFUND: &str = "pos_attachment_version_step_refund";
pub const ATTACH_STEP_SHIFT: &str = "pos_attachment_version_step_shift";
pub const PACKAGE_OBLIGATION_LOCK: &str = "pos_lock_package_obligation_sources";
pub const PRODUCT_IMAGE_READ: &str = "pos_read_product_image";
pub const PRODUCT_IMAGE_LOCK: &str = "pos_lock_product_image_read";
pub const STARTUP_SOURCE_STATE: &str = "pos_read_startup_source_state";
pub const RECORD_SOURCE_SALE_LOCK: &str = "pos_lock_record_source_sale";
pub const RECORD_SOURCE_SALE_READ: &str = "pos_read_record_source_sale";
pub const RECORD_SOURCE_SALE_GUARD: &str = "pos_record_source_sale_guard";
/// Metric-history assignment scope probe retired from `metric-purchases.ts`:
/// the fixed `assignmentReadSql("metric_scope", "pos.reports")` EXISTS probe
/// over the closed three-column scope head. Binds stay in the retired order.
pub const METRIC_HISTORY_SCOPE: &str = "pos_read_metric_history_scope";
/// POS startup-entry scope probe retired from `startup-entry.ts`: the fixed
/// non-production (`TRUE AND TRUE AND TRUE` scheduled segment) renderings of
/// the branch (`FALSE` finance) and non-branch (finance permission) shapes.
/// The production shapes are planned by `auto_statement` below from typed
/// deployment facts; no TypeScript builder remains. Binds stay retired.
pub const STARTUP_ENTRY_BRANCH: &str = "pos_read_startup_entry_branch";
pub const STARTUP_ENTRY_NONBRANCH: &str = "pos_read_startup_entry_nonbranch";
/// POS startup-entry scope probe, production unbuilt-artifact shape retired
/// from `startup-entry.ts`: the fixed scheduled segment (release modules
/// pos/inventory/finance, engineering FALSE, unbuilt artifact) renderings of
/// the branch (`FALSE` finance) and non-branch (finance permission) shapes.
/// The built-artifact and engineering-attestation shapes are planned by
/// `auto_statement` from typed deployment facts. Binds stay retired.
pub const STARTUP_ENTRY_PROD_UNBUILT_BRANCH: &str = "pos_read_startup_entry_prod_unbuilt_branch";
pub const STARTUP_ENTRY_PROD_UNBUILT_NONBRANCH: &str = "pos_read_startup_entry_prod_unbuilt_nonbranch";
/// POS startup-entry production dynamic kinds retired from
/// `startup-entry.ts`: built-artifact and engineering-attestation shapes
/// planned by `dynamic_statement` below (release stamped from the same
/// compiled artifact; attestation predicate validated identity-exact).
/// Binds stay retired (12 branch / 21 non-branch; eng kinds carry the
/// validated predicate as a trailing planner-only value).
pub const STARTUP_ENTRY_PROD_BUILT_BRANCH: &str = "pos_read_startup_entry_prod_built_branch";
pub const STARTUP_ENTRY_PROD_BUILT_NONBRANCH: &str = "pos_read_startup_entry_prod_built_nonbranch";
pub const STARTUP_ENTRY_PROD_ENG_BRANCH: &str = "pos_read_startup_entry_prod_eng_branch";
pub const STARTUP_ENTRY_PROD_ENG_NONBRANCH: &str = "pos_read_startup_entry_prod_eng_nonbranch";
/// POS startup-entry deployment-parameterized kinds: the sole producers the
/// TypeScript caller uses. Trailing planner-only values are the typed
/// deployment facts (`production` bool, engineering attestation facts or
/// null); `auto_statement` below selects the dev / prod-unbuilt /
/// prod-built / prod-eng shape and reconstructs the attestation predicate
/// in Rust, so no scheduled/engineering SQL fragment is built in TypeScript.
/// The closed scheduled modules (pos/inventory/finance) are release and
/// registry members in the frozen production scope, matching the static
/// segments above. Binds stay retired (12 branch / 21 non-branch).
pub const STARTUP_ENTRY_AUTO_BRANCH: &str = "pos_read_startup_entry_auto_branch";
pub const STARTUP_ENTRY_AUTO_NONBRANCH: &str = "pos_read_startup_entry_auto_nonbranch";
/// POS product-image source lock retired from `pos-image-source.ts`: the
/// `FOR SHARE OF image,source,link,set_row` lease with its file-owner
/// projection joins rendered byte-identical. Binds stay retired.
pub const PRODUCT_IMAGE_SOURCE_LOCK: &str = "pos_lock_product_image_source";
/// PMS rollout POS facts probe retired from `pms-rollout-facts.ts`.
pub const PMS_ROLLOUT_FACTS: &str = "pos_read_pms_rollout_facts";
/// POS executive metric projections retired from
/// `executive-metric-projections.ts`: one kind per collapsed breakdown label
/// (pos-sales status/branch/month, net branch/month, payment-mix
/// branch/month/default). Binds stay in the retired order.
pub const EXEC_POS_SALES_STATUS: &str = "pos_read_exec_metric_pos_sales_status";
pub const EXEC_POS_SALES_BRANCH: &str = "pos_read_exec_metric_pos_sales_branch";
pub const EXEC_POS_SALES_MONTH: &str = "pos_read_exec_metric_pos_sales_month";
pub const EXEC_NET_POS_SALES_BRANCH: &str = "pos_read_exec_metric_net_pos_sales_branch";
pub const EXEC_NET_POS_SALES_MONTH: &str = "pos_read_exec_metric_net_pos_sales_month";
pub const EXEC_POS_PAYMENT_MIX_BRANCH: &str = "pos_read_exec_metric_pos_payment_mix_branch";
pub const EXEC_POS_PAYMENT_MIX_MONTH: &str = "pos_read_exec_metric_pos_payment_mix_month";
pub const EXEC_POS_PAYMENT_MIX_DEFAULT: &str = "pos_read_exec_metric_pos_payment_mix_default";
/// POS attachment policy product probe retired from `attachments-policy-facts.ts`:
/// the fixed product/catalog/assignment/register scope read. Binds stay retired.
pub const ATTACHMENT_POLICY_PRODUCT: &str = "pos_read_attachment_policy_product";
/// POS attachment backfill image scan retired from `attachment-migration-facts.ts`:
/// the fixed company-free specialized-attachment image read. No binds.
pub const ATTACHMENT_BACKFILL_IMAGES: &str = "pos_read_attachment_backfill_images";
/// POS record-source id set retired from `records-source-facts.ts`: the
/// readable `pos_sales` id projection under the `pos.read` assignment gate.
/// The non-enforced kind carries the plain `TRUE` purchase predicate; the
/// enforced kind carries the materialized purchase-clock CTE and the frozen
/// `pos` history capability probe. Binds stay in the retired order
/// `[company_id, branch_id, branch_id, department_id, department_id,
/// assignment_id, user_id, role]` on both kinds.
pub const RECORD_SOURCE_IDS: &str = "pos_read_record_source_ids";
pub const RECORD_SOURCE_IDS_ENFORCED: &str = "pos_read_record_source_ids_enforced";

pub const KINDS: &[&str] = &[
    ATTACH_OWNER_SALE,
    ATTACH_OWNER_REFUND,
    ATTACH_OWNER_SHIFT,
    ATTACH_GUARD_SALE,
    ATTACH_GUARD_REFUND,
    ATTACH_GUARD_SHIFT,
    ATTACH_STEP_SALE,
    ATTACH_STEP_REFUND,
    ATTACH_STEP_SHIFT,
    PACKAGE_OBLIGATION_LOCK,
    PRODUCT_IMAGE_READ,
    PRODUCT_IMAGE_LOCK,
    STARTUP_SOURCE_STATE,
    RECORD_SOURCE_SALE_LOCK,
    RECORD_SOURCE_SALE_READ,
    RECORD_SOURCE_SALE_GUARD,
    METRIC_HISTORY_SCOPE,
    STARTUP_ENTRY_BRANCH,
    STARTUP_ENTRY_NONBRANCH,
    STARTUP_ENTRY_PROD_UNBUILT_BRANCH,
    STARTUP_ENTRY_PROD_UNBUILT_NONBRANCH,
    STARTUP_ENTRY_PROD_BUILT_BRANCH,
    STARTUP_ENTRY_PROD_BUILT_NONBRANCH,
    STARTUP_ENTRY_PROD_ENG_BRANCH,
    STARTUP_ENTRY_PROD_ENG_NONBRANCH,
    STARTUP_ENTRY_AUTO_BRANCH,
    STARTUP_ENTRY_AUTO_NONBRANCH,
    PRODUCT_IMAGE_SOURCE_LOCK,
    PMS_ROLLOUT_FACTS,
    EXEC_POS_SALES_STATUS,
    EXEC_POS_SALES_BRANCH,
    EXEC_POS_SALES_MONTH,
    EXEC_NET_POS_SALES_BRANCH,
    EXEC_NET_POS_SALES_MONTH,
    EXEC_POS_PAYMENT_MIX_BRANCH,
    EXEC_POS_PAYMENT_MIX_MONTH,
    EXEC_POS_PAYMENT_MIX_DEFAULT,
    ATTACHMENT_POLICY_PRODUCT,
    ATTACHMENT_BACKFILL_IMAGES,
    RECORD_SOURCE_IDS,
    RECORD_SOURCE_IDS_ENFORCED,
];

pub fn supported(kind: &str) -> bool {
    KINDS.contains(&kind)
}

/// Authoritative SQL for the round-34 POS read-tail kinds, byte-identical to
/// the retired TypeScript literals. Lock kinds carry the original transaction
/// lease; guard/step kinds keep their original condition and bind order.
pub fn sql(kind: &str) -> Option<&'static str> {
    Some(match kind {
        ATTACH_OWNER_SALE => {
            "SELECT company_id,branch_id,NULL::text department_id,version FROM pos_sales WHERE id=? AND company_id=?"
        }
        ATTACH_OWNER_REFUND => {
            "SELECT company_id,branch_id,NULL::text department_id,version FROM pos_refunds WHERE id=? AND company_id=?"
        }
        ATTACH_OWNER_SHIFT => {
            "SELECT company_id,branch_id,NULL::text department_id,version FROM pos_shifts WHERE id=? AND company_id=?"
        }
        ATTACH_GUARD_SALE => {
            "EXISTS(SELECT 1 FROM pos_sales WHERE id=? AND company_id=? AND version=?)"
        }
        ATTACH_GUARD_REFUND => {
            "EXISTS(SELECT 1 FROM pos_refunds WHERE id=? AND company_id=? AND version=?)"
        }
        ATTACH_GUARD_SHIFT => {
            "EXISTS(SELECT 1 FROM pos_shifts WHERE id=? AND company_id=? AND version=?)"
        }
        ATTACH_STEP_SALE => {
            "UPDATE pos_sales SET version=version+1,updated_at=? WHERE id=? AND version=?"
        }
        ATTACH_STEP_REFUND => {
            "UPDATE pos_refunds SET version=version+1,updated_at=? WHERE id=? AND version=?"
        }
        ATTACH_STEP_SHIFT => {
            "UPDATE pos_shifts SET version=version+1,updated_at=? WHERE id=? AND version=?"
        }
        PACKAGE_OBLIGATION_LOCK => {
            "LOCK TABLE pos_sales,pos_registers,pos_settings,pos_shifts,pos_cash_movements,pos_lines,pos_fulfillments,pos_reservations,pos_stock_moves,pos_payments,pos_refunds,pos_refund_payments,pos_jobs,pos_stripe_events,pos_settlements,pos_connections,pos_day_closes,pos_room_charge_reversals,pos_room_charge_reversal_requests,pos_postings IN SHARE MODE"
        }
        PRODUCT_IMAGE_READ => {
            "SELECT jsonb_build_object('image',to_jsonb(image),'catalog',to_jsonb(catalog),\n 'registers',(SELECT jsonb_agg(jsonb_build_object('selection',to_jsonb(selection),'register',to_jsonb(register_row)) ORDER BY selection.register_id)\n FROM pos_register_catalog selection JOIN pos_registers register_row ON register_row.id=selection.register_id\n WHERE selection.product_id=image.product_id AND register_row.company_id=image.company_id))::text image\n FROM pos_product_images image LEFT JOIN pos_catalog catalog ON catalog.product_id=image.product_id AND catalog.company_id=image.company_id\n WHERE image.id=? AND image.company_id=?"
        }
        PRODUCT_IMAGE_LOCK => {
            "LOCK TABLE pos_product_images,pos_catalog,pos_register_catalog,pos_registers IN SHARE ROW EXCLUSIVE MODE"
        }
        STARTUP_SOURCE_STATE => {
            "SELECT\n EXISTS(SELECT 1 FROM pos_settings WHERE company_id=?) OR EXISTS(SELECT 1 FROM pos_sales WHERE company_id=?) OR EXISTS(SELECT 1 FROM pos_shifts WHERE company_id=?) OR EXISTS(SELECT 1 FROM pos_postings WHERE company_id=?) economics,\n jsonb_build_object('settings',(SELECT to_jsonb(s) FROM pos_settings s WHERE s.company_id=?),'registers',(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.id) FROM pos_registers r WHERE r.company_id=?),'catalog',(SELECT jsonb_agg(to_jsonb(c) ORDER BY c.product_id) FROM pos_catalog c WHERE c.company_id=?),'registerCatalog',(SELECT jsonb_agg(to_jsonb(c) ORDER BY c.register_id,c.product_id) FROM pos_register_catalog c JOIN pos_registers r ON r.id=c.register_id WHERE r.company_id=?),'sales',(SELECT jsonb_agg(to_jsonb(s) ORDER BY s.id) FROM pos_sales s WHERE s.company_id=?),'shifts',(SELECT jsonb_agg(to_jsonb(s) ORDER BY s.id) FROM pos_shifts s WHERE s.company_id=?),'payments',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM pos_payments p WHERE p.company_id=?),'refunds',(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.id) FROM pos_refunds r WHERE r.company_id=?),'postings',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.source_key) FROM pos_postings p WHERE p.company_id=?))::text image"
        }
        RECORD_SOURCE_SALE_LOCK => {
            "SELECT id FROM pos_sales WHERE id=? AND company_id=? FOR SHARE"
        }
        RECORD_SOURCE_SALE_READ => {
            "SELECT s.id,s.company_id,s.branch_id,NULL::text department_id,s.version,s.number title,s.state status FROM pos_sales s WHERE s.id=? AND s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR NULL::text=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=s.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'pos.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=NULL::text))"
        }
        RECORD_SOURCE_SALE_GUARD => {
            "EXISTS(SELECT 1 FROM pos_sales s WHERE s.id=? AND s.company_id=? AND s.version=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR NULL::text=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=s.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'pos.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=NULL::text)))"
        }
        METRIC_HISTORY_SCOPE => {
            "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=metric_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'pos.reports')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=metric_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=metric_scope.department_id)) allowed\n    FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) metric_scope"
        }
        STARTUP_ENTRY_BRANCH => r#"WITH pos_startup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT a.id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,?::text branch_id,NULL::text department_id) pos_startup_scope CROSS JOIN pos_startup_clock
  WHERE a.id=? AND a.user_id=? AND a.company_id=pos_startup_scope.company_id AND a.role=? AND a.version=? AND a.scope_kind IN ('holding','branch')
  AND (FALSE OR (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id))))
  AND TRUE AND TRUE AND TRUE
  AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)))"#,
        STARTUP_ENTRY_NONBRANCH => r#"WITH pos_startup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT a.id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,?::text branch_id,NULL::text department_id) pos_startup_scope CROSS JOIN pos_startup_clock
  WHERE a.id=? AND a.user_id=? AND a.company_id=pos_startup_scope.company_id AND a.role=? AND a.version=? AND a.scope_kind IN ('holding','branch')
  AND ((EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)) AND (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.approve')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)))) OR (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id))))
  AND TRUE AND TRUE AND TRUE
  AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)))"#,
        STARTUP_ENTRY_PROD_UNBUILT_BRANCH => r#"WITH pos_startup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT a.id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,?::text branch_id,NULL::text department_id) pos_startup_scope CROSS JOIN pos_startup_clock
  WHERE a.id=? AND a.user_id=? AND a.company_id=pos_startup_scope.company_id AND a.role=? AND a.version=? AND a.scope_kind IN ('holding','branch')
  AND (FALSE OR (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id))))
  AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=pos_startup_scope.company_id AND f.module_id='pos' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=pos_startup_scope.company_id AND f.module_id='inventory' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=pos_startup_scope.company_id AND f.module_id='finance' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))
  AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)))"#,
        STARTUP_ENTRY_PROD_UNBUILT_NONBRANCH => r#"WITH pos_startup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT a.id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,?::text branch_id,NULL::text department_id) pos_startup_scope CROSS JOIN pos_startup_clock
  WHERE a.id=? AND a.user_id=? AND a.company_id=pos_startup_scope.company_id AND a.role=? AND a.version=? AND a.scope_kind IN ('holding','branch')
  AND ((EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)) AND (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.approve')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)))) OR (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id))))
  AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=pos_startup_scope.company_id AND f.module_id='pos' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=pos_startup_scope.company_id AND f.module_id='inventory' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=pos_startup_scope.company_id AND f.module_id='finance' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))
  AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)))"#,
        PRODUCT_IMAGE_SOURCE_LOCK => r#"SELECT image.*,set_row.state set_state,link.state link_state,
      set_row.expected_target_version,set_row.component_ref
    FROM pos_product_images image
    JOIN (SELECT "id","upload_id","owner_type","owner_id","purpose","object_key","revision","original_name","media_type","bytes","checksum_sha256","created_by","legal_hold","created_at","revoked_at","company_id","detected_media_type","source_state","scanned_at","scanner_definition_at","preview_object_key","preview_media_type","preview_checksum_sha256","preview_bytes","destroyed_at","legacy_sanitized_only" FROM attachments) source ON source.id=image.attachment_source_id AND source.company_id=image.company_id
      AND source.owner_type='product' AND source.owner_id=image.product_id AND source.source_state='available'
      AND source.checksum_sha256=image.sha256 AND source.object_key=image.object_key
    JOIN (SELECT "id","set_id","attachment_id","upload_intent_id","caption","state","supersedes_link_id","created_by","created_at","expires_at","bound_at","binding_type","binding_id","withdrawn_at","withdrawn_by","withdrawal_reason" FROM attachment_links) link ON link.id=image.attachment_link_id AND link.attachment_id=source.id
    JOIN (SELECT "id","company_id","branch_id","department_id","target_type","target_id","component_kind","component_ref","purpose_key","expected_target_version","policy_version","classification","audience_json","retention_policy_key","retention_policy_version","retain_until","destruction_mode","required_count","max_files","state","created_by","created_at","updated_at","bound_at","bound_command_id" FROM attachment_sets) set_row ON set_row.id=image.attachment_set_id AND link.set_id=set_row.id
      AND set_row.company_id=image.company_id AND set_row.target_type='product' AND set_row.target_id=image.product_id
      AND set_row.purpose_key='product_image' AND set_row.component_kind='record'
    WHERE image.id=? AND image.company_id=? AND (?::text IS NULL OR image.product_id=?)
    FOR SHARE OF image,source,link,set_row"#,
        PMS_ROLLOUT_FACTS => r#"SELECT 1 FROM pos_settings s WHERE s.company_id=? AND s.enabled=true
      AND EXISTS(SELECT 1 FROM pos_registers r WHERE r.company_id=s.company_id AND r.active=true)
      AND EXISTS(SELECT 1 FROM (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) p WHERE p.company_id=s.company_id AND p.status='active')"#,
        EXEC_POS_SALES_STATUS => r#"SELECT s.state label,sum(s.total_minor)::text value FROM pos_sales s WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.currency=? AND s.business_date BETWEEN ? AND ? AND s.state='completed' GROUP BY 1 ORDER BY 1"#,
        EXEC_POS_SALES_BRANCH => r#"SELECT COALESCE((SELECT display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) organization_nodes WHERE id=s.branch_id AND company_id=s.company_id),'Company-wide') label,sum(s.total_minor)::text value FROM pos_sales s WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.currency=? AND s.business_date BETWEEN ? AND ? AND s.state='completed' GROUP BY 1 ORDER BY 1"#,
        EXEC_POS_SALES_MONTH => r#"SELECT substring(s.business_date,1,7) label,sum(s.total_minor)::text value FROM pos_sales s WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.currency=? AND s.business_date BETWEEN ? AND ? AND s.state='completed' GROUP BY 1 ORDER BY 1"#,
        EXEC_NET_POS_SALES_BRANCH => r#"WITH sales AS (
        SELECT s.id,s.id sale_id,s.company_id,s.branch_id,s.business_date event_date,s.total_minor amount_minor
        FROM pos_sales s WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.currency=?
          AND s.business_date BETWEEN ? AND ? AND s.state='completed'
      ), refunds AS (
        SELECT r.id,s.id sale_id,s.company_id,s.branch_id,r.accounting_date event_date,-r.amount_minor amount_minor
        FROM pos_refunds r JOIN pos_sales s ON s.id=r.sale_id AND s.company_id=r.company_id
        WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND s.currency=?
          AND r.accounting_date BETWEEN ? AND ? AND r.kind='sale' AND r.state='completed'
      ), net_events AS (SELECT * FROM sales UNION ALL SELECT * FROM refunds)
      SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=x.branch_id AND n.company_id=x.company_id),'Company-wide') label,COALESCE(sum(x.amount_minor),0)::text value FROM net_events x GROUP BY 1 ORDER BY 1"#,
        EXEC_NET_POS_SALES_MONTH => r#"WITH sales AS (
        SELECT s.id,s.id sale_id,s.company_id,s.branch_id,s.business_date event_date,s.total_minor amount_minor
        FROM pos_sales s WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.currency=?
          AND s.business_date BETWEEN ? AND ? AND s.state='completed'
      ), refunds AS (
        SELECT r.id,s.id sale_id,s.company_id,s.branch_id,r.accounting_date event_date,-r.amount_minor amount_minor
        FROM pos_refunds r JOIN pos_sales s ON s.id=r.sale_id AND s.company_id=r.company_id
        WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND s.currency=?
          AND r.accounting_date BETWEEN ? AND ? AND r.kind='sale' AND r.state='completed'
      ), net_events AS (SELECT * FROM sales UNION ALL SELECT * FROM refunds)
      SELECT substring(x.event_date,1,7) label,COALESCE(sum(x.amount_minor),0)::text value FROM net_events x GROUP BY 1 ORDER BY 1"#,
        EXEC_POS_PAYMENT_MIX_BRANCH => r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=s.branch_id AND n.company_id=s.company_id),'Company-wide') label,COALESCE(sum(p.amount_minor-COALESCE((SELECT sum(rp.amount_minor) FROM pos_refund_payments rp
        JOIN pos_refunds r ON r.id=rp.refund_id AND r.company_id=p.company_id
        WHERE rp.payment_id=p.id AND rp.state='succeeded' AND r.kind='sale'),0)),0)::text value
      FROM pos_payments p JOIN pos_sales s ON s.id=p.sale_id AND s.company_id=p.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.currency=? AND s.business_date BETWEEN ? AND ?
        AND s.state='completed' AND p.state='succeeded' GROUP BY 1 ORDER BY 1"#,
        EXEC_POS_PAYMENT_MIX_MONTH => r#"SELECT substring(s.business_date,1,7) label,COALESCE(sum(p.amount_minor-COALESCE((SELECT sum(rp.amount_minor) FROM pos_refund_payments rp
        JOIN pos_refunds r ON r.id=rp.refund_id AND r.company_id=p.company_id
        WHERE rp.payment_id=p.id AND rp.state='succeeded' AND r.kind='sale'),0)),0)::text value
      FROM pos_payments p JOIN pos_sales s ON s.id=p.sale_id AND s.company_id=p.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.currency=? AND s.business_date BETWEEN ? AND ?
        AND s.state='completed' AND p.state='succeeded' GROUP BY 1 ORDER BY 1"#,
        EXEC_POS_PAYMENT_MIX_DEFAULT => r#"SELECT p.method label,COALESCE(sum(p.amount_minor-COALESCE((SELECT sum(rp.amount_minor) FROM pos_refund_payments rp
        JOIN pos_refunds r ON r.id=rp.refund_id AND r.company_id=p.company_id
        WHERE rp.payment_id=p.id AND rp.state='succeeded' AND r.kind='sale'),0)),0)::text value
      FROM pos_payments p JOIN pos_sales s ON s.id=p.sale_id AND s.company_id=p.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.currency=? AND s.business_date BETWEEN ? AND ?
        AND s.state='completed' AND p.state='succeeded' GROUP BY 1 ORDER BY 1"#,
        ATTACHMENT_POLICY_PRODUCT => r#"SELECT product.company_id,product.version FROM (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) product
    JOIN pos_catalog catalog ON catalog.product_id=product.id AND catalog.company_id=product.company_id
    WHERE product.id=? AND product.company_id=? AND ?::text IS NULL
      AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) grant_row WHERE grant_row.id=? AND grant_row.user_id=?
        AND grant_row.role=? AND grant_row.company_id=product.company_id
        AND iam_assignment_active(grant_row.id,?) AND iam_principal_active(grant_row.user_id,grant_row.company_id,?)
        AND iam_role_allows(grant_row.role,grant_row.company_id,?)
        AND (grant_row.scope_kind='holding' OR grant_row.scope_kind='branch' AND grant_row.scope_node_id=?))
      AND (?::text IS NULL OR EXISTS(SELECT 1 FROM pos_register_catalog selected
        JOIN pos_registers register_row ON register_row.id=selected.register_id
        WHERE selected.product_id=product.id AND register_row.company_id=product.company_id
          AND register_row.branch_id=? AND selected.enabled=true))"#,
        ATTACHMENT_BACKFILL_IMAGES => r#"SELECT image.*,product.version product_version FROM pos_product_images image
    JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) product ON product.id=image.product_id AND product.company_id=image.company_id
    WHERE image.attachment_source_id IS NULL ORDER BY image.created_at,image.id"#,
        RECORD_SOURCE_IDS => r#"SELECT s.id FROM pos_sales s WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR NULL::text=?) AND TRUE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=s.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'pos.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=NULL::text))"#,
        RECORD_SOURCE_IDS_ENFORCED => r#"WITH purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint observed_at) SELECT s.id FROM pos_sales s CROSS JOIN purchase_clock WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR NULL::text=?) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=s.company_id AND starts_at<=purchase_clock.observed_at AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=s.company_id AND retained_at<=purchase_clock.observed_at
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1))) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=s.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'pos.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=NULL::text))"#,
        _ => return None,
    })
}

/// POS startup-entry production templates retired from `startup-entry.ts`:
/// the fixed branch/non-branch statements with one scheduled-segment slot.
/// The built segment and the engineering segment (built from the validated
/// attestation predicate) carry no `?` placeholders, so bind counts stay
/// 12/21 in retired order. Release literals are stamped from the same
/// compiled release artifact; built/eng kinds fail closed while unbuilt.
const SQL_STARTUP_ENTRY_PROD_BRANCH_TEMPLATE: &str = r#"WITH pos_startup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT a.id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,?::text branch_id,NULL::text department_id) pos_startup_scope CROSS JOIN pos_startup_clock
  WHERE a.id=? AND a.user_id=? AND a.company_id=pos_startup_scope.company_id AND a.role=? AND a.version=? AND a.scope_kind IN ('holding','branch')
  AND (FALSE OR (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id))))
  AND __POS_SCHEDULED__
  AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)))"#;
const SQL_STARTUP_ENTRY_PROD_NONBRANCH_TEMPLATE: &str = r#"WITH pos_startup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT a.id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,?::text branch_id,NULL::text department_id) pos_startup_scope CROSS JOIN pos_startup_clock
  WHERE a.id=? AND a.user_id=? AND a.company_id=pos_startup_scope.company_id AND a.role=? AND a.version=? AND a.scope_kind IN ('holding','branch')
  AND ((EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)) AND (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.approve')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)))) OR (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id))))
  AND __POS_SCHEDULED__
  AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)))"#;
/// Rollout-active predicate template (built accepted-release shape), shared
/// by the built and engineering scheduled segments. The release literal is
/// stamped from the same compiled artifact at plan time.
const SQL_ROLLOUT_ACTIVE_BUILT: &str = r#"(CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__POS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__POS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND (SELECT NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","currency" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END)"#;

fn release_version() -> &'static str {
    static VERSION: OnceLock<String> = OnceLock::new();
    VERSION
        .get_or_init(|| {
            serde_json::from_str::<Value>(include_str!(
                "../../../../../platform/catalogue/src/release-artifact.json"
            ))
            .ok()
            .and_then(|value| value.get("softwareVersion")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| "unbuilt".to_owned())
        })
        .as_str()
}

fn is_lower_hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn extract_literal<'a>(s: &'a str, marker: &str) -> Option<&'a str> {
    let start = s.find(marker)? + marker.len();
    let rest = &s[start..];
    let stop = rest.find('\'')?;
    Some(&rest[..stop])
}

fn validate_roster_identity(identity: &str) -> bool {
    let Some(rest) = identity.strip_prefix(
        "/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=",
    ) else {
        return false;
    };
    const MS_END: &str = " AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND (";
    let Some(ms_end) = rest.find(MS_END) else {
        return false;
    };
    let ms_str = &rest[..ms_end];
    let Ok(ms) = ms_str.parse::<u64>() else {
        return false;
    };
    if ms == 0 || ms > 9007199254740991 || ms.to_string() != ms_str {
        return false;
    }
    let Some(entries_str) = rest[ms_end + MS_END.len()..].strip_suffix(")))") else {
        return false;
    };
    let mut rest_entries = entries_str;
    let mut count = 0;
    let mut tokens: Vec<&str> = Vec::new();
    let mut oids: Vec<u64> = Vec::new();
    loop {
        let Some(r1) = rest_entries.strip_prefix("(d.datname='erpx_dev_rust_") else {
            return false;
        };
        let Some(tok_end) = r1.find("' AND d.oid=") else {
            return false;
        };
        let token = &r1[..tok_end];
        if !is_lower_hex(token, 32) || tokens.contains(&token) {
            return false;
        }
        let r2 = &r1[tok_end + "' AND d.oid=".len()..];
        const OID_END: &str =
            "::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:";
        let Some(oid_end) = r2.find(OID_END) else {
            return false;
        };
        let oid_str = &r2[..oid_end];
        let Ok(oid) = oid_str.parse::<u64>() else {
            return false;
        };
        if oid == 0 || oid > 4294967295 || oid.to_string() != oid_str || oids.contains(&oid) {
            return false;
        }
        let r3 = &r2[oid_end + OID_END.len()..];
        let Some(tok2_end) = r3.find("')") else {
            return false;
        };
        if &r3[..tok2_end] != token {
            return false;
        }
        tokens.push(token);
        oids.push(oid);
        count += 1;
        let after = &r3[tok2_end + 2..];
        if after.is_empty() {
            break;
        }
        let Some(next) = after.strip_prefix(" OR ") else {
            return false;
        };
        rest_entries = next;
    }
    count == 3
}

/// Validate the renderer-computed engineering predicate for the
/// `engineering_subject.company_id` expression (the only form the startup
/// scheduled segment computes). Mirrors the PMS feature-guard validation:
/// fixed segments and literal formats are re-validated and the fragment is
/// reconstructed identity-exact before substitution (fail-closed).
fn validate_eng_predicate(fragment: &str, artifact: &str) -> bool {
    if fragment.is_empty() || fragment.len() > 32768 {
        return false;
    }
    const FENCE: &str = "/*erpx-native-engineering-fence*/";
    if fragment.matches(FENCE).count() > 1 {
        return false;
    }
    let ban_checked = fragment.replace(FENCE, "");
    if ban_checked.contains(';')
        || ban_checked.contains("--")
        || ban_checked.contains("/*")
        || ban_checked.contains("*/")
    {
        return false;
    }
    let (Some(run), Some(fingerprint), Some(version), Some(manifest)) = (
        extract_literal(fragment, "engineering.run_id='"),
        extract_literal(fragment, "engineering.source_fingerprint='"),
        extract_literal(fragment, "engineering.software_version='"),
        extract_literal(fragment, "engineering.release_manifest_sha256='"),
    ) else {
        return false;
    };
    if !is_lower_hex(run, 12) || !is_lower_hex(fingerprint, 64) || !is_lower_hex(manifest, 64) {
        return false;
    }
    if version != format!("release-{fingerprint}") || version != artifact {
        return false;
    }
    const ENG_MARKER: &str =
        " AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE ";
    let Some(eng_idx) = fragment.find(ENG_MARKER) else {
        return false;
    };
    let Some(identity) = fragment.strip_prefix('(') else {
        return false;
    };
    let identity = &identity[..eng_idx - 1];
    if identity.starts_with("current_database() IN (") {
        let expected_identity = format!(
            "current_database() IN ('erpx_browser_{run}_h001_db','erpx_browser_{run}_h002_db','erpx_browser_{run}_h003_db')"
        );
        if identity != expected_identity {
            return false;
        }
    } else if !validate_roster_identity(identity) {
        return false;
    }
    let expected = format!("({identity} AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='{run}' AND engineering.source_fingerprint='{fingerprint}' AND engineering.software_version='{version}' AND engineering.release_manifest_sha256='{manifest}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))");
    expected == fragment
}

const STARTUP_SCHEDULED_MODULES: [&str; 3] = ["pos", "inventory", "finance"];

fn built_segment() -> String {
    STARTUP_SCHEDULED_MODULES
        .iter()
        .map(|module| {
            format!("EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=pos_startup_scope.company_id AND f.module_id='{module}' AND {SQL_ROLLOUT_ACTIVE_BUILT})")
        })
        .collect::<Vec<_>>()
        .join(" AND ")
}

fn eng_segment(fragment: &str) -> String {
    STARTUP_SCHEDULED_MODULES
        .iter()
        .map(|module| {
            format!("(SELECT (EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=engineering_subject.company_id AND f.module_id='{module}' AND {SQL_ROLLOUT_ACTIVE_BUILT}) OR {fragment}) FROM (SELECT pos_startup_scope.company_id::text company_id) engineering_subject)")
        })
        .collect::<Vec<_>>()
        .join(" AND ")
}

/// Plan one dynamic startup-entry statement. Built kinds carry the retired
/// 12/21 binds; eng kinds carry the same binds plus the validated
/// attestation predicate as the trailing value (consumed by the planner,
/// never executed as a bind). Fails closed (None) while the compiled
/// artifact is unbuilt or the fragment does not reconstruct identity-exact.
/// (SQL bind count, carries the trailing eng attestation predicate) for the
/// dynamic startup-entry kinds; the single source for their expected arity.
pub fn dynamic_binds(kind: &str) -> Option<(usize, bool)> {
    Some(match kind {
        STARTUP_ENTRY_PROD_BUILT_BRANCH => (12usize, false),
        STARTUP_ENTRY_PROD_BUILT_NONBRANCH => (21usize, false),
        STARTUP_ENTRY_PROD_ENG_BRANCH => (12usize, true),
        STARTUP_ENTRY_PROD_ENG_NONBRANCH => (21usize, true),
        _ => return None,
    })
}

/// Total positional count for an auto kind: retired binds plus the two
/// planner-only deployment facts (production, engineering facts-or-null).
pub fn auto_arity(kind: &str) -> Option<usize> {
    Some(match kind {
        STARTUP_ENTRY_AUTO_BRANCH => 12usize + 2,
        STARTUP_ENTRY_AUTO_NONBRANCH => 21usize + 2,
        _ => return None,
    })
}

const ROSTER_BINDINGS: [&str; 8] = [
    "CONTROL_DB", "CONTROL_READ_DB", "H001_DB", "H001_READ_DB", "H002_DB", "H002_READ_DB",
    "H003_DB", "H003_READ_DB",
];

/// Rebuild the engineering attestation predicate from typed deployment
/// facts (run/fingerprint/version/manifest plus the optional native
/// roster), mirroring the retired TypeScript renderer byte-exactly, then
/// re-validate it identity-exact against the compiled artifact. Any
/// malformed, mismatched or duplicate fact fails closed (None).
fn eng_fragment_from_facts(facts: &Value, artifact: &str) -> Option<String> {
    let facts = facts.as_object()?;
    if let Some(scope) = facts.get("scope") {
        if scope.as_str() != Some("isolated-engineering") {
            return None;
        }
    }
    let run = facts.get("run")?.as_str()?;
    let fingerprint = facts.get("sourceFingerprint")?.as_str()?;
    let version = facts.get("softwareVersion")?.as_str()?;
    let manifest = facts.get("fileManifestSha256")?.as_str()?;
    if !is_lower_hex(run, 12)
        || !is_lower_hex(fingerprint, 64)
        || !is_lower_hex(manifest, 64)
        || version != format!("release-{fingerprint}")
        || version != artifact
    {
        return None;
    }
    let identity = match facts.get("nativeRoster") {
        None | Some(Value::Null) => format!(
            "current_database() IN ('erpx_browser_{run}_h001_db','erpx_browser_{run}_h002_db','erpx_browser_{run}_h003_db')"
        ),
        Some(roster) => {
            let roster = roster.as_object()?;
            if roster.get("version")?.as_u64() != Some(1)
                || roster.get("run")?.as_str()? != run
                || roster.get("sourceFingerprint")?.as_str()? != fingerprint
                || roster.get("fileManifestSha256")?.as_str()? != manifest
            {
                return None;
            }
            let ms = roster.get("postmasterStartedMs")?.as_u64()?;
            if ms == 0 || ms > 9007199254740991 {
                return None;
            }
            let entries = roster.get("entries")?.as_array()?;
            if entries.len() != ROSTER_BINDINGS.len() {
                return None;
            }
            let mut tokens: Vec<&str> = Vec::new();
            let mut oids: Vec<u64> = Vec::new();
            let mut writes: Vec<String> = Vec::new();
            for (entry, binding) in entries.iter().zip(ROSTER_BINDINGS) {
                let entry = entry.as_object()?;
                if entry.get("binding")?.as_str()? != binding {
                    return None;
                }
                let token = entry.get("token")?.as_str()?;
                let oid = entry.get("oid")?.as_u64()?;
                if !is_lower_hex(token, 32)
                    || tokens.contains(&token)
                    || oid == 0
                    || oid > 4294967295
                    || oids.contains(&oid)
                {
                    return None;
                }
                tokens.push(token);
                oids.push(oid);
                if matches!(binding, "H001_DB" | "H002_DB" | "H003_DB") {
                    writes.push(format!(
                        "(d.datname='erpx_dev_rust_{token}' AND d.oid={oid}::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:{token}')"
                    ));
                }
            }
            if writes.len() != 3 {
                return None;
            }
            format!("/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint={ms} AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND ({})))", writes.join(" OR "))
        }
    };
    let fragment = format!("({identity} AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='{run}' AND engineering.source_fingerprint='{fingerprint}' AND engineering.software_version='{version}' AND engineering.release_manifest_sha256='{manifest}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))");
    validate_eng_predicate(&fragment, artifact).then_some(fragment)
}

/// Plan one deployment-parameterized startup-entry statement. Shape
/// precedence mirrors the retired TypeScript gate exactly: non-production
/// admits the fixed dev segment first; production admits the fixed
/// prod-unbuilt segment while the compiled artifact is unbuilt (fail
/// closed when engineering facts are present, as the dynamic eng kinds
/// already did), otherwise the built segment, or the engineering segment
/// built from the reconstructed attestation predicate. Planner facts are
/// consumed here and never executed as binds.
fn auto_statement(kind: &str, values: &[Value]) -> Option<(String, Vec<Value>)> {
    let (binds, branch) = match kind {
        STARTUP_ENTRY_AUTO_BRANCH => (12usize, true),
        STARTUP_ENTRY_AUTO_NONBRANCH => (21usize, false),
        _ => return None,
    };
    if values.len() != binds + 2 {
        return None;
    }
    let production = values[binds].as_bool()?;
    let engineering = &values[binds + 1];
    let binds_only = values[..binds].to_vec();
    if !production {
        let dev = if branch {
            STARTUP_ENTRY_BRANCH
        } else {
            STARTUP_ENTRY_NONBRANCH
        };
        return sql(dev).map(|s| (s.to_owned(), binds_only));
    }
    if release_version() == "unbuilt" {
        if !engineering.is_null() {
            return None;
        }
        let unbuilt = if branch {
            STARTUP_ENTRY_PROD_UNBUILT_BRANCH
        } else {
            STARTUP_ENTRY_PROD_UNBUILT_NONBRANCH
        };
        return sql(unbuilt).map(|s| (s.to_owned(), binds_only));
    }
    let segment = if engineering.is_null() {
        built_segment()
    } else {
        eng_segment(&eng_fragment_from_facts(engineering, release_version())?)
    };
    let template = if branch {
        SQL_STARTUP_ENTRY_PROD_BRANCH_TEMPLATE
    } else {
        SQL_STARTUP_ENTRY_PROD_NONBRANCH_TEMPLATE
    };
    let planned = template
        .replace("__POS_SCHEDULED__", &segment)
        .replace("__POS_RELEASE__", release_version());
    if planned.matches('?').count() != binds || planned.contains("__POS_") {
        return None;
    }
    Some((planned, binds_only))
}

pub fn dynamic_statement(kind: &str, values: &[Value]) -> Option<(String, Vec<Value>)> {
    if matches!(kind, STARTUP_ENTRY_AUTO_BRANCH | STARTUP_ENTRY_AUTO_NONBRANCH) {
        return auto_statement(kind, values);
    }
    if release_version() == "unbuilt" {
        return None;
    }
    let (binds, eng) = dynamic_binds(kind)?;
    let template = match kind {
        STARTUP_ENTRY_PROD_BUILT_BRANCH | STARTUP_ENTRY_PROD_ENG_BRANCH => {
            SQL_STARTUP_ENTRY_PROD_BRANCH_TEMPLATE
        }
        _ => SQL_STARTUP_ENTRY_PROD_NONBRANCH_TEMPLATE,
    };
    if values.len() != binds + usize::from(eng) {
        return None;
    }
    let segment = if eng {
        let fragment = values[binds].as_str()?;
        if !validate_eng_predicate(fragment, release_version()) {
            return None;
        }
        eng_segment(fragment)
    } else {
        built_segment()
    };
    let sql = template
        .replace("__POS_SCHEDULED__", &segment)
        .replace("__POS_RELEASE__", release_version());
    if sql.matches('?').count() != binds || sql.contains("__POS_") {
        return None;
    }
    Some((sql, values[..binds].to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPECTED: &[(&str, &str, usize)] = &[
        (ATTACH_OWNER_SALE, "SELECT company_id,branch_id,NULL::text department_id,version FROM pos_sales WHERE id=? AND company_id=?", 2),
        (ATTACH_OWNER_REFUND, "SELECT company_id,branch_id,NULL::text department_id,version FROM pos_refunds WHERE id=? AND company_id=?", 2),
        (ATTACH_OWNER_SHIFT, "SELECT company_id,branch_id,NULL::text department_id,version FROM pos_shifts WHERE id=? AND company_id=?", 2),
        (ATTACH_GUARD_SALE, "EXISTS(SELECT 1 FROM pos_sales WHERE id=? AND company_id=? AND version=?)", 3),
        (ATTACH_GUARD_REFUND, "EXISTS(SELECT 1 FROM pos_refunds WHERE id=? AND company_id=? AND version=?)", 3),
        (ATTACH_GUARD_SHIFT, "EXISTS(SELECT 1 FROM pos_shifts WHERE id=? AND company_id=? AND version=?)", 3),
        (ATTACH_STEP_SALE, "UPDATE pos_sales SET version=version+1,updated_at=? WHERE id=? AND version=?", 3),
        (ATTACH_STEP_REFUND, "UPDATE pos_refunds SET version=version+1,updated_at=? WHERE id=? AND version=?", 3),
        (ATTACH_STEP_SHIFT, "UPDATE pos_shifts SET version=version+1,updated_at=? WHERE id=? AND version=?", 3),
        (PACKAGE_OBLIGATION_LOCK, "LOCK TABLE pos_sales,pos_registers,pos_settings,pos_shifts,pos_cash_movements,pos_lines,pos_fulfillments,pos_reservations,pos_stock_moves,pos_payments,pos_refunds,pos_refund_payments,pos_jobs,pos_stripe_events,pos_settlements,pos_connections,pos_day_closes,pos_room_charge_reversals,pos_room_charge_reversal_requests,pos_postings IN SHARE MODE", 0),
        (PRODUCT_IMAGE_READ, "SELECT jsonb_build_object('image',to_jsonb(image),'catalog',to_jsonb(catalog),\n 'registers',(SELECT jsonb_agg(jsonb_build_object('selection',to_jsonb(selection),'register',to_jsonb(register_row)) ORDER BY selection.register_id)\n FROM pos_register_catalog selection JOIN pos_registers register_row ON register_row.id=selection.register_id\n WHERE selection.product_id=image.product_id AND register_row.company_id=image.company_id))::text image\n FROM pos_product_images image LEFT JOIN pos_catalog catalog ON catalog.product_id=image.product_id AND catalog.company_id=image.company_id\n WHERE image.id=? AND image.company_id=?", 2),
        (PRODUCT_IMAGE_LOCK, "LOCK TABLE pos_product_images,pos_catalog,pos_register_catalog,pos_registers IN SHARE ROW EXCLUSIVE MODE", 0),
        (STARTUP_SOURCE_STATE, "SELECT\n EXISTS(SELECT 1 FROM pos_settings WHERE company_id=?) OR EXISTS(SELECT 1 FROM pos_sales WHERE company_id=?) OR EXISTS(SELECT 1 FROM pos_shifts WHERE company_id=?) OR EXISTS(SELECT 1 FROM pos_postings WHERE company_id=?) economics,\n jsonb_build_object('settings',(SELECT to_jsonb(s) FROM pos_settings s WHERE s.company_id=?),'registers',(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.id) FROM pos_registers r WHERE r.company_id=?),'catalog',(SELECT jsonb_agg(to_jsonb(c) ORDER BY c.product_id) FROM pos_catalog c WHERE c.company_id=?),'registerCatalog',(SELECT jsonb_agg(to_jsonb(c) ORDER BY c.register_id,c.product_id) FROM pos_register_catalog c JOIN pos_registers r ON r.id=c.register_id WHERE r.company_id=?),'sales',(SELECT jsonb_agg(to_jsonb(s) ORDER BY s.id) FROM pos_sales s WHERE s.company_id=?),'shifts',(SELECT jsonb_agg(to_jsonb(s) ORDER BY s.id) FROM pos_shifts s WHERE s.company_id=?),'payments',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM pos_payments p WHERE p.company_id=?),'refunds',(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.id) FROM pos_refunds r WHERE r.company_id=?),'postings',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.source_key) FROM pos_postings p WHERE p.company_id=?))::text image", 13),
        (RECORD_SOURCE_SALE_LOCK, "SELECT id FROM pos_sales WHERE id=? AND company_id=? FOR SHARE", 2),
        (RECORD_SOURCE_SALE_READ, "SELECT s.id,s.company_id,s.branch_id,NULL::text department_id,s.version,s.number title,s.state status FROM pos_sales s WHERE s.id=? AND s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR NULL::text=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=s.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'pos.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=NULL::text))", 9),
        (RECORD_SOURCE_SALE_GUARD, "EXISTS(SELECT 1 FROM pos_sales s WHERE s.id=? AND s.company_id=? AND s.version=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR NULL::text=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=s.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'pos.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=NULL::text)))", 10),
        (METRIC_HISTORY_SCOPE, "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=metric_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'pos.reports')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=metric_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=metric_scope.department_id)) allowed\n    FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) metric_scope", 6),
        (STARTUP_ENTRY_BRANCH, r#"WITH pos_startup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT a.id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,?::text branch_id,NULL::text department_id) pos_startup_scope CROSS JOIN pos_startup_clock
  WHERE a.id=? AND a.user_id=? AND a.company_id=pos_startup_scope.company_id AND a.role=? AND a.version=? AND a.scope_kind IN ('holding','branch')
  AND (FALSE OR (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id))))
  AND TRUE AND TRUE AND TRUE
  AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)))"#, 12),        (STARTUP_ENTRY_NONBRANCH, r#"WITH pos_startup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT a.id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,?::text branch_id,NULL::text department_id) pos_startup_scope CROSS JOIN pos_startup_clock
  WHERE a.id=? AND a.user_id=? AND a.company_id=pos_startup_scope.company_id AND a.role=? AND a.version=? AND a.scope_kind IN ('holding','branch')
  AND ((EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)) AND (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.approve')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)))) OR (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id))))
  AND TRUE AND TRUE AND TRUE
  AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)))"#, 21),        (PRODUCT_IMAGE_SOURCE_LOCK, r#"SELECT image.*,set_row.state set_state,link.state link_state,
      set_row.expected_target_version,set_row.component_ref
    FROM pos_product_images image
    JOIN (SELECT "id","upload_id","owner_type","owner_id","purpose","object_key","revision","original_name","media_type","bytes","checksum_sha256","created_by","legal_hold","created_at","revoked_at","company_id","detected_media_type","source_state","scanned_at","scanner_definition_at","preview_object_key","preview_media_type","preview_checksum_sha256","preview_bytes","destroyed_at","legacy_sanitized_only" FROM attachments) source ON source.id=image.attachment_source_id AND source.company_id=image.company_id
      AND source.owner_type='product' AND source.owner_id=image.product_id AND source.source_state='available'
      AND source.checksum_sha256=image.sha256 AND source.object_key=image.object_key
    JOIN (SELECT "id","set_id","attachment_id","upload_intent_id","caption","state","supersedes_link_id","created_by","created_at","expires_at","bound_at","binding_type","binding_id","withdrawn_at","withdrawn_by","withdrawal_reason" FROM attachment_links) link ON link.id=image.attachment_link_id AND link.attachment_id=source.id
    JOIN (SELECT "id","company_id","branch_id","department_id","target_type","target_id","component_kind","component_ref","purpose_key","expected_target_version","policy_version","classification","audience_json","retention_policy_key","retention_policy_version","retain_until","destruction_mode","required_count","max_files","state","created_by","created_at","updated_at","bound_at","bound_command_id" FROM attachment_sets) set_row ON set_row.id=image.attachment_set_id AND link.set_id=set_row.id
      AND set_row.company_id=image.company_id AND set_row.target_type='product' AND set_row.target_id=image.product_id
      AND set_row.purpose_key='product_image' AND set_row.component_kind='record'
    WHERE image.id=? AND image.company_id=? AND (?::text IS NULL OR image.product_id=?)
    FOR SHARE OF image,source,link,set_row"#, 4),        (PMS_ROLLOUT_FACTS, r#"SELECT 1 FROM pos_settings s WHERE s.company_id=? AND s.enabled=true
      AND EXISTS(SELECT 1 FROM pos_registers r WHERE r.company_id=s.company_id AND r.active=true)
      AND EXISTS(SELECT 1 FROM (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) p WHERE p.company_id=s.company_id AND p.status='active')"#, 1),        (EXEC_POS_SALES_STATUS, r#"SELECT s.state label,sum(s.total_minor)::text value FROM pos_sales s WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.currency=? AND s.business_date BETWEEN ? AND ? AND s.state='completed' GROUP BY 1 ORDER BY 1"#, 6),        (EXEC_POS_SALES_BRANCH, r#"SELECT COALESCE((SELECT display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) organization_nodes WHERE id=s.branch_id AND company_id=s.company_id),'Company-wide') label,sum(s.total_minor)::text value FROM pos_sales s WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.currency=? AND s.business_date BETWEEN ? AND ? AND s.state='completed' GROUP BY 1 ORDER BY 1"#, 6),        (EXEC_POS_SALES_MONTH, r#"SELECT substring(s.business_date,1,7) label,sum(s.total_minor)::text value FROM pos_sales s WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.currency=? AND s.business_date BETWEEN ? AND ? AND s.state='completed' GROUP BY 1 ORDER BY 1"#, 6),        (EXEC_NET_POS_SALES_BRANCH, r#"WITH sales AS (
        SELECT s.id,s.id sale_id,s.company_id,s.branch_id,s.business_date event_date,s.total_minor amount_minor
        FROM pos_sales s WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.currency=?
          AND s.business_date BETWEEN ? AND ? AND s.state='completed'
      ), refunds AS (
        SELECT r.id,s.id sale_id,s.company_id,s.branch_id,r.accounting_date event_date,-r.amount_minor amount_minor
        FROM pos_refunds r JOIN pos_sales s ON s.id=r.sale_id AND s.company_id=r.company_id
        WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND s.currency=?
          AND r.accounting_date BETWEEN ? AND ? AND r.kind='sale' AND r.state='completed'
      ), net_events AS (SELECT * FROM sales UNION ALL SELECT * FROM refunds)
      SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=x.branch_id AND n.company_id=x.company_id),'Company-wide') label,COALESCE(sum(x.amount_minor),0)::text value FROM net_events x GROUP BY 1 ORDER BY 1"#, 12),        (EXEC_NET_POS_SALES_MONTH, r#"WITH sales AS (
        SELECT s.id,s.id sale_id,s.company_id,s.branch_id,s.business_date event_date,s.total_minor amount_minor
        FROM pos_sales s WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.currency=?
          AND s.business_date BETWEEN ? AND ? AND s.state='completed'
      ), refunds AS (
        SELECT r.id,s.id sale_id,s.company_id,s.branch_id,r.accounting_date event_date,-r.amount_minor amount_minor
        FROM pos_refunds r JOIN pos_sales s ON s.id=r.sale_id AND s.company_id=r.company_id
        WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND s.currency=?
          AND r.accounting_date BETWEEN ? AND ? AND r.kind='sale' AND r.state='completed'
      ), net_events AS (SELECT * FROM sales UNION ALL SELECT * FROM refunds)
      SELECT substring(x.event_date,1,7) label,COALESCE(sum(x.amount_minor),0)::text value FROM net_events x GROUP BY 1 ORDER BY 1"#, 12),        (EXEC_POS_PAYMENT_MIX_BRANCH, r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=s.branch_id AND n.company_id=s.company_id),'Company-wide') label,COALESCE(sum(p.amount_minor-COALESCE((SELECT sum(rp.amount_minor) FROM pos_refund_payments rp
        JOIN pos_refunds r ON r.id=rp.refund_id AND r.company_id=p.company_id
        WHERE rp.payment_id=p.id AND rp.state='succeeded' AND r.kind='sale'),0)),0)::text value
      FROM pos_payments p JOIN pos_sales s ON s.id=p.sale_id AND s.company_id=p.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.currency=? AND s.business_date BETWEEN ? AND ?
        AND s.state='completed' AND p.state='succeeded' GROUP BY 1 ORDER BY 1"#, 6),        (EXEC_POS_PAYMENT_MIX_MONTH, r#"SELECT substring(s.business_date,1,7) label,COALESCE(sum(p.amount_minor-COALESCE((SELECT sum(rp.amount_minor) FROM pos_refund_payments rp
        JOIN pos_refunds r ON r.id=rp.refund_id AND r.company_id=p.company_id
        WHERE rp.payment_id=p.id AND rp.state='succeeded' AND r.kind='sale'),0)),0)::text value
      FROM pos_payments p JOIN pos_sales s ON s.id=p.sale_id AND s.company_id=p.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.currency=? AND s.business_date BETWEEN ? AND ?
        AND s.state='completed' AND p.state='succeeded' GROUP BY 1 ORDER BY 1"#, 6),        (EXEC_POS_PAYMENT_MIX_DEFAULT, r#"SELECT p.method label,COALESCE(sum(p.amount_minor-COALESCE((SELECT sum(rp.amount_minor) FROM pos_refund_payments rp
        JOIN pos_refunds r ON r.id=rp.refund_id AND r.company_id=p.company_id
        WHERE rp.payment_id=p.id AND rp.state='succeeded' AND r.kind='sale'),0)),0)::text value
      FROM pos_payments p JOIN pos_sales s ON s.id=p.sale_id AND s.company_id=p.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.currency=? AND s.business_date BETWEEN ? AND ?
        AND s.state='completed' AND p.state='succeeded' GROUP BY 1 ORDER BY 1"#, 6),
        (ATTACHMENT_POLICY_PRODUCT, r#"SELECT product.company_id,product.version FROM (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) product
    JOIN pos_catalog catalog ON catalog.product_id=product.id AND catalog.company_id=product.company_id
    WHERE product.id=? AND product.company_id=? AND ?::text IS NULL
      AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) grant_row WHERE grant_row.id=? AND grant_row.user_id=?
        AND grant_row.role=? AND grant_row.company_id=product.company_id
        AND iam_assignment_active(grant_row.id,?) AND iam_principal_active(grant_row.user_id,grant_row.company_id,?)
        AND iam_role_allows(grant_row.role,grant_row.company_id,?)
        AND (grant_row.scope_kind='holding' OR grant_row.scope_kind='branch' AND grant_row.scope_node_id=?))
      AND (?::text IS NULL OR EXISTS(SELECT 1 FROM pos_register_catalog selected
        JOIN pos_registers register_row ON register_row.id=selected.register_id
        WHERE selected.product_id=product.id AND register_row.company_id=product.company_id
          AND register_row.branch_id=? AND selected.enabled=true))"#, 12),
        (ATTACHMENT_BACKFILL_IMAGES, r#"SELECT image.*,product.version product_version FROM pos_product_images image
    JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) product ON product.id=image.product_id AND product.company_id=image.company_id
    WHERE image.attachment_source_id IS NULL ORDER BY image.created_at,image.id"#, 0),
        (STARTUP_ENTRY_PROD_UNBUILT_BRANCH, r#"WITH pos_startup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT a.id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,?::text branch_id,NULL::text department_id) pos_startup_scope CROSS JOIN pos_startup_clock
  WHERE a.id=? AND a.user_id=? AND a.company_id=pos_startup_scope.company_id AND a.role=? AND a.version=? AND a.scope_kind IN ('holding','branch')
  AND (FALSE OR (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id))))
  AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=pos_startup_scope.company_id AND f.module_id='pos' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=pos_startup_scope.company_id AND f.module_id='inventory' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=pos_startup_scope.company_id AND f.module_id='finance' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))
  AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)))"#, 12),
        (STARTUP_ENTRY_PROD_UNBUILT_NONBRANCH, r#"WITH pos_startup_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT a.id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,?::text branch_id,NULL::text department_id) pos_startup_scope CROSS JOIN pos_startup_clock
  WHERE a.id=? AND a.user_id=? AND a.company_id=pos_startup_scope.company_id AND a.role=? AND a.version=? AND a.scope_kind IN ('holding','branch')
  AND ((EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)) AND (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.approve')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)))) OR (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=pos_startup_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'inventory.prepare')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=pos_startup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=pos_startup_scope.department_id))))
  AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=pos_startup_scope.company_id AND f.module_id='pos' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=pos_startup_scope.company_id AND f.module_id='inventory' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=pos_startup_scope.company_id AND f.module_id='finance' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))
  AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pos_startup_scope.company_id AND starts_at<=pos_startup_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pos_startup_scope.company_id AND retained_at<=pos_startup_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)))"#, 21),
        (RECORD_SOURCE_IDS, r#"SELECT s.id FROM pos_sales s WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR NULL::text=?) AND TRUE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=s.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'pos.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=NULL::text))"#, 8),
        (RECORD_SOURCE_IDS_ENFORCED, r#"WITH purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint observed_at) SELECT s.id FROM pos_sales s CROSS JOIN purchase_clock WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR NULL::text=?) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=s.company_id AND starts_at<=purchase_clock.observed_at AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=s.company_id AND retained_at<=purchase_clock.observed_at
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1))) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=s.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'pos.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=NULL::text))"#, 8),
    ];

    #[test]
    fn r34_sql_is_byte_identical_with_expected_binds() {
        assert_eq!(KINDS.len(), 41);
        assert_eq!(EXPECTED.len(), 35);
        for (kind, expected, binds) in EXPECTED {
            assert!(supported(kind), "r34 kind must be allow listed: {kind}");
            let stmt = sql(kind).unwrap_or_else(|| panic!("missing SQL for {kind}"));
            assert_eq!(stmt, *expected, "r34 SQL drifted for {kind}");
            assert_eq!(
                stmt.matches('?').count(),
                *binds,
                "bind count drifted for {kind}"
            );
        }
    }

    #[test]
    fn r34_read_kinds_are_select_only_and_lock_free() {
        for kind in [
            ATTACH_OWNER_SALE,
            ATTACH_OWNER_REFUND,
            ATTACH_OWNER_SHIFT,
            PRODUCT_IMAGE_READ,
            STARTUP_SOURCE_STATE,
            RECORD_SOURCE_SALE_READ,
            METRIC_HISTORY_SCOPE,
            PMS_ROLLOUT_FACTS,
            EXEC_POS_SALES_STATUS,
            EXEC_POS_SALES_BRANCH,
            EXEC_POS_SALES_MONTH,
            EXEC_POS_PAYMENT_MIX_BRANCH,
            EXEC_POS_PAYMENT_MIX_MONTH,
            EXEC_POS_PAYMENT_MIX_DEFAULT,
            ATTACHMENT_POLICY_PRODUCT,
            ATTACHMENT_BACKFILL_IMAGES,
            RECORD_SOURCE_IDS,
            RECORD_SOURCE_IDS_ENFORCED,
        ] {
            let stmt = sql(kind).expect("read kind");
            assert!(
                stmt.starts_with("SELECT") || stmt.starts_with("WITH "),
                "read kind must be SELECT-only: {kind}"
            );
            for forbidden in [
                "INSERT",
                "UPDATE ",
                "DELETE",
                "RETURNING",
                "FOR UPDATE",
                "FOR SHARE",
                "LOCK TABLE",
                "pg_advisory",
            ] {
                assert!(
                    !stmt.contains(forbidden),
                    "read kind must be lock-free: {kind} contains {forbidden}"
                );
            }
        }
    }

    #[test]
    fn r34_lock_kinds_keep_the_original_transaction_lease() {
        assert!(sql(PACKAGE_OBLIGATION_LOCK)
            .unwrap()
            .starts_with("LOCK TABLE "));
        assert!(sql(PRODUCT_IMAGE_LOCK).unwrap().starts_with("LOCK TABLE "));
        assert!(sql(RECORD_SOURCE_SALE_LOCK)
            .unwrap()
            .ends_with(" FOR SHARE"));
        assert_eq!(
            sql(RECORD_SOURCE_SALE_LOCK)
                .unwrap()
                .matches(" FOR SHARE")
                .count(),
            1
        );
        assert!(sql(PRODUCT_IMAGE_SOURCE_LOCK)
            .unwrap()
            .ends_with(" FOR SHARE OF image,source,link,set_row"));
    }

    #[test]
    fn r34_guard_and_step_kinds_keep_their_original_shape() {
        for kind in [ATTACH_GUARD_SALE, ATTACH_GUARD_REFUND, ATTACH_GUARD_SHIFT, RECORD_SOURCE_SALE_GUARD] {
            assert!(
                sql(kind).unwrap().starts_with("EXISTS(SELECT 1 FROM "),
                "guard must stay an EXISTS: {kind}"
            );
        }
        for kind in [ATTACH_STEP_SALE, ATTACH_STEP_REFUND, ATTACH_STEP_SHIFT] {
            assert!(
                sql(kind).unwrap().starts_with("UPDATE "),
                "step must stay an UPDATE: {kind}"
            );
        }
    }

    #[test]
    fn unknown_r34_kind_fails_closed() {
        assert!(!supported("pos_r34_unlisted"));
        assert!(sql("pos_r34_unlisted").is_none());
    }

    fn eng_fragment(identity: &str, run: &str, fp: &str, version: &str, manifest: &str) -> String {
        format!("({identity} AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='{run}' AND engineering.source_fingerprint='{fp}' AND engineering.software_version='{version}' AND engineering.release_manifest_sha256='{manifest}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))")
    }

    fn roster_identity() -> String {
        let allowed = [
            ("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", 16384u64),
            ("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", 16385u64),
            ("cccccccccccccccccccccccccccccccc", 16386u64),
        ]
        .iter()
        .map(|(token, oid)| {
            format!("(d.datname='erpx_dev_rust_{token}' AND d.oid={oid}::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:{token}')")
        })
        .collect::<Vec<_>>()
        .join(" OR ");
        format!("/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=1700000000000 AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND ({allowed})))")
    }

    #[test]
    fn startup_eng_fragments_validate_identity_exact() {
        let run = "0123456789ab";
        let fp = "f".repeat(64);
        let manifest = "e".repeat(64);
        let artifact = format!("release-{fp}");
        let noroster = format!(
            "current_database() IN ('erpx_browser_{run}_h001_db','erpx_browser_{run}_h002_db','erpx_browser_{run}_h003_db')"
        );
        assert!(validate_eng_predicate(
            &eng_fragment(&noroster, run, &fp, &artifact, &manifest),
            &artifact
        ));
        assert!(validate_eng_predicate(
            &eng_fragment(&roster_identity(), run, &fp, &artifact, &manifest),
            &artifact
        ));
        assert!(!validate_eng_predicate(
            &eng_fragment(&noroster, run, &fp, &artifact, &manifest),
            "unbuilt"
        ));
        assert!(!validate_eng_predicate(
            &eng_fragment(&noroster, "0123456789", &fp, &artifact, &manifest),
            &artifact
        ));
        let wrong_db = format!(
            "current_database() IN ('erpx_browser_{run}_h001_db','erpx_browser_{run}_h002_db','erpx_browser_{run}_h004_db')"
        );
        assert!(!validate_eng_predicate(
            &eng_fragment(&wrong_db, run, &fp, &artifact, &manifest),
            &artifact
        ));
        assert!(!validate_eng_predicate(
            &format!("{}; DROP TABLE x", eng_fragment(&noroster, run, &fp, &artifact, &manifest)),
            &artifact
        ));
        // The PMS `?` company-expression form must not validate here: this
        // planner only accepts the engineering_subject form it stamps.
        let wrong_expr = eng_fragment(&noroster, run, &fp, &artifact, &manifest)
            .replace("engineering_subject.company_id", "?");
        assert!(!validate_eng_predicate(&wrong_expr, &artifact));
    }

    #[test]
    fn startup_dynamic_kinds_fail_closed_while_unbuilt() {
        for kind in [
            STARTUP_ENTRY_PROD_BUILT_BRANCH,
            STARTUP_ENTRY_PROD_BUILT_NONBRANCH,
            STARTUP_ENTRY_PROD_ENG_BRANCH,
            STARTUP_ENTRY_PROD_ENG_NONBRANCH,
        ] {
            assert!(supported(kind), "{kind}");
            assert!(sql(kind).is_none(), "{kind} must plan dynamically, not statically");
        }
        assert_eq!(release_version(), "unbuilt");
        let binds12: Vec<Value> = (0..12).map(|_| Value::String("value".to_string())).collect();
        let binds21: Vec<Value> = (0..21).map(|_| Value::String("value".to_string())).collect();
        assert!(dynamic_statement(STARTUP_ENTRY_PROD_BUILT_BRANCH, &binds12).is_none());
        assert!(dynamic_statement(STARTUP_ENTRY_PROD_BUILT_NONBRANCH, &binds21).is_none());
        let fp = "f".repeat(64);
        let fragment = eng_fragment(
            "current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db')",
            "0123456789ab",
            &fp,
            &format!("release-{fp}"),
            &"e".repeat(64),
        );
        let mut eng12 = binds12.clone();
        eng12.push(Value::String(fragment.clone()));
        let mut eng21 = binds21.clone();
        eng21.push(Value::String(fragment));
        assert!(dynamic_statement(STARTUP_ENTRY_PROD_ENG_BRANCH, &eng12).is_none());
        assert!(dynamic_statement(STARTUP_ENTRY_PROD_ENG_NONBRANCH, &eng21).is_none());
        // Templates carry exactly one scheduled slot and no static release stamp.
        for template in [
            SQL_STARTUP_ENTRY_PROD_BRANCH_TEMPLATE,
            SQL_STARTUP_ENTRY_PROD_NONBRANCH_TEMPLATE,
        ] {
            assert_eq!(template.matches("__POS_SCHEDULED__").count(), 1);
            assert_eq!(template.matches("__POS_RELEASE__").count(), 0);
            assert!(template.starts_with("WITH pos_startup_clock AS MATERIALIZED"));
        }
        assert_eq!(SQL_ROLLOUT_ACTIVE_BUILT.matches("__POS_RELEASE__").count(), 2);
    }

    fn eng_facts(
        run: &str,
        fp: &str,
        version: &str,
        manifest: &str,
        roster: Option<Value>,
    ) -> Value {
        serde_json::json!({
            "run": run,
            "sourceFingerprint": fp,
            "softwareVersion": version,
            "fileManifestSha256": manifest,
            "nativeRoster": roster,
        })
    }

    fn roster_fact(run: &str, fp: &str, manifest: &str) -> Value {
        let entry = |binding: &str, token: String, oid: u64| {
            serde_json::json!({ "binding": binding, "token": token, "oid": oid })
        };
        serde_json::json!({
            "version": 1,
            "run": run,
            "sourceFingerprint": fp,
            "fileManifestSha256": manifest,
            "postmasterStartedMs": 1700000000000u64,
            "entries": [
                entry("CONTROL_DB", "1".repeat(32), 16380),
                entry("CONTROL_READ_DB", "2".repeat(32), 16381),
                entry("H001_DB", "a".repeat(32), 16384),
                entry("H001_READ_DB", "3".repeat(32), 16382),
                entry("H002_DB", "b".repeat(32), 16385),
                entry("H002_READ_DB", "4".repeat(32), 16383),
                entry("H003_DB", "c".repeat(32), 16386),
                entry("H003_READ_DB", "5".repeat(32), 16387),
            ],
        })
    }

    #[test]
    fn eng_facts_reconstruct_every_predicate_form() {
        let run = "0123456789ab";
        let fp = "f".repeat(64);
        let manifest = "e".repeat(64);
        let artifact = format!("release-{fp}");
        let noroster_id = format!(
            "current_database() IN ('erpx_browser_{run}_h001_db','erpx_browser_{run}_h002_db','erpx_browser_{run}_h003_db')"
        );
        assert_eq!(
            eng_fragment_from_facts(
                &eng_facts(run, &fp, &artifact, &manifest, None),
                &artifact
            ),
            Some(eng_fragment(&noroster_id, run, &fp, &artifact, &manifest))
        );
        assert_eq!(
            eng_fragment_from_facts(
                &eng_facts(run, &fp, &artifact, &manifest, Some(roster_fact(run, &fp, &manifest))),
                &artifact
            ),
            Some(eng_fragment(&roster_identity(), run, &fp, &artifact, &manifest))
        );
        // Artifact mismatch, malformed run and roster identity drift fail closed.
        assert_eq!(
            eng_fragment_from_facts(&eng_facts(run, &fp, &artifact, &manifest, None), "unbuilt"),
            None
        );
        assert_eq!(
            eng_fragment_from_facts(&eng_facts("0123456789", &fp, &artifact, &manifest, None), &artifact),
            None
        );
        assert_eq!(
            eng_fragment_from_facts(
                &eng_facts(run, &fp, &artifact, &manifest, Some(roster_fact("0123456789ac", &fp, &manifest))),
                &artifact
            ),
            None
        );
        let mut dup = roster_fact(run, &fp, &manifest);
        dup["entries"][4]["token"] = Value::String("a".repeat(32));
        assert_eq!(
            eng_fragment_from_facts(&eng_facts(run, &fp, &artifact, &manifest, Some(dup)), &artifact),
            None
        );
        let mut short = roster_fact(run, &fp, &manifest);
        short["entries"].as_array_mut().unwrap().pop();
        assert_eq!(
            eng_fragment_from_facts(&eng_facts(run, &fp, &artifact, &manifest, Some(short)), &artifact),
            None
        );
        let mut zero_ms = roster_fact(run, &fp, &manifest);
        zero_ms["postmasterStartedMs"] = serde_json::json!(0);
        assert_eq!(
            eng_fragment_from_facts(&eng_facts(run, &fp, &artifact, &manifest, Some(zero_ms)), &artifact),
            None
        );
    }

    #[test]
    fn startup_auto_kinds_select_shape_from_typed_deployment_facts() {
        for kind in [STARTUP_ENTRY_AUTO_BRANCH, STARTUP_ENTRY_AUTO_NONBRANCH] {
            assert!(supported(kind), "{kind}");
            assert!(sql(kind).is_none(), "{kind} must plan dynamically, not statically");
        }
        assert_eq!(auto_arity(STARTUP_ENTRY_AUTO_BRANCH), Some(14));
        assert_eq!(auto_arity(STARTUP_ENTRY_AUTO_NONBRANCH), Some(23));
        let binds12: Vec<Value> = (0..12).map(|_| Value::String("value".to_string())).collect();
        let binds21: Vec<Value> = (0..21).map(|_| Value::String("value".to_string())).collect();
        let with_facts = |binds: &[Value], production: Value, facts: Value| {
            let mut values = binds.to_vec();
            values.push(production);
            values.push(facts);
            values
        };
        // Non-production admits the dev segment first, whatever facts ride along.
        let (planned, used) = dynamic_statement(
            STARTUP_ENTRY_AUTO_BRANCH,
            &with_facts(&binds12, Value::Bool(false), Value::Null),
        )
        .unwrap();
        assert_eq!(planned, sql(STARTUP_ENTRY_BRANCH).unwrap());
        assert_eq!(used, binds12);
        let (planned, used) = dynamic_statement(
            STARTUP_ENTRY_AUTO_NONBRANCH,
            &with_facts(&binds21, Value::Bool(false), serde_json::json!({ "run": "junk" })),
        )
        .unwrap();
        assert_eq!(planned, sql(STARTUP_ENTRY_NONBRANCH).unwrap());
        assert_eq!(used, binds21);
        // Production while unbuilt admits the fixed prod-unbuilt segment only
        // with no engineering facts; present facts fail closed.
        let (planned, used) = dynamic_statement(
            STARTUP_ENTRY_AUTO_BRANCH,
            &with_facts(&binds12, Value::Bool(true), Value::Null),
        )
        .unwrap();
        assert_eq!(planned, sql(STARTUP_ENTRY_PROD_UNBUILT_BRANCH).unwrap());
        assert_eq!(used, binds12);
        let fp = "f".repeat(64);
        let facts = eng_facts("0123456789ab", &fp, &format!("release-{fp}"), &"e".repeat(64), None);
        assert!(dynamic_statement(
            STARTUP_ENTRY_AUTO_BRANCH,
            &with_facts(&binds12, Value::Bool(true), facts)
        )
        .is_none());
        // Arity and the production fact's type are exact.
        assert!(dynamic_statement(STARTUP_ENTRY_AUTO_BRANCH, &binds12).is_none());
        assert!(dynamic_statement(
            STARTUP_ENTRY_AUTO_BRANCH,
            &with_facts(&binds12, Value::String("true".to_string()), Value::Null)
        )
        .is_none());
    }
}
