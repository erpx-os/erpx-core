import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { ppRd25ByIdCompany } from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r25-sources';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const quoted = (literal: string) => JSON.stringify(literal);

const table = 'hr_payroll_runs';
const literal = ppRd25ByIdCompany(table);

describe('People Payroll read-tail r25 parameterized family dedupe', () => {
  test('canonical builder owns the exact read-only fragment', () => {
    expect(literal).toBe('SELECT * FROM hr_payroll_runs WHERE id=? AND company_id=?');
    expect(literal).toContain('SELECT ');
    expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });

  test('each caller keeps no local copy and uses one shared symbol', () => {
    const callers: [string, number, string][] = [
      ['leave.ts', 0, 'leave_requests'],
      ['expenses.ts', 0, 'finance_expenses'],
    ];
    for (const [name, count, calledTable] of callers) {
      const s = src(name);
      expect(s, name).not.toContain(quoted(ppRd25ByIdCompany(calledTable)));
      expect(s.match(/ppRd25ByIdCompany/g) ?? [], name).toHaveLength(count + 1);
    }
    expect(src('expense-payment-read.ts')).not.toContain('ppRd25ByIdCompany');
    expect(src('expense-payment-read.ts')).toContain('people_payroll_rd_expense_payment_draft_by_id_company');
    expect(src('expenses.ts')).not.toContain("ppRd25ByIdCompany('finance_expenses')");
    expect(src('expenses.ts')).toContain('people_payroll_rd_expense_by_id');
  });

  test('callers that moved to the native read transport keep their kinds, not the r25 builder', () => {
    // overtime/payroll-statutory/evaluation-read now route through their owner
    // native read helpers; evaluation/lifecycle/roster read native plan kinds.
    expect(src('overtime.ts')).toContain('nativeOvertimeReadRepository');
    expect(src('overtime.ts')).not.toContain('ppRd25ByIdCompany');
    expect(src('payroll-statutory.ts')).toContain("from './native-lane-8/client'");
    expect(src('payroll-statutory.ts')).not.toContain('ppRd25ByIdCompany');
    expect(src('people-evaluation-read.ts')).toContain('evaluationAssessmentRow');
    expect(src('people-evaluation-read.ts')).not.toContain('ppRd25ByIdCompany');
    const evaluation = src('people-evaluation.ts');
    expect(evaluation).toContain('people_payroll_rd_evaluation_compensation_draft');
    expect(evaluation).toContain('people_payroll_rd_evaluation_compensation_draft_by_id');
    expect(evaluation).not.toContain('ppRd25ByIdCompany(');
    const roster = src('people-roster.ts');
    expect(roster).toContain("nativePeoplePayrollReadAll<RosterRequest>('people_payroll_rd_roster_request'");
    expect(roster).not.toContain('ppRd25ByIdCompany(');
    const lifecycle = src('people-lifecycle.ts');
    expect(lifecycle).toContain('nativePeoplePayrollReadAll');
    expect(lifecycle).not.toContain('ppRd25ByIdCompany(');
  });

  test('the shared module delegates the fragment to the round-4 owner builder', () => {
    const s = src('pp-read-tail-r25-sources.ts');
    expect(s).toContain("from './pp-read-tail-round4-sources'");
    expect(s).toContain("ppRdRound4ByProjectionIdCompany('*', table)");
    expect(s).not.toContain('`SELECT * FROM ${table} WHERE id=? AND company_id=?`');
  });

  test('worktree SELECT count is strictly lower than the recorded 1459 r24 baseline', () => {
    const root = new URL('../../../modules/people-payroll/server/src/', import.meta.url);
    const files: URL[] = [];
    const walk = (dir: URL) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = new URL(entry.name + (entry.isDirectory() ? '/' : ''), dir);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(root);
    const total = files.reduce((n, p) => n + (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length, 0);
    expect(total).toBeLessThan(1459);
    expect(total).toBeLessThanOrEqual(1138);
  });
});
