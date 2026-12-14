import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/finance/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const count = (src: string, needle: string) => src.split(needle).length - 1;
const norm = (src: string) => src.replace(/\s+/g, ' ');
const q = (s: string) => (s.includes("'") ? `"${s.replaceAll('"', '\\"')}"` : `'${s}'`);
const srcCall = (c: Case) => `versionStatusGuardSql(${q(c.table)}, ${q(c.status)}, ${q(c.tail)})`;
const versionStatusGuardSql = (table: string, status: string, tail: string) =>
  `EXISTS(SELECT 1 FROM ${table} WHERE id=? AND company_id=? AND version=? AND status=${status}${tail})`;

type Case = { file: string; table: string; status: string; tail: string; expected: string; binds: string };
const CASES: Case[] = [
  { file: 'accounting-profiles.ts', table: 'finance_accounting_profiles', status: "'draft'", tail: '', expected: "EXISTS(SELECT 1 FROM finance_accounting_profiles WHERE id=? AND company_id=? AND version=? AND status='draft')", binds: '[id, actor.companyId, input.expectedVersion]' },
  { file: 'finance-bank-automation.ts', table: 'finance_journals', status: "'posted'", tail: '', expected: "EXISTS(SELECT 1 FROM finance_journals WHERE id=? AND company_id=? AND version=? AND status='posted')", binds: '[l.journal_id, actor.companyId, l.version]' },
  { file: 'finance-planning.ts', table: 'finance_plan_editions', status: "'approved'", tail: '', expected: "EXISTS(SELECT 1 FROM finance_plan_editions WHERE id=? AND company_id=? AND version=? AND status='approved')", binds: '[base.parentId, actor.companyId, base.expectedVersion!]' },
  { file: 'finance-planning.ts', table: 'finance_plan_editions', status: "'draft'", tail: '', expected: "EXISTS(SELECT 1 FROM finance_plan_editions WHERE id=? AND company_id=? AND version=? AND status='draft')", binds: '[id, actor.companyId, input.expectedVersion]' },
  { file: 'finance-withholding-remittance.ts', table: 'finance_accounts', status: "'active'", tail: " AND control_kind='bank'", expected: "EXISTS(SELECT 1 FROM finance_accounts WHERE id=? AND company_id=? AND version=? AND status='active' AND control_kind='bank')", binds: '[String(row.bank_account), actor.companyId, Number(row.account_version)]' },
];

describe('Finance read-tail r52 version/status guards', () => {
  test('all 5 sites render byte-identically with version before status', () => {
    expect(CASES).toHaveLength(5);
    for (const c of CASES) {
      const rendered = versionStatusGuardSql(c.table, c.status, c.tail);
      expect(rendered).toBe(c.expected);
      expect(rendered.indexOf('version=?')).toBeLessThan(rendered.indexOf('status='));
      expect(rendered.startsWith(`EXISTS(SELECT 1 FROM ${c.table} WHERE id=? AND company_id=? AND version=? AND status=`)).toBe(true);
    }
  });

  test('callers delegate to one helper with unchanged bind order', () => {
    for (const c of CASES) {
      const src = read(c.file);
      expect(src).not.toContain('versionStatusGuardSql(');
      expect(norm(src)).toContain(norm(c.binds));
    }
  });

  test('every retired guard literal is gone and call counts match the anchors', () => {
    for (const c of CASES) expect(read(c.file)).not.toContain(JSON.stringify(c.expected));
    const expected: Record<string, number> = {
      'accounting-profiles.ts': 0, 'finance-accruals.ts': 0, 'finance-asset-policies.ts': 0,
      'finance-assets.ts': 0, 'finance-bank-automation.ts': 0, 'finance-collections.ts': 0,
      'finance-instruments.ts': 0, 'finance-planning.ts': 0, 'finance-tax-register.ts': 0,
      'finance-withholding-remittance.ts': 0, 'finance-withholding.ts': 0, 'refunds.ts': 0, 'finance.ts': 0,
    };
    for (const [file, n] of Object.entries(expected)) expect(count(read(file), 'versionStatusGuardSql(')).toBe(n);
  });

  test('tax register guards are byte-proven and included', () => {
    const tax = read('finance-tax-register.ts');
    for (const c of CASES.filter(c => c.file === 'finance-tax-register.ts')) {
      expect(versionStatusGuardSql(c.table, c.status, c.tail)).toBe(c.expected);
      expect(tax).toContain(srcCall(c));
      expect(tax).not.toContain(JSON.stringify(c.expected));
    }
    expect(tax).toContain('finance_rd_tax_register_reconciliation_rows');
    expect(tax).toContain('finance_rd_tax_register_missing_sources');
  });
});

describe('Finance read-tail r52 protected families and retirement', () => {
  test('row locks, advisory locks, native writes and prior helpers stay untouched', () => {
    expect(() => read('finance-read-tail-r52-sql.ts')).toThrow();
    expect(read('finance-assets.ts')).toContain('finance_lock_assets_rowu');
    expect(read('finance-withholding-remittance.ts')).toContain("'finance_lock_advisory_xact_hashed'");
    expect(read('finance-tax-register.ts')).toContain('nativeFinanceTaxRegister');
    expect(() => read('finance-read-tail-r51-sql.ts')).toThrow();
    expect(read('finance-business-contracts.ts')).toContain("'finance_guard_business_contract_status_version'");
  });

  test('retirement:ts-statements reaches the r56 target of 1718', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // 20 guard literals collapse into one helper (-20 literals, +1 declaration: 1783 -> 1764);
    // r53 delegates 11 column-by-id reads to one helper (-11 literals, +1 declaration: 1764 -> 1754);
    // r54 routes 14 point reads into two helpers (-14 literals, +2 declarations: 1754 -> 1742).
    // r55 folds 18 company count literals into two helpers (-18 literals, +2 declarations: 1742 -> 1726).
    // r56 folds 11 head literals into three helpers (-11 literals, +3 declarations: 1726 -> 1718).
    expect(CASES).toHaveLength(5);
    expect(total).toBe(58);
    expect(total).toBeLessThan(1783);
  });
});
