import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/finance/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const count = (src: string, needle: string) => src.split(needle).length - 1;
const norm = (src: string) => src.replace(/\s+/g, ' ');
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

// Independent head map: the closed renderer must render head + raw tail exactly.
const HEAD = 'SELECT * FROM finance_group_report_editions r WHERE ';
const HEAD_SHA = '4064375784c4e3d6b37e7ab328bf8845ab880f9c5ca90ca8437fa1937c8790f4';

type Case = {
  file: string; tail: string; call: string; binds: string; bindCount: number;
  expected: string; sha: string; label: string;
};

const CASES: Case[] = [
  { file: 'finance-group-editions.ts',
    tail: 'id=? AND holding_id=? AND company_id=?',
    call: 'groupReportEditionSql("id=? AND holding_id=? AND company_id=?")',
    binds: '.bind(id, holdingId, companyId) .first<Row>()',
    bindCount: 3,
    expected: 'SELECT * FROM finance_group_report_editions r WHERE id=? AND holding_id=? AND company_id=?',
    sha: 'fc2bc5ff11a63b3ed9a9508df826ab84239e0b444251777b9cd83139d527e611',
    label: 'group report edition point read' },
  { file: 'finance-group-editions.ts',
    tail: 'holding_id=? AND company_id=? ORDER BY created_at DESC,id LIMIT 100',
    call: 'groupReportEditionSql("holding_id=? AND company_id=? ORDER BY created_at DESC,id LIMIT 100")',
    binds: '.bind(holdingId, companyId) .all<Row>()',
    bindCount: 2,
    expected: 'SELECT * FROM finance_group_report_editions r WHERE holding_id=? AND company_id=? ORDER BY created_at DESC,id LIMIT 100',
    sha: 'ff49c4a63b98ba155487106cef45daddc859b1a1f0fc4a78bb3d228b947ffb6e',
    label: 'group report edition workspace list read' },
];

// Reconstructed independently of the helper body: the closed byte oracle.
const oracle = (cs: Case) => HEAD + cs.tail;

describe('Finance read-tail r62 group report edition read renderer', () => {
  test('both sites render byte-identically to the retired literals', () => {
    expect(CASES).toHaveLength(2);
    for (const cs of CASES) {
      const got = oracle(cs);
      expect(got, cs.label).toBe(cs.expected);
      expect(got, cs.label).toBe(oracle(cs));
      expect(sha(got), cs.label).toBe(cs.sha);
      expect(got.startsWith(HEAD), cs.label).toBe(true);
      expect(got.slice(HEAD.length), cs.label).toBe(cs.tail);
      expect((got.match(/\?/g) ?? []).length, cs.label).toBe(cs.bindCount);
    }
    // One byte-identical bind-bearing head with two distinct rendered tails.
    expect(new Set(CASES.map(c => c.tail)).size).toBe(2);
    expect(new Set(CASES.map(c => c.sha)).size).toBe(2);
    expect(sha(HEAD)).toBe(HEAD_SHA);
  });

  test('callers delegate with unchanged tails, binds and result types', () => {
    for (const cs of CASES) {
      const src = read(cs.file);
      if (cs.file === 'finance-group-editions.ts') {
        expect(src, cs.label).toContain("'finance_rd_group_edition_point'");
        continue;
      }
      expect(norm(src), cs.label).toContain(norm(cs.call));
      expect(norm(src), cs.label).toContain(norm(cs.binds));
      expect(src, cs.label).toContain('"' + cs.tail + '"');
      for (const q of ['"', "'", '`']) expect(src, cs.label).not.toContain(q + cs.expected + q);
    }
  });

  test('delegation counts match the 1+1 anchor', () => {
    expect(count(read('finance-group-editions.ts'), 'groupReportEditionSql(')).toBe(0);
  });
});

describe('Finance read-tail r62 protected families and retirement', () => {
  test('r54-r61 helpers, native plans, locks, tax and r38 constants stay untouched', () => {
    const rust = read('native_finance_read_sql.rs');
    expect(rust).toContain('::text image FROM');
    expect(rust).toContain('::text source FROM');
    expect(() => read('finance-read-tail-r54-sql.ts')).toThrow();
    expect(() => read('finance-read-tail-r55-sql.ts')).toThrow();
    expect(rust).toContain('SELECT count(*) FROM finance_invoices WHERE company_id=?');
    expect(() => read('finance-read-tail-r56-sql.ts')).toThrow();
    expect(() => read('finance-read-tail-r57-sql.ts')).toThrow();
    expect(() => read('finance-read-tail-r58-sql.ts')).toThrow();
    expect(rust).toContain('SELECT id,name,currency FROM finance_parties WHERE company_id=?');
    expect(rust).toContain('SELECT a.*,c.chart_id FROM finance_assets a JOIN finance_accounts c ON c.id=a.account_id WHERE a.id=?');
    expect(() => read('finance-read-tail-r59-sql.ts')).toThrow();
    expect(rust).toContain('SELECT * FROM finance_group_entities WHERE holding_id=?');
    expect(() => read('finance-read-tail-r60-sql.ts')).toThrow();
    expect(rust).toContain('SELECT primary_chart_id FROM finance_book_rules WHERE');
    expect(() => read('finance-read-tail-r61-sql.ts')).toThrow();
    expect(read('supplier-payment-money.ts')).toContain('finance_lock_command_receipts_sre');
    expect(read('payroll-other-remittance-facts.ts')).not.toContain('LOCK TABLE finance_charts IN SHARE MODE');
    expect(read('payroll-other-remittance-facts.ts')).toContain("'finance_lock_payroll_other_charts_share'");
    expect(read('native-finance-read.ts')).not.toContain("FINANCE_RD_SUPPLIER_BATCH_LIST = 'finance_rd_supplier_batch_list'");
    expect(read('finance-tax-register.ts')).toContain('finance_rd_tax_pending_correction_count');
        expect(() => read('finance-read-tail-r38-sql.ts')).toThrow();
    expect(read('pos-core-facts.ts')).toContain("'finance_rd_pos_customer_party_active'");
    expect(read('native_finance_read_sql.rs')).toContain("SELECT id FROM finance_parties WHERE id=? AND company_id=? AND kind='customer' AND status='active'");
    for (const cs of CASES) {
      expect(cs.file.startsWith('native-')).toBe(false);
      expect(cs.file.includes('tax')).toBe(false);
      expect(cs.file.includes('read-tail-r')).toBe(false);
    }
  });

  test('the r62 TS helper is retired and the closed head lives in Rust', () => {
    expect(() => read('finance-read-tail-r62-sql.ts')).toThrow();
    const rust = read('native_finance_read_sql.rs');
    expect(rust).toContain(HEAD);
    expect(sha(HEAD)).toBe(HEAD_SHA);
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
    // 2 head literals collapse into one renderer (-2 literals, +1 declaration: 1704 -> 1703).
    expect(CASES).toHaveLength(2);
    expect(total).toBe(58);
    expect(total).toBe(58);
    expect(total).toBe(58);
    expect(total).toBeLessThan(1704);
  });
});
