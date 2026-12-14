import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const quoted = (literal: string) => JSON.stringify(literal);
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};

// Retired builder instances now owned by the Rust registries. Byte-identity oracles only.
const versionGuard = 'EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND company_id=? AND version=? AND status=?)';
const attachmentScopeRuns = 'SELECT company_id,NULL::text branch_id,NULL::text department_id,version FROM hr_payroll_runs WHERE id=? AND company_id=?';
const attachmentScopeOps = 'SELECT company_id,NULL::text branch_id,NULL::text department_id,version FROM people_provision_operations WHERE id=? AND company_id=?';
const receipt = 'SELECT 1 FROM command_receipts WHERE command_id=?';
const runGuard = 'NOT EXISTS(SELECT 1 FROM hr_issued_payslips WHERE run_id=?)';

describe('People Payroll read-tail r26 parameterized family dedupe', () => {
  test('the Rust registries own the exact read-only fragments', () => {
    const guards = src('native_guard_sql.rs');
    expect(guards).toContain(quoted(versionGuard));
    expect(guards).toContain(quoted(runGuard));
    const reads = src('native_read_sql.rs');
    for (const literal of [attachmentScopeRuns, attachmentScopeOps, receipt]) {
      expect(reads).toContain(quoted(literal));
    }
    for (const literal of [versionGuard, attachmentScopeRuns, attachmentScopeOps, receipt, runGuard]) readOnly(literal);
  });

  test('each caller keeps no local copy and uses the shared symbol', () => {

    for (const [name, literal] of [['attachments-finance-facts.ts', attachmentScopeOps], ['attachments-sensitive-facts.ts', attachmentScopeRuns]] as const) {
      const s = src(name);
      expect(s, name).not.toContain(quoted(literal));
      expect(s, name).not.toContain('ppRd26AttachmentTargetScopeSql');
      expect(s).toContain('nativePeoplePayrollReadAll');
    }

    for (const [name, literal] of [['final-pay-cancellation.ts', receipt]] as const) {
      const s = src(name);
      expect(s, name).not.toContain(quoted(literal));
      expect(s, name).not.toContain('ppRd26CommandReceiptPriorSql');
      expect(s, name).toContain('pp_guard_final_pay_cancellation_source');
    }

    for (const [name, literal] of [['payroll-payslips.ts', runGuard]] as const) {
      const s = src(name);
      expect(s, name).not.toContain(quoted(literal));
      expect(s, name).not.toContain('ppRd26RunIdGuard');
      expect(s, name).toContain('pp_guard_payslips_not_issued');
    }
  });

  test('worktree SELECT count is strictly lower than the recorded 1448 r25 baseline', () => {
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
    expect(total).toBeLessThan(1448);
    expect(total).toBe(14);
  });
});
