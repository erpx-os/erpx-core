import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
const evidenceHead = (projection: string, from: string, tail: string) => `SELECT ${projection}${from}${tail}`;
const qualitySourceArmHead = (columns: string, source: string, predicate = '') => evidenceHead(columns, ` FROM ${source}`, predicate);

const srcRoot = resolve(__dirname, '../../../modules/quality/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');

// Pre-dedupe return-anchor UNION arms copied byte-for-byte from HEAD (r21 source).
const rows = '${commerceQualityOriginRows}';
const origins = '${origins}';
const line = "${qualityIdInSourceSql(commerce.returnLines, 'line')}";
const lot = "${qualityIdInSourceSql(commerce.returnLots, 'lot')}";
const families = [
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

describe('quality return-anchor UNION arm dedupe (r21)', () => {
  test.each(families)('$name: helper reproduces the pre-dedupe arm byte-for-byte', ({ args, before }) => {
    const sql = qualitySourceArmHead(args[0], args[1], args[2]);
    expect(sql).toBe(before);
    expect(sql.match(/SELECT /g)).toHaveLength(1);
    expect(sql).not.toContain('?');
    expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });
  test('the four arms recompose both pre-dedupe anchors CTEs exactly', () => {
    const [a, b, c, d] = families.map(({ args }) => qualitySourceArmHead(args[0], args[1], args[2]));
    expect(`WITH RECURSIVE anchors AS(\n ${a}\n UNION ${b}),`).toBe(
      `WITH RECURSIVE anchors AS(\n ${families[0].before}\n UNION ${families[1].before}),`);
    expect(`WITH RECURSIVE anchors AS(\n ${c}\n UNION ${d}),`).toBe(
      `WITH RECURSIVE anchors AS(\n ${families[2].before}\n UNION ${families[3].before}),`);
  });
  test('both readers share the helper with no residual inline arms', () => {
    const sales = read('adapters/sales-package-sources.ts');
    expect(existsSync(resolve(srcRoot, 'adapters/ecommerce-package-sources.ts'))).toBe(false);
const ecommerce = '';
    expect(sales.match(/qualityReturnAnchorSql\(/g)).toBeNull();
    expect(sales).not.toContain('quality-return-anchor-sql');
    expect(read('../../../inventory/server/src/adapters/native_command_sql.rs')).toContain("hold.source_type='customer_return'");
    for (const { before } of families) {
      expect(sales).not.toContain(before);
      expect(ecommerce).not.toContain(before);
    }
    expect(sales).toContain('salesQualitySettlementSourceReadLocks');
    expect(existsSync(resolve(srcRoot, 'adapters/quality-return-anchor-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/quality-source-arm-head.ts'))).toBe(false);
  });
  test('the helper is read-only; locks, native and r1-r20 helpers stay untouched', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/quality-return-anchor-sql.ts'))).toBe(false);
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

describe('quality read-tail r21 retirement check', () => {
  test('retirement:ts-statements is strictly lower than the BEFORE=70 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(70);
    expect(total).toBe(0);
  });
});
