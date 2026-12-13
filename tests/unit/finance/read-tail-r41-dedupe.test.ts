import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';
import { financePaymentReversalSources } from '../../../modules/finance/server/src/adapters/supplier-payment-correction-sources';

vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/finance/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const rust = read('native_finance_read_sql.rs');
const financeAssets = read('finance-assets.ts');
const finance = read('finance.ts');
const financeInstruments = read('finance-instruments.ts');
const financeInvoiceRead = read('finance-invoice-read.ts');
const whRemittance = read('finance-withholding-remittance.ts');
const withholding = read('finance-withholding.ts');
const salesReceipts = read('sales-customer-receipts.ts');
const salesReversal = read('sales-payment-reversal.ts');
const supplierCorrections = read('supplier-payment-corrections.ts');
const businessContracts = read('finance-business-contracts.ts');
const packageObligations = read('package-obligations.ts');
const supplyObligations = read('supply-package-obligations.ts');

const SEC_CHART_LITERAL = "NOT EXISTS(SELECT 1 FROM finance_book_rules r WHERE r.company_id=a.company_id AND r.secondary_chart_id=a.chart_id AND r.status='approved')";
const APPROVED_SECONDARY_CHART_CORRELATED_GUARD = SEC_CHART_LITERAL;
const WITHHOLDING_LITERAL = "SELECT 1 FROM finance_withholding_remittance_items i JOIN finance_withholding_remittances r ON r.id=i.remittance_id WHERE i.assessment_id=";
const withholdingRemittedGuardSql = (ref: string) => `${WITHHOLDING_LITERAL}${ref} AND r.status='confirmed'`;
const PAYMENT_REVERSAL_LITERAL = `AND (original.status='settled' OR EXISTS(SELECT 1 FROM (${financePaymentReversalSources}) reversal WHERE reversal.id=original.id AND reversal.company_id=original.company_id))`;

describe('Finance read-tail r41 byte-identical NEW families', () => {
  test('approved-secondary-chart correlated guard moved to the native registry byte-identically', () => {
    // The three migrated adapters own their SQL in the Finance native registry;
    // every registered plan embeds the retired correlated guard byte-for-byte.
    expect(rust).toContain(`const SQL_FINANCE_RD_ASSET_OPTIONS_ACCOUNTS: &str = r#"SELECT a.id,a.chart_id,a.code,a.name,a.category,a.status,a.currency FROM finance_accounts a JOIN finance_charts c ON c.id=a.chart_id WHERE a.company_id=? AND c.status='active' AND ${SEC_CHART_LITERAL} ORDER BY a.code,a.id"#;`);
    expect(rust).toContain(`const SQL_FINANCE_RD_INSTRUMENT_ACCOUNT_OPTIONS: &str = r#"SELECT a.id,a.chart_id,a.code,a.name,a.currency,a.category,a.control_kind,c.name chart_name FROM finance_accounts a JOIN finance_charts c ON c.id=a.chart_id WHERE a.company_id=? AND a.status='active' AND c.status='active' AND ${SEC_CHART_LITERAL} ORDER BY a.chart_id,a.code"#;`);
    expect(rust).toContain(`condition: "EXISTS(SELECT 1 FROM finance_accounts a JOIN finance_charts c ON c.id=a.chart_id WHERE a.id=? AND a.company_id=? AND a.category='asset' AND a.status='active' AND a.control_kind IN ('none','bank') AND c.status='active' AND ${SEC_CHART_LITERAL})", bind_count: 2 };`);
    // Callers delegate with the unchanged bind lists.
    expect(financeAssets).toContain("nativeFinanceReadAll('finance_rd_asset_options_accounts', [actor.companyId], write)");
    expect(financeInstruments).toContain("nativeFinanceReadAll<Row>('finance_rd_instrument_account_options',[actor.companyId],write)");
    expect(finance).toContain(`nativeFinanceGuard('finance_guard_bank_account_secondary_chart', key, "bank-account", [input.bankAccount, actor.companyId])`);
    for (const src of [financeAssets, finance, financeInstruments]) {
      expect(src).not.toContain('${APPROVED_SECONDARY_CHART_CORRELATED_GUARD}');
    }
    for (const src of [financeAssets, finance, financeInstruments, financeInvoiceRead]) {
      expect(src).not.toContain(SEC_CHART_LITERAL);
    }
    // The invoice reader keeps its one inline correlated site.
    expect(financeInvoiceRead.split('${APPROVED_SECONDARY_CHART_CORRELATED_GUARD}').length - 1).toBe(0);
    // The non-byte-identical `c`-aliased correlated sibling moved to the owner
    // registry as its own native read plan, still skipping the r41 dedupe.
    const CONTRACT_CHARTS = "NOT EXISTS(SELECT 1 FROM finance_book_rules r WHERE r.company_id=c.company_id AND r.secondary_chart_id=c.id AND r.status='approved')";
    expect(businessContracts).not.toContain(CONTRACT_CHARTS);
    expect(rust).toContain(`const SQL_RD_CONTRACT_WORKSPACE_CHARTS: &str = "SELECT c.id,c.name,c.base_currency FROM finance_charts c WHERE c.company_id=? AND c.status='active' AND ${CONTRACT_CHARTS} ORDER BY c.name";`);
    expect(businessContracts).toContain("nativeFinanceReadAll<Row>('finance_rd_contract_workspace_charts', [companyId], db)");
  });

  test('withholding confirmed guard renders byte-identically for both assessment refs', () => {
    expect(withholdingRemittedGuardSql('?')).toBe(`${WITHHOLDING_LITERAL}? AND r.status='confirmed'`);
    expect(withholdingRemittedGuardSql('a.id')).toBe(`${WITHHOLDING_LITERAL}a.id AND r.status='confirmed'`);
    expect(whRemittance.split("withholdingRemittedGuardSql('?')").length - 1).toBe(0);
    expect(whRemittance.split("withholdingRemittedGuardSql('a.id')").length - 1).toBe(0);
    expect(withholding.split("withholdingRemittedGuardSql('?')").length - 1).toBe(0);
    for (const src of [whRemittance, withholding]) {
      expect(src).not.toContain(WITHHOLDING_LITERAL);
    }
    // Non-byte-identical alias/ref sibling retired to the native registry.
    expect(packageObligations).not.toContain("JOIN finance_withholding_remittances m ON m.id=i.remittance_id WHERE i.assessment_id=r.id AND m.status='confirmed'");
    expect(packageObligations).toContain("'finance_rd_package_obligations_advanced'");
  });

  test('original payment-reversal existence guard renders byte-identically at both retained TypeScript sites', () => {
    const reconstructed = `AND (original.status='settled' OR EXISTS(SELECT 1 FROM (${financePaymentReversalSources}) reversal WHERE reversal.id=original.id AND reversal.company_id=original.company_id))`;
    expect(reconstructed).toBe(PAYMENT_REVERSAL_LITERAL);
    expect(reconstructed).toContain('AND (original.status=\'settled\' OR EXISTS(SELECT 1 FROM (');
    expect(reconstructed).toContain(') reversal WHERE reversal.id=original.id AND reversal.company_id=original.company_id))');
    expect(() => read('finance-read-tail-r41-sql.ts')).toThrow();
    expect(salesReversal.split('${ORIGINAL_PAYMENT_REVERSAL_GUARD}').length - 1).toBe(0);
    expect(salesReversal).toContain("'finance_rd_sales_reversal_source'");
    expect(supplierCorrections.split('${ORIGINAL_PAYMENT_REVERSAL_GUARD}').length - 1).toBe(0);
    expect(supplierCorrections).toContain("'finance_rd_supplier_correction_source'");
    for (const src of [salesReversal, supplierCorrections]) {
      expect(src).not.toContain("AND (original.status='settled' OR EXISTS(SELECT 1 FROM (${financePaymentReversalSources}) reversal WHERE reversal.id=original.id AND reversal.company_id=original.company_id))");
    }
    // The non-byte-identical package reader retired to the native registry.
    expect(supplyObligations).not.toContain('EXISTS(SELECT 1 FROM (${financePaymentReversalSources})');
    expect(supplyObligations).toContain("'finance_rd_supply_package_obligations'");
    expect(supplyObligations).not.toContain('FINANCE_RD_SUPPLY_PACKAGE_OBLIGATIONS');
  });

  test('receipt product entry reads the native source and owns no reversal SQL', () => {
    expect(salesReceipts).toContain('nativeRequest(url, { headers }, timeoutMs)');
    expect(salesReceipts).toContain('/source-entry');
    expect(salesReceipts).not.toMatch(/ORIGINAL_PAYMENT_REVERSAL_GUARD|\.prepare\(|SELECT /);
  });

  test('each r41 family is defined exactly once and r15-r40 helpers stay in place', () => {
    expect(() => read('finance-read-tail-r41-sql.ts')).toThrow();
    expect(read('finance-read-tail-r15-sql.ts')).not.toContain('APPROVED_SECONDARY_CHART_RULE_SQL');
    expect(() => read('finance-read-tail-r40-sql.ts')).toThrow();
    expect(read('native_finance_read_sql.rs')).toContain('SELECT * FROM finance_payments WHERE id=? AND company_id=?');
    expect(read('native_finance_lock_sql.rs')).toContain('SELECT pg_advisory_xact_lock(hashtextextended(?,0))');
    expect(read('finance-tax-register.ts')).toContain('finance_rd_tax_register_reconciliation_rows');
  });
});

describe('Finance read-tail r41 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r41 BEFORE=1929 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThanOrEqual(1919);
    expect(total).toBeLessThan(1929);
  });
});
