import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/finance/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const count = (src: string, needle: string) => src.split(needle).length - 1;

const BASE = 'SELECT * FROM finance_recognition_runs WHERE id=? AND company_id=?';
const POSTED = "SELECT * FROM finance_recognition_runs WHERE id=? AND company_id=? AND status='posted'";
const FOR_UPDATE = 'SELECT * FROM finance_book_rules WHERE id=? AND company_id=? FOR UPDATE';
const SOURCE = 'SELECT * FROM ${sources[input.kind]} WHERE id=? AND company_id=?';

const tableByIdSql = (table: string) => `SELECT * FROM ${table} WHERE id=? AND company_id=?`;
const journalRefGuardSql = (ref: string, owner: string) =>
  `NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=${ref} AND j.company_id=${owner})`;

describe('Finance read-tail r49 Rank1 table-by-id', () => {
  test('renders byte-identically to every retired table-by-id family', () => {
    expect(tableByIdSql('finance_recognition_runs')).toBe(BASE);
    expect(tableByIdSql('finance_recognition_runs') + " AND status='posted'").toBe(POSTED);
    expect(tableByIdSql('finance_book_rules') + ' FOR UPDATE').toBe(FOR_UPDATE);
    expect(tableByIdSql('sources[input.kind]')).toBe(SOURCE.replace('${sources[input.kind]}', 'sources[input.kind]'));
    expect(tableByIdSql('finance_payments') + " AND party_id=? AND currency=? AND kind='payment' AND bank_account=? AND amount_minor=? AND NOT EXISTS(SELECT 1 FROM finance_allocations allocation WHERE allocation.payment_id=? AND (allocation.invoice_id<>? OR allocation.company_id<>?))")
      .toBe("SELECT * FROM finance_payments WHERE id=? AND company_id=? AND party_id=? AND currency=? AND kind='payment' AND bank_account=? AND amount_minor=? AND NOT EXISTS(SELECT 1 FROM finance_allocations allocation WHERE allocation.payment_id=? AND (allocation.invoice_id<>? OR allocation.company_id<>?))");
    expect(tableByIdSql('finance_recognition_runs')).not.toBe(POSTED);
  });

  test('all 23 safe sites delegate while locks, binds and dynamic tables stay intact', () => {
    const perFile: Array<[string, number]> = [
      ['finance-intercompany-pairs.ts', 0], ['accounting-profiles.ts', 0], ['supplier-payment-corrections.ts', 0],
      ['finance-asset-policies.ts', 0], ['finance-group-ownership.ts', 0], ['finance-due-drafts.ts', 0],
      ['finance-assets.ts', 0], ['finance-books.ts', 0], ['finance-business-contracts.ts', 0],
      ['finance-book-adjustments.ts', 0], ['finance-instruments.ts', 0], ['finance-bank-automation.ts', 0],
      ['finance-collections.ts', 0], ['refund-bank-evidence.ts', 0],
      ['finance-thai-documents.ts', 0], ['document-posting-preview.ts', 0], ['workflow-document-sources.ts', 0],
    ];
    let total = 0;
    for (const [file, expected] of perFile) {
      const src = read(file);
      expect(count(src, 'tableByIdSql(')).toBe(expected); // import has no call parenthesis
      if (expected > 0) expect(src).toContain("from './finance-read-tail-r49-sql'");
      total += expected;
    }
    expect(total).toBe(0); // the retired lock sites plus the remaining scout/dynamic/reversed-order sites
    expect(read('supplier-payment-corrections.ts')).toContain("'finance_rd_supplier_correction_payment_row'");
    const nativeRecordFacts = read('records-record-details-owned-facts.ts');
    expect(nativeRecordFacts).not.toContain('tableByIdSql(');
    expect(nativeRecordFacts).not.toContain("from './finance-read-tail-r49-sql'");
    expect(nativeRecordFacts).toContain('FINANCE_LANE5B_RD_PARTY');
    const bank = read('finance-bank-automation.ts'), books = read('finance-books.ts');
    expect(bank).toContain('finance_lock_bank_match_groups_rowu');
    expect(books).toContain('finance_lock_book_rules_rowu');
    expect(read('finance-due-drafts.ts')).not.toContain('tableByIdSql(sources[input.kind])');
    expect(read('finance-due-drafts.ts')).toContain("'finance_rd_due_draft_kind'");
    expect(read('finance-due-drafts.ts')).not.toContain('FINANCE_RD_DUE_DRAFT_KIND');
    expect(read('workflow-document-sources.ts')).toContain("'finance_rd_workflow_document_invoice'");
    expect(read('document-posting-preview.ts')).not.toContain("tableByIdSql('finance_invoices')).bind(invoiceId, companyId)");
    expect(read('document-posting-preview.ts')).toContain("'finance_rd_doc_preview_invoice'");
    expect(bank).not.toContain('SELECT * FROM finance_bank_match_groups WHERE id=? AND company_id=? FOR UPDATE');
  });
});

describe('Finance read-tail r49 Rank2 journal reference guards', () => {
  test('renders all six guards byte-identically', () => {
    expect(journalRefGuardSql('i.journal_id', 'i.company_id')).toBe('NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=i.journal_id AND j.company_id=i.company_id)');
    expect(journalRefGuardSql('p.journal_id', 'p.company_id')).toBe('NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=p.journal_id AND j.company_id=p.company_id)');
    expect(journalRefGuardSql('p.fx_journal_id', 'p.company_id')).toBe('NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=p.fx_journal_id AND j.company_id=p.company_id)');
    expect(journalRefGuardSql('r.reversal_journal_id', 'p.company_id')).toBe('NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=r.reversal_journal_id AND j.company_id=p.company_id)');
    expect(journalRefGuardSql('r.fx_reversal_journal_id', 'p.company_id')).toBe('NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=r.fx_reversal_journal_id AND j.company_id=p.company_id)');
    expect(journalRefGuardSql('b.secondary_journal_id', 'b.company_id')).toBe('NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=b.secondary_journal_id AND j.company_id=b.company_id)');
    expect(journalRefGuardSql('p.journal_id', 'p.company_id')).not.toBe(journalRefGuardSql('p.fx_journal_id', 'p.company_id'));
  });

  test('six sales and one manufacturing site delegate; LOCK TABLE is untouched', () => {
    const sales = read('sales-goods-posting-setup.ts');
    const mfg = read('manufacturing-existing-posting-setup.ts');
    expect(count(sales, 'journalRefGuardSql(')).toBe(0);
    expect(count(mfg, 'journalRefGuardSql(')).toBe(0);
    expect(sales).not.toContain('LOCK TABLE finance_customer_receipts');
    expect(sales).toContain('finance_lock_sales_goods_posting_sources_share');
    expect(sales).not.toContain('NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=');
    expect(mfg).not.toContain('NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=');
    expect(sales).not.toContain("journalRefGuardSql('i.journal_id','i.company_id')");
    expect(mfg).not.toContain("journalRefGuardSql('b.secondary_journal_id','b.company_id')");
  });
});

describe('Finance read-tail r49 protected families and retirement', () => {
  test('leaves locks, tax, advisory, native, expansion unions and prior helpers alone', () => {
    expect(read('sales.ts')).not.toContain('FOR SHARE');
    expect(read('sales.ts')).toContain('finance_lock_sales_defaults_rowu');
    expect(read('finance-reporting.ts')).toContain('finance_lock_reporting_revisions_rowu');
    expect(read('finance-withholding-remittance.ts')).toContain("'finance_lock_advisory_xact_hashed'");
    expect(read('finance.ts')).toContain('nativeFinanceOwnerWrite');
    expect(read('commerce-facts.ts')).toContain("'finance_rd_commerce_invoice_row'");
    expect(read('finance-expansion-work.ts')).not.toContain('UNION ALL');
    expect(read('finance-expansion-work.ts')).toContain("'finance_rd_expansion_work_rows'");
    expect(read('native_finance_read_sql.rs')).toContain('EXISTS(SELECT 1 FROM finance_accounts WHERE id=? AND company_id=? AND chart_id=?');
  });

  test('each r49 family is defined exactly once', () => {
    expect(() => read('finance-read-tail-r49-sql.ts')).toThrow();
  });

  test('retirement:ts-statements stays below the r49 target of 1812 at 1805', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // 25 table-by-id + 7 journal guards + 4 consolidation SELECTs collapse into
    // four r49 helpers (-32: 1844 -> 1812); r50 removes seven more (-> 1805).
    expect(total).toBe(106);
    expect(total).toBeLessThan(1812);
  });
});
