import { describe, expect, test } from 'vitest';
import { readdirSync, readFileSync } from 'node:fs';
import { ppRdRound4ByProjectionIdCompany } from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-round4-sources';
import { ppRd33FourColByIdCompany } from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r33-sources';

const src = (name: string) => readFileSync(
  new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8',
);

describe('People Payroll round-7 r33 id/company alias fold', () => {
  test('the r33 alias renders byte-identically from the round-4 builder', () => {
    for (const [cols, table] of [
      ['status,version,definition,review_snapshot', 'people_lifecycle_cases'],
      ['source_type,source_id,status,version', 'hr_payment_batches'],
      ['id,status,version,input_digest', 'hr_payroll_runs'],
      ['id,version,status,merged_into_id', 'hr_people'],
    ]) {
      const expected = `SELECT ${cols} FROM ${table} WHERE id=? AND company_id=?`;
      expect(ppRd33FourColByIdCompany(cols, table)).toBe(expected);
      expect(ppRdRound4ByProjectionIdCompany(cols, table)).toBe(expected);
      expect((expected.match(/\?/g) ?? []).length).toBe(2);
    }
    for (const star of ['SELECT * FROM overtime_payroll_handoffs WHERE request_id=? AND company_id=?', 'SELECT * FROM people_lifecycle_cases WHERE company_id=? AND id=?']) {
      expect(src('native_read_sql.rs'), star).toContain(star);
      expect((star.match(/\?/g) ?? []).length).toBe(2);
    }
  });

  test('the r33 module delegates its id/company head and declares no star head', () => {
    const s = src('pp-read-tail-r33-sources.ts');
    expect((s.match(/export const /g) ?? []).length).toBe(1);
    expect((s.match(/SELECT /g) ?? []).length).toBe(0);
    expect(s).not.toContain('ppRd33StarByTwoPredicates');
    expect(s).not.toContain('SELECT * FROM');
    expect(s).toContain("from './pp-read-tail-round4-sources'");
    expect(s).toContain('ppRdRound4ByProjectionIdCompany(cols, table)');
    const reads = src('native_read_sql.rs');
    expect(reads).toContain('SELECT * FROM overtime_payroll_handoffs WHERE request_id=? AND company_id=?');
    expect(reads).toContain('SELECT * FROM people_lifecycle_cases WHERE company_id=? AND id=?');
    expect(src('project-worker-startup-jobs.ts')).toContain('ppRd33FourColByIdCompany');
  });

  test('the two migrated callers name native read-plan kinds for their id/company reads', () => {
    // payroll-readiness.ts and people-payroll.ts stopped importing the r33 alias when their
    // id/company reads moved onto native read-plan kinds; the Rust file owns the literal.
    const reads = src('native_read_sql.rs');
    const exported = src('native-people-payroll-read.ts');
    for (const [name, kind, literal] of [
      ['payroll-readiness.ts', 'people_payroll_rd_payroll_submit_review_run', 'SELECT id,status,version,input_digest FROM hr_payroll_runs WHERE id=? AND company_id=?'],
      ['people-payroll.ts', 'people_payroll_rd_payment_batch_retry', 'SELECT source_type,source_id,status,version FROM hr_payment_batches WHERE id=? AND company_id=?'],
    ] as Array<[string, string, string]>) {
      const text = src(name);
      const value = kind.startsWith('people_payroll_rd_') ? kind : exported.match(new RegExp(`export const ${kind} = '([^']+)'`))?.[1];
      expect(value, kind).toBeTruthy();
      if (kind.startsWith('people_payroll_rd_')) {
        expect(exported, name).not.toContain(`export const ${kind.toUpperCase()} = '`);
      }
      expect(text).not.toContain('ppRd33FourColByIdCompany');
      expect(text).toContain(kind);
      expect(reads).toContain(`sql: "${literal}"`);
    }
  });

  test('the fold lowers the owner SELECT count below 1140', () => {
    const root = new URL('../../../modules/people-payroll/server/src/', import.meta.url);
    const files: URL[] = [];
    const walk = (dir: URL) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = new URL(entry.name + (entry.isDirectory() ? '/' : ''), dir);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) files.push(path);
      }
    };
    walk(root);
    const total = files.reduce((n, path) => n + (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length, 0);
    expect(total).toBeLessThan(1140);
    expect(total).toBeLessThanOrEqual(1139);
  });
});
