import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/quality/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const sha = (sql: string) => createHash('sha256').update(sql).digest('hex');
const rustSql = (name: string) => {
  const sql = read('adapters/native_quality_read_sql.rs').match(new RegExp('const ' + name + ': &str = r#"([\\s\\S]*?)"#;'))?.[1];
  if (sql === undefined) throw new Error(`missing ${name}`);
  return sql;
};

// Pre-dedupe obligation fact UNION arms copied byte-for-byte from the r22 source.
// Each arm differs only in projection, source relation and optional predicate.
const families = [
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


describe('quality obligation fact ARM dedupe (r23)', () => {
  test('the native supply successor inlines the three supply arms in order', () => {
    const supply = rustSql('SQL_SUPPLY_PACKAGE_OBLIGATIONS');
    const hold = "SELECT 'hold' kind,hold.id,jsonb_build_array(to_jsonb(hold),\n  (SELECT jsonb_agg(to_jsonb(inspection) ORDER BY inspection.id) FROM inventory_quality_inspections inspection WHERE inspection.hold_id=hold.id),";
    const alert = "SELECT 'alert',alert.id,to_jsonb(alert),hold.status NOT IN ('released','cancelled','disposed') AND\n  (alert.acknowledged_by IS NULL OR alert.acknowledged_at IS NULL OR NOT EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.record_id=alert.id AND receipt.operation='quality.alert.acknowledge' AND receipt.actor_id=alert.acknowledged_by AND receipt.authority_json::jsonb->>'companyId'=hold.company_id AND receipt.result_json::jsonb->>'version'=alert.version::text))\n FROM inventory_quality_alerts alert JOIN holds hold ON hold.id=alert.hold_id";
    const spec = "SELECT 'specification',spec.id,jsonb_build_array(to_jsonb(spec),(SELECT jsonb_agg(to_jsonb(metric) ORDER BY metric.id) FROM inventory_quality_spec_metrics metric WHERE metric.spec_id=spec.id)),";
    for (const arm of [hold, alert, spec]) {
      expect(supply).toContain(arm);
      expect(arm).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
    expect(supply.indexOf(alert)).toBeGreaterThan(supply.indexOf(hold));
    expect(supply.indexOf(spec)).toBeGreaterThan(supply.indexOf(alert));
    expect(supply.endsWith('FROM inventory_quality_specs spec,scope WHERE spec.company_id=scope.company_id ORDER BY kind,id')).toBe(true);
    expect(sha(supply)).toBe('64542736679ae3e82a214d67cf3154e369808fae4ad1724e316719351a6ea53f');
  });
  test('the native manufacturing successor inlines both obligation arms byte-for-byte', () => {
    const manuf = rustSql('SQL_MANUFACTURING_OBLIGATIONS');
    const [d, e] = families.slice(3).map(({ before }) => before);
    expect(manuf).toContain(d);
    expect(manuf).toContain(e);
    expect(manuf.indexOf(e)).toBeGreaterThan(manuf.indexOf(d));
    expect(manuf.endsWith('ORDER BY kind,id')).toBe(true);
    expect(sha(manuf)).toBe('11d6cfccc4d33e43988c03553971a140931c95f11dc4fbb4e27e07d1c9be8034');
  });
  test('the supply reader shares the helper and manufacturing uses the native plan', () => {
    const supply = read('adapters/supply-package-obligations.ts');
    const manuf = read('adapters/manufacturing-package-obligations.ts');
    expect(supply.match(/qualityObligationFactArm\(/g)).toBeNull();
    expect(supply).toContain('nativeQualityPlanAll<{kind:string;id:string;fact:unknown;pending:boolean}>("quality_rd_supply_package_obligations",[input.companyId,input.packageId==="supply"],database)');
    expect(manuf.match(/qualityObligationFactArm\(/g)).toBeNull();
    expect(manuf).toContain('nativeQualityPlanAll("quality_rd_manufacturing_obligations"');
    for (const { before } of families) {
      expect(supply).not.toContain(before);
      expect(manuf).not.toContain(before);
    }
    expect(supply).not.toContain('quality-obligation-fact-arm-sql');
    expect(manuf).not.toContain('quality-obligation-fact-arm-sql');
    expect(existsSync(resolve(srcRoot, 'adapters/quality-obligation-fact-arm-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/quality-source-arm-head.ts'))).toBe(false);
  });
  test('the helper is read-only; locks, native and r1-r22 helpers stay untouched', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/quality-obligation-fact-arm-sql.ts'))).toBe(false);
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
    };
    for (const [name, count] of Object.entries(counts)) {
      expect(existsSync(resolve(srcRoot, `adapters/${name}.ts`))).toBe(false);
    }
  });
});

describe('quality read-tail r23 retirement check', () => {
  test('retirement:ts-statements is strictly lower than the BEFORE=67 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(67);
    expect(total).toBe(0);
  });
});
