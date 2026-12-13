import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));

import { posFinanceRecordSources } from '../../../modules/pos/server/src/adapters/finance-record-sources';

const root = resolve(__dirname, '../../..');
const srcRoot = resolve(root, 'modules/pos/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const sha = (s: string) => createHash('sha256').update(s, 'utf8').digest('hex');
const occurrences = (text: string, needle: string) => text.split(needle).length - 1;

// Byte-identity oracle captured from the rendered output of the former
// TypeScript composition in `finance-record-sources.ts` at HEAD f9cd35b85cb0
// (head renderer + ` FROM pos_payments WHERE finance_payment_id IS NOT NULL`
// tail; POS TS SELECT-token census already 3). The fully rendered source now
// lives in the Rust-owned `owner-projection-fragments.json` contract
// (`financeRecordPaymentSource`); the Rust port
// (`owner_projection_fragments::finance_record_payment_source`) is pinned
// against the same bytes. Oracle is hash/length only here, never a live
// query source. The r45 head renderer was deleted in fam3
// (retire.pos.next-read-family-3): after r48 it had zero production
// callers (the source-image projection is fully rendered in Finance
// Rust); the head bytes remain only in the JSON/Rust contract.
const SOURCE_ORACLE = {
  len: 94,
  sha: 'ce30f681fb2a9c5c4acfe8dab54aad2de5360f61f78b6b74dda22c7b6195038e',
};
const HEAD = 'SELECT company_id,finance_payment_id id';
const TAIL = ' FROM pos_payments WHERE finance_payment_id IS NOT NULL';

describe('POS read-tail r48 finance payment source native contract', () => {
  test('the live TS export renders byte-identically from the contract', () => {
    const contract = JSON.parse(read('owner-projection-fragments.json')) as Record<string, string>;
    const sql = posFinanceRecordSources.payment;
    expect(sql).toHaveLength(SOURCE_ORACLE.len);
    expect(sha(sql)).toBe(SOURCE_ORACLE.sha);
    expect(sql).toBe(contract.financeRecordPaymentSource);
    expect(sql).toBe(`${HEAD}${TAIL}`);
    expect(sql.startsWith('SELECT ')).toBe(true);
    expect(sql.match(/\?/g)?.length ?? 0).toBe(0);
    expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|LOCK TABLE|FOR UPDATE|FOR SHARE|pg_advisory/);
    // Sibling retained identities are untouched.
    expect(posFinanceRecordSources.invoice).toBe(contract.financeRecordInvoice);
    expect(posFinanceRecordSources.journal).toBe(contract.financeRecordJournal);
  });

  test('the TS adapter carries no composition and reads the Rust-owned contract', () => {
    const adapter = read('finance-record-sources.ts');
    expect(adapter).not.toMatch(/SELECT /);
    expect(adapter).toContain('owner-projection-fragments.json');
    expect(adapter).toContain('payment: contract.financeRecordPaymentSource');
    expect(adapter).not.toContain('posFinanceRecordPaymentHeadSql');
    expect(occurrences(adapter, TAIL)).toBe(0);
    expect(adapter).not.toContain('FROM pos_payments');
    // The r45 head renderer is deleted (zero production callers in fam3);
    // its contract key and Rust port stay byte-identical.
    expect(existsSync(resolve(adapters, 'read-tail-r45-finance-record-payment-head-sql.ts'))).toBe(false);
    expect(JSON.parse(read('owner-projection-fragments.json')).financeRecordPaymentHead).toBe(HEAD);
    // The source lease stays a synchronous native lock plan.
    expect(adapter).toContain('nativePosLock("pos_lock_finance_record_sources",database)');
    const rust = read('owner_projection_fragments.rs');
    expect(rust).toContain('pub fn finance_record_payment_source()');
    expect(rust).toContain('finance_record_payment_source()');
    expect(rust).toContain('FROM pos_payments WHERE finance_payment_id IS NOT NULL');
    expect(readFileSync(resolve(srcRoot, 'public/owner_projection_fragments.rs'), 'utf8'))
      .toContain('finance_record_payment_source');
  });

  test('protected r30-r47 registries stay mounted', () => {
    const owner = read('owner_writes.rs');
    expect(owner).toContain('assert_eq!(KINDS.len(), 278)');
    expect(owner).toContain('assert_eq!(crate::adapters::sale_child_reads::KINDS.len(), 13)');
    expect(read('native-pos-day-report.ts')).toContain("'pos_day_report_");
    expect(read('native-pos-stripe-reads.ts')).toContain("'pos_stripe_");
    const core = read('pos-core.ts');
    expect(core).toContain('nativePosSaleByIdLockStatement');
    expect((core.match(/FOR UPDATE/g) ?? []).length).toBe(0);
  });

  test('retirement:ts-statements stays at 3 (sentinel and doc comments retained; composition retired)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(3);
    expect(total).toBeLessThan(39);
    expect((read('finance-record-sources.ts').match(/SELECT /g) ?? []).length).toBe(0);
    expect((read('records-source-facts.ts').match(/SELECT /g) ?? []).length).toBe(1);
  });
});
