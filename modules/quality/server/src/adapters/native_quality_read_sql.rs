//! Native Quality read registry for the owner read family.
//!
//! One statement registry serves two execution units:
//!
//! * A **plan** kind is transaction-bound. The caller must execute the
//!   statement on its own already-open unit so the read observes the
//!   caller's uncommitted writes and stays inside the caller's locks. The
//!   mounted `/quality/read-plan` route returns the statement text and the
//!   caller-unit path runs it.
//! * A **data** kind is a committed read. The owner executes the statement on
//!   the registered Holding pool and returns the typed rows through the
//!   mounted `/quality/native-read` route; no SQL crosses back to TypeScript.
//!
//! The registry is an allow-list of fixed statements: no projection, relation
//! or predicate fragment is accepted from a caller, and no TypeScript SQL
//! mirror remains.

/// Allow-listed native Quality read kind: alert id to owning hold id.
pub const RD_ALERT_HOLD_ID: &str = "quality_rd_alert_hold_id";

pub const RD_HOLD_EXISTS: &str = "quality_rd_hold_exists";

pub const RD_SPEC_EXISTS: &str = "quality_rd_spec_exists";

/// Allow-listed native Quality read kind: spec attachment version CAS guard.
pub const RD_ATTACH_SPEC_CAS: &str = "quality_rd_attach_spec_cas";

/// Allow-listed native Quality read kind: Company-scoped hold descriptor.
pub const RD_ATTACHMENT_DESCRIPTOR: &str = "quality_rd_attachment_descriptor";

/// Allow-listed native Quality read kind: legacy unscoped hold owner scope.
pub const RD_LEGACY_ATTACHMENT_SCOPE: &str = "quality_rd_legacy_attachment_scope";

/// Allow-listed native Quality read kind: Company-scoped spec owner scope.
pub const RD_ATTACHMENT_SPEC_SCOPE: &str = "quality_rd_attachment_spec_scope";

/// Committed Quality alert lookup used by record purchase controls.
const SQL_ALERT_HOLD_ID: &str = "SELECT a.hold_id FROM inventory_quality_alerts a JOIN inventory_quality_holds h ON h.id=a.hold_id WHERE a.id=? AND h.company_id=?";

/// Exact unaliased hold probe retired from the shared TypeScript id-exists helper.
const SQL_HOLD_EXISTS: &str = "SELECT 1 FROM inventory_quality_holds WHERE id=? AND company_id=?";

/// Exact unaliased spec probe retired from the shared TypeScript id-exists helper.
const SQL_SPEC_EXISTS: &str = "SELECT 1 FROM inventory_quality_specs WHERE id=? AND company_id=?";

/// Exact three-bind CAS wrapper retired from the operational attachment facts.
const SQL_ATTACH_SPEC_CAS: &str =
    "EXISTS(SELECT 1 FROM inventory_quality_specs WHERE id=? AND company_id=? AND version=?)";

/// Exact two-bind descriptor statement retired from `policyQualityFacts`. It is
/// the fenced owner port's capture statement with `$1/$2` rewritten to `?`;
/// a Rust test pins that byte identity against `DESCRIPTOR_CAPTURE_SQL`.
const SQL_ATTACHMENT_DESCRIPTOR: &str = "SELECT CASE WHEN octet_length(company_id)+coalesce(octet_length(branch_id),0)<=2097152 THEN company_id END company_id,CASE WHEN octet_length(company_id)+coalesce(octet_length(branch_id),0)<=2097152 THEN branch_id END branch_id,NULL::text department_id,version::bigint version FROM inventory_quality_holds WHERE id=? AND company_id=?";

/// Exact one-bind legacy owner scope retired from `attachment-migration-owner`.
const SQL_LEGACY_ATTACHMENT_SCOPE: &str = "SELECT company_id,branch_id branch_id,NULL department_id,version FROM inventory_quality_holds WHERE id=?";

/// Exact two-bind spec owner scope retired from `attachments-operational-facts`.
const SQL_ATTACHMENT_SPEC_SCOPE: &str = "SELECT company_id,NULL::text branch_id,NULL::text department_id,version FROM inventory_quality_specs WHERE id=? AND company_id=?";

/// Customer-return active spec witness retired from the bespoke hold builder.
/// Question form of the builder dollar lookup (`$1`/`$2` rewritten to `?`).
pub const RD_CUSTOMER_RETURN_ACTIVE_SPEC: &str = "quality_rd_customer_return_active_spec";
const SQL_CUSTOMER_RETURN_ACTIVE_SPEC: &str = r#"SELECT id::text,version::bigint FROM inventory_quality_specs WHERE company_id=? AND product_id=? AND status='active' ORDER BY version DESC LIMIT 1"#;

/// Customer-return hold spec guard retired from the bespoke hold builder.
pub const RD_CUSTOMER_RETURN_HOLD_SPEC_GUARD: &str = "quality_rd_customer_return_hold_spec_guard";
const SQL_CUSTOMER_RETURN_HOLD_SPEC_GUARD: &str = r#"INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN EXISTS(SELECT 1 FROM inventory_quality_specs WHERE id=? AND version=? AND status='active') THEN 1 ELSE 0 END)"#;

/// Customer-return Quality hold insert retired from the bespoke hold builder.
pub const RD_CUSTOMER_RETURN_HOLD_INSERT: &str = "quality_rd_customer_return_hold_insert";
const SQL_CUSTOMER_RETURN_HOLD_INSERT: &str = r#"INSERT INTO inventory_quality_holds(id,company_id,branch_id,warehouse_id,product_id,reason,due_date,created_by,created_at,updated_at,lot_id,held_quantity_milli,source_type,source_id,spec_id,spec_version,quantity_scope) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,'partial')"#;

/// Customer-return hold handoff notification retired from the bespoke hold builder.
pub const RD_CUSTOMER_RETURN_HOLD_NOTIFICATION: &str = "quality_rd_customer_return_hold_notification";
const SQL_CUSTOMER_RETURN_HOLD_NOTIFICATION: &str = r#"INSERT INTO staff_notifications(id,company_id,user_id, record_type,record_id,record_version,message,created_at) SELECT DISTINCT ?||'-'||a.user_id, h.company_id,a.user_id,'quality_hold',h.id,h.version,'Quality handoff: review the source record', h.updated_at  FROM (SELECT "id","company_id","branch_id","warehouse_id","product_id","reason", "due_date","status","created_by","last_inspector","last_result","released_by", "release_reason","released_at","version","created_at","updated_at", "cancel_requested_by","cancel_reason","cancelled_by","cancelled_at","lot_id", "held_quantity_milli","source_type","source_id","disposition_kind", "disposition_reason","disposition_requested_by","disposition_count_id","disposed_by", "disposed_at","spec_id","spec_version","quantity_scope","disposition_quantity_milli" FROM inventory_quality_holds) h  JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id", "valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id", "parent_id","source","source_id" FROM assignments) a  ON ((a.company_id=h.company_id AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=h.branch_id))  AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)  AND iam_role_allows(a.role,a.company_id,CASE WHEN h.status IN ('awaiting_release','cancel_pending')  THEN 'quality.release' ELSE 'quality.inspect' END)  AND NOT iam_same_person(a.user_id,h.created_by,h.company_id)  AND (h.status<>'cancel_pending' OR NOT iam_same_person(a.user_id,h.cancel_requested_by,h.company_id))  AND (h.status<>'awaiting_release' OR NOT iam_same_person(a.user_id,h.last_inspector,h.company_id))  AND h.status NOT IN ('released','cancelled','disposed'))  OR (h.status IN ('released','cancelled','disposed') AND a.company_id=h.company_id  AND a.user_id=h.created_by  AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=h.branch_id))  AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)  AND iam_role_allows(a.role,a.company_id,'quality.read')))  WHERE h.id=? ON CONFLICT DO NOTHING"#;


// Owner-planned caller-unit reads retired from the Quality TypeScript tail. Each
// statement is byte-identical to the literal it replaces; projection fragments from
// Commerce, Identity, Inventory, Manufacturing and PMS are inlined at their fixed
// owner text. Bind order and result shape stay unchanged.

/// Hold source row: exact scoped read retired from purchase-sources.
pub const RD_HOLD_SOURCE: &str = "quality_rd_hold_source";
const SQL_HOLD_SOURCE: &str = r#"SELECT * FROM inventory_quality_holds WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?)"#;

/// Remaining-hold lineage root: exact recursive read retired from purchase-sources.
pub const RD_HOLD_SOURCE_ROOT: &str = "quality_rd_hold_source_root";
const SQL_HOLD_SOURCE_ROOT: &str = r#"WITH RECURSIVE lineage AS (
  SELECT h.*,0 depth FROM inventory_quality_holds h WHERE h.id=? AND h.company_id=?
  UNION ALL SELECT parent.*,child.depth+1 FROM lineage child
   JOIN inventory_quality_holds parent ON parent.company_id=child.company_id AND parent.branch_id=child.branch_id AND parent.warehouse_id=child.warehouse_id AND parent.product_id=child.product_id AND parent.lot_id IS NOT DISTINCT FROM child.lot_id AND parent.created_by=child.created_by AND parent.spec_id IS NOT DISTINCT FROM child.spec_id AND parent.spec_version IS NOT DISTINCT FROM child.spec_version AND parent.source_type IS NOT DISTINCT FROM child.source_type AND parent.status='disposed'
   JOIN inventory_counts c ON c.id=parent.disposition_count_id AND c.quality_hold_id=parent.id AND c.company_id=parent.company_id AND c.branch_id=parent.branch_id AND c.warehouse_id=parent.warehouse_id AND c.status='posted'
   JOIN inventory_quality_disposition_events e ON e.hold_id=parent.id AND e.count_id=c.id AND e.action='post'
   WHERE child.depth<64 AND child.id=parent.id||'-remaining-'||c.id AND child.source_id=parent.source_id||':remaining:'||c.id AND child.held_quantity_milli=parent.held_quantity_milli-parent.disposition_quantity_milli AND child.held_quantity_milli>0
 ) SELECT * FROM lineage ORDER BY depth DESC LIMIT 1"#;

/// Current Quality assignment scope probe retired from purchases.
pub const RD_CURRENT_SCOPE: &str = "quality_rd_current_scope";
const SQL_CURRENT_SCOPE: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=quality_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'quality.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=quality_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=quality_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,NULL::text department_id) quality_scope"#;

/// Product source entry read retired from product-entry.
pub const RD_PRODUCT_ENTRY_SOURCE: &str = "quality_rd_product_entry_source";
const SQL_PRODUCT_ENTRY_SOURCE: &str = r#"WITH quality_entry_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
 SELECT quality_entry.kind FROM (SELECT s.*,NULL::text department_id FROM (WITH RECURSIVE lineage AS (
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
 AND ((origin.kind='receipt' AND root.source_type='goods_receipt') OR (origin.kind='customer-return' AND root.source_type='customer_return' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))) s) quality_entry CROSS JOIN quality_entry_clock
 WHERE quality_entry.id=? AND quality_entry.company_id=? AND (?::text IS NULL OR quality_entry.branch_id=?)
 AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=quality_entry.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'quality.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=quality_entry.branch_id OR g.scope_kind='department' AND g.scope_node_id=quality_entry.department_id)) AND EXISTS(SELECT 1 FROM assignments WHERE id=? AND version=?)
 AND TRUE
 AND ((quality_entry.kind='advanced' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_entry.company_id AND starts_at<=quality_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_entry.company_id AND retained_at<=quality_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply-quality' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_entry.company_id AND starts_at<=quality_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_entry.company_id AND retained_at<=quality_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='supply' AND parent.package_version IN (1))))) OR (quality_entry.kind='receipt' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_entry.company_id AND starts_at<=quality_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_entry.company_id AND retained_at<=quality_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_entry.company_id AND starts_at<=quality_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_entry.company_id AND retained_at<=quality_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1)))) OR (quality_entry.kind='customer-return' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_entry.company_id AND starts_at<=quality_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_entry.company_id AND retained_at<=quality_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_entry.company_id AND starts_at<=quality_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_entry.company_id AND retained_at<=quality_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_entry.company_id AND starts_at<=quality_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_entry.company_id AND retained_at<=quality_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_entry.company_id AND starts_at<=quality_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_entry.company_id AND retained_at<=quality_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_entry.company_id AND starts_at<=quality_entry_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_entry.company_id AND retained_at<=quality_entry_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1)))))"#;

/// Quality alert list retired from alerts; recipient projections stay inlined.
pub const RD_ALERTS: &str = "quality_rd_alerts";
const SQL_ALERTS: &str = r#"SELECT a.*,h.company_id,h.branch_id,h.status,h.version hold_version,p.name product_name,w.name warehouse_name,
          CASE WHEN EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) m WHERE m.company_id=h.company_id
 AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
 AND iam_role_allows(m.role,m.company_id,CASE WHEN h.status IN ('awaiting_release','cancel_pending') THEN 'quality.release' ELSE 'quality.inspect' END)
 AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=h.branch_id))
 AND NOT iam_same_person(m.user_id,h.created_by,h.company_id)
 AND (h.status<>'cancel_pending' OR NOT iam_same_person(m.user_id,h.cancel_requested_by,h.company_id))
 AND (h.status<>'awaiting_release' OR NOT iam_same_person(m.user_id,h.last_inspector,h.company_id))
             AND m.user_id=?) THEN 1 ELSE 0 END can_ack,
          (SELECT COUNT(DISTINCT m.user_id) FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) m WHERE m.company_id=h.company_id
 AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
 AND iam_role_allows(m.role,m.company_id,CASE WHEN h.status IN ('awaiting_release','cancel_pending') THEN 'quality.release' ELSE 'quality.inspect' END)
 AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=h.branch_id))
 AND NOT iam_same_person(m.user_id,h.created_by,h.company_id)
 AND (h.status<>'cancel_pending' OR NOT iam_same_person(m.user_id,h.cancel_requested_by,h.company_id))
 AND (h.status<>'awaiting_release' OR NOT iam_same_person(m.user_id,h.last_inspector,h.company_id))) recipients
         FROM inventory_quality_alerts a
         JOIN inventory_quality_holds h ON h.id=a.hold_id
         JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) p ON p.id=h.product_id
         JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=h.warehouse_id
         WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?)
         ORDER BY a.due_date,CASE WHEN a.phase='overdue' THEN 0 ELSE 1 END,a.id"#;

/// Hold attachment purchase source retired from attachment-purchases.
pub const RD_ATTACHMENT_PURCHASE_HOLD_SOURCE: &str = "quality_rd_attachment_purchase_hold_source";
const SQL_ATTACHMENT_PURCHASE_HOLD_SOURCE: &str = r#"SELECT id,company_id,branch_id,NULL::text department_id,kind,witness::text image FROM (WITH RECURSIVE lineage AS (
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
 AND ((origin.kind='receipt' AND root.source_type='goods_receipt') OR (origin.kind='customer-return' AND root.source_type='customer_return' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))) actual_quality_source WHERE id=? AND company_id=?"#;

/// Spec attachment purchase source retired from attachment-purchases.
pub const RD_ATTACHMENT_PURCHASE_SPEC_SOURCE: &str = "quality_rd_attachment_purchase_spec_source";
const SQL_ATTACHMENT_PURCHASE_SPEC_SOURCE: &str = r#"SELECT id,company_id,NULL::text branch_id,NULL::text department_id,'advanced' kind,(to_jsonb(s)-'version'-'updated_at')::text image FROM inventory_quality_specs s WHERE id=? AND company_id=?"#;

/// Purchase-source row relation: fixed plan successor for the former
/// synchronous purchase-source-rows const in purchase-sources.ts. Bind-free.
pub const RD_PURCHASE_SOURCE_ROWS: &str = "quality_rd_purchase_source_rows";
const SQL_PURCHASE_SOURCE_ROWS: &str = r#"WITH RECURSIVE lineage AS (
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
 AND ((origin.kind='receipt' AND root.source_type='goods_receipt') OR (origin.kind='customer-return' AND root.source_type='customer_return' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))"#;

/// Hold attachment read image retired from attachment-read-sources.
pub const RD_ATTACHMENT_IMAGE_HOLD: &str = "quality_rd_attachment_image_hold";
const SQL_ATTACHMENT_IMAGE_HOLD: &str = r#"SELECT jsonb_build_object('hold',to_jsonb(h),'root',to_jsonb(root),'purchase',source.witness,'commerce',origin.image,'specification',spec.image,
 'inspections',(SELECT jsonb_agg(to_jsonb(i) ORDER BY i.id) FROM inventory_quality_inspections i WHERE i.hold_id=h.id),
 'measurements',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.id) FROM inventory_quality_measurements m JOIN inventory_quality_inspections i ON i.id=m.inspection_id WHERE i.hold_id=h.id),
 'inspectionAttachments',(SELECT jsonb_agg(to_jsonb(a) ORDER BY a.inspection_id,a.attachment_id) FROM inventory_quality_inspection_attachments a JOIN inventory_quality_inspections i ON i.id=a.inspection_id WHERE i.hold_id=h.id),
 'cancellations',(SELECT jsonb_agg(to_jsonb(c) ORDER BY c.id) FROM inventory_quality_cancellations c WHERE c.hold_id=h.id),
 'dispositions',(SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM inventory_quality_disposition_events d WHERE d.hold_id=h.id))::text image
 FROM inventory_quality_holds h LEFT JOIN (WITH RECURSIVE lineage AS (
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
 LEFT JOIN inventory_quality_holds root ON root.id=source.root_id AND root.company_id=h.company_id
 LEFT JOIN (SELECT origin.hold_id,origin.company_id,
 jsonb_build_object('origin',to_jsonb(origin),'order',to_jsonb(o),'warehouse',to_jsonb(w),'product',to_jsonb(p),'lot',to_jsonb(l),
 'orderLines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM commerce_order_lines line WHERE line.order_id=o.id),
 'fulfillments',(SELECT jsonb_agg(to_jsonb(f) ORDER BY f.id) FROM commerce_fulfillments f WHERE f.order_id=o.id),
 'fulfillmentLines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM commerce_fulfillment_lines line JOIN commerce_fulfillments f ON f.id=line.fulfillment_id WHERE f.order_id=o.id),
 'fulfillmentLots',(SELECT jsonb_agg(to_jsonb(a) ORDER BY a.id) FROM inventory_fulfillment_lot_allocations a JOIN commerce_fulfillment_lines line ON line.id=a.fulfillment_line_id JOIN commerce_fulfillments f ON f.id=line.fulfillment_id WHERE f.order_id=o.id),
 'return',to_jsonb(r),
 'returnLines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM commerce_return_lines line WHERE line.return_id=r.id),
 'returnLots',(SELECT jsonb_agg(to_jsonb(a) ORDER BY a.id) FROM commerce_return_lot_allocations a JOIN commerce_return_lines line ON line.id=a.return_line_id WHERE line.return_id=r.id),
 'returnReceipt',(SELECT to_jsonb(receipt) FROM command_receipts receipt WHERE receipt.record_id=r.id AND receipt.operation='commerce.return.approve' AND receipt.actor_id=r.approved_by AND receipt.authority_json::jsonb->>'companyId'=r.company_id LIMIT 1)) image
 FROM (SELECT 'receipt'::text kind,a.quality_hold_id hold_id,o.company_id,o.branch_id,o.warehouse_id,ol.product_id,a.lot_id,a.id source_id,o.id owner_id,a.quantity_milli,a.value_minor,NULL::text created_by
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
 WHERE r.kind='customer_return' AND r.status IN ('approved','posted')) origin
 LEFT JOIN commerce_returns r ON origin.kind='customer-return' AND r.id=origin.owner_id AND r.company_id=origin.company_id
 JOIN commerce_orders o ON o.id=CASE WHEN origin.kind='receipt' THEN origin.owner_id ELSE r.order_id END AND o.company_id=origin.company_id
 LEFT JOIN commerce_warehouses w ON w.id=origin.warehouse_id AND w.company_id=origin.company_id
 LEFT JOIN commerce_products p ON p.id=origin.product_id AND p.company_id=origin.company_id
 LEFT JOIN inventory_lots l ON l.id=origin.lot_id AND l.company_id=origin.company_id) origin ON origin.hold_id=root.id AND origin.company_id=h.company_id
 LEFT JOIN (SELECT s.id,s.company_id,jsonb_build_object('specification',to_jsonb(s),'metrics',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.id) FROM inventory_quality_spec_metrics m WHERE m.spec_id=s.id)) image FROM inventory_quality_specs s) spec ON spec.id=h.spec_id AND spec.company_id=h.company_id WHERE h.id=? AND h.company_id=?"#;

/// Spec attachment read image retired from attachment-read-sources.
pub const RD_ATTACHMENT_IMAGE_SPEC: &str = "quality_rd_attachment_image_spec";
const SQL_ATTACHMENT_IMAGE_SPEC: &str = r#"SELECT s.image::text image FROM (SELECT s.id,s.company_id,jsonb_build_object('specification',to_jsonb(s),'metrics',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.id) FROM inventory_quality_spec_metrics m WHERE m.spec_id=s.id)) image FROM inventory_quality_specs s) s WHERE s.id=? AND s.company_id=?"#;

/// Executive hold evidence parent read retired from executive-main-evidence-sources.
pub const RD_HOLD_EVIDENCE_PARENT: &str = "quality_rd_hold_evidence_parent";
const SQL_HOLD_EVIDENCE_PARENT: &str = r#"SELECT i.hold_id FROM inventory_quality_inspections i
    JOIN inventory_quality_holds h ON h.id=i.hold_id
    WHERE i.id=? AND h.company_id=? AND (?::text IS NULL OR h.branch_id=?)
      AND i.created_at>=? AND i.created_at<?"#;

/// Executive inspection evidence row retired from executive-main-evidence-sources.
pub const RD_INSPECTION_EVIDENCE: &str = "quality_rd_inspection_evidence";
const SQL_INSPECTION_EVIDENCE: &str = r#"SELECT i.id,i.hold_id,i.result,i.evidence,i.inspected_by,i.created_at,i.reviewed_version,
      p.name product_name,w.name warehouse_name
    FROM inventory_quality_inspections i
    JOIN inventory_quality_holds h ON h.id=i.hold_id
    JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) p ON p.id=h.product_id AND p.company_id=h.company_id
    JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=h.warehouse_id AND w.company_id=h.company_id
    WHERE i.id=? AND i.hold_id=? AND h.company_id=? AND (?::text IS NULL OR h.branch_id=?)
      AND i.created_at>=? AND i.created_at<?"#;

/// Manufacturing package obligation facts retired from manufacturing-package-obligations.
pub const RD_MANUFACTURING_OBLIGATIONS: &str = "quality_rd_manufacturing_obligations";
const SQL_MANUFACTURING_OBLIGATIONS: &str = r#"WITH scope AS(SELECT ?::text company_id,?::boolean full),orders AS MATERIALIZED(SELECT o.* FROM (SELECT o.*,COALESCE(valid.advanced,false) advanced,valid.id IS NOT NULL source_valid FROM manufacturing_orders o LEFT JOIN (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,
 jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness
 FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,
 jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness
 FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,
 (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,
 jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness
 FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'
 AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id
 AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint
 WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version
 JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,
 jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness
 FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id
 JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) valid ON valid.id=o.id AND valid.company_id=o.company_id) o,scope WHERE o.company_id=scope.company_id AND (scope.full OR o.advanced OR NOT o.source_valid)),holds AS MATERIALIZED(SELECT h.* FROM inventory_quality_holds h,scope WHERE h.company_id=scope.company_id AND EXISTS(SELECT 1 FROM (SELECT o.id order_id,o.company_id,o.warehouse_id,s.output_product_id product_id FROM manufacturing_orders o JOIN manufacturing_specifications s ON s.id=o.specification_id AND s.company_id=o.company_id UNION SELECT o.id,o.company_id,o.warehouse_id,line.product_id FROM manufacturing_orders o JOIN manufacturing_specification_lines line ON line.specification_id=o.specification_id) source JOIN orders o ON o.id=source.order_id AND o.company_id=source.company_id WHERE source.company_id=h.company_id AND source.warehouse_id=h.warehouse_id AND source.product_id=h.product_id))
 SELECT 'quality-hold' kind,h.id,to_jsonb(h)::text fact FROM holds h WHERE h.status NOT IN ('released','cancelled','disposed')
 UNION ALL SELECT 'quality-alert',a.id,to_jsonb(a)::text FROM inventory_quality_alerts a JOIN holds h ON h.id=a.hold_id WHERE a.acknowledged_by IS NULL
 ORDER BY kind,id"#;

/// Executive metric read retired from executive-metric-projections.
pub const RD_EXEC_METRIC_QUALITY_HOLDS_DEFAULT: &str = "quality_rd_exec_metric_quality_holds_default";
const SQL_EXEC_METRIC_QUALITY_HOLDS_DEFAULT: &str = r#"SELECT h.status label,count(*)::text value FROM inventory_quality_holds h WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?) AND h.status NOT IN ('released','cancelled','disposed') GROUP BY 1 ORDER BY 1"#;

/// Executive metric read retired from executive-metric-projections.
pub const RD_EXEC_METRIC_QUALITY_HOLDS_MONTH: &str = "quality_rd_exec_metric_quality_holds_month";
const SQL_EXEC_METRIC_QUALITY_HOLDS_MONTH: &str = r#"SELECT to_char(to_timestamp(h.released_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,count(*)::text value FROM inventory_quality_holds h WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?) AND h.status NOT IN ('released','cancelled','disposed') GROUP BY 1 ORDER BY 1"#;

/// Executive metric read retired from executive-metric-projections.
pub const RD_EXEC_METRIC_QUALITY_HOLDS_BRANCH: &str = "quality_rd_exec_metric_quality_holds_branch";
const SQL_EXEC_METRIC_QUALITY_HOLDS_BRANCH: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=h.branch_id AND n.company_id=h.company_id),'Company-wide') label,count(*)::text value FROM inventory_quality_holds h WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?) AND h.status NOT IN ('released','cancelled','disposed') GROUP BY 1 ORDER BY 1"#;

/// Executive metric read retired from executive-metric-projections.
pub const RD_EXEC_METRIC_QUALITY_RELEASES_MONTH: &str = "quality_rd_exec_metric_quality_releases_month";
const SQL_EXEC_METRIC_QUALITY_RELEASES_MONTH: &str = r#"SELECT to_char(to_timestamp(h.released_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,count(*)::text value FROM inventory_quality_holds h WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?) AND h.status='released' AND h.released_at>=? AND h.released_at<? GROUP BY 1 ORDER BY 1"#;

/// Executive metric read retired from executive-metric-projections.
pub const RD_EXEC_METRIC_QUALITY_RELEASES_STATUS: &str = "quality_rd_exec_metric_quality_releases_status";
const SQL_EXEC_METRIC_QUALITY_RELEASES_STATUS: &str = r#"SELECT h.status label,count(*)::text value FROM inventory_quality_holds h WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?) AND h.status='released' AND h.released_at>=? AND h.released_at<? GROUP BY 1 ORDER BY 1"#;

/// Executive metric read retired from executive-metric-projections.
pub const RD_EXEC_METRIC_QUALITY_RELEASES_BRANCH: &str = "quality_rd_exec_metric_quality_releases_branch";
const SQL_EXEC_METRIC_QUALITY_RELEASES_BRANCH: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=h.branch_id AND n.company_id=h.company_id),'Company-wide') label,count(*)::text value FROM inventory_quality_holds h WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?) AND h.status='released' AND h.released_at>=? AND h.released_at<? GROUP BY 1 ORDER BY 1"#;

/// Executive metric read retired from executive-metric-projections.
pub const RD_EXEC_METRIC_QUALITY_RELEASES_RELEASED: &str = "quality_rd_exec_metric_quality_releases_released";
const SQL_EXEC_METRIC_QUALITY_RELEASES_RELEASED: &str = r#"SELECT 'Released' label,count(*)::text value FROM inventory_quality_holds h WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?) AND h.status='released' AND h.released_at>=? AND h.released_at<? GROUP BY 1 ORDER BY 1"#;

/// Executive metric read retired from executive-metric-projections.
pub const RD_EXEC_METRIC_INSPECTION_PASS_RATE_DEFAULT: &str = "quality_rd_exec_metric_inspection_pass_rate_default";
const SQL_EXEC_METRIC_INSPECTION_PASS_RATE_DEFAULT: &str = r#"SELECT 'All finalized inspections' label,
        count(*) FILTER (WHERE i.result='pass')::text numerator,count(*)::text denominator
      FROM inventory_quality_inspections i JOIN inventory_quality_holds h ON h.id=i.hold_id
      WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?) AND i.created_at>=? AND i.created_at<?
      GROUP BY 1 ORDER BY 1"#;

/// Executive metric read retired from executive-metric-projections.
pub const RD_EXEC_METRIC_INSPECTION_PASS_RATE_MONTH: &str = "quality_rd_exec_metric_inspection_pass_rate_month";
const SQL_EXEC_METRIC_INSPECTION_PASS_RATE_MONTH: &str = r#"SELECT to_char(to_timestamp(i.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,
        count(*) FILTER (WHERE i.result='pass')::text numerator,count(*)::text denominator
      FROM inventory_quality_inspections i JOIN inventory_quality_holds h ON h.id=i.hold_id
      WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?) AND i.created_at>=? AND i.created_at<?
      GROUP BY 1 ORDER BY 1"#;

/// Executive metric read retired from executive-metric-projections.
pub const RD_EXEC_METRIC_INSPECTION_PASS_RATE_BRANCH: &str = "quality_rd_exec_metric_inspection_pass_rate_branch";
const SQL_EXEC_METRIC_INSPECTION_PASS_RATE_BRANCH: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=h.branch_id AND n.company_id=h.company_id),'Company-wide') label,
        count(*) FILTER (WHERE i.result='pass')::text numerator,count(*)::text denominator
      FROM inventory_quality_inspections i JOIN inventory_quality_holds h ON h.id=i.hold_id
      WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?) AND i.created_at>=? AND i.created_at<?
      GROUP BY 1 ORDER BY 1"#;

/// Executive holds evidence search retired from executive-main-evidence-sources (default).
pub const RD_EXEC_EVIDENCE_QUALITY_HOLDS_DEFAULT: &str = "quality_rd_exec_evidence_quality_holds_default";
const SQL_EXEC_EVIDENCE_QUALITY_HOLDS_DEFAULT: &str = r#"SELECT h.id,h.id hold_id,h.updated_at created_at,h.version reviewed_version,h.status result,
      p.name product_name,w.name warehouse_name
    FROM inventory_quality_holds h
    JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) p ON p.id=h.product_id AND p.company_id=h.company_id
    JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=h.warehouse_id AND w.company_id=h.company_id
    WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?) AND h.status NOT IN ('released','cancelled','disposed')
    ORDER BY h.updated_at DESC,h.id DESC LIMIT ?"#;

/// Executive holds evidence search retired from executive-main-evidence-sources (cursor).
pub const RD_EXEC_EVIDENCE_QUALITY_HOLDS_CURSOR: &str = "quality_rd_exec_evidence_quality_holds_cursor";
const SQL_EXEC_EVIDENCE_QUALITY_HOLDS_CURSOR: &str = r#"SELECT h.id,h.id hold_id,h.updated_at created_at,h.version reviewed_version,h.status result,
      p.name product_name,w.name warehouse_name
    FROM inventory_quality_holds h
    JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) p ON p.id=h.product_id AND p.company_id=h.company_id
    JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=h.warehouse_id AND w.company_id=h.company_id
    WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?) AND h.status NOT IN ('released','cancelled','disposed') AND (h.updated_at,h.id)<(?,?)
    ORDER BY h.updated_at DESC,h.id DESC LIMIT ?"#;

/// Executive holds evidence search retired from executive-main-evidence-sources (query).
pub const RD_EXEC_EVIDENCE_QUALITY_HOLDS_QUERY: &str = "quality_rd_exec_evidence_quality_holds_query";
const SQL_EXEC_EVIDENCE_QUALITY_HOLDS_QUERY: &str = r#"SELECT h.id,h.id hold_id,h.updated_at created_at,h.version reviewed_version,h.status result,
      p.name product_name,w.name warehouse_name
    FROM inventory_quality_holds h
    JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) p ON p.id=h.product_id AND p.company_id=h.company_id
    JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=h.warehouse_id AND w.company_id=h.company_id
    WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?) AND h.status NOT IN ('released','cancelled','disposed') AND (position(lower(?) in lower(p.name))>0 OR position(lower(?) in lower(h.status))>0)
    ORDER BY h.updated_at DESC,h.id DESC LIMIT ?"#;

/// Executive holds evidence search retired from executive-main-evidence-sources (query/cursor).
pub const RD_EXEC_EVIDENCE_QUALITY_HOLDS_QUERY_CURSOR: &str = "quality_rd_exec_evidence_quality_holds_query_cursor";
const SQL_EXEC_EVIDENCE_QUALITY_HOLDS_QUERY_CURSOR: &str = r#"SELECT h.id,h.id hold_id,h.updated_at created_at,h.version reviewed_version,h.status result,
      p.name product_name,w.name warehouse_name
    FROM inventory_quality_holds h
    JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) p ON p.id=h.product_id AND p.company_id=h.company_id
    JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=h.warehouse_id AND w.company_id=h.company_id
    WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?) AND h.status NOT IN ('released','cancelled','disposed') AND (position(lower(?) in lower(p.name))>0 OR position(lower(?) in lower(h.status))>0) AND (h.updated_at,h.id)<(?,?)
    ORDER BY h.updated_at DESC,h.id DESC LIMIT ?"#;

/// Executive releases evidence search retired from executive-main-evidence-sources (default).
pub const RD_EXEC_EVIDENCE_QUALITY_RELEASES_DEFAULT: &str = "quality_rd_exec_evidence_quality_releases_default";
const SQL_EXEC_EVIDENCE_QUALITY_RELEASES_DEFAULT: &str = r#"SELECT h.id,h.id hold_id,h.released_at created_at,h.version reviewed_version,h.status result,
      p.name product_name,w.name warehouse_name
    FROM inventory_quality_holds h
    JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) p ON p.id=h.product_id AND p.company_id=h.company_id
    JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=h.warehouse_id AND w.company_id=h.company_id
    WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?) AND h.status='released' AND h.released_at>=? AND h.released_at<?
    ORDER BY h.released_at DESC,h.id DESC LIMIT ?"#;

/// Executive releases evidence search retired from executive-main-evidence-sources (cursor).
pub const RD_EXEC_EVIDENCE_QUALITY_RELEASES_CURSOR: &str = "quality_rd_exec_evidence_quality_releases_cursor";
const SQL_EXEC_EVIDENCE_QUALITY_RELEASES_CURSOR: &str = r#"SELECT h.id,h.id hold_id,h.released_at created_at,h.version reviewed_version,h.status result,
      p.name product_name,w.name warehouse_name
    FROM inventory_quality_holds h
    JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) p ON p.id=h.product_id AND p.company_id=h.company_id
    JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=h.warehouse_id AND w.company_id=h.company_id
    WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?) AND h.status='released' AND h.released_at>=? AND h.released_at<? AND (h.released_at,h.id)<(?,?)
    ORDER BY h.released_at DESC,h.id DESC LIMIT ?"#;

/// Executive releases evidence search retired from executive-main-evidence-sources (query).
pub const RD_EXEC_EVIDENCE_QUALITY_RELEASES_QUERY: &str = "quality_rd_exec_evidence_quality_releases_query";
const SQL_EXEC_EVIDENCE_QUALITY_RELEASES_QUERY: &str = r#"SELECT h.id,h.id hold_id,h.released_at created_at,h.version reviewed_version,h.status result,
      p.name product_name,w.name warehouse_name
    FROM inventory_quality_holds h
    JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) p ON p.id=h.product_id AND p.company_id=h.company_id
    JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=h.warehouse_id AND w.company_id=h.company_id
    WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?) AND h.status='released' AND h.released_at>=? AND h.released_at<? AND (position(lower(?) in lower(p.name))>0 OR position(lower(?) in lower(h.status))>0)
    ORDER BY h.released_at DESC,h.id DESC LIMIT ?"#;

/// Executive releases evidence search retired from executive-main-evidence-sources (query/cursor).
pub const RD_EXEC_EVIDENCE_QUALITY_RELEASES_QUERY_CURSOR: &str = "quality_rd_exec_evidence_quality_releases_query_cursor";
const SQL_EXEC_EVIDENCE_QUALITY_RELEASES_QUERY_CURSOR: &str = r#"SELECT h.id,h.id hold_id,h.released_at created_at,h.version reviewed_version,h.status result,
      p.name product_name,w.name warehouse_name
    FROM inventory_quality_holds h
    JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) p ON p.id=h.product_id AND p.company_id=h.company_id
    JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=h.warehouse_id AND w.company_id=h.company_id
    WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?) AND h.status='released' AND h.released_at>=? AND h.released_at<? AND (position(lower(?) in lower(p.name))>0 OR position(lower(?) in lower(h.status))>0) AND (h.released_at,h.id)<(?,?)
    ORDER BY h.released_at DESC,h.id DESC LIMIT ?"#;

/// Calendar quality facts read retired from calendar-quality-facts (open (purchase enforcement not applied)).
pub const RD_CALENDAR_QUALITY_FACTS_OPEN: &str = "quality_rd_calendar_quality_facts_open";
const SQL_CALENDAR_QUALITY_FACTS_OPEN: &str = r#"SELECT h.id,h.due_date,h.status,h.version,h.branch_id,p.name product_name FROM inventory_quality_holds h JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) p ON p.id=h.product_id WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?) AND h.branch_id IN (SELECT jsonb_array_elements_text(?::jsonb)) AND h.due_date>=? AND h.due_date<? AND h.status NOT IN ('released','cancelled','disposed') AND (?='team' OR h.created_by=? OR h.last_inspector=?) AND (?::text IS NULL OR h.created_by IN (SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=h.company_id)) AND (?='' OR p.name ILIKE '%'||?||'%')  ORDER BY h.id LIMIT ?"#;

/// Calendar quality facts read retired from calendar-quality-facts (enforced (calendar clock + purchase/scope EXISTS)).
pub const RD_CALENDAR_QUALITY_FACTS_ENFORCED: &str = "quality_rd_calendar_quality_facts_enforced";
const SQL_CALENDAR_QUALITY_FACTS_ENFORCED: &str = r#"WITH quality_calendar_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT h.id,h.due_date,h.status,h.version,h.branch_id,p.name product_name FROM inventory_quality_holds h JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products) p ON p.id=h.product_id WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?) AND h.branch_id IN (SELECT jsonb_array_elements_text(?::jsonb)) AND h.due_date>=? AND h.due_date<? AND h.status NOT IN ('released','cancelled','disposed') AND (?='team' OR h.created_by=? OR h.last_inspector=?) AND (?::text IS NULL OR h.created_by IN (SELECT user_id FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) hr_people WHERE id=? AND company_id=h.company_id)) AND (?='' OR p.name ILIKE '%'||?||'%')  AND EXISTS(SELECT 1 FROM (WITH RECURSIVE lineage AS (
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
 AND ((origin.kind='receipt' AND root.source_type='goods_receipt') OR (origin.kind='customer-return' AND root.source_type='customer_return' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))) quality_calendar_source CROSS JOIN quality_calendar_clock WHERE quality_calendar_source.id=h.id AND quality_calendar_source.company_id=h.company_id AND ((quality_calendar_source.kind='advanced' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_calendar_source.company_id AND starts_at<=quality_calendar_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_calendar_source.company_id AND retained_at<=quality_calendar_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply-quality' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_calendar_source.company_id AND starts_at<=quality_calendar_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_calendar_source.company_id AND retained_at<=quality_calendar_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='supply' AND parent.package_version IN (1))))) OR (quality_calendar_source.kind='receipt' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_calendar_source.company_id AND starts_at<=quality_calendar_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_calendar_source.company_id AND retained_at<=quality_calendar_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_calendar_source.company_id AND starts_at<=quality_calendar_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_calendar_source.company_id AND retained_at<=quality_calendar_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1)))) OR (quality_calendar_source.kind='customer-return' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_calendar_source.company_id AND starts_at<=quality_calendar_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_calendar_source.company_id AND retained_at<=quality_calendar_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_calendar_source.company_id AND starts_at<=quality_calendar_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_calendar_source.company_id AND retained_at<=quality_calendar_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_calendar_source.company_id AND starts_at<=quality_calendar_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_calendar_source.company_id AND retained_at<=quality_calendar_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_calendar_source.company_id AND starts_at<=quality_calendar_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_calendar_source.company_id AND retained_at<=quality_calendar_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_calendar_source.company_id AND starts_at<=quality_calendar_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_calendar_source.company_id AND retained_at<=quality_calendar_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1)))))) AND EXISTS(SELECT 1 FROM (SELECT h.company_id,h.branch_id,NULL::text department_id) quality_calendar_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=quality_calendar_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'quality.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=quality_calendar_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=quality_calendar_scope.department_id))) ORDER BY h.id LIMIT ?"#;

/// Supply package obligations read retired from supply-package-obligations.
pub const RD_SUPPLY_PACKAGE_OBLIGATIONS: &str = "quality_rd_supply_package_obligations";
const SQL_SUPPLY_PACKAGE_OBLIGATIONS: &str = r#"WITH scope AS(SELECT ?::text company_id,?::boolean full),holds AS MATERIALIZED(
  SELECT hold.*,source.kind source_kind,source.witness FROM inventory_quality_holds hold CROSS JOIN scope
  LEFT JOIN (WITH RECURSIVE lineage AS (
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
 AND ((origin.kind='receipt' AND root.source_type='goods_receipt') OR (origin.kind='customer-return' AND root.source_type='customer_return' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))) source ON source.id=hold.id AND source.company_id=hold.company_id
  WHERE hold.company_id=scope.company_id AND source.kind IS DISTINCT FROM 'customer-return' AND (scope.full OR source.kind IS DISTINCT FROM 'receipt')
  SELECT 'hold' kind,hold.id,jsonb_build_array(to_jsonb(hold),
  (SELECT jsonb_agg(to_jsonb(inspection) ORDER BY inspection.id) FROM inventory_quality_inspections inspection WHERE inspection.hold_id=hold.id),
  (SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM inventory_quality_cancellations event WHERE event.hold_id=hold.id),
  (SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM inventory_quality_disposition_events event WHERE event.hold_id=hold.id)) fact,
  NOT COALESCE((hold.status='released' AND hold.last_result='pass' AND hold.released_at IS NOT NULL AND hold.released_by IS NOT NULL
  AND EXISTS(SELECT 1 FROM inventory_quality_inspections inspection WHERE inspection.hold_id=hold.id AND inspection.result='pass' AND inspection.inspected_by=hold.last_inspector)
  AND EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.record_id=hold.id AND receipt.operation='quality.hold.release' AND receipt.actor_id=hold.released_by AND receipt.authority_json::jsonb->>'companyId'=hold.company_id AND receipt.result_json::jsonb->>'version'=hold.version::text))
  OR(hold.status='cancelled' AND EXISTS(SELECT 1 FROM inventory_quality_cancellations event JOIN command_receipts receipt
  ON event.id='quality-cancel-'||receipt.command_id AND receipt.record_id=hold.id AND receipt.actor_id=event.actor_id AND receipt.operation='quality.hold.cancel.approve'
  AND receipt.authority_json::jsonb->>'companyId'=hold.company_id AND receipt.result_json::jsonb->>'version'=hold.version::text
  WHERE event.hold_id=hold.id AND event.version=hold.version AND event.action='approve' AND event.actor_id=hold.cancelled_by))
  OR(hold.status='disposed' AND EXISTS(SELECT 1 FROM (SELECT * FROM inventory_counts) count JOIN inventory_quality_disposition_events event
  ON event.count_id=count.id AND event.hold_id=hold.id AND event.action='post'
  JOIN command_receipts receipt ON event.id='quality-disposition-'||receipt.command_id AND receipt.record_id=count.id AND receipt.operation='inventory.count.post'
  AND receipt.actor_id=event.actor_id AND receipt.authority_json::jsonb->>'companyId'=hold.company_id
  WHERE count.id=hold.disposition_count_id AND count.quality_hold_id=hold.id AND count.company_id=hold.company_id AND count.warehouse_id=hold.warehouse_id
  AND count.status='posted' AND count.approved_by=hold.disposed_by)),false) pending FROM holds hold
  UNION ALL SELECT 'alert',alert.id,to_jsonb(alert),hold.status NOT IN ('released','cancelled','disposed') AND
  (alert.acknowledged_by IS NULL OR alert.acknowledged_at IS NULL OR NOT EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.record_id=alert.id AND receipt.operation='quality.alert.acknowledge' AND receipt.actor_id=alert.acknowledged_by AND receipt.authority_json::jsonb->>'companyId'=hold.company_id AND receipt.result_json::jsonb->>'version'=alert.version::text))
 FROM inventory_quality_alerts alert JOIN holds hold ON hold.id=alert.hold_id
  UNION ALL SELECT 'specification',spec.id,jsonb_build_array(to_jsonb(spec),(SELECT jsonb_agg(to_jsonb(metric) ORDER BY metric.id) FROM inventory_quality_spec_metrics metric WHERE metric.spec_id=spec.id)),
  NOT COALESCE((spec.status IN ('active','superseded') AND spec.approved_by IS NOT NULL AND spec.activated_at IS NOT NULL AND EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.record_id=spec.id AND receipt.operation='quality.spec.activate' AND receipt.actor_id=spec.approved_by AND receipt.authority_json::jsonb->>'companyId'=spec.company_id AND receipt.result_json::jsonb->>'status'='active'))
  OR(spec.status='cancelled' AND EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.record_id=spec.id AND receipt.operation='quality.spec.cancel' AND receipt.authority_json::jsonb->>'companyId'=spec.company_id AND receipt.result_json::jsonb->>'status'='cancelled')),false)
 FROM inventory_quality_specs spec,scope WHERE spec.company_id=scope.company_id ORDER BY kind,id"#;

/// Attachment-read current-scope probe retired from attachment-read (plain assignment).
pub const RD_ATTACHMENT_READ_CURRENT_SCOPE_PLAIN: &str = "quality_rd_attachment_read_current_scope_plain";
const SQL_ATTACHMENT_READ_CURRENT_SCOPE_PLAIN: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?::bigint) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?::bigint)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#;

/// Attachment-read current-scope probe retired from attachment-read (work-context authority).
pub const RD_ATTACHMENT_READ_CURRENT_SCOPE_AUTHORITY: &str = "quality_rd_attachment_read_current_scope_authority";
const SQL_ATTACHMENT_READ_CURRENT_SCOPE_AUTHORITY: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?::bigint) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?::bigint)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#;

/// Attachment-read current-scope probe retired from attachment-read (HR seat version).
pub const RD_ATTACHMENT_READ_CURRENT_SCOPE_HRSEAT: &str = "quality_rd_attachment_read_current_scope_hrseat";
const SQL_ATTACHMENT_READ_CURRENT_SCOPE_HRSEAT: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?::bigint) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?::bigint)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))"#;

/// Attachment-read current-scope probe retired from attachment-read (authority + HR seat).
pub const RD_ATTACHMENT_READ_CURRENT_SCOPE_AUTHORITY_HRSEAT: &str = "quality_rd_attachment_read_current_scope_authority_hrseat";
const SQL_ATTACHMENT_READ_CURRENT_SCOPE_AUTHORITY_HRSEAT: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?::bigint) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?::bigint)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))"#;

/// Spec attachment version-step write retired from attachments-operational-facts (sync deferred descriptor via nativeQualityWriteStatement).
pub const RD_ATTACHMENT_SPEC_VERSION_STEP: &str = "quality_rd_attachment_spec_version_step";
const SQL_ATTACHMENT_SPEC_VERSION_STEP: &str = r#"UPDATE inventory_quality_specs SET version=version+1,updated_at=? WHERE id=? AND version=?"#;

/// Hold attachment purchase guard retired from attachment-purchases (quality.inspect).
pub const RD_ATTACHMENT_PURCHASE_GUARD_HOLD_INSPECT: &str = "quality_rd_attachment_purchase_guard_hold_inspect";
const SQL_ATTACHMENT_PURCHASE_GUARD_HOLD_INSPECT: &str = r#"EXISTS(SELECT 1 FROM (SELECT id,company_id,branch_id,NULL::text department_id,kind,witness::text image FROM (WITH RECURSIVE lineage AS (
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
 AND ((origin.kind='receipt' AND root.source_type='goods_receipt') OR (origin.kind='customer-return' AND root.source_type='customer_return' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))) actual_quality_source WHERE id=? AND company_id=?) quality_file_source WHERE image=? AND (?::text IS NULL OR branch_id IS NULL OR branch_id=?) AND ?::text IS NULL AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=quality_file_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'quality.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=quality_file_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=quality_file_source.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=quality_file_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'quality.inspect')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=quality_file_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=quality_file_source.department_id)))"#;

/// Hold attachment purchase guard retired from attachment-purchases (quality.release).
pub const RD_ATTACHMENT_PURCHASE_GUARD_HOLD_RELEASE: &str = "quality_rd_attachment_purchase_guard_hold_release";
const SQL_ATTACHMENT_PURCHASE_GUARD_HOLD_RELEASE: &str = r#"EXISTS(SELECT 1 FROM (SELECT id,company_id,branch_id,NULL::text department_id,kind,witness::text image FROM (WITH RECURSIVE lineage AS (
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
 AND ((origin.kind='receipt' AND root.source_type='goods_receipt') OR (origin.kind='customer-return' AND root.source_type='customer_return' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))) actual_quality_source WHERE id=? AND company_id=?) quality_file_source WHERE image=? AND (?::text IS NULL OR branch_id IS NULL OR branch_id=?) AND ?::text IS NULL AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=quality_file_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'quality.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=quality_file_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=quality_file_source.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=quality_file_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'quality.release')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=quality_file_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=quality_file_source.department_id)))"#;

/// Hold attachment purchase guard retired from attachment-purchases (quality.hold).
pub const RD_ATTACHMENT_PURCHASE_GUARD_HOLD_HOLD: &str = "quality_rd_attachment_purchase_guard_hold_hold";
const SQL_ATTACHMENT_PURCHASE_GUARD_HOLD_HOLD: &str = r#"EXISTS(SELECT 1 FROM (SELECT id,company_id,branch_id,NULL::text department_id,kind,witness::text image FROM (WITH RECURSIVE lineage AS (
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
 AND ((origin.kind='receipt' AND root.source_type='goods_receipt') OR (origin.kind='customer-return' AND root.source_type='customer_return' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))) actual_quality_source WHERE id=? AND company_id=?) quality_file_source WHERE image=? AND (?::text IS NULL OR branch_id IS NULL OR branch_id=?) AND ?::text IS NULL AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=quality_file_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'quality.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=quality_file_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=quality_file_source.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=quality_file_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'quality.hold')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=quality_file_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=quality_file_source.department_id)))"#;

/// Spec attachment purchase guard retired from attachment-purchases (quality.release).
pub const RD_ATTACHMENT_PURCHASE_GUARD_SPEC_RELEASE: &str = "quality_rd_attachment_purchase_guard_spec_release";
const SQL_ATTACHMENT_PURCHASE_GUARD_SPEC_RELEASE: &str = r#"EXISTS(SELECT 1 FROM (SELECT id,company_id,NULL::text branch_id,NULL::text department_id,'advanced' kind,(to_jsonb(s)-'version'-'updated_at')::text image FROM inventory_quality_specs s WHERE id=? AND company_id=?) quality_file_source WHERE image=? AND (?::text IS NULL OR branch_id IS NULL OR branch_id=?) AND ?::text IS NULL AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=quality_file_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'quality.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=quality_file_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=quality_file_source.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=quality_file_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'quality.release')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=quality_file_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=quality_file_source.department_id)))"#;

/// Record-source scope fragments retired from record-purchases. The three
/// closed visible kinds differ only in the outer id/company column references
/// (staff notifications, inbox events, workspace records); the purchase-source
/// rows relation, assignment probe and purchase predicate are shared literals
/// expanded once here so the wrappers cannot drift. Bind order is unchanged:
/// branch_id twice, then assignment id, user_id and role.
macro_rules! record_source_visible_sql {
    ($rows:literal, $assignment:literal, $purchase:literal) => {
        pub const RD_RECORD_SOURCE_VISIBLE_STAFF: &str = "quality_rd_record_source_visible_staff";
        const SQL_RECORD_SOURCE_VISIBLE_STAFF: &str = concat!(
            "EXISTS(WITH quality_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT s.id,s.company_id,s.branch_id,NULL::text department_id,s.kind FROM (",
            $rows,
            ") s UNION ALL SELECT a.id,s.company_id,s.branch_id,NULL::text,s.kind FROM inventory_quality_alerts a JOIN (",
            $rows,
            ") s ON s.id=a.hold_id UNION ALL SELECT id,company_id,NULL::text,NULL::text,'advanced' FROM inventory_quality_specs) quality_source CROSS JOIN quality_source_clock WHERE quality_source.id=staff_notifications.record_id AND quality_source.company_id=staff_notifications.company_id AND (?::text IS NULL OR quality_source.branch_id IS NULL OR quality_source.branch_id=?) AND ",
            $assignment,
            " AND ",
            $purchase,
            ")",
        );
        pub const RD_RECORD_SOURCE_VISIBLE_INBOX: &str = "quality_rd_record_source_visible_inbox";
        const SQL_RECORD_SOURCE_VISIBLE_INBOX: &str = concat!(
            "EXISTS(WITH quality_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT s.id,s.company_id,s.branch_id,NULL::text department_id,s.kind FROM (",
            $rows,
            ") s UNION ALL SELECT a.id,s.company_id,s.branch_id,NULL::text,s.kind FROM inventory_quality_alerts a JOIN (",
            $rows,
            ") s ON s.id=a.hold_id UNION ALL SELECT id,company_id,NULL::text,NULL::text,'advanced' FROM inventory_quality_specs) quality_source CROSS JOIN quality_source_clock WHERE quality_source.id=e.source_id AND quality_source.company_id=e.company_id AND (?::text IS NULL OR quality_source.branch_id IS NULL OR quality_source.branch_id=?) AND ",
            $assignment,
            " AND ",
            $purchase,
            ")",
        );
        pub const RD_RECORD_SOURCE_VISIBLE_RECORDS: &str = "quality_rd_record_source_visible_records";
        const SQL_RECORD_SOURCE_VISIBLE_RECORDS: &str = concat!(
            "EXISTS(WITH quality_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT s.id,s.company_id,s.branch_id,NULL::text department_id,s.kind FROM (",
            $rows,
            ") s UNION ALL SELECT a.id,s.company_id,s.branch_id,NULL::text,s.kind FROM inventory_quality_alerts a JOIN (",
            $rows,
            ") s ON s.id=a.hold_id UNION ALL SELECT id,company_id,NULL::text,NULL::text,'advanced' FROM inventory_quality_specs) quality_source CROSS JOIN quality_source_clock WHERE quality_source.id=workspace_records.id AND quality_source.company_id=workspace_records.company_id AND (?::text IS NULL OR quality_source.branch_id IS NULL OR quality_source.branch_id=?) AND ",
            $assignment,
            " AND ",
            $purchase,
            ")",
        );
    };
}
record_source_visible_sql!(
    r#"WITH RECURSIVE lineage AS (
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
 AND ((origin.kind='receipt' AND root.source_type='goods_receipt') OR (origin.kind='customer-return' AND root.source_type='customer_return' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))"#,
    r#"EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=quality_source.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'quality.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=quality_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=quality_source.department_id))"#,
    r#"((quality_source.kind='advanced' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_source.company_id AND starts_at<=quality_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_source.company_id AND retained_at<=quality_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply-quality' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_source.company_id AND starts_at<=quality_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_source.company_id AND retained_at<=quality_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='supply' AND parent.package_version IN (1))))) OR (quality_source.kind='receipt' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_source.company_id AND starts_at<=quality_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_source.company_id AND retained_at<=quality_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_source.company_id AND starts_at<=quality_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_source.company_id AND retained_at<=quality_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='supply' AND purchase.package_version=1)))) OR (quality_source.kind='customer-return' AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_source.company_id AND starts_at<=quality_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_source.company_id AND retained_at<=quality_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_source.company_id AND starts_at<=quality_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_source.company_id AND retained_at<=quality_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_source.company_id AND starts_at<=quality_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_source.company_id AND retained_at<=quality_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_source.company_id AND starts_at<=quality_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_source.company_id AND retained_at<=quality_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=quality_source.company_id AND starts_at<=quality_source_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=quality_source.company_id AND retained_at<=quality_source_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1)))))"#
);

/// Record-source relevant arms retired from record-purchases (records surface).
pub const RD_RECORD_SOURCE_RELEVANT_RECORDS: &str = "quality_rd_record_source_relevant_records";
const SQL_RECORD_SOURCE_RELEVANT_RECORDS: &str = r#"EXISTS(SELECT 1 FROM inventory_quality_holds actual_hold WHERE actual_hold.id=workspace_records.id) OR EXISTS(SELECT 1 FROM inventory_quality_alerts actual_alert WHERE actual_alert.id=workspace_records.id) OR EXISTS(SELECT 1 FROM inventory_quality_specs actual_spec WHERE actual_spec.id=workspace_records.id)"#;
pub const RD_RECORD_SOURCE_RELEVANT_STAFF: &str = "quality_rd_record_source_relevant_staff";
const SQL_RECORD_SOURCE_RELEVANT_STAFF: &str = r#"staff_notifications.record_type IN ('quality_hold','inventory_quality_hold','quality_alert','inventory_quality_alert','inventory_quality_spec')"#;
pub const RD_RECORD_SOURCE_RELEVANT_INBOX: &str = "quality_rd_record_source_relevant_inbox";
const SQL_RECORD_SOURCE_RELEVANT_INBOX: &str = r#"e.source_type IN ('quality_hold','inventory_quality_hold','quality_alert','inventory_quality_alert','inventory_quality_spec')"#;

pub struct QualityReadStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
}

const READ_ALERT_HOLD_ID: QualityReadStatement = QualityReadStatement {
    kind: RD_ALERT_HOLD_ID,
    sql: SQL_ALERT_HOLD_ID,
    bind_count: 2,
};

const READ_HOLD_EXISTS: QualityReadStatement = QualityReadStatement {
    kind: RD_HOLD_EXISTS,
    sql: SQL_HOLD_EXISTS,
    bind_count: 2,
};

const READ_SPEC_EXISTS: QualityReadStatement = QualityReadStatement {
    kind: RD_SPEC_EXISTS,
    sql: SQL_SPEC_EXISTS,
    bind_count: 2,
};

const READ_ATTACH_SPEC_CAS: QualityReadStatement = QualityReadStatement {
    kind: RD_ATTACH_SPEC_CAS,
    sql: SQL_ATTACH_SPEC_CAS,
    bind_count: 3,
};

const READ_ATTACHMENT_DESCRIPTOR: QualityReadStatement = QualityReadStatement {
    kind: RD_ATTACHMENT_DESCRIPTOR,
    sql: SQL_ATTACHMENT_DESCRIPTOR,
    bind_count: 2,
};

const READ_LEGACY_ATTACHMENT_SCOPE: QualityReadStatement = QualityReadStatement {
    kind: RD_LEGACY_ATTACHMENT_SCOPE,
    sql: SQL_LEGACY_ATTACHMENT_SCOPE,
    bind_count: 1,
};

const READ_ATTACHMENT_SPEC_SCOPE: QualityReadStatement = QualityReadStatement {
    kind: RD_ATTACHMENT_SPEC_SCOPE,
    sql: SQL_ATTACHMENT_SPEC_SCOPE,
    bind_count: 2,
};

const READ_HOLD_SOURCE: QualityReadStatement = QualityReadStatement {
    kind: RD_HOLD_SOURCE,
    sql: SQL_HOLD_SOURCE,
    bind_count: 4,
};

const READ_HOLD_SOURCE_ROOT: QualityReadStatement = QualityReadStatement {
    kind: RD_HOLD_SOURCE_ROOT,
    sql: SQL_HOLD_SOURCE_ROOT,
    bind_count: 2,
};

const READ_CURRENT_SCOPE: QualityReadStatement = QualityReadStatement {
    kind: RD_CURRENT_SCOPE,
    sql: SQL_CURRENT_SCOPE,
    bind_count: 5,
};

const READ_PRODUCT_ENTRY_SOURCE: QualityReadStatement = QualityReadStatement {
    kind: RD_PRODUCT_ENTRY_SOURCE,
    sql: SQL_PRODUCT_ENTRY_SOURCE,
    bind_count: 9,
};

const READ_ALERTS: QualityReadStatement = QualityReadStatement {
    kind: RD_ALERTS,
    sql: SQL_ALERTS,
    bind_count: 4,
};

const READ_ATTACHMENT_PURCHASE_HOLD_SOURCE: QualityReadStatement = QualityReadStatement {
    kind: RD_ATTACHMENT_PURCHASE_HOLD_SOURCE,
    sql: SQL_ATTACHMENT_PURCHASE_HOLD_SOURCE,
    bind_count: 2,
};

const READ_ATTACHMENT_PURCHASE_SPEC_SOURCE: QualityReadStatement = QualityReadStatement {
    kind: RD_ATTACHMENT_PURCHASE_SPEC_SOURCE,
    sql: SQL_ATTACHMENT_PURCHASE_SPEC_SOURCE,
    bind_count: 2,
};

const READ_PURCHASE_SOURCE_ROWS: QualityReadStatement = QualityReadStatement {
    kind: RD_PURCHASE_SOURCE_ROWS,
    sql: SQL_PURCHASE_SOURCE_ROWS,
    bind_count: 0,
};

const READ_ATTACHMENT_IMAGE_HOLD: QualityReadStatement = QualityReadStatement {
    kind: RD_ATTACHMENT_IMAGE_HOLD,
    sql: SQL_ATTACHMENT_IMAGE_HOLD,
    bind_count: 2,
};

const READ_ATTACHMENT_IMAGE_SPEC: QualityReadStatement = QualityReadStatement {
    kind: RD_ATTACHMENT_IMAGE_SPEC,
    sql: SQL_ATTACHMENT_IMAGE_SPEC,
    bind_count: 2,
};

const READ_HOLD_EVIDENCE_PARENT: QualityReadStatement = QualityReadStatement {
    kind: RD_HOLD_EVIDENCE_PARENT,
    sql: SQL_HOLD_EVIDENCE_PARENT,
    bind_count: 6,
};

const READ_INSPECTION_EVIDENCE: QualityReadStatement = QualityReadStatement {
    kind: RD_INSPECTION_EVIDENCE,
    sql: SQL_INSPECTION_EVIDENCE,
    bind_count: 7,
};

const READ_MANUFACTURING_OBLIGATIONS: QualityReadStatement = QualityReadStatement {
    kind: RD_MANUFACTURING_OBLIGATIONS,
    sql: SQL_MANUFACTURING_OBLIGATIONS,
    bind_count: 2,
};

const READ_EXEC_METRIC_QUALITY_HOLDS_DEFAULT: QualityReadStatement = QualityReadStatement {
    kind: RD_EXEC_METRIC_QUALITY_HOLDS_DEFAULT,
    sql: SQL_EXEC_METRIC_QUALITY_HOLDS_DEFAULT,
    bind_count: 3,
};

const READ_EXEC_METRIC_QUALITY_HOLDS_MONTH: QualityReadStatement = QualityReadStatement {
    kind: RD_EXEC_METRIC_QUALITY_HOLDS_MONTH,
    sql: SQL_EXEC_METRIC_QUALITY_HOLDS_MONTH,
    bind_count: 3,
};

const READ_EXEC_METRIC_QUALITY_HOLDS_BRANCH: QualityReadStatement = QualityReadStatement {
    kind: RD_EXEC_METRIC_QUALITY_HOLDS_BRANCH,
    sql: SQL_EXEC_METRIC_QUALITY_HOLDS_BRANCH,
    bind_count: 3,
};

const READ_EXEC_METRIC_QUALITY_RELEASES_MONTH: QualityReadStatement = QualityReadStatement {
    kind: RD_EXEC_METRIC_QUALITY_RELEASES_MONTH,
    sql: SQL_EXEC_METRIC_QUALITY_RELEASES_MONTH,
    bind_count: 5,
};

const READ_EXEC_METRIC_QUALITY_RELEASES_STATUS: QualityReadStatement = QualityReadStatement {
    kind: RD_EXEC_METRIC_QUALITY_RELEASES_STATUS,
    sql: SQL_EXEC_METRIC_QUALITY_RELEASES_STATUS,
    bind_count: 5,
};

const READ_EXEC_METRIC_QUALITY_RELEASES_BRANCH: QualityReadStatement = QualityReadStatement {
    kind: RD_EXEC_METRIC_QUALITY_RELEASES_BRANCH,
    sql: SQL_EXEC_METRIC_QUALITY_RELEASES_BRANCH,
    bind_count: 5,
};

const READ_EXEC_METRIC_QUALITY_RELEASES_RELEASED: QualityReadStatement = QualityReadStatement {
    kind: RD_EXEC_METRIC_QUALITY_RELEASES_RELEASED,
    sql: SQL_EXEC_METRIC_QUALITY_RELEASES_RELEASED,
    bind_count: 5,
};

const READ_EXEC_METRIC_INSPECTION_PASS_RATE_DEFAULT: QualityReadStatement = QualityReadStatement {
    kind: RD_EXEC_METRIC_INSPECTION_PASS_RATE_DEFAULT,
    sql: SQL_EXEC_METRIC_INSPECTION_PASS_RATE_DEFAULT,
    bind_count: 5,
};

const READ_EXEC_METRIC_INSPECTION_PASS_RATE_MONTH: QualityReadStatement = QualityReadStatement {
    kind: RD_EXEC_METRIC_INSPECTION_PASS_RATE_MONTH,
    sql: SQL_EXEC_METRIC_INSPECTION_PASS_RATE_MONTH,
    bind_count: 5,
};

const READ_EXEC_METRIC_INSPECTION_PASS_RATE_BRANCH: QualityReadStatement = QualityReadStatement {
    kind: RD_EXEC_METRIC_INSPECTION_PASS_RATE_BRANCH,
    sql: SQL_EXEC_METRIC_INSPECTION_PASS_RATE_BRANCH,
    bind_count: 5,
};

const READ_EXEC_EVIDENCE_QUALITY_HOLDS_DEFAULT: QualityReadStatement = QualityReadStatement {
    kind: RD_EXEC_EVIDENCE_QUALITY_HOLDS_DEFAULT,
    sql: SQL_EXEC_EVIDENCE_QUALITY_HOLDS_DEFAULT,
    bind_count: 4,
};

const READ_EXEC_EVIDENCE_QUALITY_HOLDS_CURSOR: QualityReadStatement = QualityReadStatement {
    kind: RD_EXEC_EVIDENCE_QUALITY_HOLDS_CURSOR,
    sql: SQL_EXEC_EVIDENCE_QUALITY_HOLDS_CURSOR,
    bind_count: 6,
};

const READ_EXEC_EVIDENCE_QUALITY_HOLDS_QUERY: QualityReadStatement = QualityReadStatement {
    kind: RD_EXEC_EVIDENCE_QUALITY_HOLDS_QUERY,
    sql: SQL_EXEC_EVIDENCE_QUALITY_HOLDS_QUERY,
    bind_count: 6,
};

const READ_EXEC_EVIDENCE_QUALITY_HOLDS_QUERY_CURSOR: QualityReadStatement = QualityReadStatement {
    kind: RD_EXEC_EVIDENCE_QUALITY_HOLDS_QUERY_CURSOR,
    sql: SQL_EXEC_EVIDENCE_QUALITY_HOLDS_QUERY_CURSOR,
    bind_count: 8,
};

const READ_EXEC_EVIDENCE_QUALITY_RELEASES_DEFAULT: QualityReadStatement = QualityReadStatement {
    kind: RD_EXEC_EVIDENCE_QUALITY_RELEASES_DEFAULT,
    sql: SQL_EXEC_EVIDENCE_QUALITY_RELEASES_DEFAULT,
    bind_count: 6,
};

const READ_EXEC_EVIDENCE_QUALITY_RELEASES_CURSOR: QualityReadStatement = QualityReadStatement {
    kind: RD_EXEC_EVIDENCE_QUALITY_RELEASES_CURSOR,
    sql: SQL_EXEC_EVIDENCE_QUALITY_RELEASES_CURSOR,
    bind_count: 8,
};

const READ_EXEC_EVIDENCE_QUALITY_RELEASES_QUERY: QualityReadStatement = QualityReadStatement {
    kind: RD_EXEC_EVIDENCE_QUALITY_RELEASES_QUERY,
    sql: SQL_EXEC_EVIDENCE_QUALITY_RELEASES_QUERY,
    bind_count: 8,
};

const READ_EXEC_EVIDENCE_QUALITY_RELEASES_QUERY_CURSOR: QualityReadStatement = QualityReadStatement {
    kind: RD_EXEC_EVIDENCE_QUALITY_RELEASES_QUERY_CURSOR,
    sql: SQL_EXEC_EVIDENCE_QUALITY_RELEASES_QUERY_CURSOR,
    bind_count: 10,
};

const READ_CALENDAR_QUALITY_FACTS_OPEN: QualityReadStatement = QualityReadStatement {
    kind: RD_CALENDAR_QUALITY_FACTS_OPEN,
    sql: SQL_CALENDAR_QUALITY_FACTS_OPEN,
    bind_count: 14,
};

const READ_CALENDAR_QUALITY_FACTS_ENFORCED: QualityReadStatement = QualityReadStatement {
    kind: RD_CALENDAR_QUALITY_FACTS_ENFORCED,
    sql: SQL_CALENDAR_QUALITY_FACTS_ENFORCED,
    bind_count: 17,
};

const READ_SUPPLY_PACKAGE_OBLIGATIONS: QualityReadStatement = QualityReadStatement {
    kind: RD_SUPPLY_PACKAGE_OBLIGATIONS,
    sql: SQL_SUPPLY_PACKAGE_OBLIGATIONS,
    bind_count: 2,
};

const READ_ATTACHMENT_READ_CURRENT_SCOPE_PLAIN: QualityReadStatement = QualityReadStatement {
    kind: RD_ATTACHMENT_READ_CURRENT_SCOPE_PLAIN,
    sql: SQL_ATTACHMENT_READ_CURRENT_SCOPE_PLAIN,
    bind_count: 19,
};

const READ_ATTACHMENT_READ_CURRENT_SCOPE_AUTHORITY: QualityReadStatement = QualityReadStatement {
    kind: RD_ATTACHMENT_READ_CURRENT_SCOPE_AUTHORITY,
    sql: SQL_ATTACHMENT_READ_CURRENT_SCOPE_AUTHORITY,
    bind_count: 25,
};

const READ_ATTACHMENT_READ_CURRENT_SCOPE_HRSEAT: QualityReadStatement = QualityReadStatement {
    kind: RD_ATTACHMENT_READ_CURRENT_SCOPE_HRSEAT,
    sql: SQL_ATTACHMENT_READ_CURRENT_SCOPE_HRSEAT,
    bind_count: 23,
};

const READ_ATTACHMENT_READ_CURRENT_SCOPE_AUTHORITY_HRSEAT: QualityReadStatement = QualityReadStatement {
    kind: RD_ATTACHMENT_READ_CURRENT_SCOPE_AUTHORITY_HRSEAT,
    sql: SQL_ATTACHMENT_READ_CURRENT_SCOPE_AUTHORITY_HRSEAT,
    bind_count: 29,
};

const READ_ATTACHMENT_SPEC_VERSION_STEP: QualityReadStatement = QualityReadStatement {
    kind: RD_ATTACHMENT_SPEC_VERSION_STEP,
    sql: SQL_ATTACHMENT_SPEC_VERSION_STEP,
    bind_count: 3,
};

const READ_ATTACHMENT_PURCHASE_GUARD_HOLD_INSPECT: QualityReadStatement = QualityReadStatement {
    kind: RD_ATTACHMENT_PURCHASE_GUARD_HOLD_INSPECT,
    sql: SQL_ATTACHMENT_PURCHASE_GUARD_HOLD_INSPECT,
    bind_count: 12,
};

const READ_ATTACHMENT_PURCHASE_GUARD_HOLD_RELEASE: QualityReadStatement = QualityReadStatement {
    kind: RD_ATTACHMENT_PURCHASE_GUARD_HOLD_RELEASE,
    sql: SQL_ATTACHMENT_PURCHASE_GUARD_HOLD_RELEASE,
    bind_count: 12,
};

const READ_ATTACHMENT_PURCHASE_GUARD_HOLD_HOLD: QualityReadStatement = QualityReadStatement {
    kind: RD_ATTACHMENT_PURCHASE_GUARD_HOLD_HOLD,
    sql: SQL_ATTACHMENT_PURCHASE_GUARD_HOLD_HOLD,
    bind_count: 12,
};

const READ_ATTACHMENT_PURCHASE_GUARD_SPEC_RELEASE: QualityReadStatement = QualityReadStatement {
    kind: RD_ATTACHMENT_PURCHASE_GUARD_SPEC_RELEASE,
    sql: SQL_ATTACHMENT_PURCHASE_GUARD_SPEC_RELEASE,
    bind_count: 12,
};

const READ_RECORD_SOURCE_VISIBLE_STAFF: QualityReadStatement = QualityReadStatement {
    kind: RD_RECORD_SOURCE_VISIBLE_STAFF,
    sql: SQL_RECORD_SOURCE_VISIBLE_STAFF,
    bind_count: 5,
};

const READ_RECORD_SOURCE_VISIBLE_INBOX: QualityReadStatement = QualityReadStatement {
    kind: RD_RECORD_SOURCE_VISIBLE_INBOX,
    sql: SQL_RECORD_SOURCE_VISIBLE_INBOX,
    bind_count: 5,
};

const READ_RECORD_SOURCE_VISIBLE_RECORDS: QualityReadStatement = QualityReadStatement {
    kind: RD_RECORD_SOURCE_VISIBLE_RECORDS,
    sql: SQL_RECORD_SOURCE_VISIBLE_RECORDS,
    bind_count: 5,
};

const READ_RECORD_SOURCE_RELEVANT_RECORDS: QualityReadStatement = QualityReadStatement {
    kind: RD_RECORD_SOURCE_RELEVANT_RECORDS,
    sql: SQL_RECORD_SOURCE_RELEVANT_RECORDS,
    bind_count: 0,
};

const READ_RECORD_SOURCE_RELEVANT_STAFF: QualityReadStatement = QualityReadStatement {
    kind: RD_RECORD_SOURCE_RELEVANT_STAFF,
    sql: SQL_RECORD_SOURCE_RELEVANT_STAFF,
    bind_count: 0,
};

const READ_RECORD_SOURCE_RELEVANT_INBOX: QualityReadStatement = QualityReadStatement {
    kind: RD_RECORD_SOURCE_RELEVANT_INBOX,
    sql: SQL_RECORD_SOURCE_RELEVANT_INBOX,
    bind_count: 0,
};


const READ_CUSTOMER_RETURN_ACTIVE_SPEC: QualityReadStatement = QualityReadStatement {
    kind: RD_CUSTOMER_RETURN_ACTIVE_SPEC,
    sql: SQL_CUSTOMER_RETURN_ACTIVE_SPEC,
    bind_count: 2,
};

const READ_CUSTOMER_RETURN_HOLD_SPEC_GUARD: QualityReadStatement = QualityReadStatement {
    kind: RD_CUSTOMER_RETURN_HOLD_SPEC_GUARD,
    sql: SQL_CUSTOMER_RETURN_HOLD_SPEC_GUARD,
    bind_count: 4,
};

const READ_CUSTOMER_RETURN_HOLD_INSERT: QualityReadStatement = QualityReadStatement {
    kind: RD_CUSTOMER_RETURN_HOLD_INSERT,
    sql: SQL_CUSTOMER_RETURN_HOLD_INSERT,
    bind_count: 16,
};

const READ_CUSTOMER_RETURN_HOLD_NOTIFICATION: QualityReadStatement = QualityReadStatement {
    kind: RD_CUSTOMER_RETURN_HOLD_NOTIFICATION,
    sql: SQL_CUSTOMER_RETURN_HOLD_NOTIFICATION,
    bind_count: 2,
};

/// Resolve one transaction-bound plan kind. The caller executes the returned
/// statement on its own already-open unit, so the caller's uncommitted state
/// and locks stay visible. No SQL is accepted from the wire.
pub fn plan_statement(kind: &str) -> Option<&'static QualityReadStatement> {
    match kind {
        RD_ATTACH_SPEC_CAS => Some(&READ_ATTACH_SPEC_CAS),
        RD_ATTACHMENT_DESCRIPTOR => Some(&READ_ATTACHMENT_DESCRIPTOR),
        RD_LEGACY_ATTACHMENT_SCOPE => Some(&READ_LEGACY_ATTACHMENT_SCOPE),
        RD_ATTACHMENT_SPEC_SCOPE => Some(&READ_ATTACHMENT_SPEC_SCOPE),
        RD_HOLD_SOURCE => Some(&READ_HOLD_SOURCE),
        RD_HOLD_SOURCE_ROOT => Some(&READ_HOLD_SOURCE_ROOT),
        RD_CURRENT_SCOPE => Some(&READ_CURRENT_SCOPE),
        RD_PRODUCT_ENTRY_SOURCE => Some(&READ_PRODUCT_ENTRY_SOURCE),
        RD_ALERTS => Some(&READ_ALERTS),
        RD_ATTACHMENT_PURCHASE_HOLD_SOURCE => Some(&READ_ATTACHMENT_PURCHASE_HOLD_SOURCE),
        RD_ATTACHMENT_PURCHASE_SPEC_SOURCE => Some(&READ_ATTACHMENT_PURCHASE_SPEC_SOURCE),
        RD_PURCHASE_SOURCE_ROWS => Some(&READ_PURCHASE_SOURCE_ROWS),
        RD_ATTACHMENT_IMAGE_HOLD => Some(&READ_ATTACHMENT_IMAGE_HOLD),
        RD_ATTACHMENT_IMAGE_SPEC => Some(&READ_ATTACHMENT_IMAGE_SPEC),
        RD_HOLD_EVIDENCE_PARENT => Some(&READ_HOLD_EVIDENCE_PARENT),
        RD_INSPECTION_EVIDENCE => Some(&READ_INSPECTION_EVIDENCE),
        RD_MANUFACTURING_OBLIGATIONS => Some(&READ_MANUFACTURING_OBLIGATIONS),
        RD_EXEC_METRIC_QUALITY_HOLDS_DEFAULT => Some(&READ_EXEC_METRIC_QUALITY_HOLDS_DEFAULT),
        RD_EXEC_METRIC_QUALITY_HOLDS_MONTH => Some(&READ_EXEC_METRIC_QUALITY_HOLDS_MONTH),
        RD_EXEC_METRIC_QUALITY_HOLDS_BRANCH => Some(&READ_EXEC_METRIC_QUALITY_HOLDS_BRANCH),
        RD_EXEC_METRIC_QUALITY_RELEASES_MONTH => Some(&READ_EXEC_METRIC_QUALITY_RELEASES_MONTH),
        RD_EXEC_METRIC_QUALITY_RELEASES_STATUS => Some(&READ_EXEC_METRIC_QUALITY_RELEASES_STATUS),
        RD_EXEC_METRIC_QUALITY_RELEASES_BRANCH => Some(&READ_EXEC_METRIC_QUALITY_RELEASES_BRANCH),
        RD_EXEC_METRIC_QUALITY_RELEASES_RELEASED => Some(&READ_EXEC_METRIC_QUALITY_RELEASES_RELEASED),
        RD_EXEC_METRIC_INSPECTION_PASS_RATE_DEFAULT => Some(&READ_EXEC_METRIC_INSPECTION_PASS_RATE_DEFAULT),
        RD_EXEC_METRIC_INSPECTION_PASS_RATE_MONTH => Some(&READ_EXEC_METRIC_INSPECTION_PASS_RATE_MONTH),
        RD_EXEC_METRIC_INSPECTION_PASS_RATE_BRANCH => Some(&READ_EXEC_METRIC_INSPECTION_PASS_RATE_BRANCH),
        RD_EXEC_EVIDENCE_QUALITY_HOLDS_DEFAULT => Some(&READ_EXEC_EVIDENCE_QUALITY_HOLDS_DEFAULT),
        RD_EXEC_EVIDENCE_QUALITY_HOLDS_CURSOR => Some(&READ_EXEC_EVIDENCE_QUALITY_HOLDS_CURSOR),
        RD_EXEC_EVIDENCE_QUALITY_HOLDS_QUERY => Some(&READ_EXEC_EVIDENCE_QUALITY_HOLDS_QUERY),
        RD_EXEC_EVIDENCE_QUALITY_HOLDS_QUERY_CURSOR => Some(&READ_EXEC_EVIDENCE_QUALITY_HOLDS_QUERY_CURSOR),
        RD_EXEC_EVIDENCE_QUALITY_RELEASES_DEFAULT => Some(&READ_EXEC_EVIDENCE_QUALITY_RELEASES_DEFAULT),
        RD_EXEC_EVIDENCE_QUALITY_RELEASES_CURSOR => Some(&READ_EXEC_EVIDENCE_QUALITY_RELEASES_CURSOR),
        RD_EXEC_EVIDENCE_QUALITY_RELEASES_QUERY => Some(&READ_EXEC_EVIDENCE_QUALITY_RELEASES_QUERY),
        RD_EXEC_EVIDENCE_QUALITY_RELEASES_QUERY_CURSOR => Some(&READ_EXEC_EVIDENCE_QUALITY_RELEASES_QUERY_CURSOR),
        RD_CALENDAR_QUALITY_FACTS_OPEN => Some(&READ_CALENDAR_QUALITY_FACTS_OPEN),
        RD_CALENDAR_QUALITY_FACTS_ENFORCED => Some(&READ_CALENDAR_QUALITY_FACTS_ENFORCED),
        RD_SUPPLY_PACKAGE_OBLIGATIONS => Some(&READ_SUPPLY_PACKAGE_OBLIGATIONS),
        RD_ATTACHMENT_READ_CURRENT_SCOPE_PLAIN => Some(&READ_ATTACHMENT_READ_CURRENT_SCOPE_PLAIN),
        RD_ATTACHMENT_READ_CURRENT_SCOPE_AUTHORITY => Some(&READ_ATTACHMENT_READ_CURRENT_SCOPE_AUTHORITY),
        RD_ATTACHMENT_READ_CURRENT_SCOPE_HRSEAT => Some(&READ_ATTACHMENT_READ_CURRENT_SCOPE_HRSEAT),
        RD_ATTACHMENT_READ_CURRENT_SCOPE_AUTHORITY_HRSEAT => Some(&READ_ATTACHMENT_READ_CURRENT_SCOPE_AUTHORITY_HRSEAT),
        RD_ATTACHMENT_SPEC_VERSION_STEP => Some(&READ_ATTACHMENT_SPEC_VERSION_STEP),
        RD_ATTACHMENT_PURCHASE_GUARD_HOLD_INSPECT => Some(&READ_ATTACHMENT_PURCHASE_GUARD_HOLD_INSPECT),
        RD_ATTACHMENT_PURCHASE_GUARD_HOLD_RELEASE => Some(&READ_ATTACHMENT_PURCHASE_GUARD_HOLD_RELEASE),
        RD_ATTACHMENT_PURCHASE_GUARD_HOLD_HOLD => Some(&READ_ATTACHMENT_PURCHASE_GUARD_HOLD_HOLD),
        RD_ATTACHMENT_PURCHASE_GUARD_SPEC_RELEASE => Some(&READ_ATTACHMENT_PURCHASE_GUARD_SPEC_RELEASE),
        RD_RECORD_SOURCE_VISIBLE_STAFF => Some(&READ_RECORD_SOURCE_VISIBLE_STAFF),
        RD_RECORD_SOURCE_VISIBLE_INBOX => Some(&READ_RECORD_SOURCE_VISIBLE_INBOX),
        RD_RECORD_SOURCE_VISIBLE_RECORDS => Some(&READ_RECORD_SOURCE_VISIBLE_RECORDS),
        RD_RECORD_SOURCE_RELEVANT_RECORDS => Some(&READ_RECORD_SOURCE_RELEVANT_RECORDS),
        RD_RECORD_SOURCE_RELEVANT_STAFF => Some(&READ_RECORD_SOURCE_RELEVANT_STAFF),
        RD_RECORD_SOURCE_RELEVANT_INBOX => Some(&READ_RECORD_SOURCE_RELEVANT_INBOX),
        RD_CUSTOMER_RETURN_ACTIVE_SPEC => Some(&READ_CUSTOMER_RETURN_ACTIVE_SPEC),
        RD_CUSTOMER_RETURN_HOLD_SPEC_GUARD => Some(&READ_CUSTOMER_RETURN_HOLD_SPEC_GUARD),
        RD_CUSTOMER_RETURN_HOLD_INSERT => Some(&READ_CUSTOMER_RETURN_HOLD_INSERT),
        RD_CUSTOMER_RETURN_HOLD_NOTIFICATION => Some(&READ_CUSTOMER_RETURN_HOLD_NOTIFICATION),
        _ => None,
    }
}

pub fn read_plan_statement(kind: &str) -> Option<&'static QualityReadStatement> {
    if matches!(
        kind,
        RD_RECORD_SOURCE_RELEVANT_RECORDS
            | RD_RECORD_SOURCE_RELEVANT_STAFF
            | RD_RECORD_SOURCE_RELEVANT_INBOX
    ) {
        return None;
    }
    let statement = plan_statement(kind)?;
    let head = statement.sql.trim_start().to_ascii_uppercase();
    if head.starts_with("INSERT") || head.starts_with("UPDATE") || head.starts_with("DELETE") {
        return None;
    }
    Some(statement)
}

/// Resolve one committed data kind. The owner executes the returned statement
/// on the registered Holding pool and returns the typed rows; the statement
/// text never reaches a TypeScript caller.
pub fn data_statement(kind: &str) -> Option<&'static QualityReadStatement> {
    match kind {
        RD_ALERT_HOLD_ID => Some(&READ_ALERT_HOLD_ID),
        RD_HOLD_EXISTS => Some(&READ_HOLD_EXISTS),
        RD_SPEC_EXISTS => Some(&READ_SPEC_EXISTS),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn planned(kind: &str, sql: &str, binds: usize) {
        let plan = plan_statement(kind).expect("registered plan read kind");
        assert_eq!(plan.kind, kind);
        assert_eq!(plan.sql, sql);
        assert_eq!(plan.bind_count, binds);
        assert_eq!(plan.sql.matches('?').count(), plan.bind_count);
        assert!(
            plan.sql.contains("FROM inventory_quality_")
        );
        assert!(!plan.sql.contains("FOR UPDATE"));
        assert!(!plan.sql.contains("LOCK "));
    }

    fn committed(kind: &str, sql: &str, binds: usize) {
        let read = data_statement(kind).expect("registered data read kind");
        assert_eq!(read.kind, kind);
        assert_eq!(read.sql, sql);
        assert_eq!(read.bind_count, binds);
        assert_eq!(read.sql.matches('?').count(), read.bind_count);
        assert!(read.sql.contains("FROM inventory_quality_"));
        assert!(!read.sql.contains("FOR UPDATE"));
        assert!(!read.sql.contains("LOCK "));
    }

    #[test]
    fn committed_alert_hold_id_read_is_exact() {
        committed(RD_ALERT_HOLD_ID, SQL_ALERT_HOLD_ID, 2);
        assert!(SQL_ALERT_HOLD_ID.starts_with("SELECT a.hold_id FROM "));
        assert!(SQL_ALERT_HOLD_ID.contains("h.company_id=?"));
        assert!(!SQL_ALERT_HOLD_ID.contains("branch_id"));
    }

    #[test]
    fn hold_and_spec_existence_read_plans_are_exact() {
        committed(RD_HOLD_EXISTS, SQL_HOLD_EXISTS, 2);
        committed(RD_SPEC_EXISTS, SQL_SPEC_EXISTS, 2);
        for sql in [SQL_HOLD_EXISTS, SQL_SPEC_EXISTS] {
            assert!(sql.starts_with("SELECT 1 FROM "));
            assert!(sql.contains("company_id=?"));
            assert!(!sql.contains("branch_id"));
            assert!(!sql.contains(" IN ("));
        }
    }

    #[test]
    fn read_plan_surface_excludes_writes_fragments_and_data_kinds() {
        for kind in [
            RD_ATTACHMENT_SPEC_VERSION_STEP,
            RD_CUSTOMER_RETURN_HOLD_SPEC_GUARD,
            RD_CUSTOMER_RETURN_HOLD_INSERT,
            RD_CUSTOMER_RETURN_HOLD_NOTIFICATION,
            RD_RECORD_SOURCE_RELEVANT_RECORDS,
            RD_RECORD_SOURCE_RELEVANT_STAFF,
            RD_RECORD_SOURCE_RELEVANT_INBOX,
            RD_ALERT_HOLD_ID,
            RD_HOLD_EXISTS,
            RD_SPEC_EXISTS,
        ] {
            assert!(read_plan_statement(kind).is_none(), "{kind}");
            assert!(plan_statement(kind).is_some() || data_statement(kind).is_some(), "{kind}");
        }
        assert!(read_plan_statement("quality_rd_missing").is_none());
        for kind in [
            RD_ATTACH_SPEC_CAS,
            RD_ATTACHMENT_DESCRIPTOR,
            RD_LEGACY_ATTACHMENT_SCOPE,
            RD_HOLD_SOURCE,
            RD_CURRENT_SCOPE,
            RD_ALERTS,
            RD_CUSTOMER_RETURN_ACTIVE_SPEC,
        ] {
            let statement = read_plan_statement(kind).expect("read surface kind");
            assert_eq!(statement.kind, kind);
            let head = statement.sql.trim_start().to_ascii_uppercase();
            assert!(!head.starts_with("INSERT"), "{kind}");
            assert!(!head.starts_with("UPDATE"), "{kind}");
            assert!(!head.starts_with("DELETE"), "{kind}");
        }
    }

    #[test]
    fn owner_tail_plan_kinds_are_closed_and_byte_exact() {
        use sha2::{Digest, Sha256};
        let cases = [
            (RD_HOLD_SOURCE, 4, "6101e5c7e1152956bb540e3cff88b2212fb83d51c4518b564600ed5ebe070ac5"),
            (RD_HOLD_SOURCE_ROOT, 2, "66e4a0ed5e01f0ce3f6c4bb59b52c8b412cce129c5cc7224ddb76969444f4306"),
            (RD_CURRENT_SCOPE, 5, "7ce3d042c246ab1f8b94d61963693825b9070dfa494077117b9c1b4d043ac50b"),
            (RD_PRODUCT_ENTRY_SOURCE, 9, "ee7f6d92d4ef4feca6f073fe7df052f6fc8133cfdc8a140887c42511946c83e0"),
            (RD_ALERTS, 4, "a4a995ef8f76d4d41ed4f43d47c1eb1bae7b62499d0d8a66b306e0ecd4b26303"),
            (RD_ATTACHMENT_PURCHASE_HOLD_SOURCE, 2, "f43a021c4b9060f771b29a1cadb1bbad90af03415271922c094f1d32a372937e"),
            (RD_ATTACHMENT_PURCHASE_SPEC_SOURCE, 2, "accb851cd449aaa9bfef339b2a1e8961473f1d46a849fa5f2e6818dc2f72b4e5"),
            (RD_PURCHASE_SOURCE_ROWS, 0, "f161074e50938ee151471ba5e865d661e8e6dd9cb9017ff563d4eeea283f3c71"),
            (RD_ATTACHMENT_IMAGE_HOLD, 2, "8dcbc9c41d8805a6b73622deb7143670048cca85a838be523258088c1bb166ef"),
            (RD_ATTACHMENT_IMAGE_SPEC, 2, "5ad8b9057e3775b62dfd2d162c9ad25d167a880f697536456d80e62d522f7841"),
            (RD_HOLD_EVIDENCE_PARENT, 6, "1a0d9d195e9e48cfd1fb875f4c80bbc432ac6e4605f49608168ed1b6acd0e624"),
            (RD_INSPECTION_EVIDENCE, 7, "4dda854f2c22bb34a9f235321df42601d7a64c19fcad35a42267d4bbcd3f3445"),
            (RD_MANUFACTURING_OBLIGATIONS, 2, "11d6cfccc4d33e43988c03553971a140931c95f11dc4fbb4e27e07d1c9be8034"),
        ];
        for (kind, binds, hash) in cases {
            let plan = plan_statement(kind).expect("registered plan kind");
            assert_eq!(plan.kind, kind);
            assert_eq!(plan.bind_count, binds, "{kind}");
            assert_eq!(plan.sql.matches('?').count(), binds, "{kind}");
            assert!(!plan.sql.contains("FOR UPDATE"), "{kind}");
            assert!(!plan.sql.contains("LOCK "), "{kind}");
            assert!(!plan.sql.contains(';'), "{kind}");
            assert!(data_statement(kind).is_none(), "{kind}");
            assert_eq!(format!("{:x}", Sha256::digest(plan.sql.as_bytes())), hash, "{kind}");
        }
        assert!(plan_statement("quality_rd_attach_hold_cas").is_none());
        planned(RD_ATTACH_SPEC_CAS, SQL_ATTACH_SPEC_CAS, 3);
        assert!(SQL_ATTACH_SPEC_CAS.starts_with("EXISTS(SELECT 1 FROM "));
        assert!(SQL_ATTACH_SPEC_CAS.ends_with(" WHERE id=? AND company_id=? AND version=?)"));
    }

    #[test]
    fn attachment_descriptor_read_plan_is_exact() {
        planned(RD_ATTACHMENT_DESCRIPTOR, SQL_ATTACHMENT_DESCRIPTOR, 2);
        assert!(SQL_ATTACHMENT_DESCRIPTOR.starts_with("SELECT CASE WHEN octet_length(company_id)"));
        assert!(
            SQL_ATTACHMENT_DESCRIPTOR.contains("NULL::text department_id,version::bigint version")
        );
        assert!(SQL_ATTACHMENT_DESCRIPTOR
            .ends_with("FROM inventory_quality_holds WHERE id=? AND company_id=?"));
        assert_eq!(
            SQL_ATTACHMENT_DESCRIPTOR,
            crate::adapters::attachment_descriptor::DESCRIPTOR_CAPTURE_SQL
                .replace("$1", "?")
                .replace("$2", "?")
        );
    }

    #[test]
    fn attachment_owner_scope_read_plans_are_exact() {
        planned(RD_LEGACY_ATTACHMENT_SCOPE, SQL_LEGACY_ATTACHMENT_SCOPE, 1);
        planned(RD_ATTACHMENT_SPEC_SCOPE, SQL_ATTACHMENT_SPEC_SCOPE, 2);
        assert_eq!(
            SQL_LEGACY_ATTACHMENT_SCOPE,
            "SELECT company_id,branch_id branch_id,NULL department_id,version FROM inventory_quality_holds WHERE id=?"
        );
        assert_eq!(
            SQL_ATTACHMENT_SPEC_SCOPE,
            "SELECT company_id,NULL::text branch_id,NULL::text department_id,version FROM inventory_quality_specs WHERE id=? AND company_id=?"
        );
    }

    #[test]
    fn committed_kinds_never_expose_a_statement_to_the_plan_route() {
        for kind in [RD_ALERT_HOLD_ID, RD_HOLD_EXISTS, RD_SPEC_EXISTS] {
            assert!(plan_statement(kind).is_none());
            assert!(data_statement(kind).is_some());
        }
        for kind in [
            RD_ATTACH_SPEC_CAS,
            RD_ATTACHMENT_DESCRIPTOR,
            RD_ATTACHMENT_SPEC_SCOPE,
            RD_LEGACY_ATTACHMENT_SCOPE,
        ] {
            assert!(plan_statement(kind).is_some());
            assert!(data_statement(kind).is_none());
        }
    }


    #[test]
    fn executive_metric_reads_are_exact() {
        use sha2::{Digest, Sha256};
        let cases = [
            (RD_EXEC_METRIC_QUALITY_HOLDS_DEFAULT, 3, "e535be71c722d722f8fec476d36872be45de99a7c955e5f194ed828c7d99904d"),
            (RD_EXEC_METRIC_QUALITY_HOLDS_MONTH, 3, "594883c83cf3a449f42ca43443c1ba1a68a0dd008d0d494f37d4d9fdb623f7f3"),
            (RD_EXEC_METRIC_QUALITY_HOLDS_BRANCH, 3, "f59010699495126b28aa1b626306a488cbde98b3f4ef0c1e75f9b3141e6e52a9"),
            (RD_EXEC_METRIC_QUALITY_RELEASES_MONTH, 5, "78ae80388c2af4a0c22404469518ab35525bca48186d614a7aeb16d8cfd3ef55"),
            (RD_EXEC_METRIC_QUALITY_RELEASES_STATUS, 5, "5a10255d336c6c70f14ce0a3fca7d54bf2ee89eb542692b443d97c1fa5d60f9c"),
            (RD_EXEC_METRIC_QUALITY_RELEASES_BRANCH, 5, "67ca1aac235925d569103fa60d43157697b24565623007a48c2983ee746164fa"),
            (RD_EXEC_METRIC_QUALITY_RELEASES_RELEASED, 5, "fbb38f9f2ac09cd11ba72590cf0ba9169079cf5c811e7fa8d6b3af15e87ec1f9"),
            (RD_EXEC_METRIC_INSPECTION_PASS_RATE_DEFAULT, 5, "69c4315ed4d9bc7ecc5343d685be7d49a4e770576cd2970fd8da5e4071ec4b3f"),
            (RD_EXEC_METRIC_INSPECTION_PASS_RATE_MONTH, 5, "50f158e2b40ec11ad33fa2532dd19170c6a2cfa94a65cc8a977a9bac5068e08b"),
            (RD_EXEC_METRIC_INSPECTION_PASS_RATE_BRANCH, 5, "1e873eeeab855e95072569b982a3893a00a5f522da8805c94973adc87d819090"),
        ];
        for (kind, binds, hash) in cases {
            let plan = plan_statement(kind).expect("registered executive metric plan kind");
            assert_eq!(plan.kind, kind);
            assert_eq!(plan.bind_count, binds, "{kind}");
            assert_eq!(plan.sql.matches('?').count(), binds, "{kind}");
            assert!(plan.sql.starts_with("SELECT "), "{kind}");
            assert!(!plan.sql.contains("FOR UPDATE"), "{kind}");
            assert!(!plan.sql.contains("LOCK "), "{kind}");
            assert!(!plan.sql.contains(';'), "{kind}");
            assert!(data_statement(kind).is_none(), "{kind}");
            assert_eq!(format!("{:x}", Sha256::digest(plan.sql.as_bytes())), hash, "{kind}");
        }
        assert!(plan_statement("quality_rd_exec_metric_quality_holds_missing").is_none());
    }


    #[test]
    fn executive_evidence_search_reads_are_exact() {
        use sha2::{Digest, Sha256};
        let cases = [
            (RD_EXEC_EVIDENCE_QUALITY_HOLDS_DEFAULT, 4, "c7b3a912bef6ea23874db1bd8f0726d1998a8b832ce3e1de7216081170e03f2f"),
            (RD_EXEC_EVIDENCE_QUALITY_HOLDS_CURSOR, 6, "4431f3c52c85e125470821a462adaf86d0c3bd589d4b4fb667080c9f3513dc0f"),
            (RD_EXEC_EVIDENCE_QUALITY_HOLDS_QUERY, 6, "5c6b932fe28f3f8cd749868f8776ef54b68946e42afeff3bd29f9da96526e1f5"),
            (RD_EXEC_EVIDENCE_QUALITY_HOLDS_QUERY_CURSOR, 8, "e3adbd926700c5c591ac57b33a78c0e72113bb0f0883ede61a61962971c38237"),
            (RD_EXEC_EVIDENCE_QUALITY_RELEASES_DEFAULT, 6, "bf6b73e4c01b7609622ff14ecd601af48be17cd052620ffba530efd94621c166"),
            (RD_EXEC_EVIDENCE_QUALITY_RELEASES_CURSOR, 8, "129df5b6468d71e6f4ee22b6cbe073a7d1b912be34194b4b7ec2dffe43bfa1ef"),
            (RD_EXEC_EVIDENCE_QUALITY_RELEASES_QUERY, 8, "fd9c011c05c86888725de17b29683fbe4163c47da8befca58d060bb3e3747f9c"),
            (RD_EXEC_EVIDENCE_QUALITY_RELEASES_QUERY_CURSOR, 10, "eadc44f409a738d162e82158e9ee8fccb39a1524676a6aa55534042ed39edc9d"),
        ];
        for (kind, binds, hash) in cases {
            let plan = plan_statement(kind).expect("registered executive evidence plan kind");
            assert_eq!(plan.kind, kind);
            assert_eq!(plan.bind_count, binds, "{kind}");
            assert_eq!(plan.sql.matches('?').count(), binds, "{kind}");
            assert!(plan.sql.starts_with("SELECT h.id,h.id hold_id,"), "{kind}");
            assert!(!plan.sql.contains("FOR UPDATE"), "{kind}");
            assert!(!plan.sql.contains("LOCK "), "{kind}");
            assert!(!plan.sql.contains(';'), "{kind}");
            assert!(data_statement(kind).is_none(), "{kind}");
            assert_eq!(format!("{:x}", Sha256::digest(plan.sql.as_bytes())), hash, "{kind}");
        }
        assert!(plan_statement("quality_rd_exec_evidence_quality_holds_missing").is_none());
    }


    #[test]
    fn calendar_quality_facts_reads_are_exact() {
        use sha2::{Digest, Sha256};
        let cases = [
            (RD_CALENDAR_QUALITY_FACTS_OPEN, 14, "a9f68806a94d73bd8346040be758e06c707f16533d2d0f1c14b2466b8e30d479"),
            (RD_CALENDAR_QUALITY_FACTS_ENFORCED, 17, "2d7b85d4db77cbcd32bb978f0442306ce4aa094c46354c2cac0dbb270873a86f"),
        ];
        for (kind, binds, hash) in cases {
            let plan = plan_statement(kind).expect("registered calendar facts plan kind");
            assert_eq!(plan.kind, kind);
            assert_eq!(plan.bind_count, binds, "{kind}");
            assert_eq!(plan.sql.matches('?').count(), binds, "{kind}");
            assert!(plan.sql.contains("FROM inventory_quality_holds h JOIN ("), "{kind}");
            assert!(plan.sql.ends_with("ORDER BY h.id LIMIT ?"), "{kind}");
            assert!(!plan.sql.contains("FOR UPDATE"), "{kind}");
            assert!(!plan.sql.contains("LOCK "), "{kind}");
            assert!(!plan.sql.contains(';'), "{kind}");
            assert!(data_statement(kind).is_none(), "{kind}");
            assert_eq!(format!("{:x}", Sha256::digest(plan.sql.as_bytes())), hash, "{kind}");
        }
        assert!(SQL_CALENDAR_QUALITY_FACTS_ENFORCED.starts_with("WITH quality_calendar_clock AS MATERIALIZED "));
        assert!(SQL_CALENDAR_QUALITY_FACTS_ENFORCED.contains("quality_calendar_source CROSS JOIN quality_calendar_clock"));
        assert!(SQL_CALENDAR_QUALITY_FACTS_ENFORCED.contains("(SELECT h.company_id,h.branch_id,NULL::text department_id) quality_calendar_scope"));
        assert!(!SQL_CALENDAR_QUALITY_FACTS_OPEN.contains("quality_calendar_clock"));
        assert!(plan_statement("quality_rd_calendar_quality_facts_missing").is_none());
    }


    #[test]
    fn supply_obligations_and_attachment_read_scope_reads_are_exact() {
        use sha2::{Digest, Sha256};
        let cases = [
            (RD_SUPPLY_PACKAGE_OBLIGATIONS, 2, "64542736679ae3e82a214d67cf3154e369808fae4ad1724e316719351a6ea53f"),
            (RD_ATTACHMENT_READ_CURRENT_SCOPE_PLAIN, 19, "c04f56d9ccdfd65708f99f1e1de246208c7972b691e9767e956442b560c525d6"),
            (RD_ATTACHMENT_READ_CURRENT_SCOPE_AUTHORITY, 25, "9cb46f1888330452c5faf4f3a33f423c172c84658ac40f67ac3e900294fa9c25"),
            (RD_ATTACHMENT_READ_CURRENT_SCOPE_HRSEAT, 23, "9154112477ccadd77d8b7fd5931258f810f36ebbcefdceef849a2c8c3ad2bc7b"),
            (RD_ATTACHMENT_READ_CURRENT_SCOPE_AUTHORITY_HRSEAT, 29, "e9a17b05d89153f6b6b76b0bd27e0cc27467cb56e04681d572a2e6ab877a5147"),
        ];
        for (kind, binds, hash) in cases {
            let plan = plan_statement(kind).expect("registered plan kind");
            assert_eq!(plan.kind, kind);
            assert_eq!(plan.bind_count, binds, "{kind}");
            assert_eq!(plan.sql.matches('?').count(), binds, "{kind}");
            assert!(!plan.sql.contains("FOR UPDATE"), "{kind}");
            assert!(!plan.sql.contains("LOCK "), "{kind}");
            assert!(!plan.sql.contains(';'), "{kind}");
            assert!(data_statement(kind).is_none(), "{kind}");
            assert_eq!(format!("{:x}", Sha256::digest(plan.sql.as_bytes())), hash, "{kind}");
        }
        assert!(SQL_SUPPLY_PACKAGE_OBLIGATIONS.starts_with("WITH scope AS(SELECT ?::text company_id,?::boolean full),holds AS MATERIALIZED("));
        assert!(SQL_SUPPLY_PACKAGE_OBLIGATIONS.ends_with("WHERE spec.company_id=scope.company_id ORDER BY kind,id"));
        assert!(SQL_ATTACHMENT_READ_CURRENT_SCOPE_PLAIN.starts_with("SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g"));
        assert!(SQL_ATTACHMENT_READ_CURRENT_SCOPE_AUTHORITY.contains("FROM active_work_contexts c WHERE c.session_id=?"));
        assert!(SQL_ATTACHMENT_READ_CURRENT_SCOPE_HRSEAT.contains("iam_same_person(p.user_id,?,s.company_id)"));
        assert!(!SQL_ATTACHMENT_READ_CURRENT_SCOPE_PLAIN.contains("active_work_contexts"));
        assert!(!SQL_ATTACHMENT_READ_CURRENT_SCOPE_PLAIN.contains("iam_same_person(p.user_id"));
        assert!(plan_statement("quality_rd_supply_package_obligations_missing").is_none());
    }

    #[test]
    fn attachment_spec_version_step_write_is_exact() {
        use sha2::{Digest, Sha256};
        let plan = plan_statement(RD_ATTACHMENT_SPEC_VERSION_STEP).expect("registered write kind");
        assert_eq!(plan.kind, RD_ATTACHMENT_SPEC_VERSION_STEP);
        assert_eq!(plan.bind_count, 3);
        assert_eq!(plan.sql.matches('?').count(), 3);
        assert_eq!(plan.sql, "UPDATE inventory_quality_specs SET version=version+1,updated_at=? WHERE id=? AND version=?");
        assert_eq!(format!("{:x}", Sha256::digest(plan.sql.as_bytes())), "ac2a7beb4f0aea64f72079d633dfefef6b69aeb1e7860647b043053f1c0b8063");
        assert!(data_statement(RD_ATTACHMENT_SPEC_VERSION_STEP).is_none());
    }


    #[test]
    fn attachment_purchase_guards_are_exact() {
        use sha2::{Digest, Sha256};
        let cases = [
            (RD_ATTACHMENT_PURCHASE_GUARD_HOLD_INSPECT, 12, "8750bb1237191d3850041ab57a3aed07ba2762be663500f1b2709322c6c6ab99"),
            (RD_ATTACHMENT_PURCHASE_GUARD_HOLD_RELEASE, 12, "1c90e91fd25208753c4124ed9c92b6d7640d1396bbba4de323207cf71b1fddb3"),
            (RD_ATTACHMENT_PURCHASE_GUARD_HOLD_HOLD, 12, "7cfc47cff7e3d9265c38424d50677d7ac80b164b7adfb9fcfb62a741481f825a"),
            (RD_ATTACHMENT_PURCHASE_GUARD_SPEC_RELEASE, 12, "5990f37ebda3d4ed16879227a95859e29dbbbfa52151b2df4b17616a981589b1"),
        ];
        for (kind, binds, hash) in cases {
            let plan = plan_statement(kind).expect("registered attachment purchase guard kind");
            assert_eq!(plan.kind, kind);
            assert_eq!(plan.bind_count, binds, "{kind}");
            assert_eq!(plan.sql.matches('?').count(), binds, "{kind}");
            assert!(plan.sql.starts_with("EXISTS(SELECT 1 FROM ("), "{kind}");
            assert!(plan.sql.contains("quality_file_source WHERE image=? AND (?::text IS NULL OR branch_id IS NULL OR branch_id=?) AND ?::text IS NULL"), "{kind}");
            assert!(!plan.sql.contains("FOR UPDATE"), "{kind}");
            assert!(!plan.sql.contains("LOCK "), "{kind}");
            assert!(!plan.sql.contains(';'), "{kind}");
            assert!(data_statement(kind).is_none(), "{kind}");
            assert_eq!(format!("{:x}", Sha256::digest(plan.sql.as_bytes())), hash, "{kind}");
        }
        assert!(SQL_ATTACHMENT_PURCHASE_GUARD_HOLD_INSPECT.contains("actual_quality_source") && SQL_ATTACHMENT_PURCHASE_GUARD_HOLD_INSPECT.contains("company_id=?) quality_file_source"));
        assert!(SQL_ATTACHMENT_PURCHASE_GUARD_HOLD_INSPECT.contains("iam_role_allows(g.role,g.company_id,'quality.inspect')"));
        assert!(SQL_ATTACHMENT_PURCHASE_GUARD_HOLD_RELEASE.contains("iam_role_allows(g.role,g.company_id,'quality.release')"));
        assert!(SQL_ATTACHMENT_PURCHASE_GUARD_HOLD_HOLD.contains("iam_role_allows(g.role,g.company_id,'quality.hold')"));
        assert!(SQL_ATTACHMENT_PURCHASE_GUARD_SPEC_RELEASE.contains("'advanced' kind,(to_jsonb(s)-'version'-'updated_at')::text image FROM inventory_quality_specs s"));
        assert!(plan_statement("quality_rd_attachment_purchase_guard_missing").is_none());
    }

    #[test]
    fn record_source_scope_fragments_are_exact() {
        use sha2::{Digest, Sha256};
        let cases = [
            (RD_RECORD_SOURCE_VISIBLE_STAFF, 5, "277b90a0eb5f9572e4ee1113a9a79164bbbe1da652081a2fa330e39d91e06441"),
            (RD_RECORD_SOURCE_VISIBLE_INBOX, 5, "6bfe776725716a1a82d50cde1eb7640ea67e8cef9d29a2c124c37ff560529967"),
            (RD_RECORD_SOURCE_VISIBLE_RECORDS, 5, "34fd6d3012b5d849a36f5b1a59af783b171f3df9e3e753c2f9c9e747a3b6be16"),
            (RD_RECORD_SOURCE_RELEVANT_RECORDS, 0, "f8de6e73ff0707f1293a2666674a2141603d9ec981b2ce099e2b212769fd6583"),
            (RD_RECORD_SOURCE_RELEVANT_STAFF, 0, "e9c9e10423c5e97022df815a3a71d9064e87773e740441abaf91ff405b2c1713"),
            (RD_RECORD_SOURCE_RELEVANT_INBOX, 0, "2d22193ab1a1d3e74ee286f449a052ca7ae6614ba938c3316977e00cf888e79e"),
        ];
        for (kind, binds, hash) in cases {
            let plan = plan_statement(kind).expect("registered plan kind");
            assert_eq!(plan.kind, kind);
            assert_eq!(plan.bind_count, binds, "{kind}");
            assert_eq!(plan.sql.matches('?').count(), binds, "{kind}");
            assert!(!plan.sql.contains("FOR UPDATE"), "{kind}");
            assert!(!plan.sql.contains("LOCK "), "{kind}");
            assert!(!plan.sql.contains(';'), "{kind}");
            assert!(data_statement(kind).is_none(), "{kind}");
            assert_eq!(format!("{:x}", Sha256::digest(plan.sql.as_bytes())), hash, "{kind}");
        }
        assert!(SQL_RECORD_SOURCE_VISIBLE_STAFF.contains("quality_source.id=staff_notifications.record_id AND quality_source.company_id=staff_notifications.company_id"));
        assert!(SQL_RECORD_SOURCE_VISIBLE_INBOX.contains("quality_source.id=e.source_id AND quality_source.company_id=e.company_id"));
        assert!(SQL_RECORD_SOURCE_VISIBLE_RECORDS.contains("quality_source.id=workspace_records.id AND quality_source.company_id=workspace_records.company_id"));
        assert!(SQL_RECORD_SOURCE_VISIBLE_STAFF.starts_with("EXISTS(WITH quality_source_clock AS MATERIALIZED "));
        assert!(plan_statement("quality_rd_record_source_visible_missing").is_none());
    }

    #[test]
    fn customer_return_hold_write_kinds_are_exact() {
        use sha2::{Digest, Sha256};
        let cases = [
            (RD_CUSTOMER_RETURN_ACTIVE_SPEC, 2, "6605250abbbd82b47e9f766bdce22d2040e67c015e5f363241bcabfb9998863d"),
            (RD_CUSTOMER_RETURN_HOLD_SPEC_GUARD, 4, "df314be4b0a48dd56a1e804e636fb23f8b307a14b2ddbc84bdc2c427212d852b"),
            (RD_CUSTOMER_RETURN_HOLD_INSERT, 16, "b688c6291d3d782fe8487eb366934009c10fbaf150bd03b4c81091d03776cf64"),
            (RD_CUSTOMER_RETURN_HOLD_NOTIFICATION, 2, "3c4fc0fe95cb6b97c1c7f52e2bf4605351890c34364b94ebb06e048640f7937c"),
        ];
        for (kind, binds, hash) in cases {
            let plan = plan_statement(kind).expect("registered write kind");
            assert_eq!(plan.kind, kind);
            assert_eq!(plan.bind_count, binds, "{kind}");
            assert_eq!(plan.sql.matches('?').count(), binds, "{kind}");
            assert!(!plan.sql.contains("FOR UPDATE"), "{kind}");
            assert!(!plan.sql.contains("LOCK "), "{kind}");
            assert!(!plan.sql.contains(';'), "{kind}");
            assert!(data_statement(kind).is_none(), "{kind}");
            assert_eq!(format!("{:x}", Sha256::digest(plan.sql.as_bytes())), hash, "{kind}");
        }
        assert_eq!(SQL_CUSTOMER_RETURN_ACTIVE_SPEC, "SELECT id::text,version::bigint FROM inventory_quality_specs WHERE company_id=? AND product_id=? AND status='active' ORDER BY version DESC LIMIT 1");
        assert_eq!(SQL_CUSTOMER_RETURN_HOLD_SPEC_GUARD, "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN EXISTS(SELECT 1 FROM inventory_quality_specs WHERE id=? AND version=? AND status='active') THEN 1 ELSE 0 END)");
        assert!(SQL_CUSTOMER_RETURN_HOLD_INSERT.starts_with("INSERT INTO inventory_quality_holds(id,company_id,branch_id,warehouse_id,product_id,reason,due_date,created_by,created_at,updated_at,lot_id,held_quantity_milli,source_type,source_id,spec_id,spec_version,quantity_scope) VALUES("));
        assert!(SQL_CUSTOMER_RETURN_HOLD_INSERT.ends_with(",'partial')"));
        assert!(SQL_CUSTOMER_RETURN_HOLD_NOTIFICATION.starts_with("INSERT INTO staff_notifications(id,company_id,user_id, record_type,record_id,record_version,message,created_at) SELECT DISTINCT"));
        assert!(SQL_CUSTOMER_RETURN_HOLD_NOTIFICATION.contains("'quality_hold'"));
        assert!(SQL_CUSTOMER_RETURN_HOLD_NOTIFICATION.ends_with("WHERE h.id=? ON CONFLICT DO NOTHING"));
        assert!(plan_statement("quality_rd_customer_return_hold_missing").is_none());
    }

    #[test]
    fn unknown_kinds_fail_closed() {
        for kind in [
            "unknown_quality_read",
            "quality_rd_hold_exists ",
            "QUALITY_RD_SPEC_EXISTS",
            "",
        ] {
            assert!(plan_statement(kind).is_none());
            assert!(data_statement(kind).is_none());
        }
    }
}
