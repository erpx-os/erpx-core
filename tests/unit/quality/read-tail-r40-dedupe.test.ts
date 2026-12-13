import { describe, expect, test, vi } from 'vitest';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
vi.mock('server-only', () => ({}));
import { evidenceHead } from '../../../modules/quality/server/src/adapters/inspection-evidence-source-sql';
const qualitySourceArmHead = (columns: string, source: string, predicate = '') => evidenceHead(columns, ` FROM ${source}`, predicate);

const srcRoot = resolve(__dirname, '../../../modules/quality/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const sha = (sql: string) => createHash('sha256').update(sql).digest('hex');
const writer = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i;

// Byte oracles captured at HEAD before the r40 fold, rendered by the retired
// inline `SELECT ${columns} FROM ${source}${predicate}` in qualitySourceArmHead
// and by the two wrappers that share it (return anchors / obligation facts).
// The head now routes through evidenceHead, so every rendering, bind order and
// spacing must stay byte-identical to these digests. `head` is the exact
// evidenceHead(projection, from, tail) triple each rendering must equal.
type Arm = {
  name: string;
  render: () => string;
  head: [string, string, string];
  before: string;
  digest: string;
  binds: number;
};
const arms: Arm[] = [
  {
    name: 'plain source arm (no predicate)',
    render: () => qualitySourceArmHead('x', 'y'),
    head: ['x', ' FROM y', ''],
    before: 'SELECT x FROM y',
    digest: '08b4aef2127eac679fc3018ea289955a1faf6dd909d501cb9fb4b3f0f751909c',
    binds: 0,
  },
  {
    name: 'source arm with predicate bind',
    render: () => qualitySourceArmHead('x', 'y', ' WHERE z=?'),
    head: ['x', ' FROM y', ' WHERE z=?'],
    before: 'SELECT x FROM y WHERE z=?',
    digest: '2e9dbf22e2400d9b55900184a1d492f79d5989cf8ebd3e6b57e2a6c4be2e6836',
    binds: 1,
  },
  {
    name: 'inventory hold source rows',
    render: () => qualitySourceArmHead('"id", "company_id", "status"', 'inventory_quality_holds'),
    head: ['"id", "company_id", "status"', ' FROM inventory_quality_holds', ''],
    before: 'SELECT "id", "company_id", "status" FROM inventory_quality_holds',
    digest: '96e83c1e6528e2d433e55874f5afe40319447b5934810727c72a5439717284dd',
    binds: 0,
  },
  {
    name: 'alerts join source arm',
    render: () => qualitySourceArmHead('a.id,s.company_id,s.branch_id,NULL::text,s.kind', 'inventory_quality_alerts a JOIN (source_rows) s ON s.id=a.hold_id'),
    head: ['a.id,s.company_id,s.branch_id,NULL::text,s.kind', ' FROM inventory_quality_alerts a JOIN (source_rows) s ON s.id=a.hold_id', ''],
    before: 'SELECT a.id,s.company_id,s.branch_id,NULL::text,s.kind FROM inventory_quality_alerts a JOIN (source_rows) s ON s.id=a.hold_id',
    digest: '77e74d404da7c31c8ea752b5a86bdcfc7e9f450a10d896c40ba229c53076b503',
    binds: 0,
  },
  {
    name: 'return anchor over holds',
    render: () => qualitySourceArmHead('h.id,h.company_id source_company', 'inventory_quality_holds h', " WHERE h.source_type='customer_return'"),
    head: ['h.id,h.company_id source_company', ' FROM inventory_quality_holds h', " WHERE h.source_type='customer_return'"],
    before: "SELECT h.id,h.company_id source_company FROM inventory_quality_holds h WHERE h.source_type='customer_return'",
    digest: '8521756878774de260cb09449e9b570cf3cfd710b6638562ea25cd9fccf6be07',
    binds: 0,
  },
  {
    name: 'return anchor over origins',
    render: () => qualitySourceArmHead('origin.hold_id,origin.company_id', '(origins) origin', " WHERE origin.kind='customer-return'"),
    head: ['origin.hold_id,origin.company_id', ' FROM (origins) origin', " WHERE origin.kind='customer-return'"],
    before: "SELECT origin.hold_id,origin.company_id FROM (origins) origin WHERE origin.kind='customer-return'",
    digest: '7c7dccd6c6edd711c939d667b426bf1e821b4b41c8641590dfb1064b8dd5af68',
    binds: 0,
  },
];

const kpi = (pattern: RegExp) => {
  let total = 0;
  const walk = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) walk(path);
      else if (entry.name.endsWith('.ts')) {
        total += (readFileSync(path, 'utf8').match(pattern) ?? []).length;
      }
    }
  };
  walk(srcRoot);
  return total;
};

describe('quality read-tail r40 source-arm evidence head dedupe', () => {
  test.each(arms)('$name: byte-identical to the pre-dedupe rendering', (t) => {
    const sql = t.render();
    expect(sql).toBe(t.before);
    expect(sha(sql)).toBe(t.digest);
    expect(sql).toBe(evidenceHead(...t.head));
    expect(sql.startsWith('SELECT ')).toBe(true);
    expect(sql.match(/SELECT /g)).toHaveLength(1);
    expect((sql.match(/\?/g) ?? []).length).toBe(t.binds);
    expect(sql.match(/\$[0-9]/g)).toBeNull();
    expect(sql).not.toMatch(writer);
  });

  test('the helper delegates to evidenceHead and owns no inline SELECT', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/quality-source-arm-head.ts'))).toBe(false);
    const head = read('adapters/inspection-evidence-source-sql.ts');
    expect(head).toContain('export const evidenceHead = (projection: string, from: string, tail: string) => `SELECT ${projection}${from}${tail}`;');
    expect(head.match(/SELECT /g)).toHaveLength(1);
    expect(existsSync(resolve(srcRoot, 'adapters/quality-return-anchor-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/quality-obligation-fact-arm-sql.ts'))).toBe(false);
  });

  test('the retired obligation fact arms live in the native successors', () => {
    const registry = read('adapters/native_quality_read_sql.rs');
    const rustSql = (name: string) => {
      const sql = registry.match(new RegExp('const ' + name + ': &str = r#"([\\s\\S]*?)"#;'))?.[1];
      if (sql === undefined) throw new Error(`missing ${name}`);
      return sql;
    };
    const manuf = rustSql('SQL_MANUFACTURING_OBLIGATIONS');
    expect(manuf).toContain("SELECT 'quality-hold' kind,h.id,to_jsonb(h)::text fact FROM holds h WHERE h.status NOT IN ('released','cancelled','disposed')");
    expect(manuf).toContain("SELECT 'quality-alert',a.id,to_jsonb(a)::text FROM inventory_quality_alerts a JOIN holds h ON h.id=a.hold_id WHERE a.acknowledged_by IS NULL");
    expect(sha(manuf)).toBe('11d6cfccc4d33e43988c03553971a140931c95f11dc4fbb4e27e07d1c9be8034');
    const supply = rustSql('SQL_SUPPLY_PACKAGE_OBLIGATIONS');
    expect(supply).toContain("SELECT 'hold' kind,hold.id,jsonb_build_array(to_jsonb(hold),");
    expect(supply).toContain("SELECT 'alert',alert.id,to_jsonb(alert),hold.status NOT IN ('released','cancelled','disposed') AND");
    expect(supply).toContain("SELECT 'specification',spec.id,jsonb_build_array(to_jsonb(spec),");
    expect(sha(supply)).toBe('64542736679ae3e82a214d67cf3154e369808fae4ad1724e316719351a6ea53f');
  });

  test('readers still consume the shared head with no residual inline arms', () => {
    const sites = [
      ['adapters/record-purchases.ts', 'quality_rd_record_source_visible_records'],
      ['adapters/record-purchases.ts', 'quality_rd_record_source_relevant_records'],
    ] as const;
    for (const [path, pin] of sites) expect(read(path)).toContain(pin);
    expect(read('adapters/sales-package-sources.ts')).not.toContain('qualityReturnAnchorSql');
    expect(existsSync(resolve(srcRoot, 'adapters/ecommerce-package-sources.ts'))).toBe(false);
    expect(read('adapters/attachment-read-sources.ts')).toContain('quality_rd_attachment_image_hold');
    expect(read('adapters/supply-package-obligations.ts')).not.toContain('quality-obligation-fact-arm-sql');
    expect(read('adapters/supply-package-obligations.ts')).toContain('quality_rd_supply_package_obligations');
    expect(read('adapters/manufacturing-package-obligations.ts')).toContain('quality_rd_manufacturing_obligations');
    for (const t of arms) {
      expect(existsSync(resolve(srcRoot, 'adapters/quality-source-arm-head.ts'))).toBe(false);
      expect(existsSync(resolve(srcRoot, 'adapters/quality-return-anchor-sql.ts'))).toBe(false);
    }
  });

  test('native registry, CAS guards and all protected locks are untouched', () => {
    expect(read('adapters/native-quality-read.ts')).not.toContain('RD_ATTACH_SPEC_CAS');
    expect(read('adapters/native_quality_read_sql.rs')).toContain('EXISTS(SELECT 1 FROM inventory_quality_specs WHERE id=? AND company_id=? AND version=?)');
    expect(read('adapters/purchase-sources.ts')).toContain('qualityPurchaseSourceReadLocks');
    expect(read('adapters/attachment-read-sources.ts')).toContain('nativeQualityLock(QUALITY_LOCK_ATTACHMENT_READ_SOURCES');
    expect(read('adapters/sales-package-sources.ts')).toContain('salesQualitySettlementSourceReadLocks');
  });

  test('retirement:ts-statements is strictly lower than the BEFORE=22 baseline', () => {
    expect(kpi(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g)).toBeLessThan(22);
    expect(kpi(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g)).toBe(1);
    expect(kpi(/SELECT /g)).toBe(1);
  });
});
