import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
const srcRoot = resolve(__dirname, '../../../modules/quality/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');

describe('quality work-scope tuple family dedupe (r16)', () => {
  const inline = [
    ['?::text company_id,?::text branch_id,NULL::text department_id', 'quality_scope', ' ',
      '(SELECT ?::text company_id,?::text branch_id,NULL::text department_id) quality_scope'],
    ['h.company_id,h.branch_id,NULL::text department_id', 'quality_calendar_scope', ' ',
      '(SELECT h.company_id,h.branch_id,NULL::text department_id) quality_calendar_scope'],
    ['?::text company_id,?::text branch_id,?::text department_id', 'workforce_actor_scope', '',
      '(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope'],
  ] as const;
  test.each(inline)('tuple %s is inlined byte-for-byte in the native registry', (columns, alias, separator, before) => {
    expect(read('adapters/native_quality_read_sql.rs')).toContain(before);
    expect(before.match(/SELECT /g)).toHaveLength(1);
    expect(before).toBe(`(SELECT ${columns})${separator}${alias}`);
  });
  test('the retained current-scope reader shares the tuple with no inline copies', () => {
    expect(read('adapters/attachment-read.ts')).not.toContain('qualityWorkScopeTuple(');
    expect(read('adapters/attachment-read.ts')).toContain('quality_rd_attachment_read_current_scope_plain');
    expect(read('adapters/native_quality_read_sql.rs')).toContain('(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope');
    expect(read('adapters/calendar-quality-facts.ts')).not.toContain('qualityWorkScopeTuple(');
    expect(read('adapters/calendar-quality-facts.ts')).toContain('quality_rd_calendar_quality_facts_enforced');
    const purchases=read('adapters/purchases.ts');
    expect(purchases).toContain('nativeQualityPlanFirst<{allowed:boolean}>("quality_rd_current_scope"');
    expect(purchases).not.toContain('qualityWorkScopeTuple(');
    expect(read('adapters/calendar-quality-facts.ts')).not.toContain('(SELECT h.company_id,h.branch_id,NULL::text department_id)');
    expect(read('adapters/attachment-read.ts')).not.toContain('FROM(SELECT ?::text company_id');
    expect(existsSync(resolve(srcRoot, 'adapters/quality-work-scope-sql.ts'))).toBe(false);
  });
});

describe('quality native source wrapper family dedupe (r16)', () => {
  test('the TS wrapper and ecommerce sources are retired to the native registry', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/native-source-wrapper-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/ecommerce-package-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'public/ecommerce-package-sources.ts'))).toBe(false);
    const native = read('../../../inventory/server/src/adapters/native_command_sql.rs');
    expect(native).toContain('SQL_RD_SALES_PACKAGE_OBLIGATIONS_ECOMMERCE');
    expect(native).toContain("native.kind='customer-return' AND native.owner_id IN (SELECT id FROM");
  });
});

describe('quality executive evidence join family dedupe (r16)', () => {
  const list = 'i.id,i.hold_id,i.result,i.created_at,i.reviewed_version,p.name product_name,w.name warehouse_name';
  test('the retained evidence reader routes through the native plan with no inline copy', () => {
    const text = read('adapters/executive-main-evidence-sources.ts');
    expect(text.match(/inspectionEvidenceSource\(/g)).toBeNull();
    expect(text).toContain('quality_rd_hold_evidence_parent');
    expect(text).toContain('quality_rd_inspection_evidence');
    expect(text).not.toContain(`SELECT ${list}`);
    expect(text).not.toContain('SELECT i.id,i.hold_id,i.result,i.evidence,i.inspected_by');
    expect(existsSync(resolve(srcRoot, 'adapters/inspection-evidence-source-sql.ts'))).toBe(false);
  });
});

describe('quality read-tail r16 retirement check', () => {
  test('retirement:ts-statements stays strictly below the BEFORE=75 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(75);
    expect(total).toBe(0);
  });
  test('the three helpers are read-only and leave locks and prior families untouched', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/inspection-evidence-source-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/quality-work-scope-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/native-source-wrapper-sql.ts'))).toBe(false);
    expect(read('adapters/sales-package-sources.ts')).toContain('nativeQualityLock(QUALITY_LOCK_SALES_SETTLEMENT');
    expect(read('adapters/attachment-read.ts')).toContain('qualityAttachmentReadSourceLocks');
    expect(existsSync(resolve(srcRoot, 'adapters/quality-lineage-recursion-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/quality-child-agg-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/quality-receipt-guard-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/quality-source-rows-sql.ts'))).toBe(false);
  });
});
