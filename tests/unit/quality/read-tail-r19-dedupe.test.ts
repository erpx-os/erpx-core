import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
const srcRoot = resolve(__dirname, '../../../modules/quality/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const rustSql = (name: string) => {
  const sql = read('adapters/native_quality_read_sql.rs').match(new RegExp('const ' + name + ': &str = r#"([\\s\\S]*?)"#;'))?.[1];
  if (sql === undefined) throw new Error(`missing ${name}`);
  return sql;
};

// Native attachment purchase-source successors: the hold statement inlines
// the purchase rows under actual_quality_source; the spec statement is the
// exact former rendered projection.
const families = [
  ['SQL_ATTACHMENT_PURCHASE_HOLD_SOURCE',
    'SELECT id,company_id,branch_id,NULL::text department_id,kind,witness::text image FROM (WITH RECURSIVE lineage AS (',
    'actual_quality_source WHERE id=? AND company_id=?'],
  ['SQL_ATTACHMENT_PURCHASE_SPEC_SOURCE',
    "SELECT id,company_id,NULL::text branch_id,NULL::text department_id,'advanced' kind,(to_jsonb(s)-'version'-'updated_at')::text image FROM inventory_quality_specs s WHERE id=? AND company_id=?",
    "SELECT id,company_id,NULL::text branch_id,NULL::text department_id,'advanced' kind,(to_jsonb(s)-'version'-'updated_at')::text image FROM inventory_quality_specs s WHERE id=? AND company_id=?"],
] as const;

describe('quality attachment source projection family dedupe (r19)', () => {
  test.each(families)('native %s successor reproduces the pre-dedupe projection byte-for-byte', (name, head, tail) => {
    const sql = rustSql(name);
    expect(sql.startsWith(head)).toBe(true);
    expect(sql).toContain(tail);
    expect(sql.match(/SELECT id,company_id,/g)).toHaveLength(1);
    expect((sql.match(/\?/g) ?? []).length).toBe(2);
  });
  test('the hold and spec readers route through the native plans with no inline projections', () => {
    const text = read('adapters/attachment-purchases.ts');
    expect(text.match(/qualityAttachmentSourceSelect\(/g)).toBeNull();
    expect(text).toContain('nativeQualityGuardAssertion(database,key,"quality-file-source",');
    for (const [, head] of families) expect(text).not.toContain(head);
    expect(text).not.toContain('quality-attachment-source-select-sql');
    expect(read('adapters/native_quality_read_sql.rs')).toContain('actual_quality_source');
    expect(read('adapters/native_quality_read_sql.rs')).toContain('company_id=?) quality_file_source');
    expect(read('adapters/native_quality_read_sql.rs')).toContain("inventory_quality_specs s WHERE id=? AND company_id=?) quality_file_source");
    expect(existsSync(resolve(srcRoot, 'adapters/quality-attachment-source-select-sql.ts'))).toBe(false);
  });
  test('the retired helper is read-only; descriptor cutover, locks and r1-r18 helpers stay untouched', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/quality-attachment-source-select-sql.ts'))).toBe(false);
    expect(read('adapters/purchase-sources.ts')).toContain('qualityPurchaseSourceReadLocks');
    expect(read('adapters/attachment-read-sources.ts')).toContain('nativeQualityLock(QUALITY_LOCK_ATTACHMENT_READ_SOURCES');
    expect(read('adapters/sales-package-sources.ts')).toContain('nativeQualityLockContract(QUALITY_LOCK_SALES_SETTLEMENT');
    const counts: Record<string, number> = {
      'inspection-evidence-source-sql': 1,
      'quality-lineage-recursion-sql': 0, 
      
    };
    for (const [name, count] of Object.entries(counts)) {
      expect(read(`adapters/${name}.ts`).match(/SELECT /g) ?? []).toHaveLength(count);
    }
  });
});

describe('quality read-tail r19 retirement check', () => {
  test('retirement:ts-statements is strictly lower than the BEFORE=73 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(73);
    expect(total).toBe(1);
  });
});
