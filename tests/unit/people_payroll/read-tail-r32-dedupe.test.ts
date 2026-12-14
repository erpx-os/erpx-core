import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { ppRd32TwoColProjection } from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r32-sources';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(symbol, 'g')) ?? []).length;

describe('People Payroll read-tail r32 two-column projection family dedupe', () => {
  test('canonical builder owns the exact read-only two-predicate projection', () => {
    const normal = ppRd32TwoColProjection('pay_group_id,period_end', 'hr_payroll_runs', 'id', 'company_id');
    expect(normal).toBe('SELECT pay_group_id,period_end FROM hr_payroll_runs WHERE id=? AND company_id=?');
    readOnly(normal);
    const reversed = ppRd32TwoColProjection('status,workflow_stage', 'finance_expenses', 'company_id', 'id');
    expect(reversed).toBe('SELECT status,workflow_stage FROM finance_expenses WHERE company_id=? AND id=?');
    readOnly(reversed);
  });

  test('callers that still compose keep no local copy and use the shared builder', () => {
    const callers: Array<[string, string, string]> = [];
    for (const [name, literal, call] of callers) {
      expect(src(name), name).not.toContain(`"${literal}"`);
      expect(src(name), name).not.toContain(`'${literal}'`);
      expect(src(name), name).toContain(call);
    }
    expect(uses('workflow-approvals-facts.ts', 'ppRd32TwoColProjection\\(')).toBe(0);
    expect(uses('payroll-purchases.ts', 'ppRd32TwoColProjection\\(')).toBe(0);
    expect(src('payroll-purchases.ts')).toContain('people_payroll_rd_payroll_batch_source');
    // payroll-payslips.ts export-byte read is native-lane-8 delegated.
    expect(uses('payroll-payslips.ts', 'ppRd32TwoColProjection\\(')).toBe(0);
    expect(src('payroll-payslips.ts')).toContain('readExportBytes');
  });

  test('the migrated callers name native read-plan kinds instead of the builder', () => {
    // Each retired r32 projection is owned by native_read_sql.rs (RD_* kinds).
    const reads = src('native_read_sql.rs');
    const migrated: Array<[string, string, string, string]> = [
      ['people-evaluation.ts', 'SELECT id,observed_on FROM hr_evaluation_evidence WHERE assessment_id=? AND company_id=?', 'RD_EVALUATION_EVIDENCE_PROJECTION', 'people_payroll_rd_evaluation_evidence_projection'],
      ['people-evaluation.ts', 'SELECT pay_group_id,status FROM hr_engagements WHERE id=? AND company_id=?', 'RD_EVALUATION_ENGAGEMENT', 'people_payroll_rd_evaluation_engagement'],
      ['people-payroll.ts', 'SELECT pay_group_id,period_end FROM hr_payroll_runs WHERE id=? AND company_id=?', 'RD_PAYROLL_POST_RUN', 'people_payroll_rd_payroll_post_run'],
      ['people-lifecycle.ts', 'SELECT version,definition FROM people_access_packages WHERE company_id=? AND id=?', 'RD_LIFECYCLE_PACKAGE_ROW', 'people_payroll_rd_lifecycle_package_row'],
      ['people-lifecycle.ts', 'SELECT package_id,revision FROM people_position_packages WHERE company_id=? AND position_id=?', 'RD_LIFECYCLE_POSITION_PACKAGE', 'people_payroll_rd_lifecycle_position_package'],
      ['expense-purchases.ts', 'SELECT status,workflow_stage FROM finance_expenses WHERE company_id=? AND id=?', 'RD_EXPENSE_PURCHASE_STATUS_STAGE', 'people_payroll_rd_expense_purchase_status_stage'],
      ['calendar-commands-facts.ts', 'SELECT assignee_id,responsibility FROM people_preparation_tasks WHERE id=? AND company_id=?', 'RD_CALENDAR_TASK_ASSIGNEE', 'people_payroll_rd_calendar_task_assignee'],
    ];
    for (const [name, literal, rustKind, tsKind] of migrated) {
      expect(src(name), name).not.toContain(literal);
      expect(reads).toContain(`kind: ${rustKind},`);
      expect(reads).toContain(`sql: ${JSON.stringify(literal)},`);
      if (tsKind.startsWith('people_payroll_rd_')) {
        expect(src('native-people-payroll-read.ts'), name).not.toContain(`export const ${tsKind.toUpperCase()} = '`);
      } else {
        expect(src('native-people-payroll-read.ts')).toContain(`export const ${tsKind} = '`);
      }
      expect(src(name), name).toContain(tsKind);
    }
    const body = (name: string) => src(name).split('\n').filter(l => !/^import\s/.test(l)).join('\n');
    expect(body('people-evaluation.ts')).not.toContain('ppRd32TwoColProjection(');
    expect(body('people-payroll.ts')).not.toContain('ppRd32TwoColProjection(');
    expect(body('people-lifecycle.ts')).not.toContain('ppRd32TwoColProjection(');
  });

  test('the shared module declares the read fragment exactly once', () => {
    const s = src('pp-read-tail-r32-sources.ts');
    const json = src('pp-read-tail-r32-sources.json');
    expect((s.match(/export const /g) ?? []).length).toBe(1);
    // The Rust JSON contract owns the template bytes; the TS adapter carries no copy.
    expect(s).not.toContain('SELECT ');
    expect(s).toContain("from './pp-read-tail-r32-sources.json'");
    expect(s).toContain('ppRd32TwoColProjection');
    const contract = JSON.parse(json) as Record<string, string>;
    expect(Object.keys(contract)).toEqual(['ppRd32TwoColProjection']);
    expect(contract.ppRd32TwoColProjection).toBe('SELECT {cols} FROM {table} WHERE {c1}=? AND {c2}=?');
    expect(src('pp_read_tail_r32_sources.rs')).toContain('render_pp_rd32_two_col_projection');
  });

  test('lock-bearing and cross-owner reads in touched files remain untouched', () => {
    expect(src('payroll-purchases.ts')).toContain('PP_LOCK_PAYROLL_BATCH_SHARE');
    expect(src('people-lifecycle.ts')).toContain('PP_LOCK_LIFECYCLE_PACKAGE_ROW');
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_advisory"');
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_engagement"');
  });

  test('worktree SELECT count is strictly lower than the recorded 1409 r31 baseline', () => {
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
    expect(total).toBeLessThan(1409);
    expect(total).toBe(14);
  });
});
