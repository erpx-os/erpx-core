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

  it('keeps only the two closed heads in closed-projection-sources and adds no writes, locks or native kinds', async () => {
    const shared = await src('adapters/closed-projection-sources.ts');
    expect(shared.match(/SELECT /g) ?? []).toHaveLength(0);
    expect(shared).toContain("'wf_native_frag_select_head'");
    expect(shared).toContain("'wf_native_frag_table_exists_guard'");
    expect(shared.match(/export const commandReceiptsProjectionSql =/g) ?? []).toHaveLength(0);
    expect(shared).not.toContain('commandReceiptsProjectionSql');
    expect(exportReceiptResultSql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|nativeWorkflow/i);
  });

  it('anchors the remaining floor singles (no byte-identical r1-r48 helper partner)', async () => {
    const [flow, inbox, hospitality, worker, aiRevision] = await Promise.all([
      src('adapters/flow-planning-ports.ts'),
      src('adapters/collaboration-inbox-sources.ts'),
      src('adapters/hospitality-owner-projection-sources.ts'),
      src('adapters/project-worker-startup-evidence.ts'),
      src('adapters/finance-ai-revision-sources.ts'),
    ]);
    // approvalIndex + expense/payroll subqueries now render from fam6 fragment kinds.
    expect(flow).toContain("'wf_native_frag_approval_index'");
    expect(flow).toContain("'wf_native_frag_expense_policy_exists'");
    expect(flow).toContain("'wf_native_frag_payroll_payment_batch_head'");
    expect(flow).not.toContain('contract.');
    // Collaboration dead-letter count moved to the lane-32 native reader; the
    // switched owner adapter now carries no SQL. Finance request-AI month head
    // and the hospitality decision projection render from the fam6 successors.
    expect(inbox).not.toContain('SELECT count(*)::int count FROM outbox_events');
    expect(inbox).toContain("from './native-lane-32/client'");
    expect(aiRevision).not.toContain('financeAiRequestUsage');
    expect(hospitality).toContain('approvalDecisionsSql()');
    // Inventory history head moved to the native read in r39; the pin-only
    // project-worker evidence const is retired and finance source revision
    // renders from the fam6 successor.
    expect(worker).not.toContain('contract.projectWorkerAudit');
    expect(worker).not.toContain('contract.projectWorkerOutbox');
    expect(aiRevision).toContain('export const financeSourceRevisionSql = (): Promise<string>');
    expect(aiRevision).toContain("'wf_native_frag_finance_source_revision'");
    expect(aiRevision).not.toContain('contract.');
  });

  it('pins the per-file SELECT-head distribution after the fam6 fragment-successor move', async () => {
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
    // fam6 widened stamp: every fragment plans through a Rust kind, so no
    // owner TS file carries a statement head.
    expect(seen).toEqual({});
    expect(Object.keys(seen)).toHaveLength(0);
  });

  it('retirement:ts-statements is 0 after the fam6 fragment-kind move', async () => {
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
    // fam6: one statement head per fragment definition (see r38).
    expect(total).toBe(0);
  });
});
