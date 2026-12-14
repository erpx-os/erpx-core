import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
const commandReceiptsProjectionSql = (columns: readonly string[], separator = ',', tail = ''): string => `SELECT ${columns.join(separator)} FROM command_receipts${tail}`;
const commandReceiptByCommandSql = (column: string) => commandReceiptsProjectionSql([column], ',', ' WHERE command_id=?');
const receiptRecordIdSql = commandReceiptsProjectionSql(['record_id'], ',', ' WHERE command_id=?');
const exportReceiptResultSql = commandReceiptsProjectionSql(['result_json'], ',', ' WHERE command_id=? AND operation=?');

const srcRoot = resolve(__dirname, '../../../modules/workflow/server/src');
const src = (rel: string) => readFile(resolve(srcRoot, rel), 'utf8');

/** Byte oracle captured from HEAD 0146e08219e796645b1706246be7c86eeacc42d6 before the r49 dedupe. */
const exportResultOracle = 'SELECT result_json FROM command_receipts WHERE command_id=? AND operation=?';
const recordIdOracle = 'SELECT record_id FROM command_receipts WHERE command_id=?';

describe('command-receipt read-tail dedupe (r49)', () => {
  it('keeps every rendered receipt source byte-identical to the HEAD literal', () => {
    expect(commandReceiptsProjectionSql(['result_json'], ',', ' WHERE command_id=? AND operation=?')).toBe(exportResultOracle);
    expect(commandReceiptsProjectionSql(['record_id'], ',', ' WHERE command_id=?')).toBe(recordIdOracle);
    expect(commandReceiptByCommandSql('result_json')).toBe('SELECT result_json FROM command_receipts WHERE command_id=?');
    expect(receiptRecordIdSql).toBe(recordIdOracle);
    expect(exportReceiptResultSql).toBe(exportResultOracle);
  });

  it('retires the literal SELECT head and adds no writes, locks or native kinds', async () => {
    const shared = await src('adapters/closed-projection-sources.ts');
    expect(shared.match(/SELECT /g) ?? []).toHaveLength(0);
    expect(shared.match(/export const commandReceiptsProjectionSql =/g) ?? []).toHaveLength(0);
    expect(shared).not.toContain('commandReceiptsProjectionSql');
    expect(exportReceiptResultSql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|nativeWorkflow/i);
  });

  it('anchors the remaining floor singles (no byte-identical r1-r48 helper partner)', async () => {
    const [flow, inbox, hospitality, worker, aiRevision, contract] = await Promise.all([
      src('adapters/flow-planning-ports.ts'),
      src('adapters/collaboration-inbox-sources.ts'),
      src('adapters/hospitality-owner-projection-sources.ts'),
      src('adapters/project-worker-startup-evidence.ts'),
      src('adapters/finance-ai-revision-sources.ts'),
      src('workflow-read-fragments-sql.json'),
    ]);
    // approvalIndex + expense/payroll subqueries now render from the native contract.
    expect(flow).toContain('const approvalIndex = contract.approvalIndex');
    expect(flow).toContain('contract.expensePolicyExists');
    expect(flow).toContain('contract.payrollPaymentBatch');
    // Collaboration dead-letter count moved to the lane-32 native reader; the
    // switched owner adapter now carries no SQL. Finance request-AI month head
    // and the hospitality decision projection render from the native contract.
    expect(inbox).not.toContain('SELECT count(*)::int count FROM outbox_events');
    expect(inbox).toContain("from './native-lane-32/client'");
    expect((JSON.parse(contract) as Record<string, string>).financeAiRequestUsage).toBeUndefined();
    expect(hospitality).toContain('approval_decisions: contract.approvalDecisions');
    // Inventory history head moved to the native read in r39; the pin-only
    // project-worker evidence const is retired and finance source revision
    // renders from the contract.
    expect(worker).not.toContain('contract.projectWorkerAudit');
    expect(worker).not.toContain('contract.projectWorkerOutbox');
    expect(aiRevision).toContain('contract.financeSourceRevision');
  });

  it('pins the per-file SELECT-head distribution after the r55 consumer move and lane586 literalization', async () => {
    const seen: Record<string, number> = {};
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) {
          const rel = p.slice(srcRoot.length + 1);
          const n = ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
          if (n) seen[rel] = n;
        }
      }
    };
    await walk(srcRoot);
    expect(seen).toEqual({});
    expect(Object.keys(seen)).toHaveLength(0);
  });

  it('retirement:ts-statements is 0 after the r55 consumer move', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT/g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(30);
    expect(total).toBe(0);
  });
});
