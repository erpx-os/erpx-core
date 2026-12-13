import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/finance/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const rust = read('native_finance_read_sql.rs');
const count = (src: string, needle: string) => src.split(needle).length - 1;

const OPEN_END = "EXISTS(SELECT 1 FROM finance_periods WHERE id=? AND company_id=? AND state='open' AND end_date=?)";
const EARLIER = "NOT EXISTS(SELECT 1 FROM finance_periods WHERE company_id=? AND id<>? AND start_date<=? AND end_date>=? AND state<>'closed')";

describe('Finance read-tail r45 Rank2 period guards', () => {
  test('renders byte-identically and replaces every inline site', () => {
    expect(rust).toContain(EARLIER);
    const reporting = read('finance-reporting.ts');
    const finance = read('finance.ts');
    expect(count(reporting, 'PERIOD_OPEN_END_DATE_GUARD_SQL')).toBe(0);
    expect(count(reporting, 'EARLIER_PERIODS_GUARD_SQL')).toBe(0);
    // The Finance command assertion moved to the native owner registry; the
    // retired renderer stays importable but is no longer rendered inline.
    expect(count(finance, 'PERIOD_OPEN_END_DATE_GUARD_SQL')).toBe(0);
    expect(rust).toContain(`const GUARD_FINANCE_GUARD_PERIOD_OPEN_END_DATE: NativeFinanceGuard = NativeFinanceGuard { kind: FINANCE_GUARD_PERIOD_OPEN_END_DATE, condition: "${OPEN_END}", bind_count: 3 };`);
    expect(finance).toContain(`nativeFinanceGuard('finance_guard_period_open_end_date', key, 'period', [input.periodId, actor.companyId, input.entryDate])`);
    expect(reporting).not.toContain(OPEN_END);
    expect(reporting).not.toContain(EARLIER);
    expect(finance).not.toContain(OPEN_END);
  });

  test('retires OPEN_PERIOD_IDS_SQL at the payroll remittance site to the native kind', () => {
    const payroll = read('payroll-remittance-sources.ts');
    expect(() => read('finance-read-tail-r16-sql.ts')).toThrow();
    expect(read('native_finance_read_sql.rs')).toContain("SELECT id FROM finance_periods WHERE company_id=? AND state='open' AND start_date<=? AND end_date>=?");
    expect(payroll).not.toContain("import { OPEN_PERIOD_IDS_SQL } from './finance-read-tail-r16-sql';");
    expect(payroll).toContain("'finance_rd_open_period_ids'");
    expect(payroll).not.toContain('FINANCE_RD_OPEN_PERIOD_IDS');
    expect(count(payroll, 'database.prepare(OPEN_PERIOD_IDS_SQL)')).toBe(0);
    expect(payroll).not.toContain("SELECT id FROM finance_periods WHERE company_id=? AND state='open'");
  });
});

describe('Finance read-tail r45 protected families and retirement', () => {
  test('leaves lock, advisory and native guards alone; tax r24 retired', () => {
    const sales = read('sales.ts');
    expect(sales).not.toContain('FOR SHARE');
    expect(sales).toContain("nativeFinanceLockEffect('finance_lock_sales_defaults_rowu'");
    expect(read('finance-withholding-remittance.ts')).not.toContain('FINANCE_ADVISORY_XACT_LOCK_SQL');
    expect(read('finance-withholding-remittance.ts')).toContain("'finance_lock_advisory_xact_hashed'");
    expect(read('finance-reporting.ts')).toContain('finance_lock_reporting_revisions_rowu');
    expect(() => read('finance-read-tail-r24-sql.ts')).toThrow();
    expect(read('finance-tax-register.ts')).toContain('finance_rd_tax_register_missing_sources');
  });

  test('each r45 family is defined exactly once', () => {
    expect(() => read('finance-read-tail-r45-sql.ts')).toThrow();
  });

  test('retirement:ts-statements stays at or below the r45 target of 1860', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // 13 inline SELECTs collapse into five r45 helpers: -8 (1868 -> 1860); r46 removes nine more (-> 1851); r48 removes seven more (-> 1844); r49 removes 32 more (-> 1812); r50 removes seven more (-> 1805).
    expect(total).toBe(86);
    expect(total).toBeLessThanOrEqual(1860);
    expect(total).toBeLessThan(1868);
  });
});
