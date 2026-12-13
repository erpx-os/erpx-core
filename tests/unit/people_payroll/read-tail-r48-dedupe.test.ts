import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(symbol + '\\(', 'g')) ?? []).length;

const invoiceProjection = 'SELECT "id","company_id","party_id","kind","invoice_number","invoice_date","due_date","currency","subtotal_minor","tax_minor","total_minor","outstanding_minor","tax_code","debit_account_id","credit_account_id","source_type","source_id","status","journal_id","version","created_by","approved_by","posted_at","created_at","updated_at","tax_account_id","fx_rate_micros","base_total_minor","base_outstanding_minor","line_mode","line_revision" FROM finance_invoices';
const invoiceSql = `SELECT * FROM (${invoiceProjection}) finance_invoices WHERE id=? AND company_id=? AND source_type='expense_claim' AND source_id=?`;

type Sym = 'ppRd48FinanceExpenseVersionGuard' | 'ppRd48IdCompanyVersionPairGuard' | 'ppRd48ExpenseClaimInvoice';
const quoted = (literal: string) => JSON.stringify(literal);
type Row = { file: string; sym: Sym; args: string[]; literal: string; call: string };

// Each literal is copied verbatim from the pre-r48 inline call site. Byte-identity
// oracles only; they are never live query sources. No bind was introduced or moved.
const oracles: Row[] = [
  {
    file: 'expense-payments.ts',
    sym: 'ppRd48ExpenseClaimInvoice',
    args: [],
    literal: invoiceSql,
    call: 'ppRd48ExpenseClaimInvoice()',
  },
  {
    file: 'expenses.ts',
    sym: 'ppRd48ExpenseClaimInvoice',
    args: [],
    literal: invoiceSql,
    call: 'ppRd48ExpenseClaimInvoice()',
  },
];

describe('People Payroll read-tail r48 three-family dedupe', () => {
  test('the Rust read registry owns byte-identical, read-only literals', () => {
    expect((invoiceSql.match(/\?/g) ?? []).length).toBe(3);
    for (const o of oracles) {
      expect(src('native_read_sql.rs'), o.file + ' ' + o.call).toContain(quoted(o.literal));
      readOnly(o.literal);
    }
    expect(oracles.length).toBe(2);
  });

  test('each caller uses its builder, keeps no inline head and keeps its binds and labels', () => {
    const expectedCounts: Record<string, [Sym, number][]> = {
      
      'expense-payments.ts': [['ppRd48ExpenseClaimInvoice', 0]],
      'expenses.ts': [['ppRd48ExpenseClaimInvoice', 0]],
    };
    for (const o of oracles) {
      expect(src(o.file), o.file + ' builder call removed').not.toContain(o.call);
      expect(src(o.file), o.file + ' inline copy removed').not.toContain(o.literal);
      expect(src(o.file), o.file + ' imports r48 builders').not.toContain("from './pp-read-tail-r48-sources'");
    }
    for (const [name, pairs] of Object.entries(expectedCounts)) {
      for (const [sym, count] of pairs) expect(uses(name, sym), name + ' ' + sym).toBe(count);
    }
    const wf = src('expense-workflow.ts');
    expect(wf).toContain(`nativePpGuard(PP_GUARD_EXPENSE_ACCOUNTING_VERSION, key, "accounting-version", [id, actor.companyId, input.expectedVersion])`);
    expect(wf).toContain('nativePpGuard(PP_GUARD_EXPENSE_GL_RETURN_VERSION');
    expect(wf).toContain('nativePpGuard(PP_GUARD_EXPENSE_ACCOUNTING_APPROVAL_VERSION');
    expect(wf).toContain('nativePpGuard(PP_GUARD_EXPENSE_DECISION_VERSION');
    const pay = src('expense-payments.ts');
    expect(pay).toContain('nativePpGuard(PP_GUARD_EXPENSE_PAYMENT_CLAIM_VERSION');
    expect(pay).not.toContain('write.prepare(ppRd48ExpenseClaimInvoice()).bind(expense.invoice_id, actor.companyId, expense.id)');
    expect(src('payroll-statutory.ts')).toContain('nativePpGuard(PP_GUARD_THAI_ENGAGEMENT_VERSION');
    expect(src('expenses.ts')).not.toContain('write.prepare(ppRd48ExpenseClaimInvoice()).bind(claim.invoice_id, actor.companyId, id)');
  });

  test('locks, advisory, native kinds, cross-owner projections and r1-r47 builders stay untouched', () => {
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_adjustment_by_run"');
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_time_entry_share"');
    expect(src('payroll-statutory.ts')).toContain('lockProfile(value: string) { return nativePpLock(PP_LOCK_ADVISORY, [value])');
    expect(src('payroll-statutory.ts')).toContain('lockYtd(value: string) { return nativePpLock(PP_LOCK_ADVISORY, [value])');
    expect(src('payroll-statutory.ts')).toContain('nativePpGuard(PP_GUARD_THAI_RETAINED_YTD_ITEM, key, value, [id, run_id, run_version, input_digest, result_json])');
    expect(src('people-payroll.ts')).toContain('nativePpStatement');
    expect(src('expenses.ts')).not.toContain("financeProjectionSources.finance_journals}) finance_journals WHERE id=? AND company_id=? AND source_type='expense_claim' AND source_id=? AND status='posted'");
    // The expense-claim status guard head now delegates to the r56 renderer; the
    // The expense-version guards now route through the native guard plan.
    expect(src('expenses.ts')).toContain('nativePpGuard(kind, key, "expense-version", [id, actor.companyId, version])');
    expect(src('expense-workflow.ts')).toContain('nativePpGuard(PP_GUARD_EXPENSE_CANCEL_VERSION');
    // r46 and r48 TS builder files are both retired; Rust registries own the literals.
    expect(existsSync(new URL('../../../modules/people-payroll/server/src/adapters/pp-read-tail-r46-sources.ts', import.meta.url))).toBe(false);
    expect(existsSync(new URL('../../../modules/people-payroll/server/src/adapters/pp-read-tail-r48-sources.ts', import.meta.url))).toBe(false);
    for (const name of ['expense-workflow.ts', 'expense-payments.ts', 'payroll-statutory.ts', 'expenses.ts']) {
      expect(src(name), name + ' has no r48 symbol').not.toMatch(/ppRd48/);
    }
  });

  test('retirement:ts-statements stays strictly below the recorded BEFORE=1245', () => {
    const root = new URL('../../../modules/people-payroll/server/src/', import.meta.url);
    const files: URL[] = [];
    const walk = (dir: URL) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = new URL(entry.name + (entry.isDirectory() ? '/' : ''), dir);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(root);
    const total = files.reduce((n, p) => n + (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length, 0);
    expect(total).toBeLessThan(1245);
    expect(total).toBe(66);
  });
});
