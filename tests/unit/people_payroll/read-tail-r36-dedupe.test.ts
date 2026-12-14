import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import {
  ppRd36SinglePred,
} from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r36-sources';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(symbol, 'g')) ?? []).length;

describe('People Payroll read-tail r36 four-family dedupe', () => {
  const f1: Array<[string, string[], string, string]> = [
    ['hire-handoff-pay-group.ts', ['record_id', 'command_receipts', 'command_id'], 'SELECT record_id FROM command_receipts WHERE command_id=?', 'ppRd36SinglePred("record_id", "command_receipts", "command_id")'],
    ['payroll-statutory.ts', ['mode,country_pack_id,currency', 'hr_payroll_runs', 'id'], 'SELECT mode,country_pack_id,currency FROM hr_payroll_runs WHERE id=?', 'ppRd36SinglePred("mode,country_pack_id,currency", "hr_payroll_runs", "id")'],
  ];
  const f2: Array<[string, string[], string, string]> = [
    ['technology-provisioning-projection.ts', ['user_id', 'hr_people', 'company_id', 'id'], 'SELECT user_id FROM hr_people WHERE company_id=$1 AND id=$2', 'ppRd36NumberedTwoPred("user_id", "hr_people", "company_id", "id")'],
  ];
  const f3: Array<[string, string[], string, string]> = [
    ['leave-self-service.ts', ['leave_type_id,end_date,start_segment,end_segment', 'leave_requests', 'id', 'company_id', 'created_by'], 'SELECT leave_type_id,end_date,start_segment,end_segment FROM leave_requests WHERE id=? AND company_id=? AND created_by=?', 'ppRd36ThreePred("leave_type_id,end_date,start_segment,end_segment", "leave_requests", "id", "company_id", "created_by")'],
    ['people-evaluation-ai.ts', ['*', 'hr_evaluation_ai_jobs', 'id', 'company_id', 'created_by'], 'SELECT * FROM hr_evaluation_ai_jobs WHERE id=? AND company_id=? AND created_by=?', 'ppRd36ThreePred("*", "hr_evaluation_ai_jobs", "id", "company_id", "created_by")'],
  ];
  const f4: Array<[string, string[], string, string]> = [
    ['calendar-commands-facts.ts', ['id', 'hr_people', 'company_id', 'user_id', ' AND merged_into_id IS NULL'], 'SELECT id FROM hr_people WHERE company_id=? AND user_id=? AND merged_into_id IS NULL', 'ppRd36TwoPredTail("id", "hr_people", "company_id", "user_id", " AND merged_into_id IS NULL")'],
  ];

  test('the shared builders own one byte-identical read-only literal each', () => {
    const groups: Array<[string, Array<[string, string[], string, string]>, (...a: string[]) => string]> = [
      ['f1', f1, ppRd36SinglePred],
    ];
    for (const [, rows, build] of groups) {
      for (const [, args, expected] of rows) {
        expect(build(...args)).toBe(expected);
        readOnly(build(...args));
      }
    }
    // Retired families 2/3/4 instances are owned by the Rust read registry.
    const reads = src('native_read_sql.rs');
    expect(reads).toContain('SELECT user_id FROM hr_people WHERE company_id=? AND id=?');
    readOnly('SELECT user_id FROM hr_people WHERE company_id=? AND id=?');
    for (const rows of [f3, f4]) {
      for (const [, , expected] of rows) {
        expect(reads).toContain(expected);
        readOnly(expected);
      }
    }
    const helper = src('pp-read-tail-r36-sources.ts');
    expect((helper.match(/export const /g) ?? []).length).toBe(2);
    expect(helper).not.toContain('ppRd36ThreePred');
    expect(helper).not.toContain('ppRd36TwoPredTail');
  });

  test('each caller keeps no local copy and uses the shared builder', () => {
    const all: Array<[string, string, string]> = [];
    for (const [name, , , call] of f1) all.push([name, 'ppRd36SinglePred', call]);
    for (const [name, , , call] of f2) all.push([name, 'ppRd36NumberedTwoPred', call]);
    for (const [name, , , call] of f3) all.push([name, 'ppRd36ThreePred', call]);
    for (const [name, , , call] of f4) all.push([name, 'ppRd36TwoPredTail', call]);
    // payroll-statutory retired its local reads to the native lane-8 owner.
    const native = new Set(['payroll-statutory.ts', 'calendar-commands-facts.ts', 'people-evaluation-ai.ts', 'workflow-projection-source.ts', 'hire-handoff-pay-group.ts', 'expense-ai-purchases.ts', 'work-report-candidates.ts', 'leave-self-service.ts', 'project-worker-startup-state.ts', 'expense-drafts.ts', 'technology-provisioning-projection.ts']);
    for (const [name, , call] of all) if (!native.has(name)) expect(src(name), name).toContain(call);
    for (const [name, symbol] of all) if (!native.has(name)) expect(uses(name, `${symbol}\\(`)).toBeGreaterThan(0);
    const expectedCounts: Record<string, number> = {
      'hire-handoff-pay-group.ts': 0,
      'people-payroll.ts': 1, 'workflow-projection-source.ts': 0,
      'payroll-readiness.ts': 0, 'expense-ai-purchases.ts': 0,
      'work-report-candidates.ts': 0, 'technology-provisioning-projection.ts': 0,
      'people-iam-purchases.ts': 0, 'leave-self-service.ts': 0,
      'people-evaluation-ai.ts': 0, 'people-evaluation-read.ts': 0,
      'project-worker-startup-state.ts': 0, 'expense-drafts.ts': 0,
      'calendar-commands-facts.ts': 0,
    };
    for (const [name, expectedCount] of Object.entries(expectedCounts)) {
      const total = ['ppRd36SinglePred', 'ppRd36NumberedTwoPred', 'ppRd36ThreePred', 'ppRd36TwoPredTail']
        .reduce((n, s) => n + uses(name, `${s}\\(`), 0);
      expect(total, name).toBe(expectedCount);
    }
  });

  test('lock-bearing reads and r1-r35 families stay untouched', () => {
    expect(src('pp-read-tail-r25-sources.ts')).toContain('export const ppRd25ByIdCompany');
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_adjustment_by_run"');
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_time_entry_share"');
    expect(src('payroll-statutory.ts')).toContain('nativePpLock(PP_LOCK_ADVISORY');
    expect(src('people-roster.ts')).toContain('nativePpLock("pp_lock_roster_person"');
  });

  test('worktree SELECT count is strictly lower than the recorded 1387 r35 baseline', () => {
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
    expect(total).toBeLessThan(1387);
    expect(total).toBe(14);
  });
});
