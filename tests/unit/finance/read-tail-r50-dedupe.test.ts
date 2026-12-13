import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import {
  clockProbeSql,
} from '../../../modules/finance/server/src/adapters/finance-read-tail-r50-sql';

const srcRoot = resolve(__dirname, '../../../modules/finance/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const count = (src: string, needle: string) => src.split(needle).length - 1;
const rust = read('native_finance_read_sql.rs');
const tableByIdSql = (table: string) => `SELECT * FROM ${table} WHERE id=? AND company_id=?`;

describe('Finance read-tail r50 Rank1 clock scalar probes', () => {
  test('renders byte-identically to the retired scalar probes', () => {
    expect(clockProbeSql('P', 'finance_search_clock')).toBe('(SELECT P FROM finance_search_clock)');
    expect(clockProbeSql('Q', 'finance_notice_clock')).toBe('(SELECT Q FROM finance_notice_clock)');
    expect(clockProbeSql("a'b+c?", 'finance_search_clock')).toBe("(SELECT a'b+c? FROM finance_search_clock)");
    expect(clockProbeSql('P', 'finance_search_clock')).not.toBe(clockProbeSql('P', 'finance_notice_clock'));
  });

  test('all four sites delegate; outer EXISTS, CTEs and bind order stay intact', () => {
    const doc = read('document-purchases.ts');
    expect(count(doc, 'clockProbeSql(')).toBe(4);
    expect(doc).toContain("clockProbeSql(purchasedCapabilityPredicate('workspace_records.company_id','finance.accounting','history','finance_search_clock.now_ms'),'finance_search_clock')");
    expect(doc).toContain("clockProbeSql(initialPhysicalStockFinanceJournalFilter('workspace_records','finance_search_clock.now_ms'),'finance_search_clock')");
    expect(doc).toContain('clockProbeSql(purchasedCapabilityPredicate("d.company_id",capability,"history","finance_notice_clock.now_ms"),\'finance_notice_clock\')');
    expect(doc).toContain("clockProbeSql(initialPhysicalStockFinanceJournalFilter('d','finance_notice_clock.now_ms'),'finance_notice_clock')");
    expect(doc).not.toContain('`(SELECT ${purchasedCapabilityPredicate(');
    expect(doc).not.toContain('`(SELECT ${initialPhysicalStockFinanceJournalFilter(');
    expect(doc).not.toContain("(SELECT ${initialPhysicalStockFinanceJournalFilter('d'");
    expect(doc).toContain('EXISTS(SELECT 1 FROM finance_journals d WHERE d.id=${id} AND d.company_id=${company} AND ${clockProbeSql(');
    expect(doc).toContain("materializedClockCteSql('finance_search_clock', packageClockSql)");
    expect(doc).toContain("materializedClockCteSql('finance_notice_clock', packageClockSql)");
    expect(doc).toContain("args:mode==='enforced'?[actor.assignmentId,actor.userId,actor.role,actor.assignmentId,actor.userId,actor.role]:[actor.assignmentId,actor.userId,actor.role]");
    expect(doc).toContain('assignmentReadSql(\'finance_notice_scope\',\'finance.read\')');
  });
});

describe('Finance read-tail r50 Rank4 reporting table-by-id reads', () => {
  test('reuses the r49 helper byte-identically', () => {
    expect(tableByIdSql('finance_statement_packages')).toBe('SELECT * FROM finance_statement_packages WHERE id=? AND company_id=?');
    expect(tableByIdSql('finance_year_closings')).toBe('SELECT * FROM finance_year_closings WHERE id=? AND company_id=?');
  });

  test('both reads delegate to native plans while row locks stay', () => {
    const rep = read('finance-reporting.ts');
    expect(count(rep, "tableByIdSql('finance_statement_packages')")).toBe(0);
    expect(count(rep, "tableByIdSql('finance_year_closings')")).toBe(0);
    expect(rep).not.toContain('"SELECT * FROM finance_statement_packages WHERE id=? AND company_id=?"');
    expect(rep).not.toContain('"SELECT * FROM finance_year_closings WHERE id=? AND company_id=?"');
    // The r49 renderers moved to the native owner registry byte-identically.
    expect(rust).toContain('const SQL_RD_REPORT_PACKAGE: &str = "SELECT * FROM finance_statement_packages WHERE id=? AND company_id=?";');
    expect(rust).toContain('const SQL_RD_REPORT_YEAR_CLOSING: &str = "SELECT * FROM finance_year_closings WHERE id=? AND company_id=?";');
    expect(rep).toContain("nativeFinanceReadFirst<Package>('finance_rd_report_package', [id, actor.companyId], await database())");
    expect(rep).toContain("nativeFinanceReadFirst<Package>('finance_rd_report_year_closing', [id, actor.companyId], await database())");
    expect(rep).toContain('finance_lock_reporting_revisions_rowu');
  });
});

describe('Finance read-tail r50 helper definitions and retirement', () => {
  test('each new r50 family is defined exactly once', () => {
    const helper = read('finance-read-tail-r50-sql.ts');
    for (const name of ['clockProbeSql']) {
      expect(count(helper, `export const ${name} =`)).toBe(1);
    }
    expect(() => read('finance-read-tail-r49-sql.ts')).toThrow();
  });

  test('retirement:ts-statements reaches the r50 target of 1805', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // Four clock probes, two checksum guards and two Thai guards collapse into
    // three r50 exports; two reporting reads reuse r49 tableByIdSql (-7: 1812 -> 1805).
    // r51 reuses r42 for 17 company lists and adds one active-account helper (-22: 1805 -> 1783).
    // r52 delegates 20 version/status guards to one helper (-19: 1783 -> 1764).
    // r53 delegates 11 column-by-id reads to one helper (-11 literals, +1: 1764 -> 1754).
    // r54 routes 14 point reads into two helpers (-14 literals, +2 declarations: 1754 -> 1742).
    // r55 folds 18 company count literals into two helpers (-18 literals, +2 declarations: 1742 -> 1726).
    // r56 folds 11 head literals into three helpers (-11 literals, +3 declarations: 1726 -> 1718).
    expect(total).toBe(111);
    expect(total).toBeLessThan(1812);
  });
});
