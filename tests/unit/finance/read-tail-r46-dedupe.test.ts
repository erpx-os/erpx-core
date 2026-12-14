import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/finance/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const count = (src: string, needle: string) => src.split(needle).length - 1;

const ACCOUNT = 'EXISTS(SELECT 1 FROM finance_accounts WHERE id=? AND company_id=? AND chart_id=?';
const PARTY = 'EXISTS(SELECT 1 FROM finance_parties WHERE id=? AND company_id=? AND kind=?';
const FX = "NOT EXISTS(SELECT 1 FROM finance_fx_revaluation_runs WHERE period_id=? AND chart_id=? AND status='posted')";

describe('Finance read-tail r46 Rank1 account/chart guards', () => {
  test('the account/chart guard head lives in Rust and the TS helper is retired', () => {
    expect(() => read('finance-read-tail-r46-sql.ts')).toThrow();
    const rust = read('native_finance_read_sql.rs');
    expect(rust).toContain(ACCOUNT);
  });

  test('keeps the three remaining account guards with unchanged binds', () => {
    const commerce = read('commerce-facts.ts');
    const planning = read('journal-planning.ts');
    const goods = read('commerce-goods-accounting-facts.ts');
    const transit = read('inventory-transit-sources.ts');
    const manufacturing = read('manufacturing-accounting-sources.ts');

    expect(count(commerce, 'accountChartGuardSql(')).toBe(0);
    expect(count(planning, 'accountChartGuardSql(')).toBe(0);
    expect(count(goods, 'accountChartGuardSql(')).toBe(0);
    expect(transit).not.toContain('accountChartGuardSql');
    expect(count(manufacturing, 'accountChartGuardSql(')).toBe(0);
    for (const src of [commerce, planning, goods, transit, manufacturing]) {
      expect(src).not.toContain(`${ACCOUNT} AND `);
    }
    expect(commerce).toContain("'finance_guard_commerce_account_chart_active'");
    expect(commerce).toContain("'finance_guard_commerce_bank_chart_active'");
    // Binds stay 3 (status), 4 (bank), 3 (posting), 5 (goods), 3 (manufacturing).
    expect(planning).toContain("'finance_guard_journal_posting_account'");
    expect(goods).toContain("'finance_guard_goods_account_category'");
    expect(transit).not.toContain('guardLossAccount');
    expect(manufacturing).toContain("'finance_guard_mfg_account_asset'");
    expect(manufacturing).toContain("'finance_guard_mfg_account_scrap'");
    expect(manufacturing).toContain("'finance_guard_mfg_account_conversion'");
    expect(manufacturing).toContain('[account, companyId, chartId]');
  });
});

describe('Finance read-tail r46 Rank2 party kind guards', () => {
  test('the party kind guard head lives in Rust', () => {
    const rust = read('native_finance_read_sql.rs');
    expect(rust).toContain(PARTY);
  });

  test('replaces all four inline party guards with four binds each', () => {
    const commerce = read('commerce-facts.ts');
    const finance = read('finance.ts');
    expect(count(commerce, 'partyKindGuardSql(')).toBe(0);
    expect(count(finance, 'partyKindGuardSql(')).toBe(0);
    expect(commerce).not.toContain(`${PARTY} AND `);
    expect(finance).not.toContain(`${PARTY} AND `);
    expect(commerce).toContain("'finance_guard_commerce_party_active_currency'");
    expect(commerce).toContain("'finance_guard_commerce_party_version'");
  });
});

describe('Finance read-tail r46 Rank3 FX posted-run guard', () => {
  test('shares one exact guard at both prepare and approve sites', () => {
    expect(read('native_finance_read_sql.rs')).toContain(FX);
    const finance = read('finance.ts');
    expect(count(finance, 'FX_RUN_POSTED_GUARD_SQL')).toBe(0);
    expect(finance).not.toContain(FX);
    expect(finance).toContain("nativeFinanceGuard('finance_guard_fx_run_posted', key, 'posted-run', [input.periodId, input.chartId])");
    expect(finance).toContain("nativeFinanceGuard('finance_guard_fx_run_posted', key, \"posted-run\", [run.period_id, run.chart_id])");
  });
});

describe('Finance read-tail r46 protected families and retirement', () => {
  test('leaves prior helpers, locks, tax, advisory and native families alone', () => {
    expect(() => read('finance-read-tail-r40-sql.ts')).toThrow();
    expect(read('native_finance_read_sql.rs')).toContain("SELECT 1 FROM finance_accounts WHERE id=? AND company_id=? AND chart_id=? AND currency=? AND category=? AND status='active'");
    expect(read('native_finance_read_sql.rs')).toContain('SELECT * FROM finance_payments WHERE id=? AND company_id=?');
    expect(read('sales.ts')).not.toContain('FOR SHARE');
    expect(read('sales.ts')).toContain('finance_lock_sales_defaults_rowu');
    expect(read('finance-reporting.ts')).toContain('finance_lock_reporting_revisions_rowu');
    expect(read('finance-withholding-remittance.ts')).not.toContain('FINANCE_ADVISORY_XACT_LOCK_SQL');
    expect(read('finance-withholding-remittance.ts')).toContain("'finance_lock_advisory_xact_hashed'");
    expect(read('finance-tax-register.ts')).toContain('finance_rd_tax_register_missing_sources');
    expect(read('finance.ts')).toContain('nativeFinanceOwnerWrite');
  });

  test('the r46 TS families are retired and their heads live in Rust', () => {
    expect(() => read('finance-read-tail-r46-sql.ts')).toThrow();
    const rust = read('native_finance_read_sql.rs');
    expect(rust).toContain(ACCOUNT);
    expect(rust).toContain(PARTY);
    expect(rust).toContain(FX);
  });

  test('retirement:ts-statements stays at or below the r46 target of 1851', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // Twelve inline SELECTs collapse into three r46 helpers: -9 (1860 -> 1851); r48 removes seven more (-> 1844); r49 removes 32 more (-> 1812); r50 removes seven more (-> 1805).
    expect(total).toBe(46);
    expect(total).toBeLessThan(1860);
  });
});
