import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import {
  expensePaymentCancellations,
  expensePaymentTreasurySql,
} from '../../../modules/people-payroll/server/src/adapters/expense-payment-cancellation-sources';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(symbol + '\\(', 'g')) ?? []).length;
const flat = (text: string) => text.replace(/\s+/g, ' ');

// The Treasury/cancellation fragments are the real owner literals so the
// oracles prove byte identity, including their tails. The retired validity
// builder's sentinel-tail pins have no Rust counterpart and are dropped; its
// real instances live in the RD_EXPENSE_PAYMENT_CANCEL_VALIDITY_* reads.
const imageTerminal = `SELECT to_jsonb(d)::text draft,to_jsonb(e)::text expense FROM expense_payment_drafts d JOIN finance_expenses e ON e.id=d.expense_id AND e.company_id=d.company_id
    WHERE d.id=? AND d.expense_id=? AND d.company_id=? AND EXISTS(SELECT 1 FROM (${expensePaymentCancellations}) terminal WHERE terminal.id=d.id AND terminal.company_id=d.company_id)
    AND (${expensePaymentTreasurySql('e')})`;
const imagePlain = 'SELECT to_jsonb(d)::text draft,to_jsonb(e)::text expense FROM expense_payment_drafts d JOIN finance_expenses e ON e.id=d.expense_id AND e.company_id=d.company_id WHERE d.id=? AND d.expense_id=? AND d.company_id=?';
type Sym = 'ppRd52PaymentImage' | 'ppRd52PaymentValidity';
const quoted = (literal: string) => JSON.stringify(literal);
type Row = { file: string; sym: Sym; args: string[]; literal: string; binds: string[]; call: string; bindCall: string };

// One row per former inline site. Binds are the original arrays, in original order;
// spread binds are expanded to their exact arity so the ? count is checkable.
const oracles: Row[] = [
  {
    file: 'expense-payment-cancellation.ts', sym: 'ppRd52PaymentImage', args: ['terminal'], literal: imageTerminal,
    binds: ['id', 'expenseId', 'actor.companyId', 'actor.assignmentId', 'actor.userId'],
    call: "nativePeoplePayrollReadAll<{draft:string;expense:string}>('people_payroll_rd_expense_payment_cancel_image_terminal',[id,expenseId,actor.companyId,actor.assignmentId,actor.userId],database)", bindCall: '[id,expenseId,actor.companyId,actor.assignmentId,actor.userId]',
  },
  {
    file: 'expense-payment-cancellation.ts', sym: 'ppRd52PaymentImage', args: ['plain'], literal: imagePlain,
    binds: ['id', 'expenseId', 'actor.companyId'],
    call: "nativePeoplePayrollReadAll<{draft:string;expense:string}>('people_payroll_rd_expense_payment_cancel_image_current',[id,expenseId,actor.companyId],database)", bindCall: '[id,expenseId,actor.companyId]',
  },
];

describe('People Payroll read-tail r52 dedupe', () => {
  test('the Rust read registry owns byte-identical, read-only literals and bind counts', () => {
    const reads = src('native_read_sql.rs');
    for (const o of oracles) {
      expect(reads, o.file + ' ' + o.call).toContain(quoted(o.literal));
      expect((o.literal.match(/\?/g) ?? []).length, o.file + ' bind arity').toBe(o.binds.length);
      readOnly(o.literal);
    }
    expect(oracles.length).toBe(2);
    readOnly(imagePlain);
  });

  test('each caller uses its builder, keeps no inline copy and keeps binds and spread', () => {
    for (const o of oracles) {
      expect(src(o.file), o.file + ' builder call').toContain(o.call);
      expect(src(o.file), o.file + ' inline copy removed').not.toContain(o.literal);
      expect(src(o.file), o.file + ' imports r52 builders').not.toContain("from './pp-read-tail-r52-sources'");
      expect(flat(src(o.file)), o.file + ' bind array').toContain(flat(o.bindCall));
    }
    expect(uses('expense-payment-cancellation.ts', 'ppRd52PaymentImage')).toBe(0);
    expect(src('expense-payment-cancellation.ts')).toContain('people_payroll_rd_expense_payment_cancel_validity_history');
    expect(src('expense-payment-cancellation.ts')).toContain('people_payroll_rd_expense_payment_cancel_validity_final');
    // The independent guard and native source stay at the consumer; the authority
    // fragment and spread args are still passed by the caller, not captured.
    expect(src('expense-payment-cancellation.ts')).toContain('PP_GUARD_EXPENSE_PAYMENT_CANCEL_NATIVE_SOURCE');
    expect(src('expense-payment-cancellation.ts')).toContain('const authority=await expenseAuthoritySnapshot(database,actor.companyId)');
  });

  test('locks, advisory, native kinds and r1-r51 builders stay untouched', () => {
    expect(src('expense-payment-cancellation.ts')).toContain('PP_LOCK_EXPENSE_ROW');
    expect(src('expense-payment-cancellation.ts')).toContain('PP_LOCK_EXPENSE_PAYMENT_DRAFT_ROW');
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_adjustment_by_run"');
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_payroll_run_row"');
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_time_entry_share"');
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_advisory"');
    expect(src('people-evaluation.ts')).toContain('nativePpStatement');
    for (const name of ['expense-payment-cancellation.ts']) {
      expect(src(name), name + ' has no r52 symbol').not.toMatch(/ppRd52/);
    }
  });

  test('retirement:ts-statements stays strictly below the recorded BEFORE=1224', () => {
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
    expect(total).toBeLessThan(1224);
    expect(total).toBe(14);
  });
});
