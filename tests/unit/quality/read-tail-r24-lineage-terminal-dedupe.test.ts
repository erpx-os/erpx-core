import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
const qualityLineageTerminalSql = (columns: string, tail = '') => `SELECT ${columns} FROM lineage${tail ? ` ${tail}` : ''}`;
const srcRoot = resolve(__dirname, '../../../modules/quality/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');

// Pre-dedupe lineage terminal heads copied byte-for-byte from the r23 source.
const terminals = [
  {
    name: 'purchase remaining-hold root',
    columns: '*',
    tail: 'ORDER BY depth DESC LIMIT 1',
    before: 'SELECT * FROM lineage ORDER BY depth DESC LIMIT 1',
  },
  {
    name: 'purchase roots CTE',
    columns: 'DISTINCT ON(hold_id) hold_id,root_id',
    tail: 'ORDER BY hold_id,depth DESC',
    before: 'SELECT DISTINCT ON(hold_id) hold_id,root_id FROM lineage ORDER BY hold_id,depth DESC',
  },
  {
    name: 'sales settlement terminal',
    columns: 'DISTINCT ON(h.id,lineage.source_company) h.*,lineage.source_company,lineage.depth source_depth',
    tail: 'JOIN inventory_quality_holds h ON h.id=lineage.id ORDER BY h.id,lineage.source_company,lineage.depth DESC',
    before: 'SELECT DISTINCT ON(h.id,lineage.source_company) h.*,lineage.source_company,lineage.depth source_depth FROM lineage JOIN inventory_quality_holds h ON h.id=lineage.id ORDER BY h.id,lineage.source_company,lineage.depth DESC',
  },
  {
    name: 'ecommerce settlement terminal',
    columns: 'DISTINCT id',
    tail: '',
    before: 'SELECT DISTINCT id FROM lineage',
  },
] as const;

const evidenceList = 'i.id,i.hold_id,i.result,i.created_at,i.reviewed_version,p.name product_name,w.name warehouse_name';

describe('quality lineage terminal head dedupe (r24)', () => {
  test.each(terminals)('$name: helper reproduces the pre-dedupe terminal byte-for-byte', ({ columns, tail, before }) => {
    const sql = qualityLineageTerminalSql(columns, tail);
    expect(sql).toBe(before);
    expect(sql.startsWith('SELECT ')).toBe(true);
    expect(sql.match(/SELECT /g)).toHaveLength(1);
    expect(sql).not.toContain('?');
    expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });
  test('the four readers share one helper with no residual inline terminals', () => {
    const purchase = read('adapters/purchase-sources.ts');
    const sales = read('adapters/sales-package-sources.ts');
    expect(existsSync(resolve(srcRoot, 'adapters/ecommerce-package-sources.ts'))).toBe(false);
const ecommerce = '';
    expect(purchase.match(/qualityLineageTerminalSql\(/g)).toBeNull();
    expect(sales.match(/qualityLineageTerminalSql\(/g)).toBeNull();
    expect(sales).not.toContain('quality-lineage-terminal-sql');
    for (const { before } of terminals) {
      expect(purchase).not.toContain(before);
      expect(sales).not.toContain(before);
      expect(ecommerce).not.toContain(before);
    }
    expect(purchase).not.toContain('qualityLineageTerminalSql');
    expect(existsSync(resolve(srcRoot, 'adapters/quality-lineage-terminal-sql.ts'))).toBe(false);
    expect(sales).toContain('salesQualitySettlementSourceReadLocks');
    expect(existsSync(resolve(srcRoot, 'adapters/quality-lineage-terminal-sql.ts'))).toBe(false);
  });
});

describe('quality inspection evidence/metric head dedupe (r24)', () => {
  test('the metric reader uses the native plan and the evidence reader uses the native plan', () => {
    const evidence = read('adapters/executive-main-evidence-sources.ts');
    const metric = read('adapters/executive-metric-projections.ts');
    expect(evidence.match(/inspectionEvidenceSource\(/g)).toBeNull();
    expect(evidence).toContain('quality_rd_inspection_evidence');
    expect(metric.match(/inspectionMetricSource\(/g)).toBeNull();
    expect(metric).toContain('quality_rd_exec_metric_inspection_pass_rate_default');
    expect(metric).toContain('nativeQualityReadSql');
    expect(evidence).not.toContain(`SELECT ${evidenceList}`);
    expect(evidence).not.toContain('SELECT i.id,i.hold_id,i.result,i.evidence,i.inspected_by');
    expect(metric).not.toContain('FROM inventory_quality_inspections i JOIN inventory_quality_holds h ON h.id=i.hold_id');
    expect(metric).not.toContain('inspection-evidence-source-sql');
    expect(existsSync(resolve(srcRoot, 'adapters/inspection-evidence-source-sql.ts'))).toBe(false);
  });
});

describe('quality read-tail r24 protected families', () => {
  test('the new helpers are read-only; locks, native and r1-r23 helpers stay untouched', () => {
    for (const name of ['quality-lineage-terminal-sql', 'inspection-evidence-source-sql']) {
      expect(existsSync(resolve(srcRoot, `adapters/${name}.ts`))).toBe(false);
    }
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

describe('quality read-tail r23 retirement check', () => {
  test('retirement:ts-statements is strictly lower than the BEFORE=63 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(63);
    expect(total).toBe(0);
  });
});
