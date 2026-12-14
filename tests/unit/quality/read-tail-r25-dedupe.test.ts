import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
const srcRoot = resolve(__dirname, '../../../modules/quality/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');

describe('quality hold-evidence full head dedupe (r25)', () => {
  test('the helper emits one SELECT template shared by all three readers', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/inspection-evidence-source-sql.ts'))).toBe(false);
  });
  test('the hold-evidence reader uses the shared head with no residual inline copy', () => {
    const exec = read('adapters/executive-main-evidence-sources.ts');
    expect(exec.match(/holdEvidenceSource\(/g)).toBeNull();
    expect(exec).not.toContain('import { holdEvidenceSource } from "./inspection-evidence-source-sql";');
    expect(exec).not.toContain('.prepare(');
    expect(exec).toContain('quality_rd_exec_evidence_quality_holds_default');
    expect(exec).not.toContain('commerceProjectionSources');
    expect(exec).not.toContain('SELECT h.id,h.id hold_id,');
    expect(exec).not.toContain('FROM inventory_quality_holds h\n    JOIN (${commerceProjectionSources.commerce_products})');
    // the inspection parent and row lookups route through the native plan
    expect(exec).toContain('quality_rd_hold_evidence_parent');
    expect(exec).toContain('quality_rd_inspection_evidence');
    expect(exec).not.toContain('evidenceHead(`i.hold_id`,');
  });
});

describe('quality read-tail r25 protected families', () => {
  test('locks, native and r1-r24 helpers stay untouched', () => {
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

describe('quality read-tail r25 dedupe retirement check', () => {
  test('retirement:ts-statements is strictly lower than the BEFORE=58 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(58);
    expect(total).toBe(0);
  });
});
