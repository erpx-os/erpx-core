//! Records-surface enforced count-source read scope.
//!
//! Rust port of the records branch of the retained TypeScript
//! `countSourceReadScope` (`adapters/count-record-purchases.ts:43-68`)
//! at enforced commerce mode, including the per-kind alternatives
//! (`:64-66`): a records row passes when it is not a relevant native
//! inventory count, or when the authority-scoped count source exists
//! under the `count_source` clock with branch and current-assignment
//! (`inventory.read`) scope and the history purchase predicate for
//! its branch. A department actor, or an actor without
//! `inventory.read`, only ever passes the `NOT (relevant)` term.
//!
//! The commerce mode gate stays the caller's: this port assumes
//! enforced mode exactly like the retained `mode === 'enforced'`
//! shapes. Relevant means `module_id='inventory'` with a backing
//! `inventory_counts` row for `workspace_records.id`. Purchase
//! predicates render in-crate over the Commercial catalogue (the
//! same `packages.v1.json` the Commerce port loads): this crate
//! does not depend on the Commercial server crate, so the history
//! renderer is ported here byte-exact with the retained builder;
//! the source-row bodies below are the rendered
//! retained rows (byte-identical to the inner bodies of the
//! registered `RD_*_COUNT_SOURCE_PROOF` /
//! `INVENTORY_RD_QUALITY_COUNT_SOURCE` plans). The scheduled-feature
//! tail mirrors `scheduledFeaturePredicate` as the inventory
//! production guards already render it: `TRUE` outside production;
//! in production `FALSE` for non-release modules and the pilot
//! rollout EXISTS for release modules, assuming the compiled
//! unbuilt artifact with no engineering-verification context (a
//! deviation that only ever denies narrower, never admits wider).
use crate::adapters::marked_count_authority::MarkedCountKind;

/// Actor facts the records scope reads. `permissions` is the resolved
/// permission list (`iam.permissions ?? actor.permissions` in the
/// retained context); the retained role fallback applies only when
/// that list is absent, which composition resolves before binding.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CountRecordActor {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub assignment_id: String,
    pub user_id: String,
    pub role: String,
    pub permissions: Vec<String>,
}

impl CountRecordActor {
    /// Retained `hasPermission(actor, permission)` over the resolved
    /// list: `inventory.read` is live with holding/branch scopes, and
    /// the department case is already refused by the caller shape
    /// below, so membership is the whole test here.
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

/// The enforced records scope: the joined `where` fragment, its binds
/// in hole order, and the disjoint per-kind alternatives whose union
/// is exactly the `where` (retained `alternatives`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CountRecordReadScope {
    pub where_sql: String,
    pub args: Vec<Option<String>>,
    pub alternatives: Vec<(String, Vec<Option<String>>)>,
}

const RECORD_ID: &str = "workspace_records.id";
const RECORD_COMPANY: &str = "workspace_records.company_id";
const COUNT_SOURCE_ID: &str = "count_source.id";
const COUNT_SOURCE_COMPANY: &str = "count_source.company_id";
const CLOCK: &str = "count_source_clock.now_ms";
const PERMISSION: &str = "inventory.read";

/// Records-surface relevance, retained verbatim.
const RELEVANT: &str = "(module_id='inventory' AND EXISTS(SELECT 1 FROM inventory_counts native_count WHERE native_count.id=workspace_records.id))";

/// `clockCteSql('count_source_clock')` over the package clock.
const CLOCK_CTE: &str = "count_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)";

/// `countAuthorityScopeSql('count_source')`.
const AUTHORITY_SCOPE: &str =
    "(SELECT id,company_id,branch_id,NULL::text department_id FROM inventory_counts) count_source";

/// `assignmentReadSql("count_source", "inventory.read")` from the
/// identity record-source-authority owner, byte-exact.
const ASSIGNMENT_READ_SQL: &str = concat!(
    "EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=count_source.company_id\n",
    "    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n",
    "    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n",
    "    AND iam_role_allows(g.role,g.company_id,'inventory.read')\n",
    "    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=count_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=count_source.department_id))"
);

/// Retained `initialPhysicalStockCountSourceRows` body.
const INITIAL_SOURCE_ROWS: &str = r#"SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_initialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN command_receipts goods ON goods.command_id=receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'goodsSetupCommandId' AND goods.operation='commerce.sales-goods-posting-setup.initialize' AND goods.record_id=c.company_id AND goods.authority_json::jsonb->>'companyId'=c.company_id AND goods.result_json::jsonb->>'id'=c.company_id AND goods.result_json::jsonb->>'status'='configured' AND goods.result_json::jsonb->>'version'='1' AND goods.request_hash=receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'goodsSetupRequestHash'
 WHERE jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'kind'='initial-physical-stock-count'
 AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'companyId'=c.company_id
 AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_initialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1'
 AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL
 AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1"#;

/// Retained `serviceInitialPhysicalStockCountSourceRows` body.
const SERVICE_SOURCE_ROWS: &str = r#"SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN (SELECT receipt.command_id,receipt.record_id company_id,receipt.request_hash,receipt.result_json::jsonb->'_servicePartsPostingSetup' source_proof,receipt.result_json::jsonb->'_servicePartsPostingSetup'->'mapping' mapping
 FROM command_receipts receipt WHERE to_regclass('commerce_service_parts_posting_sources') IS NOT NULL
 AND receipt.operation IN ('commerce.service-parts-posting-setup.initialize','commerce.service-parts-posting-setup.confirm-existing')
 AND receipt.authority_json::jsonb->>'companyId'=receipt.record_id AND receipt.result_json::jsonb->>'id'=receipt.record_id AND receipt.result_json::jsonb->>'version'='1'
 AND receipt.result_json::jsonb->>'status'=CASE receipt.operation WHEN 'commerce.service-parts-posting-setup.initialize' THEN 'configured' ELSE 'confirmed-existing' END
 AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->>'kind'='service-parts-posting-setup' AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->>'companyId'=receipt.record_id AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->>'commandId'=receipt.command_id AND receipt.result_json::jsonb->'_servicePartsPostingSetup'->'mapping'->>'company_id'=receipt.record_id) goods ON goods.command_id=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'serviceSetupCommandId' AND goods.company_id=c.company_id AND goods.request_hash=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'serviceSetupRequestHash'
 AND goods.mapping->>'chart_id'=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'chartId' AND goods.mapping->>'inventory_account_id'=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'inventoryAccountId' AND goods.mapping->>'currency'=receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'currency' 
 WHERE to_regclass('inventory_service_initial_physical_sources') IS NOT NULL AND NOT jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_manufacturingInitialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_posInitialPhysicalStockCount') AND jsonb_exists(receipt.result_json::jsonb,'_serviceInitialPhysicalStockCount') AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'kind'='service-initial-physical-stock-count'
 AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'companyId'=c.company_id
 AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_serviceInitialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1'
 AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL
 AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1"#;

/// Retained `posInitialPhysicalStockCountSourceRows` body.
const POS_SOURCE_ROWS: &str = r#"SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_posInitialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN command_receipts goods ON goods.command_id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posSetupCommandId' AND goods.record_id=c.company_id AND goods.operation='commerce.pos-posting-setup.initialize' AND goods.authority_json::jsonb->>'companyId'=c.company_id AND goods.result_json::jsonb->>'id'=c.company_id AND goods.result_json::jsonb->>'status'='configured' AND goods.result_json::jsonb->>'version'='1' AND goods.request_hash=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posSetupRequestHash'
 JOIN pos_receipts bootstrap ON bootstrap.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posBootstrapReceiptId' AND bootstrap.company_id=c.company_id AND bootstrap.request_hash=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posBootstrapRequestHash'
 JOIN pos_audit bootstrap_audit ON bootstrap_audit.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posBootstrapAuditId' AND bootstrap_audit.company_id=c.company_id AND bootstrap_audit.record_id=c.company_id AND bootstrap_audit.operation='settings.bootstrap' AND bootstrap_audit.branch_id IS NULL AND bootstrap_audit.details_json::jsonb->'result'=bootstrap.result_json::jsonb AND bootstrap.result_json::jsonb->>'id'=c.company_id AND bootstrap.result_json::jsonb->>'warehouseId'=c.warehouse_id
 JOIN pos_receipts approval ON approval.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posApprovalReceiptId' AND approval.company_id=c.company_id AND approval.request_hash=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posApprovalRequestHash'
 JOIN pos_audit approval_audit ON approval_audit.id=receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'posApprovalAuditId' AND approval_audit.company_id=c.company_id AND approval_audit.record_id=c.company_id AND approval_audit.operation='accounting.approve' AND approval_audit.branch_id IS NULL AND approval_audit.actor_id<>bootstrap_audit.actor_id AND approval_audit.details_json::jsonb->'result'=approval.result_json::jsonb AND approval.result_json::jsonb->>'id'=c.company_id AND approval.result_json::jsonb->>'state'='approved'
 WHERE to_regclass('inventory_pos_initial_physical_sources') IS NOT NULL AND jsonb_exists(receipt.result_json::jsonb,'_posInitialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_manufacturingInitialPhysicalStockCount')
 AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'kind'='pos-initial-physical-stock-count' AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'companyId'=c.company_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_posInitialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1' AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1"#;

/// Retained `manufacturingInitialPhysicalStockCountSourceRows` body.
const MANUFACTURING_SOURCE_ROWS: &str = r#"SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount' source_proof
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN (SELECT r.* FROM command_receipts r WHERE
 (r.operation='commerce.manufacturing-posting-setup.initialize' AND r.result_json::jsonb->>'id'=r.record_id AND r.result_json::jsonb->>'status'='configured' AND r.result_json::jsonb->>'version'='1' AND r.authority_json::jsonb->>'companyId'=r.record_id)
 OR (r.operation='commerce.manufacturing-posting-setup.confirm-existing' AND jsonb_exists(r.result_json::jsonb,'_manufacturingExistingPostingSetup')
 AND r.authority_json::jsonb->>'companyId'=r.record_id AND r.result_json::jsonb->>'id'=r.record_id AND r.result_json::jsonb->>'status'='confirmed-existing' AND r.result_json::jsonb->>'version'='1'
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'kind'='manufacturing-existing-posting-setup'
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'companyId'=r.record_id
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->>'confirmationCommandId'=r.command_id
 AND r.result_json::jsonb->'_manufacturingExistingPostingSetup'->'mapping'->>'company_id'=r.record_id)) goods ON goods.command_id=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'manufacturingSetupCommandId' AND goods.record_id=c.company_id AND goods.authority_json::jsonb->>'companyId'=c.company_id AND goods.result_json::jsonb->>'id'=c.company_id AND goods.result_json::jsonb->>'version'='1' AND goods.request_hash=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'manufacturingSetupRequestHash'
 AND (goods.operation='commerce.manufacturing-posting-setup.initialize' OR goods.result_json::jsonb->'_manufacturingExistingPostingSetup'->'mapping'->>'chart_id'=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'chartId' AND goods.result_json::jsonb->'_manufacturingExistingPostingSetup'->'mapping'->>'inventory_account_id'=receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'inventoryAccountId')
 WHERE NOT jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND jsonb_exists(receipt.result_json::jsonb,'_manufacturingInitialPhysicalStockCount') AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'kind'='manufacturing-initial-physical-stock-count'
 AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'countId'=c.id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'companyId'=c.company_id
 AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'productId'=line.product_id AND receipt.result_json::jsonb->'_manufacturingInitialPhysicalStockCount'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1'
 AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL
 AND (SELECT count(*) FROM inventory_count_lines actual WHERE actual.count_id=c.id)=1"#;

/// Retained `qualityDisposalCountRows` body.
const QUALITY_DISPOSAL_ROWS: &str = r#"SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,c.quality_hold_id,source.kind,source.stock_capability,source.finance_capability,source.witness source_witness,receipt.command_id source_command_id
 FROM inventory_counts c JOIN inventory_quality_holds h ON h.id=c.quality_hold_id AND h.company_id=c.company_id AND h.branch_id=c.branch_id AND h.warehouse_id=c.warehouse_id
 JOIN inventory_quality_disposition_events e ON e.hold_id=h.id AND e.count_id=c.id AND e.action='request' AND e.actor_id=c.created_by
 JOIN command_receipts receipt ON receipt.operation='quality.hold.disposition.scrap' AND receipt.record_id=h.id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id AND receipt.result_json::jsonb->>'countId'=c.id AND e.id='quality-disposition-'||receipt.command_id AND c.id='quality-scrap-'||receipt.command_id
 JOIN (WITH RECURSIVE lineage AS (
 SELECT id hold_id,id root_id,0 depth FROM inventory_quality_holds
 UNION ALL SELECT walk.hold_id,parent.id,walk.depth+1 FROM lineage walk JOIN inventory_quality_holds child ON child.id=walk.root_id JOIN inventory_quality_holds parent ON parent.company_id=child.company_id AND parent.branch_id=child.branch_id AND parent.warehouse_id=child.warehouse_id AND parent.product_id=child.product_id AND parent.lot_id IS NOT DISTINCT FROM child.lot_id AND parent.created_by=child.created_by AND parent.spec_id IS NOT DISTINCT FROM child.spec_id AND parent.spec_version IS NOT DISTINCT FROM child.spec_version AND parent.source_type IS NOT DISTINCT FROM child.source_type AND parent.status='disposed'
 JOIN inventory_counts c ON c.id=parent.disposition_count_id AND c.quality_hold_id=parent.id AND c.company_id=parent.company_id AND c.branch_id=parent.branch_id AND c.warehouse_id=parent.warehouse_id AND c.status='posted'
 JOIN inventory_quality_disposition_events e ON e.hold_id=parent.id AND e.count_id=c.id AND e.action='post'
 WHERE walk.depth<64 AND child.id=parent.id||'-remaining-'||c.id AND child.source_id=parent.source_id||':remaining:'||c.id AND child.held_quantity_milli=parent.held_quantity_milli-parent.disposition_quantity_milli AND child.held_quantity_milli>0
 ), roots AS (SELECT DISTINCT ON(hold_id) hold_id,root_id FROM lineage ORDER BY hold_id,depth DESC)
 SELECT h.id,h.company_id,h.branch_id,h.warehouse_id,h.product_id,h.lot_id,root.id root_id,
 COALESCE(origin.kind,'advanced') kind,CASE WHEN origin.kind='customer-return' THEN 'inventory.stock-core' ELSE 'supply.stock' END stock_capability,
 CASE WHEN origin.kind='customer-return' THEN 'finance.sales-posting' ELSE 'finance.inventory-valuation' END finance_capability,
 jsonb_build_array(jsonb_build_object('id',h.id,'company',h.company_id,'branch',h.branch_id,'warehouse',h.warehouse_id,'product',h.product_id,'lot',h.lot_id,'sourceType',h.source_type,'sourceId',h.source_id,'spec',h.spec_id,'specVersion',h.spec_version,'creator',h.created_by,'quantity',h.held_quantity_milli),jsonb_build_object('id',root.id,'company',root.company_id,'branch',root.branch_id,'warehouse',root.warehouse_id,'product',root.product_id,'lot',root.lot_id,'sourceType',root.source_type,'sourceId',root.source_id,'spec',root.spec_id,'specVersion',root.spec_version,'creator',root.created_by,'quantity',root.held_quantity_milli),to_jsonb(origin)) witness
 FROM roots JOIN inventory_quality_holds h ON h.id=roots.hold_id JOIN inventory_quality_holds root ON root.id=roots.root_id
 LEFT JOIN (SELECT 'receipt'::text kind,a.quality_hold_id hold_id,o.company_id,o.branch_id,o.warehouse_id,ol.product_id,a.lot_id,a.id source_id,o.id owner_id,a.quantity_milli,a.value_minor,NULL::text created_by
 FROM inventory_fulfillment_lot_allocations a JOIN commerce_fulfillment_lines line ON line.id=a.fulfillment_line_id
 JOIN commerce_order_lines ol ON ol.id=line.order_line_id AND ol.item_type<>'service'
 JOIN commerce_fulfillments f ON f.id=line.fulfillment_id JOIN commerce_orders o ON o.id=f.order_id AND o.id=ol.order_id AND o.kind='purchase'
 WHERE a.quality_hold_id IS NOT NULL AND a.disposition='quarantine' UNION ALL SELECT 'customer-return'::text kind,'quality-return-'||receipt.command_id||'-'||line.ordinal::text hold_id,r.company_id,r.branch_id,o.warehouse_id,line.product_id,NULL::text lot_id,line.id source_id,r.id owner_id,line.quantity_milli,line.value_minor,r.approved_by created_by FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='sales'
 JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id
 JOIN commerce_return_lines line ON line.return_id=r.id JOIN commerce_fulfillment_lines fl ON fl.id=line.fulfillment_line_id AND fl.fulfillment_id=f.id
 JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND ol.product_id=line.product_id AND ol.item_type<>'service'
 JOIN command_receipts receipt ON receipt.record_id=r.id AND receipt.operation='commerce.return.approve' AND receipt.actor_id=r.approved_by AND receipt.authority_json::jsonb->>'companyId'=r.company_id
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted') AND NOT EXISTS(SELECT 1 FROM commerce_return_lot_allocations allocation WHERE allocation.return_line_id=line.id) UNION ALL SELECT 'customer-return'::text kind,'quality-return-'||receipt.command_id||'-'||line.ordinal::text||'-'||allocation.lot_ordinal::text hold_id,r.company_id,r.branch_id,o.warehouse_id,line.product_id,allocation.lot_id,allocation.id source_id,r.id owner_id,allocation.quantity_milli,allocation.value_minor,r.approved_by created_by FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='sales'
 JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id
 JOIN commerce_return_lines line ON line.return_id=r.id JOIN commerce_fulfillment_lines fl ON fl.id=line.fulfillment_line_id AND fl.fulfillment_id=f.id
 JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND ol.product_id=line.product_id AND ol.item_type<>'service'
 JOIN command_receipts receipt ON receipt.record_id=r.id AND receipt.operation='commerce.return.approve' AND receipt.actor_id=r.approved_by AND receipt.authority_json::jsonb->>'companyId'=r.company_id
 JOIN (SELECT *,row_number() OVER (PARTITION BY return_line_id ORDER BY id)-1 lot_ordinal FROM commerce_return_lot_allocations) allocation ON allocation.return_line_id=line.id
 JOIN inventory_fulfillment_lot_allocations original ON original.id=allocation.fulfillment_allocation_id AND original.fulfillment_line_id=fl.id AND original.lot_id=allocation.lot_id
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted')) origin ON root.spec_id IS NULL AND origin.hold_id=root.id AND origin.company_id=root.company_id AND origin.branch_id=root.branch_id AND origin.warehouse_id=root.warehouse_id AND origin.product_id=root.product_id AND origin.lot_id IS NOT DISTINCT FROM root.lot_id AND origin.quantity_milli=root.held_quantity_milli
 AND ((origin.kind='receipt' AND root.source_type='goods_receipt') OR (origin.kind='customer-return' AND root.source_type='customer_return' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))) source ON source.id=h.id AND source.company_id=h.company_id
 WHERE c.created_by=c.prepared_by AND EXISTS(SELECT 1 FROM inventory_count_lines line WHERE line.count_id=c.id AND line.product_id=h.product_id AND line.snapshot_quantity_milli>line.counted_quantity_milli)
 AND NOT EXISTS(SELECT 1 FROM inventory_count_lines line WHERE line.count_id=c.id AND line.product_id<>h.product_id)
 AND (c.status IN ('rejected','cancelled') OR (h.disposition_count_id=c.id AND h.disposition_kind='scrap' AND h.disposition_quantity_milli>0 AND h.last_result='fail' AND h.status IN ('disposition_pending','disposed')))"#;

/// `countCreateMarkedRowsSql(marker)`: raw create-receipt markers.
fn marked_rows(marker: &str) -> String {
    format!(
        "SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE operation='inventory.count.create' AND jsonb_exists(result_json::jsonb,'{marker}')"
    )
}

/// `countInitialMarkedExistsSql(rows, id, alias)`.
fn marked_exists(rows: &str, id: &str, alias: &str) -> String {
    format!("EXISTS(SELECT 1 FROM ({rows}) {alias} WHERE {alias}.id={id})")
}

/// `sourceRowsExistsSql(rows, alias, id, company, predicates)`.
fn source_rows_exists(
    rows: &str,
    alias: &str,
    id: &str,
    company: &str,
    predicates: &str,
) -> String {
    format!(
        "EXISTS(SELECT 1 FROM ({rows}) {alias} WHERE {alias}.id={id} AND {alias}.company_id={company} AND {predicates})"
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
/// uses the `history` purpose. The fragment carries no binds; a
/// capability outside the catalogue renders `FALSE`, as retained.
/// Company/now expressions are fixed code-owned identifiers.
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

/// Production-scope modules (`productionScope.modules` plus `legal`);
/// every other scheduled module renders `FALSE` in production.
const RELEASE_MODULES: [&str; 13] = [
    "organization",
    "identity_access",
    "people_payroll",
    "operations",
    "procurement",
    "inventory",
    "finance",
    "pos",
    "pms",
    "crm",
    "marketing",
    "collaboration",
    "legal",
];

/// Retained `scheduledFeaturePredicate(company, module)` as rendered
/// for the current compiled artifact: `TRUE` outside production; in
/// production, `FALSE` for non-release modules and the pilot-rollout
/// EXISTS (accepted-release `FALSE` while unbuilt) for release
/// modules. No engineering-verification wrap is rendered: when such
/// a context exists the retained predicate would only widen, so
/// this port denies narrower than retained there.
fn scheduled_feature(company: &str, module: &str) -> String {
    if std::env::var("NODE_ENV").ok().as_deref() != Some("production") {
        return "TRUE".to_owned();
    }
    if !RELEASE_MODULES.contains(&module) {
        return "FALSE".to_owned();
    }
    format!(
        "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id={company} AND f.module_id='{module}' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))"
    )
}

fn purchased_all(company: &str, capabilities: &[&str]) -> String {
    capabilities
        .iter()
        .map(|capability| purchased(company, capability))
        .collect::<Vec<_>>()
        .join(" AND ")
}

fn scheduled_all(company: &str, modules: &[&str]) -> String {
    modules
        .iter()
        .map(|module| scheduled_feature(company, module))
        .collect::<Vec<_>>()
        .join(" AND ")
}

/// One retained `countSourcePurchaseBranches` entry, in retained
/// return order: service, POS, manufacturing, initial, ordinary.
struct Branch {
    marked: Option<String>,
    predicate: String,
}

/// Retained `countSourcePurchaseBranches(id, company, 'history',
/// CLOCK)` verbatim, including the service branch's `pos_source`
/// alias (retained `:29`).
fn purchase_branches(id: &str, company: &str) -> [Branch; 5] {
    let initial_marked = marked_exists(
        &marked_rows(MarkedCountKind::Initial.marker()),
        id,
        "initial_marker",
    );
    let manufacturing_marked = marked_exists(
        &marked_rows(MarkedCountKind::Manufacturing.marker()),
        id,
        "marker",
    );
    let service_marked = marked_exists(
        &marked_rows(MarkedCountKind::Service.marker()),
        id,
        "marker",
    );
    let pos_marked = marked_exists(&marked_rows(MarkedCountKind::Pos.marker()), id, "marker");
    let ordinary = format!(
        "({} OR EXISTS(SELECT 1 FROM ({QUALITY_DISPOSAL_ROWS}) actual_disposal WHERE actual_disposal.id={id} AND actual_disposal.company_id={company} AND actual_disposal.kind='customer-return' AND {} AND {}))",
        purchased(company, "supply.counts"),
        purchased("actual_disposal.company_id", "sales.orders"),
        purchased("actual_disposal.company_id", "inventory.stock-core"),
    );
    [
        Branch {
            marked: Some(service_marked),
            predicate: source_rows_exists(
                SERVICE_SOURCE_ROWS,
                "pos_source",
                id,
                company,
                &format!(
                    "{} AND {}",
                    purchased_all(
                        "pos_source.company_id",
                        MarkedCountKind::Service.capabilities()
                    ),
                    scheduled_all(
                        "pos_source.company_id",
                        &["field_service", "inventory", "finance"]
                    )
                ),
            ),
        },
        Branch {
            marked: Some(pos_marked),
            predicate: source_rows_exists(
                POS_SOURCE_ROWS,
                "pos_source",
                id,
                company,
                &format!(
                    "{} AND {}",
                    purchased_all("pos_source.company_id", MarkedCountKind::Pos.capabilities()),
                    scheduled_all("pos_source.company_id", &["pos", "inventory", "finance"])
                ),
            ),
        },
        Branch {
            marked: Some(manufacturing_marked),
            predicate: source_rows_exists(
                MANUFACTURING_SOURCE_ROWS,
                "manufacturing_source",
                id,
                company,
                &format!(
                    "{} AND {}",
                    purchased_all(
                        "manufacturing_source.company_id",
                        MarkedCountKind::Manufacturing.capabilities()
                    ),
                    scheduled_all(
                        "manufacturing_source.company_id",
                        &["manufacturing", "inventory", "finance"]
                    )
                ),
            ),
        },
        Branch {
            marked: Some(initial_marked),
            predicate: source_rows_exists(
                INITIAL_SOURCE_ROWS,
                "initial_source",
                id,
                company,
                &format!(
                    "{} AND {}",
                    purchased_all(
                        "initial_source.company_id",
                        MarkedCountKind::Initial.capabilities()
                    ),
                    scheduled_all(
                        "initial_source.company_id",
                        &["sales", "inventory", "finance"]
                    )
                ),
            ),
        },
        Branch {
            marked: None,
            predicate: ordinary,
        },
    ]
}

/// Retained `countSourcePurchasePredicate(id, company, 'history',
/// CLOCK)`: the marked-branch CASE in retained order.
fn purchase_predicate(id: &str, company: &str) -> String {
    let branches = purchase_branches(id, company);
    format!(
        "(CASE WHEN {} THEN {} WHEN {} THEN {} WHEN {} THEN {} WHEN {} THEN {} ELSE {} END)",
        branches[0].marked.as_deref().expect("service marked"),
        branches[0].predicate,
        branches[1].marked.as_deref().expect("pos marked"),
        branches[1].predicate,
        branches[2].marked.as_deref().expect("manufacturing marked"),
        branches[2].predicate,
        branches[3].marked.as_deref().expect("initial marked"),
        branches[3].predicate,
        branches[4].predicate,
    )
}

/// Retained `visibleWith(branchPredicate)` at the records surface.
fn visible_with(branch_predicate: &str) -> String {
    format!(
        "EXISTS(WITH {CLOCK_CTE} SELECT 1 FROM {AUTHORITY_SCOPE} CROSS JOIN count_source_clock WHERE count_source.id={RECORD_ID} AND count_source.company_id={RECORD_COMPANY} AND (?::text IS NULL OR count_source.branch_id=?) AND {ASSIGNMENT_READ_SQL} AND {branch_predicate})"
    )
}

/// Retained bind order: branch pair, then assignment, user, role.
fn visible_args(actor: &CountRecordActor) -> Vec<Option<String>> {
    vec![
        actor.branch_id.clone(),
        actor.branch_id.clone(),
        Some(actor.assignment_id.clone()),
        Some(actor.user_id.clone()),
        Some(actor.role.clone()),
    ]
}

/// Retained `guardFor(index)` over the records-surface branches:
/// negated higher-priority markers plus this branch's own marker.
fn guard_for(guard_branches: &[Branch], index: usize) -> String {
    let mut parts: Vec<String> = guard_branches[..index]
        .iter()
        .map(|branch| format!("NOT ({})", branch.marked.as_deref().expect("marked guard")))
        .collect();
    if let Some(marked) = &guard_branches[index].marked {
        parts.push(format!("({marked})"));
    }
    parts.join(" AND ")
}

/// Enforced records scope with alternatives (see
/// [`CountRecordReadScope`]). Bind order is
/// `[branch_id, branch_id, assignment_id, user_id, role]` on the
/// permitted branch and empty when denied.
pub fn count_source_read_scope_records_enforced_with_alternatives(
    actor: &CountRecordActor,
) -> CountRecordReadScope {
    if actor.department_present() || !actor.has_permission(PERMISSION) {
        let where_sql = format!("NOT ({RELEVANT})");
        return CountRecordReadScope {
            alternatives: vec![(where_sql.clone(), vec![])],
            where_sql,
            args: vec![],
        };
    }
    let visible = visible_with(&purchase_predicate(COUNT_SOURCE_ID, COUNT_SOURCE_COMPANY));
    let where_sql = format!("(NOT ({RELEVANT}) OR {visible})");
    let args = visible_args(actor);
    let branches = purchase_branches(COUNT_SOURCE_ID, COUNT_SOURCE_COMPANY);
    let guard_branches = purchase_branches(RECORD_ID, RECORD_COMPANY);
    let mut alternatives = vec![(format!("NOT ({RELEVANT})"), vec![])];
    for (index, branch) in branches.iter().enumerate() {
        alternatives.push((
            format!(
                "({RELEVANT} AND {} AND {})",
                guard_for(&guard_branches, index),
                visible_with(&branch.predicate)
            ),
            args.clone(),
        ));
    }
    CountRecordReadScope {
        where_sql,
        args,
        alternatives,
    }
}

/// Enforced records count-source scope as `(where, binds)`; the
/// caller has already resolved enforced commerce mode (the retained
/// mode gate itself stays caller-side).
pub fn count_source_read_scope_records_enforced(
    actor: &CountRecordActor,
) -> (String, Vec<Option<String>>) {
    let scope = count_source_read_scope_records_enforced_with_alternatives(actor);
    (scope.where_sql, scope.args)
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

    fn permitted() -> CountRecordActor {
        CountRecordActor {
            company_id: "company-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: None,
            assignment_id: "assignment-1".to_owned(),
            user_id: "user-1".to_owned(),
            role: "warehouse_manager".to_owned(),
            permissions: vec!["inventory.read".to_owned()],
        }
    }

    #[test]
    fn permitted_scope_binds_match_holes() {
        let actor = permitted();
        let (sql, binds) = count_source_read_scope_records_enforced(&actor);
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
        assert!(sql.starts_with("(NOT ((module_id='inventory' AND EXISTS(SELECT 1 FROM inventory_counts native_count WHERE native_count.id=workspace_records.id))) OR EXISTS(WITH count_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT id,company_id,branch_id,NULL::text department_id FROM inventory_counts) count_source CROSS JOIN count_source_clock WHERE count_source.id=workspace_records.id AND count_source.company_id=workspace_records.company_id AND (?::text IS NULL OR count_source.branch_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=count_source.company_id"));
        assert!(sql.contains("iam_role_allows(g.role,g.company_id,'inventory.read')"));
        assert!(sql.contains("(CASE WHEN EXISTS(SELECT 1 FROM (SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE operation='inventory.count.create' AND jsonb_exists(result_json::jsonb,'_serviceInitialPhysicalStockCount')) marker WHERE marker.id=count_source.id) THEN EXISTS(SELECT 1 FROM ("));
        if !production() {
            assert_eq!(
                hash(&sql),
                "8aaf44d008515c16ffbf4dcd97847e80a2d8095cf564ddb6142673d55f0034f2"
            );
        }
    }

    #[test]
    fn permitted_without_branch_binds_null_pair() {
        let mut actor = permitted();
        actor.branch_id = None;
        let (sql, binds) = count_source_read_scope_records_enforced(&actor);
        assert_eq!(sql.matches('?').count(), binds.len());
        assert_eq!(binds[..2], [None, None]);
    }

    #[test]
    fn denied_without_permission_is_not_relevant() {
        let mut actor = permitted();
        actor.permissions = vec!["inventory.write".to_owned()];
        let (sql, binds) = count_source_read_scope_records_enforced(&actor);
        assert_eq!(
            sql,
            "NOT ((module_id='inventory' AND EXISTS(SELECT 1 FROM inventory_counts native_count WHERE native_count.id=workspace_records.id)))"
        );
        assert_eq!(sql.matches('?').count(), binds.len());
        assert!(binds.is_empty());
        let scope = count_source_read_scope_records_enforced_with_alternatives(&actor);
        assert_eq!(scope.alternatives, vec![(sql.clone(), vec![])]);
        assert_eq!(
            hash(&sql),
            "68d22536a2dba6d73a3c7dea6f6a388d6f4c4ce8f63666d08272f9cb29782170"
        );
    }

    #[test]
    fn department_actor_is_denied_even_with_permission() {
        let mut actor = permitted();
        actor.department_id = Some("department-1".to_owned());
        let (sql, binds) = count_source_read_scope_records_enforced(&actor);
        assert_eq!(
            sql,
            "NOT ((module_id='inventory' AND EXISTS(SELECT 1 FROM inventory_counts native_count WHERE native_count.id=workspace_records.id)))"
        );
        assert_eq!(sql.matches('?').count(), binds.len());
        assert!(binds.is_empty());
    }

    #[test]
    fn enforced_alternatives_mirror_marked_variants() {
        let actor = permitted();
        let scope = count_source_read_scope_records_enforced_with_alternatives(&actor);
        assert_eq!(scope.alternatives.len(), 6);
        assert_eq!(
            scope.alternatives[0].0,
            "NOT ((module_id='inventory' AND EXISTS(SELECT 1 FROM inventory_counts native_count WHERE native_count.id=workspace_records.id)))"
        );
        assert!(scope.alternatives[0].1.is_empty());
        for (sql, binds) in &scope.alternatives[1..] {
            assert_eq!(sql.matches('?').count(), binds.len(), "{sql}");
            assert_eq!(binds, &scope.args);
            assert!(sql.starts_with("((module_id='inventory' AND EXISTS(SELECT 1 FROM inventory_counts native_count WHERE native_count.id=workspace_records.id)) AND "));
        }
        // Guard shapes: service is its own marker; ordinary negates all four.
        assert!(scope.alternatives[1].0.contains("AND (EXISTS(SELECT 1 FROM (SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE operation='inventory.count.create' AND jsonb_exists(result_json::jsonb,'_serviceInitialPhysicalStockCount')) marker WHERE marker.id=workspace_records.id)) AND EXISTS(WITH count_source_clock"));
        assert!(scope.alternatives[5].0.contains("NOT (EXISTS(SELECT 1 FROM (SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE operation='inventory.count.create' AND jsonb_exists(result_json::jsonb,'_initialPhysicalStockCount')) initial_marker WHERE initial_marker.id=workspace_records.id)) AND EXISTS(WITH count_source_clock"));
        if !production() {
            let expected = [
                "badd3c9b5978d7a0b36963ce78dcff0ddfaf64f5c632bf6b397bb4fd9cdb6c57",
                "1ad95161a670ce6db8403571492f40b4f490219cc984b75b9a09d5c468dc9202",
                "42c504833ea342f457476e63e92da395f944284201dac5cdc885c516642021d8",
                "0e80b297ef83a38920640c5f29c0984b1cb90b1ec980299e30af50d6dacd7410",
                "ec9175505f4dd264272697308d61eb3885f0422b31a910983aa6d301a703b32f",
            ];
            for ((sql, _), want) in scope.alternatives[1..].iter().zip(expected) {
                assert_eq!(hash(sql), want);
            }
        }
    }
}
