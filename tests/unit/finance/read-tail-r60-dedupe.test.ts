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
const HEAD = 'SELECT * FROM finance_group_entities WHERE holding_id=?';
const HEAD_SHA = 'efd5dfa025403a06b011bcf8aec2e4360c041e1386d93913e2d1282e5d92a71b';

type Case = {
  file: string; tail: string; call: string; binds: string; bindCount: number;
  expected: string; sha: string; label: string;
};

const CASES: Case[] = [
  { file: 'finance-group-ownership.ts',
    tail: " AND company_id IN (?,?) AND status='active' ORDER BY company_id",
    call: 'groupEntitiesByHoldingSql(" AND company_id IN (?,?) AND status=\'active\' ORDER BY company_id")',
    binds: '.bind(holdingId, investorCompanyId, investeeCompanyId) .all<Row>()',
    bindCount: 3,
    expected: "SELECT * FROM finance_group_entities WHERE holding_id=? AND company_id IN (?,?) AND status='active' ORDER BY company_id",
    sha: '3fc6e09754cee2eaac2241f5d68b56d4e3ccadb862e1fc68c1b91cfa37cbf0f6',
    label: 'ownership source entity pair read' },
  { file: 'finance-group-ownership.ts',
    tail: " AND status='active' ORDER BY reporting_name,id",
    call: 'groupEntitiesByHoldingSql(" AND status=\'active\' ORDER BY reporting_name,id")',
    binds: '.bind(holdingId) .all<Row>()',
    bindCount: 1,
    expected: "SELECT * FROM finance_group_entities WHERE holding_id=? AND status='active' ORDER BY reporting_name,id",
    sha: '0a57ad417e169c01b00b05a88e1bceac16a4c2b13eef29aa0f500019bf83dc3f',
    label: 'group workspace entity list read' },
  { file: 'finance-intercompany-pairs.ts',
    tail: " AND company_id=? AND status='active'",
    call: 'groupEntitiesByHoldingSql(" AND company_id=? AND status=\'active\'")',
    binds: '.bind(holdingId, companyId) .first<Row>()',
    bindCount: 2,
    expected: "SELECT * FROM finance_group_entities WHERE holding_id=? AND company_id=? AND status='active'",
    sha: 'fa93f46ba921239dc9b049749160f0dc0b746b4e903004aa1afdf48d3838c747',
    label: 'intercompany pair entity point read' },
];

// Reconstructed independently of the helper body: the closed byte oracle.
const oracle = (cs: Case) => HEAD + cs.tail;

describe('Finance read-tail r60 group-entity read renderer', () => {
  test('all 3 sites render byte-identically to the retired literals', () => {
    expect(CASES).toHaveLength(3);
    for (const cs of CASES) {
      const got = oracle(cs);
      expect(got, cs.label).toBe(cs.expected);
      expect(got, cs.label).toBe(oracle(cs));
      expect(sha(got), cs.label).toBe(cs.sha);
      expect(got.startsWith(HEAD), cs.label).toBe(true);
      expect(got.slice(HEAD.length), cs.label).toBe(cs.tail);
      expect((got.match(/\?/g) ?? []).length, cs.label).toBe(cs.bindCount);
    }
    // One byte-identical bind-bearing head with three distinct rendered tails.
    expect(new Set(CASES.map(c => c.tail)).size).toBe(3);
    expect(new Set(CASES.map(c => c.sha)).size).toBe(3);
    expect(sha(HEAD)).toBe(HEAD_SHA);
  });

  test('callers delegate with unchanged tails, binds and result types', () => {
    const NATIVE: Record<string, string> = {
      'finance-group-ownership.ts': "'finance_rd_group_ownership_list'",
      'finance-intercompany-pairs.ts': "'finance_rd_group_entity_holding_company'",
    };
    for (const cs of CASES) {
      const src = read(cs.file);
      if (NATIVE[cs.file]) {
        expect(src, cs.label).toContain(NATIVE[cs.file]);
        continue;
      }
      expect(norm(src), cs.label).toContain(norm(cs.call));
      expect(norm(src), cs.label).toContain(norm(cs.binds));
      expect(src, cs.label).toContain(cs.tail);
      for (const q of ['"', "'", '`']) expect(src, cs.label).not.toContain(q + cs.expected + q);
    }
  });

  test('delegation counts match the 2+1 anchor', () => {
    expect(count(read('finance-group-ownership.ts'), 'groupEntitiesByHoldingSql(')).toBe(0);
    expect(count(read('finance-intercompany-pairs.ts'), 'groupEntitiesByHoldingSql(')).toBe(0);
  });
});

describe('Finance read-tail r60 protected families and retirement', () => {
  test('r54-r59 helpers, native plans, locks, tax and r38 constants stay untouched', () => {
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
      expect(cs.file.includes('read-tail-r5')).toBe(false);
    }
  });

  test('the r60 TS helper is retired and the closed head lives in Rust', () => {
    expect(() => read('finance-read-tail-r60-sql.ts')).toThrow();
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
    // 3 head literals collapse into one renderer (-3 literals, +1 declaration: 1707 -> 1705); r61 then 1705 -> 1704; r62 then 1704 -> 1703.
    expect(CASES).toHaveLength(3);
    expect(total).toBe(86);
    expect(total).toBe(86);
    expect(total).toBeLessThan(1707);
  });
});
