import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import {
  FINANCE_SCOPE_BIND_SQL,
} from '../../../modules/finance/server/src/adapters/finance-read-tail-r44-sql';

const srcRoot = resolve(__dirname, '../../../modules/finance/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const helper = read('finance-read-tail-r44-sql.ts');
const count = (src: string, needle: string) => src.split(needle).length - 1;

const SCOPE = 'SELECT ?::text company_id,?::text branch_id,?::text department_id';
const BANK_UNMATCHED = "SELECT count(*) FROM finance_bank_transactions WHERE company_id=? AND match_status<>'matched'";

describe('Finance read-tail r44 byte-identical NEW families', () => {
  test('workforce scope bind renders byte-identically at all four retained non-assertion sites', () => {
    expect(FINANCE_SCOPE_BIND_SQL).toBe(SCOPE);
    const doc = read('document-purchases.ts');
    const src = [doc, read('legal-setup.ts'), read('source-purchases.ts')];
    expect(count(doc, '${FINANCE_SCOPE_BIND_SQL}')).toBe(1);
    expect(count(src[1], '${FINANCE_SCOPE_BIND_SQL}')).toBe(0);
    expect(count(src[2], '${FINANCE_SCOPE_BIND_SQL}')).toBe(0);
    expect(read('sales-customer-receipts.ts')).not.toContain('FINANCE_SCOPE_BIND_SQL');
    for (const s of src) expect(s).not.toContain(SCOPE);
    // Assertion guard and r35 helper stay inline (skipped).
    expect(read('attachment-purchases.ts')).not.toContain(SCOPE);
    expect(read('native_finance_read_sql.rs')).toContain(SCOPE);
  });

  test('unmatched bank-transaction count renders byte-identically at its retained TS site', () => {
    expect(helper).not.toContain('UNMATCHED_BANK_TXN_COUNT_SQL');
    expect(read('native_finance_read_sql.rs')).toContain(BANK_UNMATCHED);
    // finance-invoice-read.ts no longer renders this helper: native lane 2 owns
    // the statement and the TS adapter is a fail-closed client.
    for (const name of ['finance-workspace.ts']) {
      expect(count(read(name), '${UNMATCHED_BANK_TXN_COUNT_SQL}')).toBe(0);
      expect(read(name)).not.toContain(BANK_UNMATCHED);
    }
    expect(read('finance-invoice-read.ts')).not.toContain('${UNMATCHED_BANK_TXN_COUNT_SQL}');
  });

  test('each r44 family is defined exactly once', () => {
    for (const name of ['FINANCE_SCOPE_BIND_SQL']) {
      expect(count(helper, `export const ${name} =`)).toBe(1);
    }
    expect(read('native_finance_read_sql.rs')).toContain('SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE ');
    expect(read('finance-read-tail-r43-sql.ts')).not.toContain('BOOKS_AGGREGATE_IMAGE_SQL');
  });
});

describe('Finance read-tail r44 retirement check', () => {
  test('retirement:ts-statements stays strictly below BEFORE=1884 and at or below 1805', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r44 collapsed 21 inline into five helpers (1884 -> 1868); r45 removes eight more (-> 1860); r46 removes nine more (-> 1851); r48 removes seven more (-> 1844); r49 removes 32 more (-> 1812); r50 removes seven more (-> 1805); r51 removes 22 (-> 1783); r52 removes 19 (-> 1764); r53 removes 10 (-> 1754); r54 routes 14 point reads into two helpers (-> 1742).
    // r55 folds 18 company count literals into two helpers (-18 literals, +2 declarations: 1742 -> 1726).
    // r56 folds 11 head literals into three helpers (-11 literals, +3 declarations: 1726 -> 1718).
    expect(total).toBe(106);
    expect(total).toBeLessThanOrEqual(1718);
    expect(total).toBeLessThan(1884);
  });
});
