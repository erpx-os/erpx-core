import { describe, expect, test } from 'vitest';
import { readdirSync, readFileSync } from 'node:fs';
import { ppRdRound4ByProjectionIdCompany } from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-round4-sources';
import { ppRd25ByIdCompany } from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r25-sources';

const src = (name: string) => readFileSync(
  new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8',
);
// people-roster.ts still carries an unused import of the retired alias; the oracle asserts
// the alias is gone from the module body rather than editing production for a dead import.
const body = (name: string) => src(name).replace(/^import[\s\S]*?from\s+['"][^'"]+['"];?$/gm, '');

describe('People Payroll round-8 r25 select-star alias fold', () => {
  test('the r25 alias renders byte-identically from the round-4 builder', () => {
    for (const table of ['hr_pay_groups', 'people_roster_requests', 'hr_evaluation_compensation_drafts', 'leave_types']) {
      const expected = `SELECT * FROM ${table} WHERE id=? AND company_id=?`;
      expect(ppRd25ByIdCompany(table)).toBe(expected);
      expect(ppRdRound4ByProjectionIdCompany('*', table)).toBe(expected);
      expect((expected.match(/\?/g) ?? []).length).toBe(2);
    }
  });

  test('the r25 module keeps the consumer-facing name but no local SELECT token', () => {
    const s = src('pp-read-tail-r25-sources.ts');
    expect(s).toContain('export const ppRd25ByIdCompany');
    expect((s.match(/SELECT /g) ?? []).length).toBe(0);
    expect(s).toContain("from './pp-read-tail-round4-sources'");
    expect(s).toContain("ppRdRound4ByProjectionIdCompany('*', table)");
  });

  test('the three migrated callers name native read-plan kinds for their select-star reads', () => {
    // people-evaluation.ts, people-roster.ts and payroll-statutory.ts stopped importing the
    // r25 alias when their select-star reads moved onto native read-plan kinds; the Rust file
    // owns the literal and payroll-statutory.ts reaches its kind through the r26 delegate.
    const reads = src('native_read_sql.rs');
    const exported = src('native-people-payroll-read.ts');
    const delegate = src('pp-read-tail-r26-native.ts');
    for (const [name, kind, sql, reached] of [
      ['people-evaluation.ts', 'people_payroll_rd_evaluation_evidence_by_id', 'SELECT * FROM hr_evaluation_evidence WHERE id=? AND company_id=?', ''],
      ['people-evaluation.ts', 'people_payroll_rd_evaluation_compensation_draft_by_id', 'SELECT * FROM hr_evaluation_compensation_drafts WHERE id=? AND company_id=?', ''],
      ['people-roster.ts', 'people_payroll_rd_roster_week', 'SELECT * FROM people_roster_weeks WHERE company_id=? AND id=?', ''],
      ['people-roster.ts', 'people_payroll_rd_roster_request', 'SELECT * FROM people_roster_requests WHERE company_id=? AND id=?', ''],
      ['payroll-statutory.ts', 'people_payroll_rd_thai_payroll_profile', 'SELECT * FROM hr_thai_payroll_profiles WHERE id=? AND company_id=?', 'pp-read-tail-r26-native.ts'],
    ] as Array<[string, string, string, string]>) {
      const text = src(name);
      const value = kind.startsWith('people_payroll_rd_') ? kind : exported.match(new RegExp(`export const ${kind} = '([^']+)'`))?.[1];
      expect(value, kind).toBeTruthy();
      if (kind.startsWith('people_payroll_rd_')) {
        expect(exported, kind).not.toContain(`export const ${kind.toUpperCase()} = '`);
      }
      expect(body(name), name).not.toContain('ppRd25ByIdCompany(');
      expect(reads.includes(`sql: "${sql}"`) || reads.includes(`"${sql}"`), sql).toBe(true);
      const target = reached ? src(reached) : text;
      expect(target, name + ' native read kind').toContain(kind);
    }
    expect(src('payroll-statutory.ts')).toContain('thaiPayrollProfile<Profile>(database, id, companyId)');
  });

  test('the fold lowers the owner SELECT count below 1139', () => {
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
    expect(total).toBeLessThan(1139);
    expect(total).toBeLessThanOrEqual(1138);
  });
});
