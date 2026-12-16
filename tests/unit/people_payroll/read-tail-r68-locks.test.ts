import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));
const { nativeRequest } = vi.hoisted(() => ({ nativeRequest: vi.fn() }));
vi.mock('@erpx/platform-runtime-server/public/native-http', () => ({ nativeRequest }));
import { readFileSync } from 'node:fs';
import {
  PP_LOCK_ENGAGEMENT_ROW,
  PP_LOCK_EXPENSE_PAYMENT_DRAFT_ROW,
  PP_LOCK_EXPENSE_ROW,
  PP_LOCK_LEAVE_POLICY_ASSIGNMENT_ROW,
  PP_LOCK_LEAVE_REQUEST_OWNED_ROW,
  PP_LOCK_LEAVE_REQUEST_ROW,
  PP_LOCK_OVERTIME_ENGAGEMENT_ROW,
  PP_LOCK_OVERTIME_REQUEST_ROW,
  PP_LOCK_PAYROLL_BATCH_SHARE,
  PP_LOCK_PAYROLL_RUN_COMPANY_ROW,
  PP_LOCK_TABLE_BENEFIT_PAYROLL,
  PP_LOCK_TABLE_EXPENSE_APPROVAL,
  PP_LOCK_TABLE_EXPENSE_RECORD,
  PP_LOCK_TABLE_FINAL_PAY_RUN,
  PP_LOCK_TABLE_FINAL_PAY_SETTLEMENT,
  PP_LOCK_TABLE_FINAL_PAY_TERMINAL,
  PP_LOCK_TABLE_LEGACY_ACCESS,
  PP_LOCK_TABLE_LIFECYCLE_COMMAND,
  PP_LOCK_TABLE_PACKAGE_OBLIGATION,
  PP_LOCK_TABLE_PAYROLL_ADDON,
  PP_LOCK_TABLE_PROJECT_STARTUP,
  PP_LOCK_TABLE_QUEUED_AUTHORITY,
  PP_LOCK_TABLE_RECEIPTS,
  PP_LOCK_TABLE_RECEIPTS_READ,
  PP_LOCK_TABLE_TALENT_PACKAGE,
  PP_LOCK_TABLE_BENEFITS_PEOPLE_SOURCE,
  PP_LOCK_TABLE_TALENT_HIRE_PEOPLE_SOURCE,
  PP_TX_COMMIT,
  PP_TX_REPEATABLE_READ_BEGIN,
  PP_TX_ROLLBACK,
  PP_TX_SERIALIZABLE_BEGIN,
  ppLockRows,
} from '../../../modules/people-payroll/server/src/adapters/pp-lock-tail-r68-native';

const src = (name: string) => readFileSync(
  new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8',
);
const rustLocks = () => src('native_lock_sql.rs');
const envKey = 'ERPX_NATIVE_PEOPLE_PAYROLL_CONFIG';
const original = process.env[envKey];
const config = {
  privateBaseUrl: 'http://127.0.0.1:44993', timeoutMs: 1000,
  holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001', companyId: 'company' }],
};
beforeEach(() => { process.env[envKey] = JSON.stringify(config); });
afterEach(() => {
  if (original === undefined) delete process.env[envKey];
  else process.env[envKey] = original;
  nativeRequest.mockReset();
});

const ADDON = "LOCK TABLE command_receipts,hr_people,hr_engagements,hr_pay_groups,\n hr_payroll_runs,hr_payroll_items,hr_payroll_postings,hr_payroll_run_cancellations,\n hr_payroll_corrections,hr_payroll_correction_events,hr_payroll_advances,hr_payroll_advance_repayments,hr_payroll_advance_events,\n hr_payroll_recoveries,hr_payroll_recovery_events,hr_payroll_deduction_consumptions,\n hr_payroll_adjustments,hr_payroll_adjustment_revisions,hr_payroll_adjustment_time_claims,\n hr_payroll_final_pay_preparations,hr_payroll_final_pay_events,people_lifecycle_cases,people_preparation_tasks,\n hr_payroll_account_mappings,hr_payment_batches,hr_payment_batch_items,hr_payment_batch_exports,\n hr_payroll_payment_settlements,hr_payroll_statutory_remittances,\n finance_expenses,expense_decisions,expense_payment_drafts,expense_ai_proposals,expense_ai_usage IN SHARE MODE";
const LEGACY = "LOCK TABLE hr_people,hr_engagements,people_access_cutoffs,people_lifecycle_cases,people_lifecycle_grants,\n    people_package_revisions,people_applied_packages,people_provision_operations,people_provision_grants IN SHARE MODE";
const PACKAGE = "LOCK TABLE hr_people,hr_engagements,hr_compensation_revisions,people_lifecycle_cases,people_preparation_tasks,\n people_lifecycle_grants,people_access_cutoffs,people_roster_weeks,people_roster_shifts,people_roster_assignments,people_roster_requests,\n hr_time_entries,leave_requests,leave_day_segments,leave_balance_entries,leave_cancellation_reviews,leave_types,leave_policy_versions,\n leave_policy_rules,leave_policy_assignments,leave_holiday_calendars,leave_holidays,overtime_requests,overtime_eligibility,overtime_payroll_handoffs,\n hr_pay_groups,hr_payroll_runs,hr_payroll_items,hr_payroll_postings,hr_payment_batches,hr_payment_batch_items,\n hr_payroll_payment_settlements,hr_payroll_statutory_remittances,hr_payroll_corrections,hr_payroll_final_pay_preparations,\n hr_payroll_advances,hr_payroll_advance_repayments,hr_payroll_recoveries,hr_payroll_account_mappings,\n hr_evaluation_assessments,hr_evaluation_compensation_drafts,hr_evaluation_ai_jobs,command_receipts IN SHARE MODE";

const locks: Array<{ kind: string; decl: string; sql: string; values: unknown[] }> = [
  { kind: PP_LOCK_ENGAGEMENT_ROW, decl: 'PP_LOCK_ENGAGEMENT', sql: 'SELECT id FROM hr_engagements WHERE id=? FOR UPDATE', values: ['e'] },
  { kind: PP_LOCK_LEAVE_REQUEST_ROW, decl: 'PP_LOCK_LEAVE_REQUEST_ROW', sql: 'SELECT id FROM leave_requests WHERE id=? AND company_id=? FOR UPDATE', values: ['l', 'company'] },
  { kind: PP_LOCK_EXPENSE_ROW, decl: 'PP_LOCK_EXPENSE_ROW', sql: 'SELECT id FROM finance_expenses WHERE id=? AND company_id=? FOR UPDATE', values: ['x', 'company'] },
  { kind: PP_LOCK_EXPENSE_PAYMENT_DRAFT_ROW, decl: 'PP_LOCK_EXPENSE_PAYMENT_DRAFT_ROW', sql: 'SELECT id FROM expense_payment_drafts WHERE id=? AND company_id=? FOR UPDATE', values: ['d', 'company'] },
  { kind: PP_LOCK_LEAVE_REQUEST_OWNED_ROW, decl: 'PP_LOCK_LEAVE_REQUEST_OWNED_ROW', sql: 'SELECT * FROM leave_requests WHERE id=? AND company_id=? AND created_by=? FOR UPDATE', values: ['l', 'company', 'u'] },
  { kind: PP_LOCK_LEAVE_POLICY_ASSIGNMENT_ROW, decl: 'PP_LOCK_LEAVE_POLICY_ASSIGNMENT_ROW', sql: 'SELECT effective_from,version FROM leave_policy_assignments WHERE id=? AND company_id=? FOR UPDATE', values: ['a', 'company'] },
  { kind: PP_LOCK_OVERTIME_REQUEST_ROW, decl: 'PP_LOCK_OVERTIME_REQUEST_ROW', sql: 'SELECT id FROM overtime_requests WHERE id=? AND company_id=? FOR UPDATE', values: ['o', 'company'] },
  { kind: PP_LOCK_OVERTIME_ENGAGEMENT_ROW, decl: 'PP_LOCK_OVERTIME_ENGAGEMENT_ROW', sql: 'SELECT id FROM hr_engagements WHERE id=? AND company_id=? FOR UPDATE', values: ['e', 'company'] },
  { kind: PP_LOCK_PAYROLL_BATCH_SHARE, decl: 'PP_LOCK_PAYROLL_BATCH_SHARE', sql: 'SELECT source_type,source_id FROM hr_payment_batches WHERE id=? AND company_id=? FOR SHARE', values: ['b', 'company'] },
  { kind: PP_LOCK_PAYROLL_RUN_COMPANY_ROW, decl: 'PP_LOCK_PAYROLL_RUN_COMPANY_ROW', sql: 'SELECT id FROM hr_payroll_runs WHERE id=? AND company_id=? FOR UPDATE', values: ['r', 'company'] },
  { kind: PP_LOCK_TABLE_PAYROLL_ADDON, decl: 'PP_LOCK_TABLE_PAYROLL_ADDON', sql: ADDON, values: [] },
  { kind: PP_LOCK_TABLE_BENEFIT_PAYROLL, decl: 'PP_LOCK_TABLE_BENEFIT_PAYROLL', sql: 'LOCK TABLE hr_people,hr_engagements,hr_payroll_runs,hr_payroll_items,hr_payroll_postings IN SHARE MODE', values: [] },
  { kind: PP_LOCK_TABLE_EXPENSE_APPROVAL, decl: 'PP_LOCK_TABLE_EXPENSE_APPROVAL', sql: 'LOCK TABLE command_receipts,approval_instances IN SHARE ROW EXCLUSIVE MODE', values: [] },
  { kind: PP_LOCK_TABLE_EXPENSE_RECORD, decl: 'PP_LOCK_TABLE_EXPENSE_RECORD', sql: 'LOCK TABLE command_receipts,workspace_records,finance_expenses,expense_payment_drafts,approval_instances,approval_steps,approval_decisions IN SHARE ROW EXCLUSIVE MODE', values: [] },
  { kind: PP_LOCK_TABLE_FINAL_PAY_TERMINAL, decl: 'PP_LOCK_TABLE_FINAL_PAY_TERMINAL', sql: 'LOCK TABLE command_receipts,hr_payroll_final_pay_events,hr_issued_payslips,hr_payroll_deduction_consumptions,audit_events,outbox_events IN SHARE MODE', values: [] },
  { kind: PP_LOCK_TABLE_RECEIPTS, decl: 'PP_LOCK_TABLE_RECEIPTS', sql: 'LOCK TABLE command_receipts IN SHARE ROW EXCLUSIVE MODE', values: [] },
  { kind: PP_LOCK_TABLE_FINAL_PAY_RUN, decl: 'PP_LOCK_TABLE_FINAL_PAY_RUN', sql: 'LOCK TABLE hr_payroll_runs,hr_payroll_final_pay_preparations,hr_payroll_final_pay_events,people_lifecycle_cases,people_preparation_tasks,audit_events,outbox_events IN SHARE ROW EXCLUSIVE MODE', values: [] },
  { kind: PP_LOCK_TABLE_FINAL_PAY_SETTLEMENT, decl: 'PP_LOCK_TABLE_FINAL_PAY_SETTLEMENT', sql: 'LOCK TABLE hr_engagements,hr_payroll_items,hr_payroll_postings,hr_issued_payslips,hr_payment_batches,hr_payroll_deduction_consumptions,hr_payroll_corrections IN SHARE MODE', values: [] },
  { kind: PP_LOCK_TABLE_LIFECYCLE_COMMAND, decl: 'PP_LOCK_TABLE_LIFECYCLE_COMMAND', sql: 'LOCK TABLE hr_people,hr_engagements,people_lifecycle_cases,command_receipts,audit_events,outbox_events,iam_audit IN SHARE MODE', values: [] },
  { kind: PP_LOCK_TABLE_LEGACY_ACCESS, decl: 'PP_LOCK_TABLE_LEGACY_ACCESS', sql: LEGACY, values: [] },
  { kind: PP_LOCK_TABLE_PACKAGE_OBLIGATION, decl: 'PP_LOCK_TABLE_PACKAGE_OBLIGATION', sql: PACKAGE, values: [] },
  { kind: PP_LOCK_TABLE_RECEIPTS_READ, decl: 'PP_LOCK_TABLE_RECEIPTS_READ', sql: 'LOCK TABLE command_receipts IN SHARE MODE', values: [] },
  { kind: PP_LOCK_TABLE_PROJECT_STARTUP, decl: 'PP_LOCK_TABLE_PROJECT_STARTUP', sql: 'LOCK TABLE people_lifecycle_settings,people_access_packages,people_package_revisions,people_position_packages,people_lifecycle_grants,people_applied_packages,people_access_cutoffs,people_provision_operations,people_provision_grants,hr_compensation_revisions,hr_pay_groups,leave_policy_assignments,leave_policy_versions,leave_policy_rules,leave_types IN SHARE MODE', values: [] },
  { kind: PP_LOCK_TABLE_QUEUED_AUTHORITY, decl: 'PP_LOCK_TABLE_QUEUED_AUTHORITY', sql: 'LOCK TABLE hr_people,hr_engagements,people_access_cutoffs,people_lifecycle_cases,people_lifecycle_grants,people_package_revisions,people_applied_packages,people_provision_operations,people_provision_grants IN SHARE MODE', values: [] },
  { kind: PP_LOCK_TABLE_TALENT_PACKAGE, decl: 'PP_LOCK_TABLE_TALENT_PACKAGE', sql: 'LOCK TABLE hr_people,hr_engagements,hr_compensation_revisions,hr_pay_groups,command_receipts IN SHARE MODE', values: [] },
  { kind: PP_LOCK_TABLE_BENEFITS_PEOPLE_SOURCE, decl: 'PP_LOCK_TABLE_BENEFITS_PEOPLE_SOURCE', sql: 'LOCK TABLE hr_people,hr_engagements IN SHARE MODE', values: [] },
  { kind: PP_LOCK_TABLE_TALENT_HIRE_PEOPLE_SOURCE, decl: 'PP_LOCK_TABLE_TALENT_HIRE_PEOPLE_SOURCE', sql: 'LOCK TABLE hr_people,hr_engagements,hr_compensation_revisions,hr_pay_groups IN SHARE ROW EXCLUSIVE MODE', values: [] },
  { kind: PP_TX_SERIALIZABLE_BEGIN, decl: 'PP_TX_SERIALIZABLE_BEGIN', sql: 'BEGIN ISOLATION LEVEL SERIALIZABLE', values: [] },
  { kind: PP_TX_REPEATABLE_READ_BEGIN, decl: 'PP_TX_REPEATABLE_READ_BEGIN', sql: 'BEGIN ISOLATION LEVEL REPEATABLE READ', values: [] },
  { kind: PP_TX_COMMIT, decl: 'PP_TX_COMMIT', sql: 'COMMIT', values: [] },
  { kind: PP_TX_ROLLBACK, decl: 'PP_TX_ROLLBACK', sql: 'ROLLBACK', values: [] },
];

const fakeDb = () => {
  const prepared: string[] = [];
  const bound: unknown[][] = [];
  const db = {
    prepare(sql: string) {
      prepared.push(sql);
      return {
        bind(...values: unknown[]) { bound.push(values); return this; },
        async all() { return { results: [{ ok: true }], success: true, meta: { changes: 0, duration: 0 } }; },
      };
    },
  };
  return { db, prepared, bound };
};

describe('People Payroll r68 lock and transaction wave', () => {
  test('the Rust lock registry owns each retired statement and bind arity', () => {
    const registry = rustLocks();
    for (const lock of locks) {
      expect(registry, lock.kind).toContain(`pub const ${lock.decl}: &str = "${lock.kind}";`);
      expect(registry, lock.kind + ' literal').toContain(`sql: ${JSON.stringify(lock.sql)},`);
      const start = registry.indexOf(`kind: ${lock.decl},`);
      expect(start, lock.kind + ' entry').toBeGreaterThan(-1);
      expect(registry.slice(start, start + 5000), lock.kind + ' binds').toContain(`bind_count: ${lock.values.length},`);
    }
    expect(registry).toContain('assert_eq!(LOCKS.len(), 96);');
  });

  test('each helper plans its kind and executes the returned statement on the caller unit', async () => {
    for (const lock of locks) {
      const bodies: { kind: string; values: unknown[] }[] = [];
      nativeRequest.mockImplementationOnce(async (_url: URL, init: RequestInit) => {
        const body = JSON.parse(String(init.body)) as { kind: string; values: unknown[] };
        bodies.push({ kind: body.kind, values: body.values });
        return new Response(JSON.stringify({ data: { sql: lock.sql, values: body.values } }), {
          status: 200, headers: { 'content-type': 'application/json' },
        });
      });
      const { db, prepared, bound } = fakeDb();
      const result = await ppLockRows(lock.kind, lock.values, db as never, 'company');

      expect(bodies, lock.kind).toEqual([{ kind: lock.kind, values: lock.values }]);
      expect(prepared, lock.kind + ' planned literal').toEqual([lock.sql]);
      expect(bound, lock.kind + ' caller binds').toEqual([lock.values]);
      expect(result.rows, lock.kind).toEqual([{ ok: true }]);
      const [url] = nativeRequest.mock.calls.at(-1) as unknown as [URL];
      expect(url.toString()).toBe('http://127.0.0.1:44993/api/v1/holdings/acme/people-payroll/lock-plan');
    }
  });

  test('the converted callers carry kinds, not raw lock or transaction SQL', () => {
    const expectations: Array<[string, string[]]> = [
      ['addon-package-obligations.ts', ['PP_LOCK_TABLE_PAYROLL_ADDON']],
      ['benefits-package-obligations.ts', ['PP_LOCK_TABLE_BENEFIT_PAYROLL']],
      ['expense-purchases.ts', ['PP_LOCK_TABLE_EXPENSE_APPROVAL']],
      ['expense-record-purchases.ts', ['PP_LOCK_TABLE_EXPENSE_RECORD']],
      ['final-pay-cancellation-terminal-sources.ts', ['PP_LOCK_TABLE_FINAL_PAY_TERMINAL']],
      ['final-pay-cancellation.ts', ['PP_LOCK_TABLE_RECEIPTS', 'PP_LOCK_TABLE_FINAL_PAY_RUN', 'PP_LOCK_TABLE_FINAL_PAY_SETTLEMENT']],
      ['learning-package-obligations.ts', ['PP_LOCK_TABLE_LIFECYCLE_COMMAND']],
      ['legacy-license-access.ts', ['PP_LOCK_TABLE_LEGACY_ACCESS']],
      ['package-obligations.ts', ['PP_LOCK_TABLE_PACKAGE_OBLIGATION']],
      ['performance-package-obligations.ts', ['PP_LOCK_TABLE_RECEIPTS_READ']],
      ['project-package-obligations.ts', ['PP_LOCK_TABLE_LIFECYCLE_COMMAND']],
      ['queued-command-authority.ts', ['PP_LOCK_TABLE_QUEUED_AUTHORITY']],
      ['talent-package-obligations.ts', ['PP_LOCK_TABLE_TALENT_PACKAGE']],
      ['attachments-service-facts.ts', ['PP_LOCK_LEAVE_REQUEST_ROW']],
      ['expense-payment-cancellation.ts', ['PP_LOCK_EXPENSE_ROW', 'PP_LOCK_EXPENSE_PAYMENT_DRAFT_ROW']],
      ['leave-self-service.ts', ['PP_LOCK_ENGAGEMENT_ROW', 'PP_LOCK_LEAVE_REQUEST_OWNED_ROW', 'PP_LOCK_LEAVE_POLICY_ASSIGNMENT_ROW']],
      ['leave.ts', ['PP_LOCK_LEAVE_REQUEST_ROW']],
      ['overtime.ts', ['PP_LOCK_OVERTIME_REQUEST_ROW', 'PP_LOCK_OVERTIME_ENGAGEMENT_ROW']],
      ['payroll-purchases.ts', ['PP_LOCK_PAYROLL_BATCH_SHARE']],
      ['payroll-other-remittance.ts', ['PP_LOCK_PAYROLL_RUN_COMPANY_ROW']],
      ['payroll-remittance.ts', ['PP_LOCK_PAYROLL_RUN_COMPANY_ROW']],
      ['people-lifecycle-jobs.ts', ['PP_TX_SERIALIZABLE_BEGIN', 'PP_TX_COMMIT', 'PP_TX_ROLLBACK']],
      ['people-templates.ts', ['PP_TX_REPEATABLE_READ_BEGIN', 'PP_TX_ROLLBACK']],
    ];
    for (const [file, constants] of expectations) {
      const source = src(file);
      for (const constant of constants) expect(source, file).toContain(constant);
      expect(source, file).not.toContain('LOCK TABLE');
    }
    expect(src('people-lifecycle-jobs.ts')).not.toContain("client.query('BEGIN");
    expect(src('people-templates.ts')).not.toContain("c.query('BEGIN");
  });

  test('dynamic or cross-owner lock providers stay untouched for a later wave', () => {
    expect(src('attachment-read-sources.ts')).toContain('nativePpLock(PP_LOCK_ATTACHMENT_READ_SOURCES,[]).withContext({db:database})');
    expect(src('payroll-other-remittance-sources.ts')).not.toContain("IN ${write");
    expect(src('payroll-other-remittance-sources.ts')).toContain("pp_lock_payroll_other_sre");
    expect(src('payroll-other-remittance-sources.ts')).toContain("pp_lock_payroll_other_share");
    expect(src('project-worker-startup-unit.ts')).toContain('PP_LOCK_PROJECT_WORKER_RECEIPTS_WRITER');
    expect(src('project-worker-startup-unit.ts')).toContain('PP_LOCK_PROJECT_WORKER_SOURCES_SHARE');
    expect(src('project-worker-startup-unit.ts')).toContain('PP_LOCK_TABLE_PROJECT_STARTUP');
    expect(src('base-attachment-purchases.ts')).toContain('PP_LOCK_PEOPLE_FILE_SOURCES');
  });
});
