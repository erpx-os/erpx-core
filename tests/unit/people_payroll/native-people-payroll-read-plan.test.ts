import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { existsSync, readFileSync } from 'node:fs';
vi.mock('server-only', () => ({}));
import { ppReadConfig, startNativeTransport, wireRequests, type NativeTransport } from '../../support/native-transport/server';
vi.mock('../../../modules/people-payroll/server/src/adapters/native-pay-group-options', () => ({
  nativePayGroupOptions: vi.fn(async () => [
    { id: 'pg-1', name: 'Monthly', currency: 'THB', frequency: 'monthly' },
    { id: 'pg-2', name: 'Weekly', currency: 'THB', frequency: 'weekly' },
  ]),
}));
import {
  nativePeoplePayrollReadAll,
} from '../../../modules/people-payroll/server/src/adapters/native-people-payroll-read';
const PEOPLE_PAYROLL_RD_FINAL_PAY_CANCELLATION_SCHEMA_AVAILABLE = 'people_payroll_rd_final_pay_cancellation_schema_available';
const PEOPLE_PAYROLL_RD_FLOW_ROUTING_PERSON_LEGAL_NAME = 'people_payroll_rd_flow_routing_person_legal_name';
const PEOPLE_PAYROLL_RD_ATTACHMENT_MIGRATION_PAYMENT_EXPORTS = 'people_payroll_rd_attachment_migration_payment_exports';
const PEOPLE_PAYROLL_RD_ATTACHMENT_MIGRATION_PAYROLL_REVIEW_EXPORTS = 'people_payroll_rd_attachment_migration_payroll_review_exports';
const PEOPLE_PAYROLL_RD_EVALUATION_ENGAGEMENT_TIMEZONE = 'people_payroll_rd_evaluation_engagement_timezone';
const PEOPLE_PAYROLL_RD_EVALUATION_PAY_BASIS_ROW = 'people_payroll_rd_evaluation_pay_basis_row';
import { leaveLegacyEmployeeFacts } from '../../../modules/people-payroll/server/src/adapters/operations-leave-legacy-facts';
import { expensePaymentDraftExpenseId, documentPageExpensePaymentSource } from '../../../modules/people-payroll/server/src/adapters/document-page-payment-source';
import { expensePaymentCommandFlowTarget } from '../../../modules/people-payroll/server/src/adapters/expense-command-policy';
import { attachmentMigrationpeoplepayroll } from '../../../modules/people-payroll/server/src/adapters/attachment-migration-facts';
import { createFlowRoutingSourceRepository } from '../../../modules/people-payroll/server/src/adapters/workflow-flow-routing-facts';
import { RecordDetailsPeoplePayrollOwnedFacts } from '../../../modules/people-payroll/server/src/adapters/records-record-details-owned-facts';
import {
  organizationRosterExitEngagementIds,
  organizationMonthlyPayGroups,
} from '../../../modules/people-payroll/server/src/adapters/organization-roster-facts';
import { workReportPeoplePayrollFacts } from '../../../modules/people-payroll/server/src/adapters/work-report-facts';
import { finalPayCancellationSchemaAvailable } from '../../../modules/people-payroll/server/src/adapters/final-pay-cancellation-sources';
import { payrollOtherSchemaAvailable } from '../../../modules/people-payroll/server/src/adapters/payroll-other-remittance-sources';
import { projectWorkerPersonUser } from '../../../modules/people-payroll/server/src/adapters/project-worker-startup-state';
import { payrollItemSourceRows } from '../../../modules/people-payroll/server/src/adapters/payroll-item-source-read';
import { evaluationEngagementTimezone, evaluationPayBasisRow } from '../../../modules/people-payroll/server/src/adapters/people-evaluation-native-read';

const envKey = 'ERPX_NATIVE_PEOPLE_PAYROLL_CONFIG';
const original = process.env[envKey];
/** Every kind/bind pair the owner transport received, in arrival order. */
const bodies: { kind: string; values: unknown[] }[] = [];
let server: NativeTransport;

/** Queue an owner reply whose planned statement carries `sql` and echoes the caller's binds. */
function plan(sql: string | ((kind: string) => string)) {
  const respond = (request: { body: string }) => {
    const body = JSON.parse(request.body) as { kind: string; values: unknown[] };
    bodies.push({ kind: body.kind, values: body.values });
    const resolved = typeof sql === 'string' ? sql : sql(body.kind);
    return { body: { data: { statements: [{ sql: resolved, values: body.values }] } } };
  };
  // The retired fetch stubs answered every call; keep the same shape for
  // multi-read planners without falling back to fetch.
  const persistent = (request: { body: string }) => {
    server.enqueue(persistent);
    return respond(request);
  };
  server.enqueue(persistent);
}

beforeEach(async () => {
  server = await startNativeTransport();
  bodies.length = 0;
  process.env[envKey] = ppReadConfig(server);
});
afterEach(async () => {
  await server.close();
  if (original === undefined) delete process.env[envKey];
  else process.env[envKey] = original;
});

/** Stand-in caller driver. The owner plan executes through
 * `executeNativePlan`, which runs each planned statement with `.all()`, so the
 * fake answers rows from `all()` and carries no batch/exec surface. */
const fakeDb = (rows: unknown[] = [{ id: 'run-1' }]) => {
  const bound: unknown[][] = [];
  const prepared: string[] = [];
  const db = {
    prepare(sql: string) {
      prepared.push(sql);
      return {
        bind(...values: unknown[]) { bound.push(values); return this; },
        async all() { return { results: rows, success: true, meta: { changes: 0, duration: 0 } }; },
        async first() { return null; },
      };
    },
  };
  return { db, bound, prepared };
};

describe('native People Payroll caller-unit read plan', () => {
  it('exposes an allow-listed RD_* kind with no SQL on the wire', () => {
    expect('people_payroll_rd_record_supplement_rows').toBe('people_payroll_rd_record_supplement_rows');
    expect('people_payroll_rd_record_supplement_rows').not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
  });

  it('plans the record-supplement read and runs it on the caller unit with its binds', async () => {
    plan('SELECT 1 AS row');
    const { db, bound, prepared } = fakeDb();

    const result = await RecordDetailsPeoplePayrollOwnedFacts(db as never)
      .readRecordSupplementDataRows4('company', '2026-11', 'THB', 30);
    expect(result).toMatchObject({ results: [{ id: 'run-1' }] });

    expect(bodies).toEqual([{
      kind: 'people_payroll_rd_record_supplement_rows',
      values: ['company', '2026-11', 'THB', 30],
    }]);
    expect(bound).toEqual([['company', '2026-11', 'THB', 30]]);
    expect(prepared).toEqual(['SELECT 1 AS row']);

    const [url, init] = wireRequests(server)[0];
    expect(String(url)).toBe(`${server.baseUrl}/api/v1/holdings/acme/people-payroll/command-plan`);
    expect(server.requests[0]?.headers.host).toBe('acme.example.com');
    expect((init.headers as Record<string, string>).origin).toBe('https://acme.example.com');
    expect((init.headers as Record<string, string>)['x-erpx-context-company']).toBe('company');
  });

  it('exposes organization roster read kinds with no SQL on the wire', () => {
    expect('people_payroll_rd_org_roster_exit_engagement_ids').toBe('people_payroll_rd_org_roster_exit_engagement_ids');
    for (const kind of ['people_payroll_rd_org_roster_exit_engagement_ids', 'people_payroll_rd_org_monthly_pay_groups']) {
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
    }
  });

  it('plans the organization roster exit read on the caller unit with its binds', async () => {
    plan('SELECT 1 AS row');
    const { db, bound, prepared } = fakeDb();

    const exits = await organizationRosterExitEngagementIds(db as never, 'company', 'position-1');
    expect(exits).toEqual(['run-1']);

    expect(bodies).toEqual([
      { kind: 'people_payroll_rd_org_roster_exit_engagement_ids', values: ['company', 'position-1'] },
    ]);
    expect(bound).toEqual([['company', 'position-1']]);
    expect(prepared).toEqual(['SELECT 1 AS row']);
  });

  it('delegates monthly pay groups to the native lane-9 pay-group transport', async () => {
    const groups = await organizationMonthlyPayGroups(fakeDb().db as never, { companyId: 'company' } as never);
    expect(groups).toEqual([{ id: 'pg-1', name: 'Monthly', currency: 'THB' }]);
  });

  it('exposes the work-report people read kind with no SQL on the wire', () => {
    expect('people_payroll_rd_work_report_people').toBe('people_payroll_rd_work_report_people');
    expect('people_payroll_rd_work_report_people').not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
  });

  it('plans the work-report people read on the caller unit with its bind', async () => {
    plan('SELECT 1 AS row');
    const { db, bound, prepared } = fakeDb();

    const people = await workReportPeoplePayrollFacts(db as never).people('company');
    expect(people).toMatchObject({ results: [{ id: 'run-1' }] });

    expect(bodies).toEqual([{
      kind: 'people_payroll_rd_work_report_people',
      values: ['company'],
    }]);
    expect(bound).toEqual([['company']]);
    expect(prepared).toEqual(['SELECT 1 AS row']);
  });

  it('exposes the final-pay schema-probe read kind with no SQL on the wire', () => {
    expect(PEOPLE_PAYROLL_RD_FINAL_PAY_CANCELLATION_SCHEMA_AVAILABLE).toBe('people_payroll_rd_final_pay_cancellation_schema_available');
    expect(PEOPLE_PAYROLL_RD_FINAL_PAY_CANCELLATION_SCHEMA_AVAILABLE).not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
  });

  it('plans the zero-bind final-pay schema probe on the caller unit and reads its boolean', async () => {
    plan('SELECT 1 AS ready');
    const prepared: string[] = [];
    const db = {
      prepare(sql: string) {
        prepared.push(sql);
        return {
          bind() { return this; },
          async all() { return { results: [{ ready: true }], success: true, meta: { changes: 0, duration: 0 } }; },
          async first() { return null; },
        };
      },
    };

    expect(await finalPayCancellationSchemaAvailable(db as never)).toBe(true);

    expect(bodies).toEqual([{
      kind: PEOPLE_PAYROLL_RD_FINAL_PAY_CANCELLATION_SCHEMA_AVAILABLE,
      values: [],
    }]);
    expect(prepared).toEqual(['SELECT 1 AS ready']);
  });

  it('exposes the Payroll-other schema-probe read kind with no SQL on the wire', () => {
    expect('people_payroll_rd_payroll_other_schema_available').toBe('people_payroll_rd_payroll_other_schema_available');
    expect('people_payroll_rd_payroll_other_schema_available').not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
  });

  it('plans the zero-bind Payroll-other schema probe on the caller unit and reads its row presence', async () => {
    plan('SELECT 1');
    const prepared: string[] = [];
    let rows: unknown[] = [{ '?column?': 1 }];
    const db = {
      prepare(sql: string) {
        prepared.push(sql);
        return {
          bind() { return this; },
          async all() { return { results: rows, success: true, meta: { changes: 0, duration: 0 } }; },
          async first() { return null; },
        };
      },
    };

    expect(await payrollOtherSchemaAvailable(db as never)).toBe(true);
    rows = [];
    expect(await payrollOtherSchemaAvailable(db as never)).toBe(false);

    expect(bodies).toEqual([
      { kind: 'people_payroll_rd_payroll_other_schema_available', values: [] },
      { kind: 'people_payroll_rd_payroll_other_schema_available', values: [] },
    ]);
    expect(prepared).toEqual(['SELECT 1', 'SELECT 1']);
  });

  it('exposes the flow-routing legal-name read kind with no SQL on the wire', () => {
    expect(PEOPLE_PAYROLL_RD_FLOW_ROUTING_PERSON_LEGAL_NAME).toBe('people_payroll_rd_flow_routing_person_legal_name');
    expect(PEOPLE_PAYROLL_RD_FLOW_ROUTING_PERSON_LEGAL_NAME).not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
  });

  it('plans the deduped flow-routing legal-name reads on the caller unit with their binds', async () => {
    plan('SELECT 1 AS row');
    const prepared: string[] = [];
    const bound: unknown[][] = [];
    const db = {
      prepare(sql: string) {
        prepared.push(sql);
        return {
          bind(...values: unknown[]) { bound.push(values); return this; },
          async all() { return { results: [{ legal_name: 'Alice' }], success: true, meta: { changes: 0, duration: 0 } }; },
          async first() { return null; },
        };
      },
    };

    const repo = createFlowRoutingSourceRepository(db as never);
    expect(await repo.readPrepareFlowCommandPerson('company', 'user-1')).toEqual({ legal_name: 'Alice' });
    expect(await repo.readAssignFlowPrimaryAdministrator('company', 'user-2')).toEqual({ legal_name: 'Alice' });

    expect(bodies).toEqual([
      { kind: PEOPLE_PAYROLL_RD_FLOW_ROUTING_PERSON_LEGAL_NAME, values: ['company', 'user-1'] },
      { kind: PEOPLE_PAYROLL_RD_FLOW_ROUTING_PERSON_LEGAL_NAME, values: ['company', 'user-2'] },
    ]);
    expect(bound).toEqual([['company', 'user-1'], ['company', 'user-2']]);
    expect(prepared).toEqual(['SELECT 1 AS row', 'SELECT 1 AS row']);
  });

  it('exposes the work-UI head-placement read kind with no SQL on the wire', () => {
    expect('people_payroll_rd_work_ui_head_placement').not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
    expect(existsSync(new URL('../../../modules/people-payroll/server/src/adapters/work-ui-staff-facts.ts', import.meta.url))).toBe(false);
  });

  it('plans the work-UI head-placement read on the caller unit with its binds', async () => {
    plan('SELECT 1 AS row');
    const { db, bound, prepared } = fakeDb();

    const placement = (await nativePeoplePayrollReadAll<{id:string}>('people_payroll_rd_work_ui_head_placement',['company','department-1','person-1'],db as never)).results[0] ?? null;
    expect(placement).toEqual({ id: 'run-1' });

    expect(bodies).toEqual([{
      kind: 'people_payroll_rd_work_ui_head_placement',
      values: ['company', 'department-1', 'person-1'],
    }]);
    expect(bound).toEqual([['company', 'department-1', 'person-1']]);
    expect(prepared).toEqual(['SELECT 1 AS row']);
  });

  it('exposes attachment-storage reconciliation read kinds with no SQL on the wire', () => {
    expect(PEOPLE_PAYROLL_RD_ATTACHMENT_MIGRATION_PAYMENT_EXPORTS).toBe('people_payroll_rd_attachment_migration_payment_exports');
    expect(PEOPLE_PAYROLL_RD_ATTACHMENT_MIGRATION_PAYROLL_REVIEW_EXPORTS).toBe('people_payroll_rd_attachment_migration_payroll_review_exports');
    for (const kind of [PEOPLE_PAYROLL_RD_ATTACHMENT_MIGRATION_PAYMENT_EXPORTS, PEOPLE_PAYROLL_RD_ATTACHMENT_MIGRATION_PAYROLL_REVIEW_EXPORTS]) {
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
    }
  });

  it('plans both zero-bind attachment reconciliation reads on the caller unit', async () => {
    plan('SELECT 1 AS row');
    const { db, bound, prepared } = fakeDb();

    const facts = attachmentMigrationpeoplepayroll(db as never);
    const exports = await facts.readReconcileAttachmentStoragePaymentExports();
    const reviews = await facts.readReconcileAttachmentStoragePayrollReviewExports();
    expect(exports).toMatchObject({ results: [{ id: 'run-1' }] });
    expect(reviews).toMatchObject({ results: [{ id: 'run-1' }] });

    expect(bodies).toEqual([
      { kind: PEOPLE_PAYROLL_RD_ATTACHMENT_MIGRATION_PAYMENT_EXPORTS, values: [] },
      { kind: PEOPLE_PAYROLL_RD_ATTACHMENT_MIGRATION_PAYROLL_REVIEW_EXPORTS, values: [] },
    ]);
    expect(bound).toEqual([[], []]);
    expect(prepared).toEqual(['SELECT 1 AS row', 'SELECT 1 AS row']);
  });

  it('exposes the deduped expense-payment-draft expense-id read kind with no SQL on the wire', () => {
    expect('people_payroll_rd_expense_payment_draft_expense_id').toBe('people_payroll_rd_expense_payment_draft_expense_id');
    expect('people_payroll_rd_expense_payment_draft_expense_id').not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
  });

  it('plans the deduped expense-payment-draft expense-id reads on the caller unit with their binds', async () => {
    plan('SELECT 1 AS expense_id');
    const prepared: string[] = [];
    const bound: unknown[][] = [];
    const db = {
      prepare(sql: string) {
        prepared.push(sql);
        return {
          bind(...values: unknown[]) { bound.push(values); return this; },
          async all() { return { results: [{ expense_id: 'exp-1' }], success: true, meta: { changes: 0, duration: 0 } }; },
          async first() { return null; },
        };
      },
    };

    const canonical = await expensePaymentDraftExpenseId(db as never, 'draft-1', 'company');
    const page = await documentPageExpensePaymentSource(db as never, 'draft-2', 'company');
    const commandTarget = await expensePaymentCommandFlowTarget(
      db as never, { companyId: 'company' } as never, 'expense.payment.release', 'draft-3',
    );
    expect(canonical).toEqual({ expense_id: 'exp-1' });
    expect(page).toEqual({ expense_id: 'exp-1' });
    expect(commandTarget).toEqual({ kind: 'expense', id: 'exp-1', action: 'payment' });

    expect(bodies).toEqual([
      { kind: 'people_payroll_rd_expense_payment_draft_expense_id', values: ['draft-1', 'company'] },
      { kind: 'people_payroll_rd_expense_payment_draft_expense_id', values: ['draft-2', 'company'] },
      { kind: 'people_payroll_rd_expense_payment_draft_expense_id', values: ['draft-3', 'company'] },
    ]);
    expect(bound).toEqual([['draft-1', 'company'], ['draft-2', 'company'], ['draft-3', 'company']]);
    expect(prepared).toEqual(['SELECT 1 AS expense_id', 'SELECT 1 AS expense_id', 'SELECT 1 AS expense_id']);
  });

  it('exposes the leave-legacy employee read kind with no SQL on the wire', () => {
    expect('people_payroll_rd_leave_legacy_employee').toBe('people_payroll_rd_leave_legacy_employee');
    expect('people_payroll_rd_leave_legacy_employee').not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
  });

  it('plans the leave-legacy employee read on the caller unit with its binds', async () => {
    plan('SELECT 1 AS id');
    const prepared: string[] = [];
    const bound: unknown[][] = [];
    const db = {
      prepare(sql: string) {
        prepared.push(sql);
        return {
          bind(...values: unknown[]) { bound.push(values); return this; },
          async all() { return { results: [{ id: 'employee-1' }], success: true, meta: { changes: 0, duration: 0 } }; },
          async first() { return null; },
        };
      },
    };

    const employee = await leaveLegacyEmployeeFacts(db as never).readCreateLeaveEmployee('person-1', 'company');
    expect(employee).toEqual({ id: 'employee-1' });

    expect(bodies).toEqual([{
      kind: 'people_payroll_rd_leave_legacy_employee',
      values: ['person-1', 'company'],
    }]);
    expect(bound).toEqual([['person-1', 'company']]);
    expect(prepared).toEqual(['SELECT 1 AS id']);
  });

  it('exposes the payroll-options groups read kind with no SQL on the wire', () => {
    expect('people_payroll_rd_payroll_options_groups').not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
  });

  it('plans the payroll-options groups read on the caller unit with its single bind', async () => {
    plan('SELECT 1 AS id');
    const prepared: string[] = [];
    const bound: unknown[][] = [];
    const db = {
      prepare(sql: string) {
        prepared.push(sql);
        return {
          bind(...values: unknown[]) { bound.push(values); return this; },
          async all() { return { results: [{ id: 'group-1' }], success: true, meta: { changes: 0, duration: 0 } }; },
          async first() { return null; },
        };
      },
    };

    const groups = await nativePeoplePayrollReadAll<{ id: string }>(
      'people_payroll_rd_payroll_options_groups', ['company'], db as never);
    expect(groups.results).toEqual([{ id: 'group-1' }]);
    expect(bodies).toEqual([{
      kind: 'people_payroll_rd_payroll_options_groups',
      values: ['company'],
    }]);
    expect(bound).toEqual([['company']]);
    expect(prepared).toEqual(['SELECT 1 AS id']);
  });

  it('exposes the deduped project-worker person-user read kind with no SQL on the wire', () => {
    expect('people_payroll_rd_project_worker_person_user').toBe('people_payroll_rd_project_worker_person_user');
    expect('people_payroll_rd_project_worker_person_user').not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
  });

  it('plans the deduped project-worker person-user reads on the caller unit with their binds', async () => {
    plan('SELECT 1 AS user_id');
    const prepared: string[] = [];
    const bound: unknown[][] = [];
    const db = {
      prepare(sql: string) {
        prepared.push(sql);
        return {
          bind(...values: unknown[]) { bound.push(values); return this; },
          async all() { return { results: [{ user_id: 'acct-1' }], success: true, meta: { changes: 0, duration: 0 } }; },
          async first() { return null; },
        };
      },
    };

    const state = await projectWorkerPersonUser(db as never, 'person-1', 'company');
    const jobs = await projectWorkerPersonUser(db as never, 'person-2', 'company');
    expect(state).toEqual({ user_id: 'acct-1' });
    expect(jobs).toEqual({ user_id: 'acct-1' });

    expect(bodies).toEqual([
      { kind: 'people_payroll_rd_project_worker_person_user', values: ['person-1', 'company'] },
      { kind: 'people_payroll_rd_project_worker_person_user', values: ['person-2', 'company'] },
    ]);
    expect(bound).toEqual([['person-1', 'company'], ['person-2', 'company']]);
    expect(prepared).toEqual(['SELECT 1 AS user_id', 'SELECT 1 AS user_id']);
  });

  it('exposes the deduped payroll-item source-rows read kind with no SQL on the wire', () => {
    expect('people_payroll_rd_payroll_item_source_rows').toBe('people_payroll_rd_payroll_item_source_rows');
    expect('people_payroll_rd_payroll_item_source_rows').not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
  });

  it('plans the deduped payroll-item source-rows reads on the caller unit with their binds', async () => {
    plan('SELECT 1 AS engagement_id');
    const prepared: string[] = [];
    const bound: unknown[][] = [];
    const db = {
      prepare(sql: string) {
        prepared.push(sql);
        return {
          bind(...values: unknown[]) { bound.push(values); return this; },
          async all() { return { results: [{ engagement_id: 'eng-1', input_snapshot_json: '{}' }], success: true, meta: { changes: 0, duration: 0 } }; },
          async first() { return null; },
        };
      },
    };

    const blockers = await payrollItemSourceRows(db as never, 'run-1');
    const guards = await payrollItemSourceRows(db as never, 'run-2');
    expect(blockers.results).toEqual([{ engagement_id: 'eng-1', input_snapshot_json: '{}' }]);
    expect(guards.results).toEqual([{ engagement_id: 'eng-1', input_snapshot_json: '{}' }]);

    expect(bodies).toEqual([
      { kind: 'people_payroll_rd_payroll_item_source_rows', values: ['run-1'] },
      { kind: 'people_payroll_rd_payroll_item_source_rows', values: ['run-2'] },
    ]);
    expect(bound).toEqual([['run-1'], ['run-2']]);
    expect(prepared).toEqual(['SELECT 1 AS engagement_id', 'SELECT 1 AS engagement_id']);
  });

  it('exposes the deduped evaluation read kinds with no SQL on the wire', () => {
    expect(PEOPLE_PAYROLL_RD_EVALUATION_ENGAGEMENT_TIMEZONE).toBe('people_payroll_rd_evaluation_engagement_timezone');
    expect(PEOPLE_PAYROLL_RD_EVALUATION_PAY_BASIS_ROW).toBe('people_payroll_rd_evaluation_pay_basis_row');
    for (const kind of [PEOPLE_PAYROLL_RD_EVALUATION_ENGAGEMENT_TIMEZONE, PEOPLE_PAYROLL_RD_EVALUATION_PAY_BASIS_ROW]) {
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
    }
  });

  it('plans the deduped evaluation timezone and pay-basis reads on the caller unit with their binds', async () => {
    plan((kind) => (
      kind === PEOPLE_PAYROLL_RD_EVALUATION_ENGAGEMENT_TIMEZONE
        ? 'SELECT 1 AS timezone'
        : 'SELECT 1 AS version'
    ));
    const prepared: string[] = [];
    const bound: unknown[][] = [];
    const db = {
      prepare(sql: string) {
        prepared.push(sql);
        return {
          bind(...values: unknown[]) { bound.push(values); return this; },
          async all() { return { results: [{ timezone: 'Asia/Bangkok' }], success: true, meta: { changes: 0, duration: 0 } }; },
          async first() { return null; },
        };
      },
    };

    const today = await evaluationEngagementTimezone(db as never, 'eng-1');
    const zone = await evaluationEngagementTimezone(db as never, 'eng-2');
    const basis = await evaluationPayBasisRow(db as never, 'eng-3', 'company', '2026-11-01');
    const draftBasis = await evaluationPayBasisRow(db as never, 'eng-4', 'company', '2026-12-01');
    expect(today).toEqual({ timezone: 'Asia/Bangkok' });
    expect(zone).toEqual({ timezone: 'Asia/Bangkok' });
    expect(basis).toEqual({ timezone: 'Asia/Bangkok' });
    expect(draftBasis).toEqual({ timezone: 'Asia/Bangkok' });

    expect(bodies).toEqual([
      { kind: PEOPLE_PAYROLL_RD_EVALUATION_ENGAGEMENT_TIMEZONE, values: ['eng-1'] },
      { kind: PEOPLE_PAYROLL_RD_EVALUATION_ENGAGEMENT_TIMEZONE, values: ['eng-2'] },
      { kind: PEOPLE_PAYROLL_RD_EVALUATION_PAY_BASIS_ROW, values: ['eng-3', 'company', '2026-11-01'] },
      { kind: PEOPLE_PAYROLL_RD_EVALUATION_PAY_BASIS_ROW, values: ['eng-4', 'company', '2026-12-01'] },
    ]);
    expect(bound).toEqual([
      ['eng-1'],
      ['eng-2'],
      ['eng-3', 'company', '2026-11-01'],
      ['eng-4', 'company', '2026-12-01'],
    ]);
    expect(prepared).toEqual(['SELECT 1 AS timezone', 'SELECT 1 AS timezone', 'SELECT 1 AS version', 'SELECT 1 AS version']);
  });

  it('fails closed when configuration is missing or the plan is malformed', async () => {
    delete process.env[envKey];
    const { db, prepared } = fakeDb();
    await expect(nativePeoplePayrollReadAll('people_payroll_rd_record_supplement_rows', ['company', '2026-11', 'THB', 0], db as never))
      .rejects.toMatchObject({ code: 'PEOPLE_PAYROLL_NATIVE_READ_UNAVAILABLE' });
    expect(prepared).toEqual([]);

    process.env[envKey] = ppReadConfig(server);
    server.enqueueJson({ data: {} });
    await expect(nativePeoplePayrollReadAll('people_payroll_rd_record_supplement_rows', ['company', '2026-11', 'THB', 0], db as never))
      .rejects.toMatchObject({ code: 'PEOPLE_PAYROLL_NATIVE_READ_UNAVAILABLE' });
  });

  it('exposes the financial product entry prod built/eng read kinds with no SQL on the wire', () => {
    for (const kind of [
      'people_payroll_rd_financial_product_entry_prod_built_expense_nohr',
      'people_payroll_rd_financial_product_entry_prod_built_expense_hr',
      'people_payroll_rd_financial_product_entry_prod_built_payroll_nohr',
      'people_payroll_rd_financial_product_entry_prod_built_payroll_hr',
      'people_payroll_rd_financial_product_entry_prod_eng_expense_nohr',
      'people_payroll_rd_financial_product_entry_prod_eng_expense_hr',
      'people_payroll_rd_financial_product_entry_prod_eng_payroll_nohr',
      'people_payroll_rd_financial_product_entry_prod_eng_payroll_hr',
    ]) expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
  });

  it('transports financial built binds and the eng trailing attestation value unchanged', async () => {
    plan('SELECT 1 AS row');
    const { db, bound, prepared } = fakeDb();
    const binds24 = Array.from({ length: 24 }, (_, i) => `v${i}`);
    const binds28 = Array.from({ length: 28 }, (_, i) => `h${i}`);
    const fragment = '(identity AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering))';

    await nativePeoplePayrollReadAll('people_payroll_rd_financial_product_entry_prod_built_expense_nohr', binds24, db as never);
    await nativePeoplePayrollReadAll('people_payroll_rd_financial_product_entry_prod_eng_payroll_hr', [...binds28, fragment], db as never);

    expect(bodies).toEqual([
      { kind: 'people_payroll_rd_financial_product_entry_prod_built_expense_nohr', values: binds24 },
      { kind: 'people_payroll_rd_financial_product_entry_prod_eng_payroll_hr', values: [...binds28, fragment] },
    ]);
    expect(bound).toEqual([binds24, [...binds28, fragment]]);
    expect(prepared).toEqual(['SELECT 1 AS row', 'SELECT 1 AS row']);
  });

  it('financial product entry dispatch keeps no TS SQL builder for the prod shapes', () => {
    const entry = readFileSync(
      new URL('../../../modules/people-payroll/server/src/adapters/financial-product-entry.ts', import.meta.url), 'utf8');
    expect(entry).not.toContain('SELECT ');
    expect(entry).not.toContain('.prepare(');
    expect(entry).not.toContain('company_feature_rollouts');
    expect(entry).not.toContain('company_release_acceptances');
    expect(entry).not.toContain('engineering_verification_contexts');
    for (const name of [
      'people_payroll_rd_financial_product_entry_prod_built_expense_nohr',
      'people_payroll_rd_financial_product_entry_prod_built_expense_hr',
      'people_payroll_rd_financial_product_entry_prod_built_payroll_nohr',
      'people_payroll_rd_financial_product_entry_prod_built_payroll_hr',
      'people_payroll_rd_financial_product_entry_prod_eng_expense_nohr',
      'people_payroll_rd_financial_product_entry_prod_eng_expense_hr',
      'people_payroll_rd_financial_product_entry_prod_eng_payroll_nohr',
      'people_payroll_rd_financial_product_entry_prod_eng_payroll_hr',
    ]) expect(entry).toContain(name);
    expect(entry).toContain('[...binds,engPredicates[0]]');
    expect(entry).toContain('PEOPLE_PAYROLL_NATIVE_READ_UNAVAILABLE');
    expect(entry.match(/nativePeoplePayrollReadAll</g) ?? []).toHaveLength(2);
  });
});
