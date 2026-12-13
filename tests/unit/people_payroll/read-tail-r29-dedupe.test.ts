import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

// Retired fragments now owned by the Rust registries. Byte-identity oracles only.
const PERIOD_GUARD_TAIL = "finance_periods WHERE id=? AND company_id=? AND state='open' AND start_date<=? AND end_date>=?";
const FINAL_PAY_TERMINAL = 'NOT EXISTS(SELECT 1 FROM final_pay_terminals fp WHERE fp.preparation_id=p.id AND fp.company_id=p.company_id AND fp.version=p.version)';
const PLACEMENT_TERMINAL_TAIL = 'terminal WHERE terminal.id=c.id AND terminal.company_id=c.company_id';
const LIFECYCLE_CASE = 'EXISTS(SELECT 1 FROM people_lifecycle_cases lc WHERE lc.engagement_id=e.id AND lc.company_id=e.company_id)';
const TREASURY_HEAD = 'EXISTS(SELECT 1 FROM finance_expenses e WHERE e.id=? AND e.company_id=? AND (';
const PARTY_TAIL = "finance_parties WHERE id=? AND company_id=? AND kind='supplier' AND status='active' AND currency=?";

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(symbol, 'g')) ?? []).length;

describe('People Payroll read-tail r29 parameterized family dedupe', () => {
  test('canonical builders own the exact read-only fragments', () => {
    const guards = src('native_guard_sql.rs');
    for (const fragment of [PERIOD_GUARD_TAIL, TREASURY_HEAD, PARTY_TAIL]) {
      expect(guards).toContain(fragment);
    }
    const reads = src('native_read_sql.rs');
    for (const fragment of [PLACEMENT_TERMINAL_TAIL, FINAL_PAY_TERMINAL, LIFECYCLE_CASE]) {
      expect(reads).toContain(fragment);
    }
    // The IAM-role-active fragment is Rust-owned (SQL_PEOPLE_CURRENT_ALLOWED /
    // native guard); the former TS copy in pp-read-tail-r29-sources.ts is retired.
    expect(reads).toContain("EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=a.role AND role.company_id IN ('*',a.company_id) AND role.status='active')");

    for (const literal of [PERIOD_GUARD_TAIL, PLACEMENT_TERMINAL_TAIL, TREASURY_HEAD, PARTY_TAIL, FINAL_PAY_TERMINAL, "EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=a.role AND role.company_id IN ('*',a.company_id) AND role.status='active')", LIFECYCLE_CASE]) readOnly('SELECT ' + literal);
  });

  test('each caller keeps no local copy and uses the shared symbol', () => {
    expect(src('expense-workflow.ts')).not.toContain("finance_periods WHERE id=? AND company_id=? AND state='open' AND start_date<=? AND end_date>=?");
    expect(src('expense-workflow.ts')).toContain('pp_guard_expense_open_period');
    expect(src('expenses.ts')).not.toContain("finance_periods WHERE id=? AND company_id=? AND state='open' AND start_date<=? AND end_date>=?");
    expect(uses('expenses.ts', 'ppRd29OpenFinancePeriodSql\\('), 'expenses.ts').toBe(0);
    for (const name of ['addon-package-obligations.ts', 'package-obligations.ts']) {
      expect(src(name), name).not.toContain('NOT EXISTS(SELECT 1 FROM final_pay_terminals fp WHERE fp.preparation_id=p.id');
      expect(uses(name, 'PP_RD29_FINAL_PAY_TERMINAL_SQL'), name).toBe(0);
    }
    expect(src('package-obligations.ts')).toContain("'people_payroll_rd_package_obligation_facts'");
    for (const name of ['people-purchases.ts', 'workforce-attachment-purchases.ts']) {
      expect(src(name), name).not.toContain("EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=a.role AND role.company_id IN ('*',a.company_id)");
    }
    expect(uses('people-purchases.ts', 'PP_RD29_IAM_ROLE_ACTIVE_SQL'), 'people-purchases.ts').toBe(0);
    expect(src('people-purchases.ts')).toContain('people_payroll_rd_people_current_allowed');
    expect(src('native_read_sql.rs')).toContain('RD_PEOPLE_CURRENT_ALLOWED');
    expect(uses('workforce-attachment-purchases.ts', 'PP_RD29_IAM_ROLE_ACTIVE_SQL'), 'workforce-attachment-purchases.ts').toBe(0);
    expect(src('workforce-attachment-purchases.ts')).toContain('pp_guard_workforce_assignment');
    for (const name of ['project-package-obligations.ts', 'learning-package-obligations.ts']) {
      expect(src(name), name).not.toContain('NOT EXISTS(SELECT 1 FROM (${projectWorkerPlacementTerminalRows}) terminal WHERE terminal.id=c.id');
      expect(uses(name, 'ppRd29PlacementTerminalSql\\('), name).toBe(0);
    }
    // people-lifecycle.ts reads engagement cases through the native plan kind.
    expect(src('people-lifecycle.ts')).not.toContain('EXISTS(SELECT 1 FROM people_lifecycle_cases lc WHERE lc.engagement_id=e.id AND lc.company_id=e.company_id)');
    expect(uses('people-lifecycle.ts', 'PP_RD29_LIFECYCLE_CASE_FOR_ENGAGEMENT_SQL'), 'import only').toBe(0);
    expect(src('people-lifecycle.ts')).toContain('people_payroll_rd_lifecycle_active_case');
    expect(src('native_read_sql.rs')).toContain('RD_LIFECYCLE_ACTIVE_CASE');
    // calendar-access-facts.ts now executes its people list in native lane 6.
    expect(src('calendar-access-facts.ts')).toContain('nativeCalendarAccessPeople');
    expect(src('calendar-access-facts.ts')).not.toContain('PP_RD29_LIFECYCLE_CASE_FOR_ENGAGEMENT_SQL');
    expect(src('expense-payment-cancellation.ts')).not.toContain('EXISTS(SELECT 1 FROM finance_expenses e WHERE e.id=? AND e.company_id=? AND (${expensePaymentTreasurySql');
    expect(src('expense-payment-cancellation.ts')).toContain('PP_GUARD_EXPENSE_PAYMENT_CANCEL_TREASURY');
    expect(src('expenses.ts')).not.toContain('EXISTS(SELECT 1 FROM finance_expenses e WHERE e.id=? AND e.company_id=? AND (${expensePaymentTreasurySql');
    expect(uses('expenses.ts', 'ppRd29FinanceExpenseTreasurySql\\('), 'expenses.ts').toBe(0);
    expect(src('expense-drafts.ts')).not.toContain("finance_parties WHERE id=? AND company_id=? AND kind='supplier' AND status='active' AND currency=?");
    expect(uses('expense-drafts.ts', 'ppRd29FinancePartySupplierSql\\('), 'expense-drafts.ts').toBe(0);
    expect(src('expenses.ts')).not.toContain("finance_parties WHERE id=? AND company_id=? AND kind='supplier' AND status='active' AND currency=?");
    expect(uses('expenses.ts', 'ppRd29FinancePartySupplierSql\\('), 'expenses.ts').toBe(0);
  });

  test('the retired TS shared module is deleted; Rust owns the fragments', () => {
    expect(existsSync(new URL('../../../modules/people-payroll/server/src/adapters/pp-read-tail-r29-sources.ts', import.meta.url))).toBe(false);
    expect(src('native_read_sql.rs')).toContain('RD_PEOPLE_CURRENT_ALLOWED');
    expect(src('native_guard_sql.rs')).toContain("iam_roles role WHERE role.id=a.role AND role.company_id IN ('*',a.company_id) AND role.status='active'");
  });

  test('lock-bearing reads in touched owners remain untouched', () => {
    expect(src('project-package-obligations.ts')).toContain('PP_LOCK_TABLE_LIFECYCLE_COMMAND');
    expect(src('payroll-readiness.ts')).toContain('PP_LOCK_PAYROLL_PREVIEW_RUN');
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_engagement"');
  });

  test('worktree SELECT count is strictly lower than the recorded 1423 r28 baseline', () => {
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
    expect(total).toBeLessThan(1423);
    expect(total).toBeLessThanOrEqual(1140);
  });
});
