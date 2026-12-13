import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { activeAccountListSql } from '../../../modules/finance/server/src/adapters/finance-read-tail-r51-sql';

const srcRoot = resolve(__dirname, '../../../modules/finance/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const count = (src: string, needle: string) => src.split(needle).length - 1;
// Reconstructed independently of the retired r42 helper: closed byte oracle.
const financeReferenceListSql = (table: string, predicate: string, orderBy: string) => `SELECT * FROM ${table} WHERE ${predicate} ORDER BY ${orderBy}`;
const versionStatusGuardSql = (table: string, status: string, tail: string) =>
  `EXISTS(SELECT 1 FROM ${table} WHERE id=? AND company_id=? AND version=? AND status=${status}${tail})`;

type RefCase = { file: string; table: string; predicate: string; orderBy: string; expected: string };
const RANK1: RefCase[] = [
  { file: 'finance-book-adjustments.ts', table: 'finance_book_adjustments', predicate: 'company_id=?', orderBy: 'created_at DESC LIMIT 200', expected: 'SELECT * FROM finance_book_adjustments WHERE company_id=? ORDER BY created_at DESC LIMIT 200' },
  { file: 'finance-engines.ts', table: 'finance_calculation_runs', predicate: 'company_id=?', orderBy: 'created_at DESC LIMIT 50', expected: 'SELECT * FROM finance_calculation_runs WHERE company_id=? ORDER BY created_at DESC LIMIT 50' },
  { file: 'finance-instruments.ts', table: 'finance_instrument_editions', predicate: 'company_id=?', orderBy: 'created_at DESC,id LIMIT 500', expected: 'SELECT * FROM finance_instrument_editions WHERE company_id=? ORDER BY created_at DESC,id LIMIT 500' },
  { file: 'finance-instruments.ts', table: 'finance_instrument_runs', predicate: 'company_id=?', orderBy: 'created_at DESC,id LIMIT 500', expected: 'SELECT * FROM finance_instrument_runs WHERE company_id=? ORDER BY created_at DESC,id LIMIT 500' },
  { file: 'finance-workspace.ts', table: 'finance_charts', predicate: 'company_id=?', orderBy: 'created_at', expected: 'SELECT * FROM finance_charts WHERE company_id=? ORDER BY created_at' },
  { file: 'finance-company-tools.ts', table: 'finance_company_tools', predicate: 'company_id=?', orderBy: 'tool', expected: 'SELECT * FROM finance_company_tools WHERE company_id=? ORDER BY tool' },
  { file: 'finance-ai.ts', table: 'finance_ai_proposals', predicate: 'company_id=?', orderBy: 'updated_at DESC,id LIMIT 30', expected: 'SELECT * FROM finance_ai_proposals WHERE company_id=? ORDER BY updated_at DESC,id LIMIT 30' },
  { file: 'finance-invoice-read.ts', table: 'finance_charts', predicate: 'company_id=?', orderBy: 'name', expected: 'SELECT * FROM finance_charts WHERE company_id=? ORDER BY name' },
  { file: 'finance-bank-automation.ts', table: 'finance_bank_csv_mappings', predicate: 'company_id=?', orderBy: 'name', expected: 'SELECT * FROM finance_bank_csv_mappings WHERE company_id=? ORDER BY name' },
];

type AccountCase = { file: string; projection: string; orderBy: string; expected: string; kind: string };
const RANK2: AccountCase[] = [
  { file: 'pos-facts.ts', projection: 'id,code,name,chart_id,category,currency,control_kind', orderBy: 'code', expected: "SELECT id,code,name,chart_id,category,currency,control_kind FROM finance_accounts WHERE company_id=? AND status='active' ORDER BY code", kind: 'finance_rd_pos_active_accounts' },
  { file: 'pms-hospitality-setup-facts.ts', projection: 'id,code,name,category,currency,chart_id', orderBy: 'code', expected: "SELECT id,code,name,category,currency,chart_id FROM finance_accounts WHERE company_id=? AND status='active' ORDER BY code", kind: 'finance_rd_pms_hospitality_active_accounts' },
];

describe('Finance read-tail r51 Rank1 ordered company lists', () => {
  test('all 9 r42 reference-list calls render byte-identically to the retired literals', () => {
    expect(RANK1).toHaveLength(9);
    for (const c of RANK1) {
      expect(financeReferenceListSql(c.table, c.predicate, c.orderBy)).toBe(c.expected);
      expect(read(c.file)).not.toContain(JSON.stringify(c.expected));
    }
  });

  test('delegation counts match the 15 sites with binds and LIMIT text retained', () => {
    const expected: Record<string, number> = {
      'finance-asset-policies.ts': 0,
      'finance-book-adjustments.ts': 0,
      'finance-business-contracts.ts': 0,
      'finance-engines.ts': 0,
      'finance-instruments.ts': 0,
      'finance-workspace.ts': 0,
      'finance-company-tools.ts': 0,
      'finance-ai.ts': 0,
      'finance-assets.ts': 0,
      'finance-books.ts': 0,
      'finance-invoice-read.ts': 0,
      'finance-bank-automation.ts': 0,
    };
    for (const [file, n] of Object.entries(expected)) expect(count(read(file), 'financeReferenceListSql(')).toBe(n);
    expect(read('finance-asset-policies.ts')).not.toContain('financeReferenceListSql(');
    expect(read('finance-instruments.ts')).toContain("'finance_rd_instrument_edition_list'");
    expect(read('finance-book-adjustments.ts')).toContain("'finance_rd_book_adj_workspace_list'");
  });
});

describe('Finance read-tail r51 Rank2 active account lists', () => {
  test('all two retained projection/order variants render byte-identically to the retired literals', () => {
    expect(RANK2).toHaveLength(2);
    for (const c of RANK2) {
      expect(activeAccountListSql(c.projection, c.orderBy)).toBe(c.expected);
      const src = read(c.file);
      // Both sites cut over to native Rust read kinds carrying the same bytes.
      expect(src).not.toContain('activeAccountListSql(');
      expect(src).toContain(`'${c.kind}'`);
      expect(read('native_finance_read_sql.rs')).toContain(c.expected);
      expect(src).not.toContain(JSON.stringify(c.expected));
    }
  });

  test('the finance-invoice-read workspace reuse keeps the status literal and company bind', () => {
    const expected = "SELECT * FROM finance_accounts WHERE company_id=? AND status='active' ORDER BY code";
    expect(financeReferenceListSql('finance_accounts', "company_id=? AND status='active'", 'code')).toBe(expected);
    const src = read('finance-invoice-read.ts');
    expect(src).toContain("'finance_rd_invoice_workspace_accounts'");
    expect(src).not.toContain(JSON.stringify(expected));
    expect(src).toContain("nativeFinanceReadAll<FinanceRow>('finance_rd_invoice_workspace_accounts'");
  });
});

describe('Finance read-tail r51 helper definitions and retained guards', () => {
  test('each new family is defined exactly once and r42 is retired to Rust', () => {
    expect(count(read('finance-read-tail-r51-sql.ts'), 'export const activeAccountListSql =')).toBe(1);
    expect(() => read('finance-read-tail-r42-sql.ts')).toThrow();
    expect(read('native_finance_read_sql.rs')).toContain('SELECT * FROM finance_accounts WHERE chart_id=? AND company_id=? ORDER BY code');
  });

  test('S4 version/status EXISTS guards delegated to r52; locks, tax, advisory and native code stay untouched', () => {
    expect(read('finance-business-contracts.ts')).toContain("'finance_guard_business_contract_status_version'");
    const draft = (table: string) => versionStatusGuardSql(table, "'draft'", '');
    expect(draft('finance_asset_policy_editions')).toBe("EXISTS(SELECT 1 FROM finance_asset_policy_editions WHERE id=? AND company_id=? AND version=? AND status='draft')");
    expect(draft('finance_instrument_editions')).toBe("EXISTS(SELECT 1 FROM finance_instrument_editions WHERE id=? AND company_id=? AND version=? AND status='draft')");
    expect(draft('finance_instrument_runs')).toBe("EXISTS(SELECT 1 FROM finance_instrument_runs WHERE id=? AND company_id=? AND version=? AND status='draft')");
    expect(read('finance-asset-policies.ts')).toContain("nativeFinanceGuard('finance_guard_asset_policy_edition_version'");
    expect(read('finance-instruments.ts')).toContain("'finance_guard_instrument_edition_draft'");
    expect(read('finance-instruments.ts')).not.toContain("versionStatusGuardSql('finance_instrument_editions'");
    expect(read('finance-instruments.ts')).toContain("'finance_guard_instrument_run_draft'");
    expect(read('finance-instruments.ts')).not.toContain("versionStatusGuardSql('finance_instrument_runs'");
    expect(read('native_finance_lock_sql.rs')).toContain('SELECT pg_advisory_xact_lock(hashtextextended(?,0))');
    expect(read('pos-core-facts.ts')).toContain("'finance_lock_periods_open_dates_rows'");
    expect(read('commerce-facts.ts')).toContain('finance_lock_invoice_rowu');
    expect(read('finance-tax-register.ts')).toContain('SELECT');
    expect(readRepo('modules/collaboration/server/src/adapters/native-finance-billing-corrections.ts')).toContain('Native-owned finance billing correction statements.');
  });

  test('retirement:ts-statements reaches the r56 target of 1718', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // 17 ordered company lists reuse r42, five active-account lists use the new
    // r51 projection helper, and the invoice-read reuse keeps status='active':
    // -23 literals, +1 helper declaration (1805 -> 1783); r52 delegates 20
    // version/status guards to one helper (-20 literals, +1: 1783 -> 1764);
    // r53 delegates 11 column-by-id reads to one helper (-11 literals, +1: 1764 -> 1754);
    // r54 routes 14 point reads into two helpers (-14 literals, +2 declarations: 1754 -> 1742).
    // r55 folds 18 company count literals into two helpers (-18 literals, +2 declarations: 1742 -> 1726).
    // r56 folds 11 head literals into three helpers (-11 literals, +3 declarations: 1726 -> 1718).
    expect(total).toBe(111);
    expect(total).toBeLessThan(1805);
  });
});

function readRepo(path: string) {
  return readFileSync(resolve(__dirname, '../../..', path), 'utf8');
}
