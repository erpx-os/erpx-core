import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import {
  finPartyIdNameByCompanySql,
} from '../../../modules/finance/server/src/adapters/finance-read-tail-r57-sql';

const srcRoot = resolve(__dirname, '../../../modules/finance/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const count = (src: string, needle: string) => src.split(needle).length - 1;
const norm = (src: string) => src.replace(/\s+/g, ' ');
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

type Helper = 'finPartyIdNameByCompanySql' | 'finPeriodIdByCompanySql'
  | 'finPeriodProbeByCompanySql';
type Case = { file: string; helper: Helper; tail: string; call: string; expected: string; sha: string; label: string };

// Independent head map: the closed builders must render head + raw tail exactly.
const HEADS: Record<Helper, string> = {
  finPartyIdNameByCompanySql: 'SELECT id,name FROM finance_parties WHERE company_id=?',
  finPeriodIdByCompanySql: 'SELECT id FROM finance_periods WHERE company_id=?',
  finPeriodProbeByCompanySql: 'SELECT 1 FROM finance_periods WHERE company_id=?',
};

const CASES: Case[] = [
  { file: "ecommerce-customers.ts", helper: 'finPartyIdNameByCompanySql', tail: " AND kind='customer' AND status='active' ORDER BY name",
    call: "finPartyIdNameByCompanySql(\" AND kind='customer' AND status='active' ORDER BY name\")", expected: "SELECT id,name FROM finance_parties WHERE company_id=? AND kind='customer' AND status='active' ORDER BY name",
    sha: 'eb267ffba1002d02dcd8b42c4c998b05d1605eff5f0eeb2645919af40dd37791', label: "ecommerce customer candidates" },
  { file: "pos-daily-facts.ts", helper: 'finPartyIdNameByCompanySql', tail: " AND kind='customer' AND status='active'\n  AND (lower(trim(name))=lower(?) OR (?<>'' AND regexp_replace(COALESCE(phone,''),'[^0-9]','','g')=?)\n   OR (?<>'' AND lower(notification_email)=lower(?))) LIMIT 1",
    call: "finPartyIdNameByCompanySql(` AND kind='customer' AND status='active'\n  AND (lower(trim(name))=lower(?) OR (?<>'' AND regexp_replace(COALESCE(phone,''),'[^0-9]','','g')=?)\n   OR (?<>'' AND lower(notification_email)=lower(?))) LIMIT 1`)", expected: "SELECT id,name FROM finance_parties WHERE company_id=? AND kind='customer' AND status='active'\n  AND (lower(trim(name))=lower(?) OR (?<>'' AND regexp_replace(COALESCE(phone,''),'[^0-9]','','g')=?)\n   OR (?<>'' AND lower(notification_email)=lower(?))) LIMIT 1",
    sha: 'aeb49101b785ecf0c0c4130a3577e7e4c6c851e00e81948597316f779caaa24f', label: "pos daily fuzzy customer" },
];

const render = (cs: Case) => finPartyIdNameByCompanySql(cs.tail);

// Reconstructed independently of the helper bodies: the closed byte oracle.
const oracle = (cs: Case) => HEADS[cs.helper] + cs.tail;

describe('Finance read-tail r57 closed read-tail renderers', () => {
  test('all 2 retained TS sites render byte-identically to the retired literals', () => {
    expect(CASES).toHaveLength(2);
    for (const cs of CASES) {
      const got = render(cs);
      expect(got).toBe(cs.expected);
      expect(got).toBe(oracle(cs));
      expect(sha(got)).toBe(cs.sha);
      expect(got.startsWith(HEADS[cs.helper])).toBe(true);
      expect(got.slice(HEADS[cs.helper].length)).toBe(cs.tail);
    }
    // The 2 retained sites span one byte-identical head family.
    expect(CASES.filter(c => c.helper === 'finPartyIdNameByCompanySql')).toHaveLength(2);
    expect(new Set(CASES.map(c => c.expected.split('?')[0])).size).toBe(1);
    expect(new Set(CASES.map(c => c.sha)).size).toBe(2);
    expect(finPartyIdNameByCompanySql('')).toBe(HEADS.finPartyIdNameByCompanySql);
    const helper57 = read('finance-read-tail-r57-sql.ts');
    for (const name of ['finPeriodIdByCompanySql', 'finPeriodProbeByCompanySql']) expect(helper57).not.toContain('export const ' + name + ' =');
  });

  test('callers delegate with unchanged tails, binds and lock clauses', () => {
    for (const cs of CASES) {
      const src = read(cs.file);
      if (cs.file === 'pos-daily-facts.ts') {
        // Cut over to the native Rust kind carrying the same rendered bytes.
        expect(norm(src)).not.toContain(norm(cs.call));
        expect(src).not.toContain(cs.tail);
        expect(src).toContain("'finance_rd_pos_customer_by_contact'");
        expect(read('native_finance_read_sql.rs')).toContain(cs.expected);
      } else {
        expect(src).not.toContain(cs.call);
        expect(src).not.toContain(cs.tail);
      }
      for (const q of ['"', "'", '`']) expect(src).not.toContain(q + cs.expected + q);
    }
    // finance-starter keeps the reversed bind order end,start and its chart probe.
    const starter = read('finance-starter.ts');
    expect(starter).not.toContain("finPeriodProbeByCompanySql(' AND start_date<=? AND end_date>=?')");
    expect(starter).not.toContain('.bind(actor.companyId, end, start)');
    expect(starter).toContain("nativeFinanceGuard('finance_guard_starter_chart_absent'");
    expect(starter).not.toContain('FINANCE_GUARD_STARTER_CHART_ABSENT');
    // Finance-books keeps its advisory lock; commerce-facts keeps its FOR UPDATE writer.
    expect(read('finance-books.ts')).toContain('finance_lock_advisory_xact_hashed');
    expect(read('commerce-facts.ts')).toContain('finance_lock_invoice_rowu');
    // The AI scan tail keeps its native NOT EXISTS proposal guard inline.
    expect(read('finance-ai.ts')).not.toContain('NOT EXISTS(SELECT 1 FROM finance_ai_proposals p');
    expect(read('record-presentation.ts')).toContain('detail.invoice.status==="draft"&&detail.invoice.source_type==="standalone"');
    expect(read('pos-daily-facts.ts')).toContain("'finance_rd_pos_customer_by_contact'");
    expect(read('native_finance_read_sql.rs')).toContain("regexp_replace(COALESCE(phone,''),'[^0-9]','','g')");
  });

  test('delegation counts match the remaining retained anchors', () => {
    const calls = (file: string, helper: Helper) => count(read(file), helper + '(');
    expect(calls('ecommerce-customers.ts', 'finPartyIdNameByCompanySql')).toBe(0);
    // pms-command-facts.ts cut over natively; its TS helper call site is gone.
    expect(calls('pms-command-facts.ts', 'finPartyIdNameByCompanySql')).toBe(0);
    // pos-daily-facts.ts cut over natively; its TS helper call site is gone.
    expect(calls('pos-daily-facts.ts', 'finPartyIdNameByCompanySql')).toBe(0);
    expect(calls('commerce-facts.ts', 'finPeriodIdByCompanySql')).toBe(0);
    expect(calls('finance-ai.ts', 'finPeriodIdByCompanySql')).toBe(0);
    expect(calls('manufacturing-accounting-sources.ts', 'finPeriodIdByCompanySql')).toBe(0);
    // finance-books cut over natively; its TS probe call site is gone.
    expect(calls('finance-books.ts', 'finPeriodProbeByCompanySql')).toBe(0);
    expect(calls('finance-starter.ts', 'finPeriodProbeByCompanySql')).toBe(0);
    expect(calls('journal-planning.ts', 'finPeriodProbeByCompanySql')).toBe(0);
  });
});

describe('Finance read-tail r57 protected families and retirement', () => {
  test('r15-r56 helpers, native plans, locks and other families stay untouched', () => {
    const rust = read('native_finance_read_sql.rs');
    expect(rust).toContain('::text image FROM');
    expect(() => read('finance-read-tail-r54-sql.ts')).toThrow();
    expect(() => read('finance-read-tail-r55-sql.ts')).toThrow();
    expect(rust).toContain('SELECT count(*) FROM finance_invoices WHERE company_id=?');
    expect(() => read('finance-read-tail-r56-sql.ts')).toThrow();
    expect(rust).toContain('EXISTS(SELECT 1 FROM finance_bank_transactions t');
    expect(read('supplier-payment-money.ts')).toContain('finance_lock_command_receipts_sre');
    expect(read('payroll-other-remittance-facts.ts')).not.toContain('LOCK TABLE finance_charts IN SHARE MODE');
    expect(read('payroll-other-remittance-facts.ts')).toContain("'finance_lock_payroll_other_charts_share'");
    expect(read('native-finance-read.ts')).not.toContain("FINANCE_RD_SUPPLIER_BATCH_LIST = 'finance_rd_supplier_batch_list'");
    const imported = [...new Set(CASES.map(c => c.file))].sort();
    expect(imported).toEqual([
      'ecommerce-customers.ts', 'pos-daily-facts.ts',
    ]);
    for (const file of imported) expect(file.startsWith('native-')).toBe(false);
  });

  test('each r57 helper is defined exactly once', () => {
    const helper = read('finance-read-tail-r57-sql.ts');
    expect(count(helper, 'export const finPartyIdNameByCompanySql =')).toBe(1);
    for (const name of ['finPeriodIdByCompanySql',
      'finPartiesAllByCompanySql', 'finPeriodProbeByCompanySql']) {
      expect(count(helper, 'export const ' + name + ' =')).toBe(0);
    }
    expect(count(helper, 'SELECT ')).toBe(1);
  });

  test('retirement:ts-statements pins the current owner target of 1394', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // 12 head literals collapse into four helpers (-12 literals, +4 declarations: 1718 -> 1710); r58 then 1710 -> 1708; r59 then 1708 -> 1707; r60 then 1707 -> 1705; r61 then 1705 -> 1704; r62 then 1704 -> 1703.
    expect(CASES).toHaveLength(2);
    expect(total).toBe(111);
    expect(total).toBe(111);
    expect(total).toBeLessThan(1718);
  });
});
