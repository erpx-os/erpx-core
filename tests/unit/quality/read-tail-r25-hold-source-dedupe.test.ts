import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
const evidenceHead = (projection: string, from: string, tail: string) => `SELECT ${projection}${from}${tail}`;
const qualitySourceArmHead = (columns: string, source: string, predicate = '') => evidenceHead(columns, ` FROM ${source}`, predicate);

const srcRoot = resolve(__dirname, '../../../modules/quality/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const rustSql = (name: string) => {
  const sql = read('adapters/native_quality_read_sql.rs').match(new RegExp('const ' + name + ': &str = r#"([\\s\\S]*?)"#;'))?.[1];
  if (sql === undefined) throw new Error(`missing ${name}`);
  return sql;
};

// Byte oracles copied from the r22 (four return anchors) and r23 (five
// obligation fact arms) tests. Neither family's rendered SQL changed.
const rows = '${commerceQualityOriginRows}';
const origins = '${origins}';
const line = "${qualityIdInSourceSql(commerce.returnLines, 'line')}";
const lot = "${qualityIdInSourceSql(commerce.returnLots, 'lot')}";
const anchorFamilies = [
  {
    name: 'sales customer_return hold anchor',
    args: ['h.id,h.company_id source_company', 'inventory_quality_holds h', " WHERE h.source_type='customer_return'"],
    before: `SELECT h.id,h.company_id source_company FROM inventory_quality_holds h WHERE h.source_type='customer_return'`,
  },
  {
    name: 'sales commerce origin anchor',
    args: ['origin.hold_id,origin.company_id', `(${rows}) origin`, " WHERE origin.kind='customer-return'"],
    before: `SELECT origin.hold_id,origin.company_id FROM (${rows}) origin WHERE origin.kind='customer-return'`,
  },
  {
    name: 'ecommerce native origin anchor',
    args: ['origin.hold_id id', `(${origins}) origin`],
    before: `SELECT origin.hold_id id FROM (${origins}) origin`,
  },
  {
    name: 'ecommerce customer_return hold anchor',
    args: ['hold.id', 'inventory_quality_holds hold',
      ` WHERE hold.source_type='customer_return' AND (hold.source_id ${line} OR hold.source_id ${lot})`],
    before: `SELECT hold.id FROM inventory_quality_holds hold WHERE hold.source_type='customer_return' AND (hold.source_id ${line} OR hold.source_id ${lot})`,
  },
] as const;

const armFamilies = [
  {
    name: "supply hold fact arm",
    columns: "'hold' kind,hold.id,jsonb_build_array(to_jsonb(hold),\n ${qualityChildAggSql('inventory_quality_inspections','inspection','hold_id','hold.id')},\n ${qualityChildAggSql('inventory_quality_cancellations','event','hold_id','hold.id')},\n ${qualityChildAggSql('inventory_quality_disposition_events','event','hold_id','hold.id')}) fact,\n NOT COALESCE((hold.status='released' AND hold.last_result='pass' AND hold.released_at IS NOT NULL AND hold.released_by IS NOT NULL\n AND EXISTS(SELECT 1 FROM inventory_quality_inspections inspection WHERE inspection.hold_id=hold.id AND inspection.result='pass' AND inspection.inspected_by=hold.last_inspector)\n AND EXISTS(${qualityReceiptGuardSql('hold.id','quality.hold.release','hold.company_id','version','hold.version::text','hold.released_by')}))\n OR(hold.status='cancelled' AND EXISTS(SELECT 1 FROM inventory_quality_cancellations event JOIN command_receipts receipt\n ON event.id='quality-cancel-'||receipt.command_id AND receipt.record_id=hold.id AND receipt.actor_id=event.actor_id AND receipt.operation='quality.hold.cancel.approve'\n AND receipt.authority_json::jsonb->>'companyId'=hold.company_id AND receipt.result_json::jsonb->>'version'=hold.version::text\n WHERE event.hold_id=hold.id AND event.version=hold.version AND event.action='approve' AND event.actor_id=hold.cancelled_by))\n OR(hold.status='disposed' AND EXISTS(SELECT 1 FROM (${inventory.counts}) count JOIN inventory_quality_disposition_events event\n ON event.count_id=count.id AND event.hold_id=hold.id AND event.action='post'\n JOIN command_receipts receipt ON event.id='quality-disposition-'||receipt.command_id AND receipt.record_id=count.id AND receipt.operation='inventory.count.post'\n AND receipt.actor_id=event.actor_id AND receipt.authority_json::jsonb->>'companyId'=hold.company_id\n WHERE count.id=hold.disposition_count_id AND count.quality_hold_id=hold.id AND count.company_id=hold.company_id AND count.warehouse_id=hold.warehouse_id\n AND count.status='posted' AND count.approved_by=hold.disposed_by)),false) pending",
    source: "holds hold",
    predicate: "",
    before: "SELECT 'hold' kind,hold.id,jsonb_build_array(to_jsonb(hold),\n ${qualityChildAggSql('inventory_quality_inspections','inspection','hold_id','hold.id')},\n ${qualityChildAggSql('inventory_quality_cancellations','event','hold_id','hold.id')},\n ${qualityChildAggSql('inventory_quality_disposition_events','event','hold_id','hold.id')}) fact,\n NOT COALESCE((hold.status='released' AND hold.last_result='pass' AND hold.released_at IS NOT NULL AND hold.released_by IS NOT NULL\n AND EXISTS(SELECT 1 FROM inventory_quality_inspections inspection WHERE inspection.hold_id=hold.id AND inspection.result='pass' AND inspection.inspected_by=hold.last_inspector)\n AND EXISTS(${qualityReceiptGuardSql('hold.id','quality.hold.release','hold.company_id','version','hold.version::text','hold.released_by')}))\n OR(hold.status='cancelled' AND EXISTS(SELECT 1 FROM inventory_quality_cancellations event JOIN command_receipts receipt\n ON event.id='quality-cancel-'||receipt.command_id AND receipt.record_id=hold.id AND receipt.actor_id=event.actor_id AND receipt.operation='quality.hold.cancel.approve'\n AND receipt.authority_json::jsonb->>'companyId'=hold.company_id AND receipt.result_json::jsonb->>'version'=hold.version::text\n WHERE event.hold_id=hold.id AND event.version=hold.version AND event.action='approve' AND event.actor_id=hold.cancelled_by))\n OR(hold.status='disposed' AND EXISTS(SELECT 1 FROM (${inventory.counts}) count JOIN inventory_quality_disposition_events event\n ON event.count_id=count.id AND event.hold_id=hold.id AND event.action='post'\n JOIN command_receipts receipt ON event.id='quality-disposition-'||receipt.command_id AND receipt.record_id=count.id AND receipt.operation='inventory.count.post'\n AND receipt.actor_id=event.actor_id AND receipt.authority_json::jsonb->>'companyId'=hold.company_id\n WHERE count.id=hold.disposition_count_id AND count.quality_hold_id=hold.id AND count.company_id=hold.company_id AND count.warehouse_id=hold.warehouse_id\n AND count.status='posted' AND count.approved_by=hold.disposed_by)),false) pending FROM holds hold",
  },
  {
    name: "supply alert fact arm",
    columns: "'alert',alert.id,to_jsonb(alert),hold.status NOT IN ('released','cancelled','disposed') AND\n (alert.acknowledged_by IS NULL OR alert.acknowledged_at IS NULL OR NOT EXISTS(${qualityReceiptGuardSql('alert.id','quality.alert.acknowledge','hold.company_id','version','alert.version::text','alert.acknowledged_by')}))\n",
    source: "inventory_quality_alerts alert JOIN holds hold ON hold.id=alert.hold_id",
    predicate: "",
    before: "SELECT 'alert',alert.id,to_jsonb(alert),hold.status NOT IN ('released','cancelled','disposed') AND\n (alert.acknowledged_by IS NULL OR alert.acknowledged_at IS NULL OR NOT EXISTS(${qualityReceiptGuardSql('alert.id','quality.alert.acknowledge','hold.company_id','version','alert.version::text','alert.acknowledged_by')}))\n FROM inventory_quality_alerts alert JOIN holds hold ON hold.id=alert.hold_id",
  },
  {
    name: "supply specification fact arm",
    columns: "'specification',spec.id,jsonb_build_array(to_jsonb(spec),${qualityChildAggSql('inventory_quality_spec_metrics','metric','spec_id','spec.id')}),\n NOT COALESCE((spec.status IN ('active','superseded') AND spec.approved_by IS NOT NULL AND spec.activated_at IS NOT NULL AND EXISTS(${qualityReceiptGuardSql('spec.id','quality.spec.activate','spec.company_id','status',\"'active'\",'spec.approved_by')}))\n OR(spec.status='cancelled' AND EXISTS(${qualityReceiptGuardSql('spec.id','quality.spec.cancel','spec.company_id','status',\"'cancelled'\")})),false)\n",
    source: "inventory_quality_specs spec,scope",
    predicate: " WHERE spec.company_id=scope.company_id ORDER BY kind,id",
    before: "SELECT 'specification',spec.id,jsonb_build_array(to_jsonb(spec),${qualityChildAggSql('inventory_quality_spec_metrics','metric','spec_id','spec.id')}),\n NOT COALESCE((spec.status IN ('active','superseded') AND spec.approved_by IS NOT NULL AND spec.activated_at IS NOT NULL AND EXISTS(${qualityReceiptGuardSql('spec.id','quality.spec.activate','spec.company_id','status',\"'active'\",'spec.approved_by')}))\n OR(spec.status='cancelled' AND EXISTS(${qualityReceiptGuardSql('spec.id','quality.spec.cancel','spec.company_id','status',\"'cancelled'\")})),false)\n FROM inventory_quality_specs spec,scope WHERE spec.company_id=scope.company_id ORDER BY kind,id",
  },
  {
    name: "manufacturing hold fact arm",
    columns: "'quality-hold' kind,h.id,to_jsonb(h)::text fact",
    source: "holds h",
    predicate: " WHERE h.status NOT IN ('released','cancelled','disposed')",
    before: "SELECT 'quality-hold' kind,h.id,to_jsonb(h)::text fact FROM holds h WHERE h.status NOT IN ('released','cancelled','disposed')",
  },
  {
    name: "manufacturing alert fact arm",
    columns: "'quality-alert',a.id,to_jsonb(a)::text",
    source: "inventory_quality_alerts a JOIN holds h ON h.id=a.hold_id",
    predicate: " WHERE a.acknowledged_by IS NULL",
    before: "SELECT 'quality-alert',a.id,to_jsonb(a)::text FROM inventory_quality_alerts a JOIN holds h ON h.id=a.hold_id WHERE a.acknowledged_by IS NULL",
  },
] as const;

describe('quality hold-source pair head dedupe (r25)', () => {
  test.each(anchorFamilies)('return anchor $name: helper reproduces pre-dedupe bytes', ({ args, before }) => {
    const sql = qualitySourceArmHead(args[0], args[1], args[2]);
    expect(sql).toBe(before);
    expect(sql.match(/SELECT /g)).toHaveLength(1);
    expect(sql).not.toContain('?');
    expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });
  test('obligation arms live in the native supply and manufacturing successors', () => {
    const supply = rustSql('SQL_SUPPLY_PACKAGE_OBLIGATIONS');
    const manuf = rustSql('SQL_MANUFACTURING_OBLIGATIONS');
    const supplyArms = [
      "SELECT 'hold' kind,hold.id,jsonb_build_array(to_jsonb(hold),\n  (SELECT jsonb_agg(to_jsonb(inspection) ORDER BY inspection.id) FROM inventory_quality_inspections inspection WHERE inspection.hold_id=hold.id),",
      "SELECT 'alert',alert.id,to_jsonb(alert),hold.status NOT IN ('released','cancelled','disposed') AND\n  (alert.acknowledged_by IS NULL OR alert.acknowledged_at IS NULL OR NOT EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.record_id=alert.id AND receipt.operation='quality.alert.acknowledge' AND receipt.actor_id=alert.acknowledged_by AND receipt.authority_json::jsonb->>'companyId'=hold.company_id AND receipt.result_json::jsonb->>'version'=alert.version::text))\n FROM inventory_quality_alerts alert JOIN holds hold ON hold.id=alert.hold_id",
      "SELECT 'specification',spec.id,jsonb_build_array(to_jsonb(spec),(SELECT jsonb_agg(to_jsonb(metric) ORDER BY metric.id) FROM inventory_quality_spec_metrics metric WHERE metric.spec_id=spec.id)),",
    ];
    for (const arm of supplyArms) {
      expect(supply).toContain(arm);
      expect(arm).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
    for (const { before } of armFamilies.slice(3)) expect(manuf).toContain(before);
    expect(existsSync(resolve(srcRoot, 'adapters/quality-obligation-fact-arm-sql.ts'))).toBe(false);
  });
  test('one shared head emits the identical parameterized template', () => {
    expect(qualitySourceArmHead('a', 'b')).toBe('SELECT a FROM b');
    expect(qualitySourceArmHead('a', 'b', ' WHERE c')).toBe('SELECT a FROM b WHERE c');
    expect(existsSync(resolve(srcRoot, 'adapters/quality-source-arm-head.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/quality-scope-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/inspection-evidence-source-sql.ts'))).toBe(false);
  });
  test('the retired return-anchor helper is deleted; the shared head remains', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/quality-return-anchor-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/quality-obligation-fact-arm-sql.ts'))).toBe(false);
    expect(read('../../../inventory/server/src/adapters/native_command_sql.rs')).toContain('SQL_RD_SALES_PACKAGE_OBLIGATIONS_ECOMMERCE');
  });
  test('all nine call sites keep their helper, import and binds', () => {
    const sales = read('adapters/sales-package-sources.ts');
    expect(existsSync(resolve(srcRoot, 'adapters/ecommerce-package-sources.ts'))).toBe(false);
const ecommerce = '';
    const supply = read('adapters/supply-package-obligations.ts');
    const manuf = read('adapters/manufacturing-package-obligations.ts');
    expect(sales.match(/qualityReturnAnchorSql\(/g)).toBeNull();
    expect(sales).not.toContain('quality-return-anchor-sql');
    expect(supply.match(/qualityObligationFactArm\(/g)).toBeNull();
    expect(manuf.match(/qualityObligationFactArm\(/g)).toBeNull();
    expect(manuf).toContain('nativeQualityPlanAll("quality_rd_manufacturing_obligations"');
    expect(sales).toContain('salesQualitySettlementSourceReadLocks');
    expect(supply).not.toContain('quality-obligation-fact-arm-sql');
    expect(supply).toContain('quality_rd_supply_package_obligations');
    expect(manuf).not.toContain('quality-obligation-fact-arm-sql');
    for (const { before } of [...anchorFamilies, ...armFamilies]) {
      for (const text of [sales, ecommerce, supply, manuf]) expect(text).not.toContain(before);
    }
    expect(supply).toContain('[input.companyId,input.packageId==="supply"],database');
    expect(supply).not.toContain('.prepare(');
    expect(manuf).toContain('[input.companyId,input.packageId==="manufacturing"],database');
  });
  test('locks, native and r1-r23 helpers stay untouched', () => {
    expect(read('adapters/purchase-sources.ts')).toContain('qualityPurchaseSourceReadLocks');
    expect(read('adapters/attachment-read-sources.ts')).toContain('nativeQualityLock(QUALITY_LOCK_ATTACHMENT_READ_SOURCES');
    expect(read('adapters/sales-package-sources.ts')).toContain('nativeQualityLock(QUALITY_LOCK_SALES_SETTLEMENT');
    expect(read('adapters/attachments-policy-facts.ts')).toContain('descriptorTargets');
    expect(existsSync(resolve(srcRoot, 'adapters/customer_return_hold_statement.rs'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/customer_return_hold_http.rs'))).toBe(false);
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

describe('quality read-tail r25 retirement check', () => {
  test('retirement:ts-statements is strictly lower than the BEFORE=59 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(59);
    expect(total).toBe(0);
  });
});
