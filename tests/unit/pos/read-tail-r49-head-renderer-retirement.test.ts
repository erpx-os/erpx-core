import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));

const root = resolve(__dirname, '../../..');
const srcRoot = resolve(root, 'modules/pos/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const sha = (s: string) => createHash('sha256').update(s, 'utf8').digest('hex');

// Fam3 (retire.pos.next-read-family-3, "pos next read family 3").
// Original ledger anchor: "Stripe settlement journal guard 156->155".
// That guard is already native at HEAD (see the settlement-by-journal
// assertions below: `pos_stripe_settlement_by_journal` in
// `stripe_reads.rs`, bridged by `nativePosSettlementByJournalStatement`
// and called from `pos-core.ts`), and the POS TS SELECT census is already
// at its floor of 3. The remaining zero-production-caller TS port in the
// allowlist was the r45 head renderer: r48 moved the fully rendered
// finance payment source into the Rust-owned contract, after which
// `posFinanceRecordPaymentHeadSql` had no caller in
// modules/pos/server/src, no public re-export and no package.json export
// (only pin suites referenced it). Fam3 deletes that renderer file;
// fam8 (G2/G3) then retired the head-only contract fragment and moved
// the full payment source to the Finance zero-bind kind, where Finance's
// native readers pin the same bytes independently.
const HEAD = 'SELECT company_id,finance_payment_id id';
const HEAD_SHA = 'b152c819bf5e8b8e126389e7666a0460da82f17825031dd1b805f34dfee7935b';
const SOURCE = 'SELECT company_id,finance_payment_id id FROM pos_payments WHERE finance_payment_id IS NOT NULL';
const SOURCE_SHA = 'ce30f681fb2a9c5c4acfe8dab54aad2de5360f61f78b6b74dda22c7b6195038e';
const RENDERER = 'read-tail-r45-finance-record-payment-head-sql.ts';

const walkTs = (dir: string): string[] =>
  readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = resolve(dir, entry.name);
    return entry.isDirectory() ? walkTs(path) : entry.name.endsWith('.ts') ? [path] : [];
  });

describe('POS read-tail r49 head renderer retirement (fam3)', () => {
  test('the dead r45 renderer is deleted and its symbol is absent from POS TS', () => {
    expect(existsSync(resolve(adapters, RENDERER))).toBe(false);
    for (const file of walkTs(srcRoot))
      expect(readFileSync(file, 'utf8')).not.toContain('posFinanceRecordPaymentHeadSql');
    const pkg = JSON.parse(readFileSync(resolve(root, 'modules/pos/server/package.json'), 'utf8')) as {
      exports: Record<string, string>;
    };
    expect(Object.values(pkg.exports)).not.toContain('./src/adapters/read-tail-r45-finance-record-payment-head-sql.ts');
    expect(existsSync(resolve(srcRoot, 'public/read-tail-r45-finance-record-payment-head-sql.ts'))).toBe(false);
  });

  test('head and fully rendered payment source bytes live in the Finance kind (POS contract retired in fam8 G2/G3)', () => {
    const contract = JSON.parse(read('owner-projection-fragments.json')) as Record<string, string>;
    expect(contract.financeRecordPaymentHead).toBeUndefined();
    expect(contract.financeRecordPaymentSource).toBeUndefined();
    expect(HEAD).toHaveLength(39);
    expect(sha(HEAD)).toBe(HEAD_SHA);
    expect(sha(SOURCE)).toBe(SOURCE_SHA);
    expect(SOURCE.startsWith(HEAD)).toBe(true);
    const rust = read('owner_projection_fragments.rs');
    expect(rust).not.toContain('finance_record_payment_head');
    expect(rust).not.toContain('finance_record_payment_source');
    expect(rust).not.toContain(RENDERER);
    expect(read('finance-record-sources.ts')).not.toContain('posFinanceRecordSources');
    expect(read('finance-record-sources.ts')).toContain('nativePosLock("pos_lock_finance_record_sources",database)');
    const financeRust = readFileSync(resolve(root, 'modules/finance/server/src/adapters/native_finance_read_sql.rs'), 'utf8');
    expect(financeRust).toContain(SOURCE);
    expect(financeRust).toContain('SQL_FINANCE_RD_DOCUMENT_NOTIFICATION_POS_PAYMENT_SOURCE');
  });

  test('the named Stripe settlement journal guard is already native (156->155 landed upstream)', () => {
    expect(read('stripe_reads.rs')).toContain('SETTLEMENT_BY_JOURNAL => "SELECT id FROM pos_settlements WHERE journal_id=?"');
    expect(read('native-pos-stripe-reads.ts')).toContain("const SETTLEMENT_BY_JOURNAL = 'pos_stripe_settlement_by_journal';");
    expect(read('native-pos-stripe-reads.ts')).toContain('nativePosSettlementByJournalStatement');
    expect(read('pos-core.ts')).toContain('nativePosSettlementByJournalStatement(db, facts.journalId)');
    expect(read('pos-core.ts')).not.toContain('SELECT id FROM pos_settlements WHERE journal_id=?');
  });

  test('protected registries stay mounted and the census stays at the retained floor', () => {
    const owner = read('owner_writes.rs');
    expect(owner).toContain('assert_eq!(KINDS.len(), 278)');
    expect(owner).toContain('assert_eq!(crate::adapters::sale_child_reads::KINDS.len(), 13)');
    expect(read('native-pos-stripe-reads.ts')).toContain("'pos_stripe_");
    let total = 0;
    for (const file of walkTs(srcRoot)) total += (readFileSync(file, 'utf8').match(/SELECT /g) ?? []).length;
    expect(total).toBe(2);
    expect(total).toBeLessThan(39);
    // Retained remainder, unchanged by fam3: two doc comments in the
    // POS TS tree. Fam8 G6: the denied shape in records-source-facts.ts
    // now carries empty sql beside denied:true (its support caller gates
    // on the flag) and the adapter no longer reads the JSON contract.
    expect((read('records-source-facts.ts').match(/SELECT /g) ?? []).length).toBe(0);
    expect(read('records-source-facts.ts')).toContain('sql: ""');
    expect(read('records-source-facts.ts')).not.toContain('owner-projection-fragments.json');
  });
});
