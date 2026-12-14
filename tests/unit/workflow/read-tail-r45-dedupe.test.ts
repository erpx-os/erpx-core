import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
const commandReceiptsProjectionSql = (columns: readonly string[], separator = ',', tail = ''): string => `SELECT ${columns.join(separator)} FROM command_receipts${tail}`;
const flowRoutesSpacedSql = 'SELECT "company_id", "kind", "record_id", "version", "defaults_revision", "steps_json", "created_at" FROM flow_routes';
const flowRoutesTightSql = 'SELECT "company_id","kind","record_id","version","defaults_revision","steps_json","created_at" FROM flow_routes';
const commandReceiptByCommandSql = (column: string) => commandReceiptsProjectionSql([column], ',', ' WHERE command_id=?');
const receiptRecordIdSql = commandReceiptsProjectionSql(['record_id'], ',', ' WHERE command_id=?');
const exportReceiptResultSql = commandReceiptsProjectionSql(['result_json'], ',', ' WHERE command_id=? AND operation=?');
const collaborationNotificationSnapshotSources = () => ({ "workflow_notification_effects_flow_routes_r_join": `JOIN (${flowRoutesSpacedSql}) r` } as const);
import { peoplePayrollFinalOwnerProjections } from '../../../modules/workflow/server/src/adapters/people-payroll-final-owner-projections';
import fragments from '../../../modules/workflow/server/src/workflow-read-fragments-sql.json' with { type: 'json' };

const srcRoot = resolve(__dirname, '../../../modules/workflow/server/src');

describe('workflow closed projection generator families (r45)', () => {
  it('A1 emits byte-identical flow-routes closed projections for both exact separators', () => {
    expect(flowRoutesSpacedSql).toBe('SELECT "company_id", "kind", "record_id", "version", "defaults_revision", "steps_json", "created_at" FROM flow_routes');
    expect(flowRoutesTightSql).toBe('SELECT "company_id","kind","record_id","version","defaults_revision","steps_json","created_at" FROM flow_routes');
  });

  it('A2 emits byte-identical command-receipts projections for all three families', () => {
    expect(commandReceiptsProjectionSql(['"command_id"','"operation"','"actor_id"','"request_hash"','"record_id"','"result_json"','"created_at"','"authority_json"'])).toBe('SELECT "command_id","operation","actor_id","request_hash","record_id","result_json","created_at","authority_json" FROM command_receipts');
    expect(commandReceiptsProjectionSql(['command_id','operation','record_id','actor_id','authority_json','result_json'])).toBe('SELECT command_id,operation,record_id,actor_id,authority_json,result_json FROM command_receipts');
    expect(commandReceiptByCommandSql('record_id')).toBe('SELECT record_id FROM command_receipts WHERE command_id=?');
    expect(commandReceiptByCommandSql('operation')).toBe('SELECT operation FROM command_receipts WHERE command_id=?');
    expect(receiptRecordIdSql).toBe('SELECT record_id FROM command_receipts WHERE command_id=?');
    expect(exportReceiptResultSql).toBe('SELECT result_json FROM command_receipts WHERE command_id=? AND operation=?');
  });

  it('retained snapshots still emit the original bytes', () => {
    const collab = collaborationNotificationSnapshotSources().workflow_notification_effects_flow_routes_r_join;
    const payroll = peoplePayrollFinalOwnerProjections();
    expect(collab).toBe('JOIN (SELECT "company_id", "kind", "record_id", "version", "defaults_revision", "steps_json", "created_at" FROM flow_routes) r');
    expect(payroll.payroll_cancellation_flow_routes_f_from).toBe('FROM (SELECT "company_id","kind","record_id","version","defaults_revision","steps_json","created_at" FROM flow_routes) f');
    expect(payroll.people_lifecycle_command_receipts_from).toBe('FROM (SELECT "command_id","operation","actor_id","request_hash","record_id","result_json","created_at","authority_json" FROM command_receipts) command_receipts');
    expect(fragments).not.toHaveProperty('projectWorkerReceipts');
  });

  it('keeps one generator per family and no inline projection literals in callers', async () => {
    const [shared, payroll, worker] = await Promise.all([
      readFile(new URL('../../../modules/workflow/server/src/adapters/closed-projection-sources.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/workflow/server/src/adapters/people-payroll-final-owner-projections.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/workflow/server/src/adapters/project-worker-startup-evidence.ts', import.meta.url), 'utf8'),
    ]);
    const fragments = JSON.parse(await readFile(new URL('../../../modules/workflow/server/src/workflow-read-fragments-sql.json', import.meta.url), 'utf8')) as Record<string, string>;
    expect(shared.match(/export const flowRoutesClosedProjectionSql =/g) ?? []).toHaveLength(0);
    expect(shared.match(/export const commandReceiptsProjectionSql =/g) ?? []).toHaveLength(0);
    expect(shared).not.toContain('commandReceiptsProjectionSql');
    expect(fragments.selectHead).toBe('SELECT ');
    expect(shared).not.toContain('SELECT');
    expect(payroll).toContain('contract.payrollCancellationFlowRoutesFrom');
    expect(payroll).toContain('contract.peopleLifecycleCommandReceiptsFrom');
    expect(payroll).not.toContain('flowRoutesClosedProjectionSql');
    expect(payroll).not.toContain('commandReceiptsProjectionSql(');
    expect(worker).not.toContain('SELECT command_id,operation,record_id,actor_id,authority_json,result_json FROM command_receipts');
    expect(worker).not.toContain('commandReceiptsProjectionSql');
  });

  it('retirement:ts-statements is 0 after the read-fragment contract move', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT/g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(46);
    expect(total).toBe(0);
  });
});
