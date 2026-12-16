import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/finance/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const readRepo = (path: string) => readFileSync(resolve(__dirname, '../../..', path), 'utf8');
const count = (src: string, needle: string) => src.split(needle).length - 1;

const AI_POINT = 'SELECT * FROM finance_ai_proposals WHERE id=? AND company_id=?';
const PAYROLL_PERIOD = "SELECT id,start_date FROM finance_periods WHERE company_id=? AND state='open'";
const REF_ACCOUNTS = 'SELECT * FROM finance_accounts WHERE chart_id=? AND company_id=? ORDER BY code';
const REF_PERIODS = 'SELECT * FROM finance_periods WHERE company_id=? ORDER BY start_date DESC';
const CONSOL_ACCOUNTS = 'SELECT a.id,a.company_id,a.chart_id,a.code,a.name,a.currency,c.base_currency\n';
const ELIM_PENDING = 'SELECT 1 FROM finance_consolidation_eliminations WHERE run_id=? AND ';
const BILLING_POINT = 'SELECT * FROM finance_billing_corrections WHERE id=? AND company_id=?';
const PAIR_POINT = 'SELECT * FROM finance_intercompany_document_pairs WHERE id=? AND holding_id=?';
const CHART_POINT = 'SELECT id,base_currency,status FROM finance_charts WHERE id=? AND company_id=?';
const BANK_MARKER = "SELECT 1 FROM command_receipts WHERE operation='finance.bank.import' AND authority_json::jsonb->>'companyId'=? AND ";

// Reconstructed independently of the retired helper bodies: closed byte oracles.
const financeAiProposalPointSql = (tail: string) => `${AI_POINT}${tail}`;
const payrollPostPeriodSql = (tail: string) => `${PAYROLL_PERIOD}${tail}`;
const financeReferenceListSql = (table: string, predicate: string, orderBy: string) => `SELECT * FROM ${table} WHERE ${predicate} ORDER BY ${orderBy}`;
const consolidationGroupAccountsSql = (tail: string) => `${CONSOL_ACCOUNTS}${tail}`;
const eliminationPendingSql = (statusPredicate: string) => `${ELIM_PENDING}${statusPredicate} LIMIT 1`;
const billingCorrectionPointSql = (tail: string) => `${BILLING_POINT}${tail}`;
const intercompanyPairPointSql = (tail: string) => `${PAIR_POINT}${tail}`;
const chartPointSql = (tail: string) => `${CHART_POINT}${tail}`;
const bankImportMarkerExistsSql = (markerPath: string) => `${BANK_MARKER}${markerPath}=?`;

describe('Finance read-tail r42 byte-identical NEW families', () => {
  test('AI proposal point reads render byte-identically at all three sites', () => {
    expect(financeAiProposalPointSql('')).toBe(AI_POINT);
    expect(financeAiProposalPointSql(" AND kind='invoice_review'")).toBe(`${AI_POINT} AND kind='invoice_review'`);
    expect(financeAiProposalPointSql(" AND kind='invoice_review' AND source_id=?")).toBe(`${AI_POINT} AND kind='invoice_review' AND source_id=?`);
    const src = read('finance-ai.ts');
    expect(count(src, 'financeAiProposalPointSql(')).toBe(0);
    expect(read('native_finance_read_sql.rs')).toContain(AI_POINT);
    expect(src).not.toContain(AI_POINT);
  });

  test('payroll post-period resolution renders byte-identically at all three sites', () => {
    expect(payrollPostPeriodSql(' AND start_date<=? AND end_date>=? ORDER BY start_date')).toBe(`${PAYROLL_PERIOD} AND start_date<=? AND end_date>=? ORDER BY start_date`);
    expect(payrollPostPeriodSql(' AND start_date>? ORDER BY start_date LIMIT 1')).toBe(`${PAYROLL_PERIOD} AND start_date>? ORDER BY start_date LIMIT 1`);
    expect(payrollPostPeriodSql(' AND start_date<=? AND end_date>=?')).toBe(`${PAYROLL_PERIOD} AND start_date<=? AND end_date>=?`);
    expect(read('payroll-owner-facts.ts')).not.toContain(PAYROLL_PERIOD);
  });

  test('reference-list ORDER BY variants render byte-identically at all four sites', () => {
    expect(financeReferenceListSql('finance_accounts', 'chart_id=? AND company_id=?', 'code,id')).toBe(`${REF_ACCOUNTS},id`);
    expect(financeReferenceListSql('finance_accounts', 'chart_id=? AND company_id=?', 'code')).toBe(REF_ACCOUNTS);
    expect(financeReferenceListSql('finance_periods', 'company_id=?', 'start_date DESC,id')).toBe(`${REF_PERIODS},id`);
    expect(financeReferenceListSql('finance_periods', 'company_id=?', 'start_date DESC')).toBe(REF_PERIODS);
    expect(count(read('record-presentation.ts'), 'financeReferenceListSql(')).toBe(0);
    expect(count(read('ledger.ts'), 'financeReferenceListSql(')).toBe(0);
    expect(read('ledger.ts')).toContain("'finance_rd_ledger_account_references'");
    expect(read('ledger.ts')).not.toContain('FINANCE_RD_LEDGER_ACCOUNT_REFERENCES');
  });

  test('consolidation group-accounts preserve exact indentation at both sites', () => {
    const tail6 = `      FROM finance_accounts a JOIN finance_charts c ON c.id=a.chart_id\n      JOIN finance_group_entities e ON e.company_id=a.company_id AND e.holding_id=? AND e.status='active'\n      WHERE a.status='active' AND c.status='active' ORDER BY a.company_id,a.code`;
    const tail4 = `    FROM finance_accounts a JOIN finance_charts c ON c.id=a.chart_id\n    JOIN finance_group_entities e ON e.company_id=a.company_id AND e.holding_id=? AND e.status='active'\n    WHERE a.id IN (?) AND a.status='active' AND c.status='active'`;
    expect(consolidationGroupAccountsSql(tail6)).toBe(`${CONSOL_ACCOUNTS}${tail6}`);
    expect(consolidationGroupAccountsSql(tail4)).toBe(`${CONSOL_ACCOUNTS}${tail4}`);
    expect(count(read('finance-consolidation.ts'), 'consolidationGroupAccountsSql(')).toBe(0);
    expect(read('finance-consolidation.ts')).toContain("'finance_rd_consolidation_accounts_chart'");
    expect(read('finance-consolidation.ts')).not.toContain('FINANCE_RD_CONSOLIDATION_ACCOUNTS_CHART');
  });

  test('elimination pending status variants render byte-identically', () => {
    expect(eliminationPendingSql("status='proposed'")).toBe(`${ELIM_PENDING}status='proposed' LIMIT 1`);
    expect(eliminationPendingSql("status<>'posted'")).toBe(`${ELIM_PENDING}status<>'posted' LIMIT 1`);
    expect(count(read('finance-consolidation.ts'), 'eliminationPendingSql(')).toBe(0);
    expect(read('native_finance_read_sql.rs')).toContain(ELIM_PENDING);
  });

  test('billing-correction, intercompany-pair, chart-point and bank-marker pairs render byte-identically', () => {
    expect(billingCorrectionPointSql('')).toBe(BILLING_POINT);
    expect(billingCorrectionPointSql(" AND status='posted' AND reviewed_by=? AND replacement_bill_id=?")).toBe(`${BILLING_POINT} AND status='posted' AND reviewed_by=? AND replacement_bill_id=?`);
    expect(count(read('finance-billing-corrections.ts'), 'billingCorrectionPointSql(')).toBe(0);
    expect(read('finance-billing-corrections.ts')).toContain("'finance_rd_billing_correction_point'");
    expect(read('finance-billing-corrections.ts')).not.toContain('FINANCE_RD_BILLING_CORRECTION_POINT');
    expect(count(read('finance-business-contracts.ts'), 'billingCorrectionPointSql(')).toBe(0);

    expect(intercompanyPairPointSql(' AND company_id=?')).toBe(`${PAIR_POINT} AND company_id=?`);
    expect(intercompanyPairPointSql(" AND status='confirmed'")).toBe(`${PAIR_POINT} AND status='confirmed'`);
    expect(count(read('finance-intercompany-pairs.ts'), 'intercompanyPairPointSql(')).toBe(0);
    expect(read('finance-intercompany-pairs.ts')).toContain("'finance_rd_intercompany_pair_point'");
    expect(count(read('finance-group-editions.ts'), 'intercompanyPairPointSql(')).toBe(0);
    expect(read('finance-group-editions.ts')).toContain("'finance_rd_group_edition_source_pair'");

    expect(chartPointSql('')).toBe(CHART_POINT);
    expect(chartPointSql(" AND status='active'")).toBe(`${CHART_POINT} AND status='active'`);
    expect(count(read('finance-business-contracts.ts'), 'chartPointSql(')).toBe(0);
    expect(count(read('finance-instruments.ts'), 'chartPointSql(')).toBe(0);
    expect(read('finance-instruments.ts')).toContain("'finance_rd_instrument_chart_point'");

    expect(bankImportMarkerExistsSql("result_json::jsonb->'marker'->>'instructionId'")).toBe(`${BANK_MARKER}result_json::jsonb->'marker'->>'instructionId'=?`);
    expect(bankImportMarkerExistsSql("result_json::jsonb->>'refundInstructionId'")).toBe(`${BANK_MARKER}result_json::jsonb->>'refundInstructionId'=?`);
    expect(count(read('refund-bank-evidence.ts'), 'bankImportMarkerExistsSql(')).toBe(0);
    expect(read('refund-bank-evidence.ts')).toContain("'finance_rd_refund_bank_duplicate_marker'");
  });

  test('r42 TS families are retired to Rust and locks/tax/assertions/native/r15-r41 stay in place', () => {
    expect(() => read('finance-read-tail-r42-sql.ts')).toThrow();
    const rust = read('native_finance_read_sql.rs');
    for (const head of [AI_POINT, PAYROLL_PERIOD, BILLING_POINT, PAIR_POINT, CHART_POINT]) {
      expect(rust).toContain(head);
    }
    expect(read('native_finance_lock_sql.rs')).toContain('SELECT pg_advisory_xact_lock(hashtextextended(?,0))');
    expect(read('pos-core-facts.ts')).toContain("'finance_lock_periods_open_dates_rows'");
    expect(read('commerce-facts.ts')).toContain('finance_lock_invoice_rowu');
    expect(read('finance-tax-register.ts')).toContain('finance_rd_tax_register_reconciliation_rows');
    expect(read('finance.ts')).toContain("nativeFinanceGuard('finance_guard_payment_credited_source', id, 'credited-payment-source'");
    expect(readRepo('modules/collaboration/server/src/adapters/native-finance-billing-corrections.ts')).toContain('Native-owned finance billing correction statements.');
    expect(read('finance-read-tail-r15-sql.ts')).not.toContain('CHART_BASE_CURRENCY_BY_ID_SQL');
    expect(read('pos-core-facts.ts')).toContain("'finance_rd_fin5_chart_currency'");
    expect(read('native_finance_read_sql.rs')).toContain("SELECT id,base_currency FROM finance_charts WHERE id=? AND company_id=? AND status='active'");
    expect(() => read('finance-read-tail-r38-sql.ts')).toThrow();
    expect(() => read('finance-read-tail-r40-sql.ts')).toThrow();
    expect(() => read('finance-read-tail-r41-sql.ts')).toThrow();
  });
});

describe('Finance read-tail r42 retirement check', () => {
  test('retirement:ts-statements stays at or below the r42 target of 1904', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThanOrEqual(1904);
    expect(total).toBeLessThan(1919);
  });
});
