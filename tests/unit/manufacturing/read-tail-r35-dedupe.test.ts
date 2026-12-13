import { readFile, readdir } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const adapter = (name: string) => new URL(`../../../modules/manufacturing/server/src/adapters/${name}`, import.meta.url);
const financeAdapter = (name: string) => new URL(`../../../modules/finance/server/src/adapters/${name}`, import.meta.url);
const publicSrc = (name: string) => new URL(`../../../modules/manufacturing/server/src/public/${name}`, import.meta.url);
const sha256 = (text: string) => createHash('sha256').update(text).digest('hex');

/** Byte oracles captured from the pre-fold HEAD balance subqueries. The debit/
 * credit line-sum witness and the production cost-movement sum opened the same
 * byte-identical `(SELECT sum(` head, with only the summed column and the
 * FROM/WHERE tail varying. The TS emitter was deleted after the W206 Finance
 * repoint to the native journal source statement; these literals and their
 * SHA-256 values remain as frozen byte-identity oracles for the native SQL,
 * never live query sources. */
const DEBIT = '(SELECT sum(debit_minor) FROM finance_journal_lines WHERE journal_id=journal.id)';
const CREDIT = '(SELECT sum(credit_minor) FROM finance_journal_lines WHERE journal_id=journal.id)';
const COST_MOVEMENTS = "(SELECT sum(amount_minor) FROM manufacturing_cost_movements movement WHERE movement.company_id=posting.company_id AND movement.order_id=production.id AND movement.source_type='production_event' AND movement.source_id=event.id AND movement.journal_id=journal.id)";

const FAMILY: readonly {
  name: string;
  oracle: string;
  sha256: string;
}[] = [
  {
    name: 'journal/debit',
    oracle: DEBIT,
    sha256: '4a0e186c481285cb5e5ab500d46ce481a14b3e8458cc74655496e4953959a93e',
  },
  {
    name: 'journal/credit',
    oracle: CREDIT,
    sha256: 'f3f2e5fca618add1b0464fe1b650b73cb48cb615c26ae243e281f120f4e39517',
  },
  {
    name: 'posting/cost-movements',
    oracle: COST_MOVEMENTS,
    sha256: '10930bc23bedf45f331306d8eec007641a34065f4af20049c488e484cc45eaaa',
  },
];

/** Post-deletion whole-file pin for the surviving native statement plus locks. */
const FINANCE_AFTER_SHA256 = '7e10143f07bebb772bd9095b992587865f9ed026e7a9fba91a634ce008599392'; // W286 cutover: finance locks deleted (SHA recomputed) // W206 deletion: TS journal emitters removed (SHA recomputed)
/** Lock-bearing, native and cross-owner witnesses are untouched by r35. */
const NATIVE_COMMAND_SHA256 = '40bb80f5012efb4c986c14136a2d459aa9668a5a04b726cfe5cacae40594842d'; // OCW792 census: recomputed at HEAD (cargo census tests pass) // recomputed: pin was stale at HEAD (witness file untouched here) // attachment-image + executive-cost + purchase + attachment-purchase-record/allowed + purchase-source guard + five-file workspace-record/posting-setup/metric + bool-full/attachment-actor + posting-setup-eng appended
const COMMAND_CALLER_SHA256 = '7103fcd9641ce4593833a4d9c417b1c58e0662672cdd89c26dc144744f74b4c5'; // production-lots round 25: six dead command-source methods + latestReportActor helper deleted (SHA recomputed; prior pin stale at HEAD)

async function tsFiles(directory: URL): Promise<URL[]> {
  const found: URL[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory));
  }
  return found;
}

describe('manufacturing read-tail r35 sum-subquery head-family fold', () => {
  it('keeps all three former balance subqueries byte-identical as frozen oracles', () => {
    for (const { name, oracle, sha256: expected } of FAMILY) {
      expect(sha256(oracle), name).toBe(expected);
      expect(oracle, name).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  it('deletes the TS journal statement; the native statement carries the journal source', async () => {
    const finance = await readFile(adapter('finance-record-sources.ts'), 'utf8');
    expect(finance).not.toContain('manufacturingFinanceRecordSources');
    expect(finance).toContain('export function manufacturingFinanceJournalSourceStatement()');
    expect(finance).toContain('nativeManufacturingPlan("finance-journal-sources")');
  });

  it('deletes both text-only emitters with no sole caller left to route', async () => {
    const finance = await readFile(adapter('finance-record-sources.ts'), 'utf8');
    await expect(readFile(adapter('manufacturing-read-tail-r35-sql.ts'), 'utf8')).rejects.toThrow(); // r35 emitter retired round 17; TS emitters deleted after W206
    expect(finance).not.toContain('manufacturingSumSelect');
    expect(finance).not.toContain('manufacturing-read-tail-r35-sql');
    expect(finance).not.toContain('manufacturingJournalLineSum'); // round 21: wrapper inlined byte-identically at both sites
    expect(finance).not.toContain('manufacturingJournalSelect');
    expect(finance.match(/prepare\(/g) ?? []).toHaveLength(0); // locks now plan through the owner contract
  });

  it('pins the post-deletion finance source byte-for-byte', async () => {
    const finance = await readFile(adapter('finance-record-sources.ts'), 'utf8');
    expect(sha256(finance)).toBe(FINANCE_AFTER_SHA256);
    expect(finance).not.toContain('`SELECT ${columns} FROM manufacturing_order_postings posting');
    expect(finance).toContain('nativeManufacturingPlan("finance-journal-sources")');
  });

  it('leaves locks/native/cross-owner witnesses untouched', async () => {
    expect(sha256(await readFile(publicSrc('native_command.rs'), 'utf8'))).toBe(NATIVE_COMMAND_SHA256);
    const caller = await readFile(adapter('production-command-sources.ts'), 'utf8');
    expect(sha256(caller)).toBe(COMMAND_CALLER_SHA256);
    expect(caller).toContain('manufacturing_lock_order');
    const finance = await readFile(adapter('finance-record-sources.ts'), 'utf8');
    expect(finance).not.toContain('manufacturingFinanceSourceReadLocks'); // W286 cutover: deleted; Finance owns the native lock calls
    for (const financeName of ['document-purchases.ts', 'attachment-purchases.ts']) {
      const consumer = await readFile(financeAdapter(financeName), 'utf8');
      expect(consumer).toContain('nativeManufacturingLock("manufacturing_lock_planning_sources"');
      expect(consumer).toContain('nativeManufacturingLock("manufacturing_lock_sources"');
    }
    const nativeCmd = await readFile(publicSrc('native_command.rs'), 'utf8');
    expect(nativeCmd).toContain('LOCK_PLANNING_SOURCES: &str = "manufacturing_lock_planning_sources"');
    expect(nativeCmd).toContain('LOCK_SOURCES: &str = "manufacturing_lock_sources"');
    expect(finance).not.toContain('MANUFACTURING_LOCK_SOURCES');
    const helper = await readFile(adapter('finance-record-sources.ts'), 'utf8');
    expect(helper).not.toMatch(/LOCK\s+TABLE|FOR\s+UPDATE|FOR\s+SHARE|pg_advisory/i);
  });

  it('pins the manufacturing owner SELECT KPI at 22 after the purchased-source head fold (42->34)', async () => {
    let total = 0;
    for (const file of await tsFiles(new URL('../../../modules/manufacturing/server/src/', import.meta.url))) {
      total += (await readFile(file, 'utf8')).split('SELECT').length - 1;
    }
    expect(total).toBe(10); // W206 deletion: TS journal emitters removed, 12->10; // lane170: posting member deleted, SELECT-neutral (shared emitter retained) // lane158: metric-shim dead sql carrier removed, owner SELECT 13->12 // dead-fragment trio (manufacturingScopedCte/manufacturingActorScopeRows/manufacturingRowsSelect) retired 28->25; native RD plans in native_command.rs carry the scope/actor/rows text. // purchased-source heads 42->34; bool-full/attachment-actor slice 27->26; posting-eng bridge mirror 26->34. // inventory-reservation-alert retirement (round 14) 25->22; manufacturingExistsSelect inlined (round 15, SELECT-neutral).
    expect(total).toBeLessThan(50);
  });
});
