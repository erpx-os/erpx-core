import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));

const root = resolve(__dirname, '../../..');
const srcRoot = resolve(root, 'modules/pos/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const occurrences = (text: string, needle: string) => text.split(needle).length - 1;

// Fam8 (retire.pos.next-read-family-8 G2): the invoice, journal and fully
// rendered payment sources moved from this POS adapter to Finance
// zero-bind kinds (byte pins live in the Finance suites and the Finance
// Rust tests); the head-only fragment retired with them (G3). This suite
// keeps only the retained lease pin and the census pins.
const SOURCE = 'SELECT company_id,finance_payment_id id FROM pos_payments WHERE finance_payment_id IS NOT NULL';

describe('POS read-tail r48 finance payment source native contract', () => {
  test('the TS adapter carries only the retained source lease', () => {
    const adapter = read('finance-record-sources.ts');
    expect(adapter).not.toMatch(/SELECT /);
    expect(adapter).not.toContain('owner-projection-fragments.json');
    expect(adapter).not.toContain('posFinanceRecordSources');
    expect(adapter).not.toContain('posFinanceRecordPaymentHeadSql');
    expect(occurrences(adapter, ' FROM pos_payments WHERE finance_payment_id IS NOT NULL')).toBe(0);
    expect(adapter).not.toContain('FROM pos_payments');
    // The r45 head renderer is deleted (zero production callers in fam3);
    // the head and full-source contract keys are retired in fam8.
    expect(existsSync(resolve(adapters, 'read-tail-r45-finance-record-payment-head-sql.ts'))).toBe(false);
    const contract = JSON.parse(read('owner-projection-fragments.json')) as Record<string, string>;
    expect(contract.financeRecordPaymentHead).toBeUndefined();
    expect(contract.financeRecordPaymentSource).toBeUndefined();
    // The source lease stays a synchronous native lock plan.
    expect(adapter).toContain('nativePosLock("pos_lock_finance_record_sources",database)');
    const rust = read('owner_projection_fragments.rs');
    expect(rust).not.toContain('finance_record_payment_source');
    expect(readFileSync(resolve(srcRoot, 'public/owner_projection_fragments.rs'), 'utf8'))
      .not.toContain('finance_record_payment_source');
    // The payment bytes live in the Finance zero-bind kind.
    const financeRust = readFileSync(resolve(root, 'modules/finance/server/src/adapters/native_finance_read_sql.rs'), 'utf8');
    expect(financeRust).toContain(SOURCE);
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

  test('retirement:ts-statements stays at 2 (composition retired)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(2);
    expect(total).toBeLessThan(39);
    expect((read('finance-record-sources.ts').match(/SELECT /g) ?? []).length).toBe(0);
    expect((read('records-source-facts.ts').match(/SELECT /g) ?? []).length).toBe(0);
  });
});
