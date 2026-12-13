import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { packageClockSql } from '@erpx/commercial-server/public/purchased-capability-sql';
import {
  PP_RD21_CLOCK_NOW_MS_SQL,
} from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r21-sources';

// Retired fragments now owned by the Rust registries. Byte-identity oracles only.
const SCOPE_COMPANY = 'WITH scope AS(SELECT ?::text company_id';
const RUN_POSTED_GUARD = "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=? AND company_id=? AND status='posted' AND version=?)";
const DRAFT_GUARD = "EXISTS(SELECT 1 FROM expense_payment_drafts WHERE id=? AND version=? AND status='draft')";

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const quoted = (literal: string) => JSON.stringify(literal);

const literals = [
  PP_RD21_CLOCK_NOW_MS_SQL,
  SCOPE_COMPANY,
  RUN_POSTED_GUARD,
  DRAFT_GUARD,
];

describe('People Payroll read-tail r21 byte-identical dedupe', () => {
  test('canonical constants/builders own the exact read-only fragments', () => {
    expect(PP_RD21_CLOCK_NOW_MS_SQL).toBe(`(SELECT ${packageClockSql} now_ms)`);
    expect(src('native_read_sql.rs')).toContain(SCOPE_COMPANY);
    const guards = src('native_guard_sql.rs');
    expect(guards).toContain(`condition: ${quoted(RUN_POSTED_GUARD)},`);
    expect(guards).toContain(`condition: "${DRAFT_GUARD}"`);
    for (const sql of literals) {
      expect(sql).toContain('SELECT ');
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('each family has one shared symbol and composed callers keep no local copy', () => {
    const families = [
      { name: 'PP_RD21_CLOCK_NOW_MS_SQL', literal: PP_RD21_CLOCK_NOW_MS_SQL, callers: [
        ['expense-record-purchases.ts', 1],
        ['record-purchases.ts', 2], ['roster-notification-purchases.ts', 1], ['workforce-record-purchases.ts', 1],
      ] as [string, number][] },
    ];
    for (const f of families) {
      for (const [name, count] of f.callers) {
        const s = src(name);
        expect(s, name).not.toContain(quoted(f.literal));
        expect(s.match(new RegExp(f.name, 'g')) ?? [], name).toHaveLength(count + 1);
      }
    }
    expect(src('record-purchases.ts')).toContain('MATERIALIZED ${PP_RD21_CLOCK_NOW_MS_SQL}');
    expect(src('expense-company-history-scope.ts')).not.toContain('PP_RD21_CLOCK_NOW_MS_SQL');
    expect(src('expense-company-history-scope.ts')).toContain('"ENFORCED"');
    expect(src('package-obligations.ts')).not.toContain('PP_RD21_SCOPE_COMPANY_SQL');
    expect(src('package-obligations.ts')).toContain("'people_payroll_rd_package_obligation_facts'");
    expect(src('benefits-package-obligations.ts')).not.toContain('PP_RD21_SCOPE_COMPANY_SQL');
    expect(src('benefits-package-obligations.ts')).toContain('people_payroll_rd_benefits_package_obligations');
    expect(src('talent-package-obligations.ts')).not.toContain('PP_RD21_SCOPE_COMPANY_SQL');
    expect(src('talent-package-obligations.ts')).toContain('people_payroll_rd_talent_package_obligations');
    expect(src('final-pay-cancellation-terminal-sources.ts')).not.toContain('PP_RD21_SCOPE_COMPANY_SQL');
    expect(src('final-pay-cancellation-terminal-sources.ts')).toContain('people_payroll_rd_final_pay_cancellation_terminal');
    expect(src('payroll-payslips.ts')).toContain("pp_guard_payslip_source_run");
    expect(src('expense-ai-source.ts')).toContain('PP_GUARD_EXPENSE_AI_EXISTS');
  });

  test('the Rust JSON contract owns the clock fragment and the TS adapter carries no copy', () => {
    const s = src('pp-read-tail-r21-sources.ts');
    const json = src('pp-read-tail-r21-sources.json');
    expect(s.split(quoted(PP_RD21_CLOCK_NOW_MS_SQL))).toHaveLength(1);
    expect(json.split(quoted(PP_RD21_CLOCK_NOW_MS_SQL))).toHaveLength(2);
    expect(s).not.toContain('PP_RD21_SCOPE_COMPANY_SQL');
    expect(s).not.toContain('ppRd21IdCompanyStatusVersionGuard');
    expect(s).not.toContain('ppRd21IdVersionStatusGuard');
    expect(s).not.toContain('WITH scope AS(SELECT ?::text company_id');
  });

  test('worktree read-only SELECT count is strictly lower than the recorded 1523 r20 baseline', () => {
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
    expect(total).toBeLessThan(1523);
    expect(total).toBe(105);
  });
});
