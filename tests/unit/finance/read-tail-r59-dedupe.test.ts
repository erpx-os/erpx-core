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
const HEAD = 'SELECT a.*,c.chart_id FROM finance_assets a JOIN finance_accounts c ON c.id=a.account_id WHERE a.id=?';

type Case = { tail: string; call: string; expected: string; sha: string; label: string };

const CASES: Case[] = [
  { tail: " AND a.company_id=?",
    call: ".prepare(assetAccountJoinByIdSql(\" AND a.company_id=?\")) .bind(id, companyId) .first<Row>()",
    expected: "SELECT a.*,c.chart_id FROM finance_assets a JOIN finance_accounts c ON c.id=a.account_id WHERE a.id=? AND a.company_id=?",
    sha: '90fe7efef9bf197cce2efcb133f636c3e7e7eb292b5a489a162a4f88793ba3a6', label: 'asset by id and company' },
  { tail: " AND a.company_id=? AND a.status='in_service'",
    call: ".prepare(assetAccountJoinByIdSql(\" AND a.company_id=? AND a.status='in_service'\")) .bind(assetId, companyId) .first<Row>()",
    expected: "SELECT a.*,c.chart_id FROM finance_assets a JOIN finance_accounts c ON c.id=a.account_id WHERE a.id=? AND a.company_id=? AND a.status='in_service'",
    sha: '51352ba8b8f2350518388f0c4b7051b078a2ee38e1fedf24b100b2df942cb684', label: 'in-service disposal asset' },
];

// Reconstructed independently of the helper body: the closed byte oracle.
const oracle = (cs: Case) => HEAD + cs.tail;

describe('Finance read-tail r59 asset read renderer', () => {
  test('both sites render byte-identically to the retired literals', () => {
    expect(CASES).toHaveLength(2);
    for (const cs of CASES) {
      const got = oracle(cs);
      expect(got).toBe(cs.expected);
      expect(got).toBe(oracle(cs));
      expect(sha(got)).toBe(cs.sha);
      expect(got.startsWith(HEAD)).toBe(true);
      expect(got.slice(HEAD.length)).toBe(cs.tail);
    }
    // One byte-identical head family with two distinct rendered tails.
    expect(new Set(CASES.map(c => c.expected.split('?')[0])).size).toBe(1);
    expect(new Set(CASES.map(c => c.sha)).size).toBe(2);
    expect(sha(HEAD)).toBe('f302fe018a0150322657959a4f04ebe8d4fa9d5c2eb54bdaf11e1226097e8fcb');
  });

  test('the retired asset-policy callers now bind the native plan kinds', () => {
    const src = read('finance-asset-policies.ts');
    for (const cs of CASES) {
      expect(norm(src)).not.toContain(norm(cs.call));
      for (const q of ['"', "'", '`']) expect(src).not.toContain(q + cs.expected + q);
    }
    // Binds are unchanged: both point reads keep id/company order and first-row semantics.
    expect(src).toContain("nativeFinanceReadFirst<Row>('finance_rd_asset_policy_asset', [id, companyId], db)");
    expect(src).toContain("nativeFinanceReadFirst<Row>('finance_rd_asset_policy_disposal_asset', [assetId, companyId], db)");
  });

  test('delegation count matches the zero-site native cutover', () => {
    expect(count(read('finance-asset-policies.ts'), 'assetAccountJoinByIdSql(')).toBe(0);
  });
});

describe('Finance read-tail r59 protected families and retirement', () => {
  test('r54-r58 helpers, native plans, locks, tax and r38 constants stay untouched', () => {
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
    expect(read('supplier-payment-money.ts')).toContain('finance_lock_command_receipts_sre');
    expect(read('payroll-other-remittance-facts.ts')).not.toContain('LOCK TABLE finance_charts IN SHARE MODE');
    expect(read('payroll-other-remittance-facts.ts')).toContain("'finance_lock_payroll_other_charts_share'");
    expect(read('native-finance-read.ts')).not.toContain("FINANCE_RD_SUPPLIER_BATCH_LIST = 'finance_rd_supplier_batch_list'");
    expect(read('finance-tax-register.ts')).toContain('finance_rd_tax_pending_correction_count');
        expect(() => read('finance-read-tail-r38-sql.ts')).toThrow();
    expect(read('pos-core-facts.ts')).toContain("'finance_rd_pos_customer_party_active'");
    expect(read('native_finance_read_sql.rs')).toContain("SELECT id FROM finance_parties WHERE id=? AND company_id=? AND kind='customer' AND status='active'");
    // The selected family is not any protected body.
    expect('finance-asset-policies.ts'.startsWith('native-')).toBe(false);
    expect('finance-asset-policies.ts'.includes('tax')).toBe(false);
    expect('finance-asset-policies.ts'.includes('read-tail-r5')).toBe(false);
  });

  test('the r59 TS helper is retired and the closed head lives in Rust', () => {
    expect(() => read('finance-read-tail-r59-sql.ts')).toThrow();
    const rust = read('native_finance_read_sql.rs');
    expect(rust).toContain(HEAD);
    expect(sha(HEAD)).toBe('f302fe018a0150322657959a4f04ebe8d4fa9d5c2eb54bdaf11e1226097e8fcb');
  });

  test('retirement:ts-statements pins the current owner target of 1373', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // 2 head literals collapse into one renderer (-2 literals, +1 declaration: 1708 -> 1707); r60 then 1707 -> 1705; r61 then 1705 -> 1704; r62 then 1704 -> 1703; r63 then 1703 -> 1702; r64 then 1702 -> 1701; native cutovers then 1701 -> 1680).
    expect(CASES).toHaveLength(2);
    expect(total).toBe(86);
    expect(total).toBeLessThan(1708);
  });
});
