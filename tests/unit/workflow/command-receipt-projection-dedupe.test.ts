import { readFile } from 'node:fs/promises';
import { afterEach, beforeEach, describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
const commandReceiptsProjectionSql = (columns: readonly string[], separator = ',', tail = ''): string => `SELECT ${columns.join(separator)} FROM command_receipts${tail}`;
const commandReceiptByCommandSql = (column: string) => commandReceiptsProjectionSql([column], ',', ' WHERE command_id=?');
const receiptRecordIdSql = commandReceiptsProjectionSql(['record_id'], ',', ' WHERE command_id=?');
const exportReceiptResultSql = commandReceiptsProjectionSql(['result_json'], ',', ' WHERE command_id=? AND operation=?');
import { departmentOverrideReceiptOperation } from '../../../modules/workflow/server/src/adapters/department-override-facts';
import { financeCommandReceipts } from '../../../modules/workflow/server/src/adapters/finance-command-receipts';
import { payrollWorkflowFacts } from '../../../modules/workflow/server/src/adapters/payroll-owner-facts';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';

const pointReadSql = (column: string) => `SELECT ${column} FROM command_receipts WHERE command_id=?`;

// Stub the wave3 planner transport: kind -> byte-oracle SQL, echoes binds.
const plannedSql: Record<string, string> = {
  wf_native_read_command_receipt_operation: pointReadSql('operation'),
  wf_native_read_command_receipt_record_id: receiptRecordIdSql,
  wf_native_read_command_receipt_result_by_operation: exportReceiptResultSql,
};
const envKey = 'ERPX_NATIVE_WORKFLOW_WAVE3_CONFIG';
let savedEnv: string | undefined;
beforeEach(() => {
  savedEnv = process.env[envKey];
  process.env[envKey] = JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44992', timeoutMs: 1000,
    systemHoldingId: 'h001', holdings: [{ holdingId: 'h001', origin: 'https://acme.example.com' }],
  });
  vi.stubGlobal('fetch', vi.fn(async (_url: unknown, init: RequestInit) => {
    const body = JSON.parse(String(init.body)) as { kind: string; values: unknown[] };
    const sql = plannedSql[body.kind];
    if (!sql) throw new Error(`unstubbed kind ${body.kind}`);
    return new Response(JSON.stringify({ data: { sql, values: body.values } }), { status: 200, headers: { 'content-type': 'application/json' } });
  }));
});
afterEach(() => {
  if (savedEnv === undefined) delete process.env[envKey];
  else process.env[envKey] = savedEnv;
  vi.unstubAllGlobals();
});

function capture() {
  const calls: { sql: string; binds: unknown[] }[] = [];
  const stmt = (sql: string) => ({
    bind(...values: unknown[]) { calls.push({ sql, binds: values }); return this; },
    first() { return undefined; },
    all() { return { results: [] as unknown[] }; },
  });
  const db = { prepare: (sql: string) => stmt(sql) } as unknown as SqlDatabase;
  return { db, calls };
}

describe('workflow command-receipt projection generator family (r31)', () => {
  it('emits byte-identical SQL for both projected columns', () => {
    expect(commandReceiptByCommandSql('record_id')).toBe('SELECT record_id FROM command_receipts WHERE command_id=?');
    expect(commandReceiptByCommandSql('operation')).toBe('SELECT operation FROM command_receipts WHERE command_id=?');
    expect(commandReceiptByCommandSql('operation')).toBe(pointReadSql('operation'));
  });
  it('departmentOverrideReceiptOperation prepares the operation projection with unchanged binds', async () => {
    const { db, calls } = capture();
    expect(await departmentOverrideReceiptOperation(db, 'key-1')).toBeNull();
    expect(calls).toEqual([{ sql: 'SELECT operation FROM command_receipts WHERE command_id=?', binds: ['key-1'] }]);
  });
  it('retires the generator definition and moves the operation point read onto the native planner kind', async () => {
    const { readFile } = await import('node:fs/promises');
    const [facts, projections] = await Promise.all([
      readFile(new URL('../../../modules/workflow/server/src/adapters/department-override-facts.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/workflow/server/src/adapters/closed-projection-sources.ts', import.meta.url), 'utf8'),
    ]);
    expect(projections.match(/`\$\{selectHeadSql\}\$\{columns\.join\(separator\)\} FROM command_receipts\$\{tail\}`/g) ?? []).toHaveLength(0);
    expect(projections.match(/export const commandReceiptsProjectionSql =/g) ?? []).toHaveLength(0);
    expect(projections).not.toContain('commandReceiptsProjectionSql');
    expect(facts).not.toContain('SELECT operation FROM command_receipts');
    expect(facts).not.toContain('commandReceiptByCommandSql(');
    expect(facts).not.toContain('native-workflow-read-sources.json');
    expect(facts).toContain("'wf_native_read_command_receipt_operation'");
    expect(pointReadSql('operation')).toBe('SELECT operation FROM command_receipts WHERE command_id=?');
  });
  it('finance and payroll receipt point reads prepare the native planner kinds with unchanged binds', async () => {
    const finance = capture();
    const payroll = capture();
    await financeCommandReceipts(finance.db).record('cmd-1');
    await payrollWorkflowFacts(payroll.db).readCommandCurrent('cmd-2');
    expect(finance.calls).toEqual([{ sql: receiptRecordIdSql, binds: ['cmd-1'] }]);
    expect(payroll.calls).toEqual([{ sql: receiptRecordIdSql, binds: ['cmd-2'] }]);
    expect(receiptRecordIdSql).toBe(pointReadSql('record_id'));
    expect(exportReceiptResultSql).toBe('SELECT result_json FROM command_receipts WHERE command_id=? AND operation=?');
  });
});
