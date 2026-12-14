import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const adapters = resolve(__dirname, '../../../modules/talent/server/src/adapters');
const src = (name: string) => readFileSync(resolve(adapters, name), 'utf8');

describe('Talent read-tail r40 straggler projection-head family', () => {
  test('scope-sql stragglers and the r37 head are deleted', () => {
    expect(existsSync(resolve(adapters, 'talent-scope-sql.ts'))).toBe(false);
    expect(existsSync(resolve(adapters, 'talent-read-tail-r37-sources.ts'))).toBe(false);
  });

  test('no retained straggler delegates to the r37 head', () => {
    expect(existsSync(resolve(adapters, 'talent-scope-sql.ts'))).toBe(false);
    // Dead product-entry assignment-version guard deleted; successor is native.
    const productEntry = src('product-entry.ts');
    expect(productEntry).not.toContain('assignmentVersionGuard');
    expect(productEntry).not.toContain('selectProjection');
    expect(productEntry).not.toContain('FROM assignments');
  });

  test('no universal head remains; locks, owner boundary and native reads stay untouched', () => {
    expect(existsSync(resolve(adapters, 'talent-read-tail-r37-sources.ts'))).toBe(false);
    expect(existsSync(resolve(adapters, 'talent-scope-sql.ts'))).toBe(false);
    expect(src('attachment-read-sources.ts')).toContain('talent_rd_attachment_source_locks');
    expect(src('attachment-purchases.ts')).toContain('talent_rd_assignment_share_lock');
    expect(readFileSync(resolve(__dirname, '../../../modules/people-payroll/server/src/adapters/people-handoffs.ts'), 'utf8')).toContain('talent_rd_consume_hire_candidate_lock');
    expect(src('native-talent-read.ts')).toContain('nativeTalentReadFirst');
    expect(existsSync(resolve(adapters, 'talent-read-tail-r36-sources.ts'))).toBe(false);
    expect(src('package-obligations.ts')).toContain('talent_rd_package_obligation_locks');
  });

  test('lowers the talent owner SELECT KPI from BEFORE=19 to 0', () => {
    const files: string[] = [];
    const walk = (d: string) => {
      for (const e of readdirSync(d, { withFileTypes: true }) as Dirent[]) {
        const p = resolve(d, e.name);
        if (e.isDirectory()) walk(p);
        else if (e.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(resolve(__dirname, '../../../modules/talent/server/src'));
    let count = 0;
    for (const f of files) count += (readFileSync(f, 'utf8').match(/\bSELECT\b/g) ?? []).length;
    expect(count).toBe(0);
    expect(count).toBeLessThan(19);
  });
});
