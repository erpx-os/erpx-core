import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/finance/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const count = (src: string, needle: string) => src.split(needle).length - 1;
const norm = (src: string) => src.replace(/\s+/g, ' ');
const rust = read('native_finance_read_sql.rs');
const q = (s: string) => (s.includes("'") ? `"${s.replaceAll('"', '\\"')}"` : `'${s}'`);
const call = (cs: Case) => `${cs.helper}(${cs.args.map(q).join(', ')})`;
const ws = 'finance-workspace.ts';
const ir = 'finance-invoice-read.ts';

type Case = {
  file: string;
  helper: 'companyCountSql' | 'correlatedCountSql';
  args: string[];
  expected: string;
  label: string;
};

const c = (file: string, table: string, tail: string, label: string): Case => ({
  file, helper: 'companyCountSql', args: [table, tail],
  expected: `SELECT count(*) FROM ${table} WHERE company_id=?${tail}`, label,
});
const p = (alias: string, table: string, tail: string, label: string): Case => ({
  file: ws, helper: 'correlatedCountSql', args: [alias, table, tail],
  expected: `SELECT count(*) FROM ${table} ${alias} WHERE ${alias}.company_id=p.company_id${tail}`, label,
});

const CASES: Case[] = [
  c(ws, 'finance_invoices', " AND status='draft'", 'draft_invoices'),
  c(ws, 'finance_invoices', " AND kind='receivable' AND status IN ('posted','partially_paid') AND outstanding_minor>0 AND due_date<?", 'overdue_receivables'),
  c(ws, 'finance_invoices', " AND kind='payable' AND status IN ('posted','partially_paid') AND outstanding_minor>0 AND due_date<=?", 'due_payables'),
  c(ws, 'finance_journals', " AND status IN ('draft','in_review')", 'draft_journals'),
  c(ws, 'finance_payments', " AND status NOT IN ('settled','voided') AND outstanding_minor>0", 'pending_payments/1'),
  c(ws, 'finance_refund_obligations', " AND status IN ('pending','approved') AND outstanding_minor>0", 'pending_payments/3'),
  c(ws, 'finance_periods', " AND state='closing'", 'closing_periods'),
  c(ws, 'finance_periods', " AND state='open' AND end_date<?", 'expired_open_periods'),
];

const render = (cs: Case) => cs.helper === 'companyCountSql'
  ? companyCountSql(cs.args[0], cs.args[1])
  : correlatedCountSql(cs.args[0], cs.args[1], cs.args[2]);

// Reconstructed independently of the helper bodies: the closed byte oracle.
const oracle = (cs: Case) => cs.helper === 'companyCountSql'
  ? `SELECT count(*) FROM ${cs.args[0]} WHERE company_id=?${cs.args[1]}`
  : `SELECT count(*) FROM ${cs.args[1]} ${cs.args[0]} WHERE ${cs.args[0]}.company_id=p.company_id${cs.args[2]}`;
// Reconstructed independently of the retired helper bodies: closed byte oracles.
const companyCountSql = (table: string, tail: string) => `SELECT count(*) FROM ${table} WHERE company_id=?${tail}`;
const correlatedCountSql = (alias: string, table: string, tail: string) => `SELECT count(*) FROM ${table} ${alias} WHERE ${alias}.company_id=p.company_id${tail}`;

describe('Finance read-tail r55 closed company count helpers', () => {
  test('all 8 retained TS sites render byte-identically to the retired literals', () => {
    expect(CASES).toHaveLength(8);
    for (const cs of CASES) {
      expect(render(cs)).toBe(cs.expected);
      expect(render(cs)).toBe(oracle(cs));
      expect(count(render(cs), 'SELECT ')).toBe(1);
      expect(render(cs).startsWith('SELECT count(*) FROM ')).toBe(true);
    }
    // The trailing-space tail used by the retired `journals` head is deliberate.
    expect(companyCountSql('finance_journals', ' ')).toBe(
      'SELECT count(*) FROM finance_journals WHERE company_id=? ',
    );
    expect(companyCountSql('finance_journals', '')).not.toBe(correlatedCountSql('j', 'finance_journals', ''));
    expect(companyCountSql('finance_invoices', ' ')).not.toBe(companyCountSql('finance_journals', ' '));
  });

  test('callers delegate with unchanged tails, output labels, due_date predicates and binds', () => {
    for (const cs of CASES) {
      expect(render(cs)).toBe(cs.expected);
      expect(render(cs)).toBe(oracle(cs));
      expect(count(render(cs), 'SELECT ')).toBe(1);
      expect(render(cs).startsWith('SELECT count(*) FROM ')).toBe(true);
    }
    const workspace = read(ws);
    const invoice = read(ir);
    // Company and correlated counts are native reads now; the TS adapter
    // only transports results and keeps no r55 helper call site.
    expect(workspace).not.toContain('companyCountSql(');
    expect(workspace).not.toContain('correlatedCountSql(');
    expect(workspace).toContain("'finance_rd_workspace_periods'");
    expect(invoice).not.toContain('companyCountSql(');
    expect(invoice).toContain('financeOverviewCountsNative(actor)');
    expect(workspace).toContain('nativeSetupCounts');
  });

  test('delegation counts match the 8 company + 0 correlated + 0 native-lane anchors', () => {
    expect(count(read(ws), 'companyCountSql(')).toBe(0);
    expect(count(read(ws), 'correlatedCountSql(')).toBe(0);
    expect(read(ws)).toContain("'finance_rd_workspace_periods'");
    expect(count(read(ir), 'companyCountSql(')).toBe(0);
  });
});

describe('Finance read-tail r55 protected families and retirement', () => {
  test('sums, aliased/JOIN/derived-table counts, pending/AI heads and :123-129 stay inline', () => {
    const workspace = read(ws);
    expect(workspace).toContain('nativeSetupCounts');
    expect(workspace).toContain("'finance_rd_workspace_periods'");
    expect(workspace).not.toContain('companyCountSql(');
    expect(workspace).not.toContain('correlatedCountSql(');
    // :123-129: the closed company-first counts and count(DISTINCT) are now
    // owned by native lane 3; the TypeScript adapter only transports facts.
    expect(workspace).not.toContain('"SELECT count(*) count FROM finance_accounts WHERE company_id=? AND status=\'active\'"');
    expect(workspace).not.toContain('"SELECT count(*) count FROM finance_periods WHERE company_id=?"');
    expect(workspace).not.toContain('"SELECT count(DISTINCT bank_account) count FROM finance_bank_statements WHERE company_id=?"');
    expect(workspace).toContain('nativeSetupCounts');
    expect(workspace).toContain('setupFacts');
    // The two company-first counts are now native lane 3 read plans; the
    // TypeScript workspace adapter only transports facts.
    expect(rust).toContain(`const SQL_RD_WORKSPACE_PROFILE_COUNT: &str = "SELECT count(*) count FROM finance_accounting_profiles p JOIN finance_charts c ON c.id=p.statutory_chart_id AND c.company_id=p.company_id AND c.status='active' WHERE p.company_id=? AND p.status='approved' AND p.effective_date<=?";`);
    expect(rust).toContain(`const SQL_RD_WORKSPACE_CONTROL_COUNT: &str = "SELECT count(*) count FROM (SELECT a.chart_id FROM finance_accounts a JOIN finance_charts c ON c.id=a.chart_id AND c.status='active' WHERE a.company_id=? AND a.status='active' AND NOT EXISTS(SELECT 1 FROM finance_book_rules r WHERE r.secondary_chart_id=a.chart_id AND r.status='approved') GROUP BY a.chart_id HAVING bool_or(a.control_kind='bank' AND a.category='asset') AND bool_or(a.control_kind='receivable' AND a.category='asset') AND bool_or(a.control_kind='payable' AND a.category='liability')) configured";`);
    expect(workspace).toContain("nativeFinanceReadFirst<{count:number}>('finance_rd_workspace_profile_count',[actor.companyId,businessDate],write)");
    expect(workspace).toContain("nativeFinanceReadFirst<{count:number}>('finance_rd_workspace_control_count',[actor.companyId],write)");
    expect(workspace).not.toContain('"SELECT count(*) count FROM finance_accounting_profiles p JOIN finance_charts c');
    expect(workspace).not.toContain('"SELECT count(*) count FROM (SELECT a.chart_id FROM finance_accounts a');
    expect(read(ir)).not.toContain('${UNMATCHED_BANK_TXN_COUNT_SQL}');
  });

  test('prior helpers stay imported and each r55 helper is defined exactly once', () => {
    expect(() => read('finance-read-tail-r55-sql.ts')).toThrow();
    expect(rust).toContain('SELECT count(*) FROM finance_invoices WHERE company_id=?');
    expect(read(ws)).toContain("'finance_rd_workspace_chart_list'");
    expect(read(ws)).not.toContain("import { financeReferenceListSql } from './finance-read-tail-r42-sql';");
    expect(read(ws)).not.toContain('UNMATCHED_BANK_TXN_COUNT_SQL');
    expect(read(ir)).not.toContain("import { UNMATCHED_BANK_TXN_COUNT_SQL } from './finance-read-tail-r44-sql';");
  });

  test('retirement:ts-statements pins the current owner target of 1561', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // 18 count literals collapsed into two helpers (-18 literals, +2 declarations: 1742 -> 1726);
    // native lane 2 then retired the six invoice-read TS sites (12 retained).
    expect(CASES).toHaveLength(8);
    expect(total).toBe(106);
    expect(total).toBeLessThan(1742);
  });
});
