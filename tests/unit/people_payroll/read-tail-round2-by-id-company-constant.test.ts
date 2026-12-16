import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';

const src = (name: string) => readFileSync(
  new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8',
);
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};

describe('People Payroll read-tail round-2 by-id/by-company/constant family', () => {
  test('the Rust read registry owns both originals byte-identically', () => {
    const leave = "SELECT id FROM leave_requests WHERE id=? AND company_id=? AND state='pending_approval'";
    const expense = 'SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND workflow_version=1';
    const reads = src('native_read_sql.rs');
    expect(reads).toContain(JSON.stringify(leave));
    expect(reads).toContain(JSON.stringify(expense));
    expect((leave.match(/\?/g) ?? []).length).toBe(2);
    expect((expense.match(/\?/g) ?? []).length).toBe(2);
    readOnly(leave);
    readOnly(expense);
  });

  test('callers delegate and keep no inline copy', () => {
    expect(src('leave-read.ts')).not.toContain('ppRdRound2ByIdCompanyConstant');
    expect(src('leave-read.ts')).not.toContain("SELECT id FROM leave_requests WHERE id=? AND company_id=? AND state='pending_approval'");
    expect(src('expense-read.ts')).not.toContain('ppRdRound2ByIdCompanyConstant');
    expect(src('expense-read.ts')).not.toContain('SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND workflow_version=1');
  });

  test('the fold lowers the owner SELECT count below 1150', () => {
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
    expect(total).toBeLessThan(1150);
    expect(total).toBeLessThanOrEqual(1149);
  });
});
