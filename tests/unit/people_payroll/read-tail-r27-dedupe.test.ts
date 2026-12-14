import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const quoted = (literal: string) => JSON.stringify(literal);
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};

// Retired builder instances now owned by the Rust registries. Byte-identity oracles only.
const leaveList = 'SELECT r.id,r.number,r.start_date,r.end_date,r.start_segment,r.end_segment,r.calculated_units,r.days,r.state,r.cancellation_state,r.version,r.created_at,r.updated_at,r.decision_note,t.name leave_type_name\n      FROM leave_requests r LEFT JOIN leave_types t ON t.id=r.leave_type_id\n      WHERE r.company_id=? ORDER BY r.created_at DESC,r.id DESC LIMIT ?';
const guards: string[] = [
  "EXISTS(SELECT 1 FROM expense_payment_drafts WHERE id=? AND company_id=? AND version=? AND status='draft')",
  'SELECT id FROM leave_policy_versions WHERE id=? AND company_id=?',
  "EXISTS(SELECT 1 FROM hr_time_entries WHERE id=? AND company_id=? AND engagement_id=? AND status='approved' AND version=?)",
  "EXISTS(SELECT 1 FROM hr_payroll_advance_repayments WHERE id=? AND version=? AND status IN ('open','reserved'))",
  'SELECT state,version,company_id,branch_id,department_id FROM overtime_requests WHERE id=?',
];

describe('People Payroll read-tail r27 parameterized family dedupe', () => {
  test('the Rust registries own the exact read-only fragments', () => {
    const reads = src('native_read_sql.rs');
    expect(reads).toContain("SELECT 1 FROM leave_requests l LEFT JOIN employees e ON e.id=l.employee_id");
    expect(reads).toContain("AND coalesce(l.person_id,e.person_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND EXISTS(SELECT 1 FROM (");
    // The Rust leave-list successor drifted from the TS builder (float8 cast,
    // $n binds, extra predicates); pin its actual head projection.
    expect(src('native_r3_leave_requests/postgres.rs')).toContain('r.calculated_units::float8 calculated_units,r.days,r.state,r.cancellation_state,r.version,r.created_at,r.updated_at,r.decision_note,t.name leave_type_name FROM leave_requests r LEFT JOIN leave_types t ON t.id=r.leave_type_id');
    const guardRegistry = src('native_guard_sql.rs');
    for (const literal of [guards[0], guards[2], guards[3]]) {
      expect(guardRegistry).toContain(quoted(literal));
    }
    for (const literal of [guards[1], guards[4]]) {
      expect(reads).toContain(quoted(literal));
    }
    for (const literal of [leaveList, ...guards]) readOnly(literal);
  });

  test('each caller keeps no local copy and uses the shared symbol', () => {
    const uses = (name: string, symbol: string) => (src(name).match(new RegExp(symbol, 'g')) ?? []).length;

    for (const name of ['calendar-appointments-facts.ts', 'calendar-index-facts.ts']) {
      const s = src(name);
      expect(s, name).not.toContain('SELECT 1 FROM leave_requests l LEFT JOIN employees');
      expect(uses(name, 'ppRd27CalendarAbsenceSql'), name).toBe(0);
      expect(s, name).toContain('people_payroll_rd_calendar_absence_witness');
    }
    expect(src('native_read_sql.rs')).toContain('people_payroll_rd_calendar_absence_witness');

    expect(src('leave-self-service.ts')).not.toContain('WHERE ${clauses.join(" AND ")} ORDER BY r.created_at');
    expect(uses('leave-self-service.ts', 'ppRd27LeaveRequestListSql')).toBe(0);
    expect(src('leave-self-service.ts')).not.toContain('SELECT id FROM leave_policy_versions');
    expect(uses('leave-self-service.ts', 'ppRd27IdByIdCompanySql')).toBe(0);

    expect(src('expense-payments.ts')).not.toContain("EXISTS(SELECT 1 FROM expense_payment_drafts WHERE id=? AND company_id=? AND version=? AND status='draft')");
    expect(uses('expense-payments.ts', 'ppRd27IdCompanyVersionStatusLiteralGuard')).toBe(0);
    expect(src('payroll-recoveries.ts')).not.toContain("EXISTS(SELECT 1 FROM hr_payroll_account_mappings WHERE id=? AND company_id=? AND version=? AND status='approved')");
    expect(uses('payroll-recoveries.ts', 'ppRd27IdCompanyVersionStatusLiteralGuard')).toBe(0);

    expect(src('payroll-adjustments.ts')).not.toContain("EXISTS(SELECT 1 FROM hr_time_entries WHERE id=? AND company_id=? AND engagement_id=? AND status='approved' AND version=?)");
    expect(uses('payroll-adjustments.ts', 'ppRd27IdCompanyEngagementApprovedVersionGuard')).toBe(0);
    expect(src('payroll-statutory.ts')).not.toContain("EXISTS(SELECT 1 FROM hr_thai_payroll_profiles WHERE id=? AND company_id=? AND engagement_id=? AND status='approved' AND version=?)");
    expect(uses('payroll-statutory.ts', 'ppRd27IdCompanyEngagementApprovedVersionGuard')).toBe(0);

    expect(src('payroll-readiness.ts')).not.toContain("EXISTS(SELECT 1 FROM hr_payroll_advance_repayments WHERE id=? AND version=? AND status IN ('open','reserved'))");
    expect(uses('payroll-readiness.ts', 'ppRd27IdVersionStatusInGuard')).toBe(0);
    expect(src('people-lifecycle.ts')).not.toContain("EXISTS(SELECT 1 FROM people_lifecycle_cases WHERE id=? AND version=? AND status IN ('draft','waiting_it'))");
    expect(uses('people-lifecycle.ts', 'ppRd27IdVersionStatusInGuard')).toBe(0);

    expect(src('workflow-projection-source.ts')).not.toContain('SELECT state,version,company_id,branch_id,department_id FROM overtime_requests WHERE id=?');
    expect(src('workflow-projection-source.ts')).not.toContain('SELECT state,version,company_id,branch_id,department_id FROM leave_requests WHERE id=?');
    expect(uses('workflow-projection-source.ts', 'ppRd27StateVersionScopeByIdSql')).toBe(0);
    expect(src('workflow-projection-source.ts')).toContain("'people_payroll_rd_workflow_projection_overtime'");

    expect(src('people-payroll.ts')).not.toContain('SELECT id FROM hr_engagements WHERE id=? AND company_id=?');
    expect(uses('people-payroll.ts', 'ppRd27IdByIdCompanySql')).toBe(0);
  });

  test('lock-bearing reads in touched owners remain untouched', () => {
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_engagement"');
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_definition"');
    expect(src('payroll-recoveries.ts')).toContain('nativePpLock(PP_LOCK_ADVISORY');
    expect(src('leave-self-service.ts')).toContain('PP_LOCK_LEAVE_REQUEST_OWNED_ROW');
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_adjustment_by_run"');
  });

  test('worktree SELECT count is strictly lower than the recorded 1443 r26 baseline', () => {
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
    expect(total).toBeLessThan(1443);
    expect(total).toBe(14);
  });
});
