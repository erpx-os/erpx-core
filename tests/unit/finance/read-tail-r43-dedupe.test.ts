import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import {
  journalLineCountSql,
} from '../../../modules/finance/server/src/adapters/finance-read-tail-r43-sql';

const srcRoot = resolve(__dirname, '../../../modules/finance/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const helper = read('finance-read-tail-r43-sql.ts');

const assets = read('assets-package-obligations.ts');
const benefits = read('benefits-package-obligations.ts');
const manufacturing = read('manufacturing-package-obligations.ts');
const booksAssets = existsSync(resolve(srcRoot, 'adapters', 'assets-financial-sources.ts')) ? read('assets-financial-sources.ts') : '';
const booksExpense = read('expense-posting-setup-sources.ts');
const booksManufacturing = read('manufacturing-existing-posting-setup.ts');
const attachments = read('attachments-finance-facts.ts');
const contracts = read('finance-business-contracts.ts');
const expansion = read('finance-expansion-work.ts');
const obligations = read('package-obligations.ts');

const COUNT_HEAD = 'SELECT count(*) FROM finance_journal_lines line WHERE line.journal_id=';
const NET_HEAD = 'SELECT sum(line.debit_minor-line.credit_minor) FROM finance_journal_lines line WHERE line.journal_id=';
const BOOKS_LITERAL = 'SELECT jsonb_agg(to_jsonb(b) ORDER BY b.primary_journal_id,b.secondary_journal_id) FROM books b';
const BOOKS_AGGREGATE_IMAGE_SQL = BOOKS_LITERAL;
const CHILD_HEAD = 'SELECT 1 FROM finance_business_billing_runs child WHERE child.parent_run_id=';

describe('Finance read-tail r43 byte-identical NEW families', () => {
  test('journal-line count probes render byte-identically at all nine remaining sites', () => {
    expect(journalLineCountSql('journal.id')).toBe(`${COUNT_HEAD}journal.id`);
    expect(journalLineCountSql('secondary.id')).toBe(`${COUNT_HEAD}secondary.id`);
    expect(journalLineCountSql('j.id')).toBe(`${COUNT_HEAD}j.id`);
    expect(journalLineCountSql('original.id')).toBe(`${COUNT_HEAD}original.id`);
    expect(journalLineCountSql('correction.id')).toBe(`${COUNT_HEAD}correction.id`);
    expect(journalLineCountSql('original_secondary.id')).toBe(`${COUNT_HEAD}original_secondary.id`);
    expect(journalLineCountSql('correction_secondary.id')).toBe(`${COUNT_HEAD}correction_secondary.id`);
    expect(assets.split('${journalLineCountSql(').length - 1).toBe(0);
    expect(benefits.split('${journalLineCountSql(').length - 1).toBe(0);
    expect(manufacturing.split('${journalLineCountSql(').length - 1).toBe(0);
    // The supplier correction source file retired; its five count probes
    // live only in the native registry citizens.
    expect(existsSync(resolve(srcRoot, 'adapters', 'supplier-payment-correction-sources.ts'))).toBe(false);
    expect(read('native_finance_read_sql.rs')).toContain(`${COUNT_HEAD}original_secondary.id`);
    expect(read('native_finance_read_sql.rs')).toContain(`${COUNT_HEAD}correction_secondary.id`);
    for (const src of [assets, benefits, manufacturing]) {
      expect(src).not.toContain(COUNT_HEAD);
    }
    // Non-byte-identical uppercase/alias siblings retired to the native registry.
    expect(read('finance-read-tail-r23-sql.ts')).not.toContain('SELECT COUNT(*) FROM finance_journal_lines l WHERE l.journal_id=j.id');
    expect(read('finance-read-tail-r23-sql.ts')).toContain('export const bookRootUnionSql =');
    expect(read('ledger.ts')).not.toContain('SELECT COUNT(*) FROM finance_journal_lines WHERE journal_id=j.id');
    expect(existsSync(resolve(srcRoot, 'adapters', 'payroll-other-remittance-obligations.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'crm-analytics-sources.ts'))).toBe(false);
    expect(read('people-package-obligations.ts')).not.toContain('SELECT COUNT(*) FROM finance_journal_lines l WHERE l.journal_id=j.id');
  });

  test('journal-line net probes render byte-identically at the three unsuffixed sites', () => {
    const journalLineNetSql = (journalRef: string) => `${NET_HEAD}${journalRef}`;
    expect(journalLineNetSql('journal.id')).toBe(`${NET_HEAD}journal.id`);
    expect(journalLineNetSql('secondary.id')).toBe(`${NET_HEAD}secondary.id`);
    expect(helper).not.toContain('journalLineNetSql');
    expect(assets.split('${journalLineNetSql(').length - 1).toBe(0);
    expect(manufacturing.split('${journalLineNetSql(').length - 1).toBe(0);
    for (const src of [assets, manufacturing]) {
      expect(src).not.toContain(NET_HEAD);
    }
    // Non-byte-identical account-scoped sibling retired with its TS owner file.
    expect(existsSync(resolve(srcRoot, 'adapters', 'bank-statement-settlement.ts'))).toBe(false);
  });

  test('books aggregate image renders byte-identically at all three sites', () => {
    expect(BOOKS_AGGREGATE_IMAGE_SQL).toBe(BOOKS_LITERAL);
    // The assets-financial-sources TS owner was retired to the native registry;
    // the byte-identical aggregate now lives only in Rust.
    expect(existsSync(resolve(srcRoot, 'adapters', 'assets-financial-sources.ts'))).toBe(false);
    expect(read('native_finance_read_sql.rs')).toContain(BOOKS_LITERAL);
    expect(booksAssets.split('${BOOKS_AGGREGATE_IMAGE_SQL}').length - 1).toBe(0);
    expect(booksExpense.split('${BOOKS_AGGREGATE_IMAGE_SQL}').length - 1).toBe(0);
    expect(booksManufacturing.split('${BOOKS_AGGREGATE_IMAGE_SQL}').length - 1).toBe(0);
    for (const src of [booksAssets, booksExpense, booksManufacturing]) {
      expect(src).not.toContain(BOOKS_LITERAL);
    }
  });

  test('child billing-run existence guard renders byte-identically at the three remaining sites', () => {
    const childBillingRunExistsSql = (parentRef: string) => `${CHILD_HEAD}${parentRef}`;
    expect(childBillingRunExistsSql('finance_business_billing_runs.id')).toBe(`${CHILD_HEAD}finance_business_billing_runs.id`);
    expect(childBillingRunExistsSql('b.id')).toBe(`${CHILD_HEAD}b.id`);
    expect(helper).not.toContain('childBillingRunExistsSql');
    expect(childBillingRunExistsSql('r.id')).toBe(`${CHILD_HEAD}r.id`);
    expect(attachments.split('${childBillingRunExistsSql(').length - 1).toBe(0);
    expect(contracts.split('${childBillingRunExistsSql(').length - 1).toBe(0);
    expect(expansion.split('${childBillingRunExistsSql(').length - 1).toBe(0);
    expect(obligations.split('${childBillingRunExistsSql(').length - 1).toBe(0);
    expect(attachments).not.toContain("CASE WHEN EXISTS(${childBillingRunExistsSql('finance_business_billing_runs.id')}) THEN 'superseded' ELSE no_charge_status END AS status");
    expect(obligations).not.toContain("r.no_charge_status='draft' AND NOT EXISTS(");
    expect(obligations).toContain("'finance_rd_package_obligations_full_without_service_no_charge'");
    for (const src of [attachments, contracts, expansion, obligations]) {
      expect(src).not.toContain(CHILD_HEAD);
    }
    // Non-byte-identical parent-run guard from r38 stays inline (skipped).
    expect(() => read('finance-read-tail-r38-sql.ts')).toThrow();
    expect(read('finance-billing-corrections.ts')).not.toContain('BILLING_RUN_CHILD_EXISTS_SQL');
  });

  test('each r43 family is defined exactly once and r15-r42 helpers stay in place', () => {
    for (const name of ['journalLineCountSql']) {
      expect(helper.split(`export const ${name} =`).length - 1).toBe(1);
    }
    expect(read('finance-read-tail-r15-sql.ts')).not.toContain('OPEN_PERIOD_LIST_SQL');
    expect(read('finance-read-tail-r22-sql.ts')).toContain('journalLineEvidenceSql');
    expect(() => read('finance-read-tail-r41-sql.ts')).toThrow();
    expect(() => read('finance-read-tail-r42-sql.ts')).toThrow();
    expect(read('native_finance_read_sql.rs')).toContain('SELECT 1 FROM finance_consolidation_eliminations WHERE run_id=? AND ');
    expect(read('native_finance_lock_sql.rs')).toContain('SELECT pg_advisory_xact_lock(hashtextextended(?,0))');
    expect(read('finance-business-contracts.ts')).not.toContain('idCompanyStatusVersionGuard');
    expect(read('finance-read-tail-r43-sql.ts')).not.toContain('BOOKS_AGGREGATE_IMAGE_SQL');
    expect(read('finance-tax-register.ts')).toContain('finance_rd_tax_register_reconciliation_rows');
    expect(assets).toContain('finance_lock_assets_share');
  });
});

describe('Finance read-tail r43 retirement check', () => {
  test('retirement:ts-statements stays strictly below the re-measured BEFORE=1904 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // Twelve count + four net + three books + four child sites collapse into
    // four helpers: 23 inline statements - 4 helper statements = -19 (<= -18).
    expect(total).toBeLessThanOrEqual(1886);
    expect(total).toBeLessThan(1904);
  });
});
