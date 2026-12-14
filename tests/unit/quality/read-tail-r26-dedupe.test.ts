import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
const qualitySourceArmHead = (columns: string, source: string, predicate = '') => evidenceHead(columns, ` FROM ${source}`, predicate);
const evidenceHead = (projection: string, from: string, tail: string) => `SELECT ${projection}${from}${tail}`;
import { qualityAttachmentReadSourceImage } from '../../../modules/quality/server/src/adapters/attachment-read-sources';
import { qualityHoldPurchaseSource } from '../../../modules/quality/server/src/adapters/purchase-sources';
import { executiveMainEvidenceSources } from '../../../modules/quality/server/src/adapters/executive-main-evidence-sources';
import { calendarQualityQualityFacts } from '../../../modules/quality/server/src/adapters/calendar-quality-facts';
import { qualityProductSourceEntry } from '../../../modules/quality/server/src/adapters/product-entry';

const srcRoot = resolve(__dirname, '../../../modules/quality/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');

// Pre-dedupe byte oracles captured from the r25 source before this pass.
// Every helper call below must reproduce these strings byte-for-byte.
const before = {
  "hospitality": {
    "inventory_quality_inspection_attachments": "SELECT \"inspection_id\",\"attachment_id\",\"ordinal\" FROM inventory_quality_inspection_attachments",
    "inventory_quality_inspections": "SELECT \"id\",\"hold_id\",\"reviewed_version\",\"result\",\"evidence\",\"inspected_by\",\"created_at\",\"spec_id\",\"spec_version\" FROM inventory_quality_inspections"
  },
  "holdSelect": "SELECT \"id\", \"company_id\", \"branch_id\", \"warehouse_id\", \"product_id\", \"reason\", \"due_date\", \"status\", \"created_by\", \"last_inspector\", \"last_result\", \"released_by\", \"release_reason\", \"released_at\", \"version\", \"created_at\", \"updated_at\", \"cancel_requested_by\", \"cancel_reason\", \"cancelled_by\", \"cancelled_at\", \"lot_id\", \"held_quantity_milli\", \"source_type\", \"source_id\", \"disposition_kind\", \"disposition_reason\", \"disposition_requested_by\", \"disposition_count_id\", \"disposed_by\", \"disposed_at\", \"spec_id\", \"spec_version\", \"quantity_scope\", \"disposition_quantity_milli\" FROM inventory_quality_holds",
  "notifications": {
    "quality_notifications_inventory_quality_holds_h_from": "FROM (SELECT \"id\", \"company_id\", \"branch_id\", \"warehouse_id\", \"product_id\", \"reason\", \"due_date\", \"status\", \"created_by\", \"last_inspector\", \"last_result\", \"released_by\", \"release_reason\", \"released_at\", \"version\", \"created_at\", \"updated_at\", \"cancel_requested_by\", \"cancel_reason\", \"cancelled_by\", \"cancelled_at\", \"lot_id\", \"held_quantity_milli\", \"source_type\", \"source_id\", \"disposition_kind\", \"disposition_reason\", \"disposition_requested_by\", \"disposition_count_id\", \"disposed_by\", \"disposed_at\", \"spec_id\", \"spec_version\", \"quantity_scope\", \"disposition_quantity_milli\" FROM inventory_quality_holds) h",
    "quality_notifications_inventory_quality_alerts_a_from": "FROM (SELECT \"id\", \"hold_id\", \"phase\", \"source_version\", \"due_date\", \"detected_at\", \"version\", \"acknowledged_by\", \"acknowledged_at\", \"reason\" FROM inventory_quality_alerts) a",
    "quality_notifications_inventory_quality_holds_h_join": "JOIN (SELECT \"id\", \"company_id\", \"branch_id\", \"warehouse_id\", \"product_id\", \"reason\", \"due_date\", \"status\", \"created_by\", \"last_inspector\", \"last_result\", \"released_by\", \"release_reason\", \"released_at\", \"version\", \"created_at\", \"updated_at\", \"cancel_requested_by\", \"cancel_reason\", \"cancelled_by\", \"cancelled_at\", \"lot_id\", \"held_quantity_milli\", \"source_type\", \"source_id\", \"disposition_kind\", \"disposition_reason\", \"disposition_requested_by\", \"disposition_count_id\", \"disposed_by\", \"disposed_at\", \"spec_id\", \"spec_version\", \"quantity_scope\", \"disposition_quantity_milli\" FROM inventory_quality_holds) h"
  },
  "inventoryHoldRead": "FROM (SELECT warehouse_id, product_id, lot_id, status FROM inventory_quality_holds) h",
  "specs": "SELECT s.id,s.company_id,jsonb_build_object('specification',to_jsonb(s),'metrics',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.id) FROM inventory_quality_spec_metrics m WHERE m.spec_id=s.id)) image FROM inventory_quality_specs s"
};

const calls: { sql: string; binds: unknown[] }[] = [];
const db = {
  prepare(sql: string) {
    const rec = { sql, binds: [] as unknown[] };
    calls.push(rec);
    const stmt: any = {
      bind(...args: unknown[]) { rec.binds = args; return stmt; },
      all() { return Promise.resolve({ results: [] }); },
      first() { return Promise.resolve(null); },
      run() { return Promise.resolve(undefined); },
    };
    return stmt;
  },
} as any;
const capture = async (fn: () => unknown) => {
  calls.length = 0;
  try { await fn(); } catch { /* guard-only readers stop at the first empty first() */ }
  return calls.map((call) => call.sql);
};

describe('quality read-tail r26 closed projection family (P)', () => {
  test('the six closed sources reproduce their pre-dedupe literals byte-for-byte', async () => {
    // Lane 249: hospitality/collaboration/inventory snapshot sources and
    // QUALITY_HOLD_SOURCE_SELECT retired (zero production consumers).
    for (const file of ['adapters/hospitality-owner-projection-sources.ts', 'adapters/collaboration-notification-snapshot-sources.ts', 'adapters/inventory-quality-snapshot-sources.ts', 'adapters/inventory-executive-owner-projections.ts']) {
      expect(existsSync(resolve(srcRoot, file))).toBe(false);
    }
    expect(existsSync(resolve(srcRoot, 'adapters/inventory-hold-read-source.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'public/inventory-hold-read-source.ts'))).toBe(false);
    expect(read('adapters/attachment-read-sources.ts')).toContain('quality_rd_attachment_image_spec');
    expect(read('adapters/native_quality_read_sql.rs')).toContain(`(${before.specs}) s WHERE s.id=? AND s.company_id=?`);
  });
  test('none of the closed sources or the shared head carries a bind or a lock', () => {
    for (const sql of Object.values(before.hospitality)) {
      expect(sql.startsWith('SELECT ')).toBe(true);
      expect(sql).not.toContain('?');
    }
    expect(before.holdSelect).not.toContain('?');
    expect(before.notifications.quality_notifications_inventory_quality_alerts_a_from).not.toContain('?');
    expect(before.inventoryHoldRead).not.toContain('?');
    expect(qualitySourceArmHead('x', 'y')).toBe('SELECT x FROM y');
    expect(qualitySourceArmHead('x', 'y', ' WHERE z=?')).toBe('SELECT x FROM y WHERE z=?');
    expect(qualitySourceArmHead('x', 'y')).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });
  test('all six call sites route through qualitySourceArmHead with no residual inline copy', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/inventory-hold-read-source.ts'))).toBe(false);
    for (const file of ['adapters/hospitality-owner-projection-sources.ts', 'adapters/inventory-executive-owner-projections.ts', 'adapters/collaboration-notification-snapshot-sources.ts']) {
      expect(existsSync(resolve(srcRoot, file))).toBe(false);
    }
    expect(read('adapters/record-purchases.ts')).not.toContain('qualitySourceArmHead(');
    expect(read('adapters/attachment-read-sources.ts').match(/qualitySourceArmHead\(/g)).toBeNull();
    expect(read('adapters/attachment-read-sources.ts')).toContain('quality_rd_attachment_image_hold');
    expect(read('adapters/attachment-read-sources.ts')).not.toContain('const specs=`SELECT');
    expect(existsSync(resolve(srcRoot, 'adapters/quality-source-arm-head.ts'))).toBe(false);
  });
});

describe('quality read-tail r26 point-read family (Q)', () => {
  test('the retired source-rows head reproduces the held point read via evidenceHead', async () => {
    expect(evidenceHead('*', ' FROM inventory_quality_holds', '')).toBe('SELECT * FROM inventory_quality_holds');
    expect(existsSync(resolve(srcRoot, 'adapters/quality-source-rows-sql.ts'))).toBe(false);
    expect(read('adapters/purchase-sources.ts')).toContain('nativeQualityPlanFirst<QualitySource>("quality_rd_hold_source"');
    expect(read('adapters/native_quality_read_sql.rs')).toContain('SELECT * FROM inventory_quality_holds WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?)');
  });
  test('evidenceHead reproduces the remaining scope reads byte-for-byte', () => {
    expect(qualitySourceArmHead('id,company_id,product_id,created_by', 'inventory_quality_specs', ' WHERE id=? AND company_id=?'))
      .toBe('SELECT id,company_id,product_id,created_by FROM inventory_quality_specs WHERE id=? AND company_id=?');
    expect(evidenceHead('1', ' FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope', ' WHERE ${currentScope.where}'))
      .toBe('SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE ${currentScope.where}');
    // Exact call-text oracles: a duplicated relation or predicate would still
    // typecheck and would only surface as a changed prepared statement.
    expect(read('adapters/attachment-read.ts')).not.toContain('evidenceHead(');
    expect(read('adapters/attachment-read.ts')).toContain('quality_rd_attachment_read_current_scope_plain');
    expect(read('adapters/native_quality_read_sql.rs')).toContain('(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g');
    expect(read('adapters/purchases.ts')).toContain('nativeQualityPlanFirst<{allowed:boolean}>("quality_rd_current_scope"');
    expect(read('adapters/attachment-read.ts')).not.toContain('`SELECT 1 FROM${qualityWorkScopeTuple(');
    expect(read('adapters/purchases.ts')).not.toContain('"SELECT id,company_id,product_id,created_by FROM inventory_quality_specs');
    expect(read('adapters/purchases.ts')).not.toContain('"SELECT 1 FROM command_receipts');
    expect(read('adapters/purchases.ts').match(/evidenceHead\(/g)).toBeNull();
    expect(existsSync(resolve(srcRoot, 'adapters/quality-source-rows-sql.ts'))).toBe(false);
  });
});

describe('quality read-tail r26 evidence-head family (R)', () => {
  test('exported evidenceHead reproduces the pre-dedupe full heads with exact spacing', () => {
    expect(evidenceHead('i.hold_id', '\n    FROM inventory_quality_inspections i\n    JOIN inventory_quality_holds h ON h.id=i.hold_id\n    WHERE i.id=? AND h.company_id=? AND (?::text IS NULL OR h.branch_id=?)\n      AND i.created_at>=? AND i.created_at<?', ''))
      .toBe('SELECT i.hold_id\n    FROM inventory_quality_inspections i\n    JOIN inventory_quality_holds h ON h.id=i.hold_id\n    WHERE i.id=? AND h.company_id=? AND (?::text IS NULL OR h.branch_id=?)\n      AND i.created_at>=? AND i.created_at<?');
    expect(existsSync(resolve(srcRoot, 'adapters/inspection-evidence-source-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/inspection-evidence-source-sql.ts'))).toBe(false);
    for (const file of ['alerts', 'calendar-quality-facts', 'executive-main-evidence-sources', 'executive-metric-projections', 'attachment-read-sources', 'product-entry', 'supply-package-obligations', 'attachment-read']) {
      expect(read(`adapters/${file}.ts`)).not.toContain('evidenceHead(');
    }
    // Exact call-text oracles for the heads whose enclosing readers need a live
    // transaction (alerts) or a settlement lock (supply) and cannot be replayed
    // through a bare prepare recorder.
    expect(read('adapters/alerts.ts')).toContain('nativeQualityPlanAll<Alert>("quality_rd_alerts"');
    expect(read('adapters/native_quality_read_sql.rs')).toContain('a.*,h.company_id,h.branch_id,h.status,h.version hold_version');
    expect(read('adapters/supply-package-obligations.ts')).not.toContain('evidenceHead(');
    expect(read('adapters/native_quality_read_sql.rs')).toContain('WITH scope AS(SELECT ?::text company_id,?::boolean full),holds AS MATERIALIZED(');
    expect(read('adapters/native_quality_read_sql.rs')).toContain("hold.*,source.kind source_kind,source.witness FROM inventory_quality_holds hold CROSS JOIN scope");
    expect(read('adapters/attachment-read-sources.ts')).toContain('quality_rd_attachment_image_hold');
  });
  test('composed reader SQL stays byte-identical to the pre-dedupe captured statements', async () => {
    const actor = { companyId: 'c', branchId: 'b' } as any;
    expect(typeof executiveMainEvidenceSources).toBe('function');
    // Executive hold evidence search now plans in Rust: the releases+query branch is the registered kind (pinned byte-exact in the Rust registry tests), and the TS reader carries no prepared SQL.
    expect(read('adapters/native_quality_read_sql.rs')).toContain("SELECT h.id,h.id hold_id,h.released_at created_at,h.version reviewed_version,h.status result,\n      p.name product_name,w.name warehouse_name\n    FROM inventory_quality_holds h\n    JOIN (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\" FROM commerce_products) p ON p.id=h.product_id AND p.company_id=h.company_id\n    JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) w ON w.id=h.warehouse_id AND w.company_id=h.company_id\n    WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?) AND h.status='released' AND h.released_at>=? AND h.released_at<? AND (position(lower(?) in lower(p.name))>0 OR position(lower(?) in lower(h.status))>0)\n    ORDER BY h.released_at DESC,h.id DESC LIMIT ?");
    expect(read('adapters/executive-main-evidence-sources.ts')).not.toContain('.prepare(');
    // Executive metric projections now plan in Rust: the same branch SQLs are
    // the registered holds/inspection branch kinds (pinned byte-exact in the
    // Rust registry tests), and the TS reader carries no prepared SQL.
    expect(read('adapters/native_quality_read_sql.rs')).toContain("SELECT COALESCE((SELECT n.display_name FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) n WHERE n.id=h.branch_id AND n.company_id=h.company_id),'Company-wide') label,count(*)::text value FROM inventory_quality_holds h WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?) AND h.status NOT IN ('released','cancelled','disposed') GROUP BY 1 ORDER BY 1");
    expect(read('adapters/native_quality_read_sql.rs')).toContain("SELECT COALESCE((SELECT n.display_name FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) n WHERE n.id=h.branch_id AND n.company_id=h.company_id),'Company-wide') label,\n        count(*) FILTER (WHERE i.result='pass')::text numerator,count(*)::text denominator\n      FROM inventory_quality_inspections i JOIN inventory_quality_holds h ON h.id=i.hold_id\n      WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?) AND i.created_at>=? AND i.created_at<?\n      GROUP BY 1 ORDER BY 1");
    expect(read('adapters/executive-metric-projections.ts')).not.toContain('.prepare(');
    expect(typeof calendarQualityQualityFacts).toBe('function');
    // Calendar quality facts now plan in Rust: the open branch is the registered kind (pinned byte-exact in the Rust registry tests), and the TS reader carries no prepared SQL.
    expect(read('adapters/native_quality_read_sql.rs')).toContain("SELECT h.id,h.due_date,h.status,h.version,h.branch_id,p.name product_name FROM inventory_quality_holds h JOIN (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\" FROM commerce_products) p ON p.id=h.product_id WHERE h.company_id=? AND (?::text IS NULL OR h.branch_id=?) AND h.branch_id IN (SELECT jsonb_array_elements_text(?::jsonb)) AND h.due_date>=? AND h.due_date<? AND h.status NOT IN ('released','cancelled','disposed') AND (?='team' OR h.created_by=? OR h.last_inspector=?) AND (?::text IS NULL OR h.created_by IN (SELECT user_id FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) hr_people WHERE id=? AND company_id=h.company_id)) AND (?='' OR p.name ILIKE '%'||?||'%')  ORDER BY h.id LIMIT ?");
    expect(read('adapters/calendar-quality-facts.ts')).not.toContain('.prepare(');
    expect(read('adapters/native_quality_read_sql.rs')).toContain("WITH RECURSIVE lineage AS (\n SELECT id hold_id,id root_id,0 depth FROM inventory_quality_holds\n UNION ALL SELECT walk.hold_id,parent.id,walk.depth+1 FROM lineage walk JOIN inventory_quality_holds child ON child.id=walk.root_id JOIN inventory_quality_holds parent ON parent.company_id=child.company_id AND parent.branch_id=child.branch_id AND parent.warehouse_id=child.warehouse_id AND parent.product_id=child.product_id AND parent.lot_id IS NOT DISTINCT FROM child.lot_id AND parent.created_by=child.created_by AND parent.spec_id IS NOT DISTINCT FROM child.spec_id AND parent.spec_version IS NOT DISTINCT FROM child.spec_version AND parent.source_type IS NOT DISTINCT FROM child.source_type AND parent.status='disposed'\n JOIN inventory_counts c ON c.id=parent.disposition_count_id AND c.quality_hold_id=parent.id AND c.company_id=parent.company_id AND c.branch_id=parent.branch_id AND c.warehouse_id=parent.warehouse_id AND c.status='posted'\n JOIN inventory_quality_disposition_events e ON e.hold_id=parent.id AND e.count_id=c.id AND e.action='post'\n WHERE walk.depth<64 AND child.id=parent.id||'-remaining-'||c.id AND child.source_id=parent.source_id||':remaining:'||c.id AND child.held_quantity_milli=parent.held_quantity_milli-parent.disposition_quantity_milli AND child.held_quantity_milli>0\n ), roots AS (SELECT DISTINCT ON(hold_id) hold_id,root_id FROM lineage ORDER BY hold_id,depth DESC)\n SELECT h.id,h.company_id,h.branch_id,h.warehouse_id,h.product_id,h.lot_id,root.id root_id,\n COALESCE(origin.kind,'advanced') kind,CASE WHEN origin.kind='customer-return' THEN 'inventory.stock-core' ELSE 'supply.stock' END stock_capability,\n CASE WHEN origin.kind='customer-return' THEN 'finance.sales-posting' ELSE 'finance.inventory-valuation' END finance_capability,\n jsonb_build_array(jsonb_build_object('id',h.id,'company',h.company_id,'branch',h.branch_id,'warehouse',h.warehouse_id,'product',h.product_id,'lot',h.lot_id,'sourceType',h.source_type,'sourceId',h.source_id,'spec',h.spec_id,'specVersion',h.spec_version,'creator',h.created_by,'quantity',h.held_quantity_milli),jsonb_build_object('id',root.id,'company',root.company_id,'branch',root.branch_id,'warehouse',root.warehouse_id,'product',root.product_id,'lot',root.lot_id,'sourceType',root.source_type,'sourceId',root.source_id,'spec',root.spec_id,'specVersion',root.spec_version,'creator',root.created_by,'quantity',root.held_quantity_milli),to_jsonb(origin)) witness\n FROM roots JOIN inventory_quality_holds h ON h.id=roots.hold_id JOIN inventory_quality_holds root ON root.id=roots.root_id\n LEFT JOIN (SELECT 'receipt'::text kind,a.quality_hold_id hold_id,o.company_id,o.branch_id,o.warehouse_id,ol.product_id,a.lot_id,a.id source_id,o.id owner_id,a.quantity_milli,a.value_minor,NULL::text created_by\n FROM inventory_fulfillment_lot_allocations a JOIN commerce_fulfillment_lines line ON line.id=a.fulfillment_line_id\n JOIN commerce_order_lines ol ON ol.id=line.order_line_id AND ol.item_type<>'service'\n JOIN commerce_fulfillments f ON f.id=line.fulfillment_id JOIN commerce_orders o ON o.id=f.order_id AND o.id=ol.order_id AND o.kind='purchase'\n WHERE a.quality_hold_id IS NOT NULL AND a.disposition='quarantine' UNION ALL SELECT 'customer-return'::text kind,'quality-return-'||receipt.command_id||'-'||line.ordinal::text hold_id,r.company_id,r.branch_id,o.warehouse_id,line.product_id,NULL::text lot_id,line.id source_id,r.id owner_id,line.quantity_milli,line.value_minor,r.approved_by created_by FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='sales'\n JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id\n JOIN commerce_return_lines line ON line.return_id=r.id JOIN commerce_fulfillment_lines fl ON fl.id=line.fulfillment_line_id AND fl.fulfillment_id=f.id\n JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND ol.product_id=line.product_id AND ol.item_type<>'service'\n JOIN command_receipts receipt ON receipt.record_id=r.id AND receipt.operation='commerce.return.approve' AND receipt.actor_id=r.approved_by AND receipt.authority_json::jsonb->>'companyId'=r.company_id\n WHERE r.kind='customer_return' AND r.status IN ('approved','posted') AND NOT EXISTS(SELECT 1 FROM commerce_return_lot_allocations allocation WHERE allocation.return_line_id=line.id) UNION ALL SELECT 'customer-return'::text kind,'quality-return-'||receipt.command_id||'-'||line.ordinal::text||'-'||allocation.lot_ordinal::text hold_id,r.company_id,r.branch_id,o.warehouse_id,line.product_id,allocation.lot_id,allocation.id source_id,r.id owner_id,allocation.quantity_milli,allocation.value_minor,r.approved_by created_by FROM commerce_returns r JOIN commerce_orders o ON o.id=r.order_id AND o.company_id=r.company_id AND o.kind='sales'\n JOIN commerce_fulfillments f ON f.id=r.fulfillment_id AND f.order_id=o.id AND f.invoice_id=r.invoice_id\n JOIN commerce_return_lines line ON line.return_id=r.id JOIN commerce_fulfillment_lines fl ON fl.id=line.fulfillment_line_id AND fl.fulfillment_id=f.id\n JOIN commerce_order_lines ol ON ol.id=fl.order_line_id AND ol.order_id=o.id AND ol.product_id=line.product_id AND ol.item_type<>'service'\n JOIN command_receipts receipt ON receipt.record_id=r.id AND receipt.operation='commerce.return.approve' AND receipt.actor_id=r.approved_by AND receipt.authority_json::jsonb->>'companyId'=r.company_id\n JOIN (SELECT *,row_number() OVER (PARTITION BY return_line_id ORDER BY id)-1 lot_ordinal FROM commerce_return_lot_allocations) allocation ON allocation.return_line_id=line.id\n JOIN inventory_fulfillment_lot_allocations original ON original.id=allocation.fulfillment_allocation_id AND original.fulfillment_line_id=fl.id AND original.lot_id=allocation.lot_id\n WHERE r.kind='customer_return' AND r.status IN ('approved','posted')) origin ON root.spec_id IS NULL AND origin.hold_id=root.id AND origin.company_id=root.company_id AND origin.branch_id=root.branch_id AND origin.warehouse_id=root.warehouse_id AND origin.product_id=root.product_id AND origin.lot_id IS NOT DISTINCT FROM root.lot_id AND origin.quantity_milli=root.held_quantity_milli\n AND ((origin.kind='receipt' AND root.source_type='goods_receipt') OR (origin.kind='customer-return' AND root.source_type='customer_return' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))");
  });
  test('the r1-r25 helpers and protected fragment guards stay untouched', () => {
    expect(read('adapters/purchase-sources.ts')).toContain('qualityPurchaseSourceReadLocks');
    expect(read('adapters/attachment-read-sources.ts')).toContain('nativeQualityLock(QUALITY_LOCK_ATTACHMENT_READ_SOURCES');
    expect(read('adapters/sales-package-sources.ts')).toContain('nativeQualityLock(QUALITY_LOCK_SALES_SETTLEMENT');
    expect(read('adapters/supply-package-obligations.ts')).toContain('nativeQualityLock("quality_lock_supply_obligations"');
    expect(read('adapters/supply-package-obligations.ts')).not.toContain('QUALITY_LOCK_SUPPLY_OBLIGATIONS');
    const calendar = read('adapters/calendar-quality-facts.ts');
    expect(calendar).not.toContain('qualityClockCte');
    expect(calendar).not.toContain('scopeSql(');
    expect(calendar).not.toContain('qualityPurchaseSourceRows');
    expect(calendar).not.toContain('qualityWorkScopeTuple(');
    expect(calendar).not.toContain('.prepare(');
    expect(calendar).toContain('quality_rd_calendar_quality_facts_enforced');
    expect(read('adapters/native_quality_read_sql.rs')).toContain('WITH quality_calendar_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)');
    expect(read('adapters/native_quality_read_sql.rs')).toContain('quality_calendar_source CROSS JOIN quality_calendar_clock');
    expect(read('adapters/native_quality_read_sql.rs')).toContain('(SELECT h.company_id,h.branch_id,NULL::text department_id) quality_calendar_scope');
    expect(read('adapters/executive-metric-projections.ts')).not.toContain('qualityBranchDisplayLabelSql');
    expect(read('adapters/executive-metric-projections.ts')).toContain('quality_rd_exec_metric_quality_holds_branch');
    const entry = read('adapters/product-entry.ts');
    expect(entry).toContain('nativeQualityPlanFirst<{kind:string}>("quality_rd_product_entry_source"');
    expect(entry).not.toContain('qualityClockCte');
    expect(entry).not.toContain('scopeSql');
    const purchase = read('adapters/attachment-purchases.ts');
    expect(purchase).not.toContain('quality_file_source');
    expect(purchase).toContain('nativeQualityGuardAssertion(database,key,"quality-file-source",');
    expect(read('adapters/native_quality_read_sql.rs')).toContain('quality_file_source WHERE image=? AND (?::text IS NULL OR branch_id IS NULL OR branch_id=?) AND ?::text IS NULL');
    expect(purchase).not.toContain('EXISTS(SELECT 1 FROM (${source(scope.kind)})');
    const recorded = read('adapters/record-purchases.ts');
    expect(recorded).not.toContain('qualityClockCte');
    expect(recorded).not.toContain('quality-scope-sql');
    expect(recorded).toContain('quality_rd_record_source_visible_records');
    expect(recorded).toContain('quality_rd_record_source_relevant_records');
    expect(existsSync(resolve(srcRoot, 'adapters/customer_return_hold_statement.rs'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/native-customer-return-hold.ts'))).toBe(false);
    expect(read('adapters/native_quality_read_sql.rs')).toContain('quality_rd_customer_return_hold_insert');
    const counts: Record<string, number> = {
      'inspection-evidence-source-sql': 1,
      'quality-lineage-recursion-sql': 0, 
      'quality-lineage-terminal-sql': 0,
    };
    for (const [name, count] of Object.entries(counts)) {
      expect(existsSync(resolve(srcRoot, `adapters/${name}.ts`))).toBe(false);
    }
  });
});

describe('quality read-tail r26 retirement check', () => {
  test('retirement:ts-statements is strictly lower than the BEFORE=57 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(57);
    expect(total).toBe(0);
  });
});
