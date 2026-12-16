import { beforeAll, describe, expect, test, vi } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
async function stubFragmentSql(kind: string, values: readonly unknown[] = []): Promise<string> {
  const literals: Record<string, string> = {
    wf_native_frag_select_head: 'SELECT ',
    wf_native_frag_approval_index: '(SELECT current_step FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id ORDER BY insertion_order DESC LIMIT 1)',
    wf_native_frag_order_fulfilled_head: "WHEN d.state='fulfilled' AND EXISTS(SELECT 1 ",
    wf_native_frag_payroll_payment_batch_head: "(SELECT CASE status WHEN 'draft' THEN 'payment_draft' WHEN 'approved' THEN 'payment_approved' WHEN 'exported' THEN 'payment_exported' WHEN 'partially_settled' THEN 'payment_partially_settled' WHEN 'settled' THEN 'payment_settled' ELSE 'posted' END ",
    wf_native_frag_payroll_cancellation_from: 'FROM (SELECT "company_id","kind","record_id","version","defaults_revision","steps_json","created_at" FROM flow_routes) f',
    wf_native_frag_people_lifecycle_from: 'FROM (SELECT "command_id","operation","actor_id","request_hash","record_id","result_json","created_at","authority_json" FROM command_receipts) command_receipts',
    wf_native_frag_finance_source_revision: "(SELECT count(*) FROM command_receipts WHERE authority_json::jsonb->>'companyId'=? AND (operation LIKE 'finance.%' OR operation LIKE 'commerce.%' OR operation LIKE 'expense.%' OR operation LIKE 'pms.%' OR operation LIKE 'people.payroll.%') AND operation NOT LIKE 'finance.ai.%' AND operation NOT LIKE 'expense.ai.%')",
  };
  const projections: Record<string, string> = {
    approval_decisions: 'SELECT "id","instance_id","step_id","action","actor_user_id","previous_approver_user_id","approver_user_id","reason","reviewed_version","command_id","created_at","authority_json","insertion_order" FROM approval_decisions',
    approval_instances: 'SELECT "id","company_id","branch_id","department_id","record_type","record_id","phase","cycle","requester_user_id","assignee_user_id","state","current_step","blocked_reason","version","created_at","updated_at","insertion_order" FROM approval_instances',
    approval_steps: 'SELECT "id","instance_id","ordinal","approver_user_id","authority","state","approver_pool_json","required_role","stage","route_snapshot_json" FROM approval_steps',
    audit_events: 'SELECT "id","command_id","actor_id","assignment_id","action","record_type","record_id","record_version","purpose","created_at","authority_json" FROM audit_events',
  };
  const [a, b, c, d, e] = values as string[];
  switch (kind) {
    case 'wf_native_frag_projection': return projections[a];
    case 'wf_native_frag_approver_union': return a === 'step'
      ? "SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))"
      : "SELECT approver_user_id UNION SELECT value FROM erpx_json_each(COALESCE(approver_pool_json,'[]'))";
    case 'wf_native_frag_table_exists_guard': return `EXISTS(SELECT 1 FROM ${a} WHERE ${b}`;
    case 'wf_native_frag_expense_policy_exists': return `EXISTS(SELECT 1 FROM approval_steps s JOIN approval_instances i ON i.id=s.instance_id WHERE i.record_type='expense' AND i.record_id=d.id AND i.company_id=d.company_id AND s.ordinal=${literals.wf_native_frag_approval_index} AND jsonb_exists(s.route_snapshot_json::jsonb,'departmentPolicyVersion'))`;
    case 'wf_native_frag_participant': return `EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='${a}' AND ai.record_id=${b}.id AND ai.company_id=${b}.company_id AND EXISTS(SELECT 1 FROM (${d}) participant WHERE iam_same_person(participant.user_id,${c},ai.company_id))${e})`;
    case 'wf_native_frag_participant_role_check': return ` AND (ast.state IN ('approved','rejected') OR ast.stage='department_approval' AND jsonb_exists(ast.route_snapshot_json::jsonb,'departmentPolicyVersion') OR ast.stage='hr_approval' AND ast.route_snapshot_json::jsonb->>'appointedPersonId' IS NOT NULL OR EXISTS(SELECT 1 ${a} WHERE aa.id=${b} AND iam_role_allows(aa.role,aa.company_id,'workflow.'||COALESCE(ast.required_role,CASE WHEN ast.authority IN ('named','department') THEN 'people_manager' ELSE ast.authority END)) AND aa.company_id=ai.company_id AND (aa.scope_kind='holding' OR aa.scope_kind='branch' AND aa.scope_node_id=ai.branch_id OR aa.scope_kind='department' AND aa.scope_node_id=ai.department_id)))`;
    default: {
      const literal = literals[kind];
      if (!literal) throw new Error(`unstubbed fragment kind ${kind}`);
      return literal;
    }
  }
}
vi.mock('../../../modules/workflow/server/src/adapters/native-workflow-read', () => ({
  nativeWorkflowReadAll: vi.fn(async () => []),
  nativeWorkflowReadFirst: vi.fn(async () => null),
  nativeWorkflowFragmentSql: stubFragmentSql,
}));
vi.mock('../../../modules/identity-access/server/src/adapters/native-control-read-plan', async (importOriginal) => {
  const orig = await importOriginal() as Record<string, unknown>;
  return {
    ...orig,
    identitySourceSql: () => 'SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments',
    planIdentityControlRead: () => new Promise(() => {}),
  };
});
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
let imageTerminal = '';
beforeAll(async () => {
  imageTerminal = `SELECT to_jsonb(d)::text draft,to_jsonb(e)::text expense FROM expense_payment_drafts d JOIN finance_expenses e ON e.id=d.expense_id AND e.company_id=d.company_id
    WHERE d.id=? AND d.expense_id=? AND d.company_id=? AND EXISTS(SELECT 1 FROM (${expensePaymentCancellations}) terminal WHERE terminal.id=d.id AND terminal.company_id=d.company_id)
    AND (${await expensePaymentTreasurySql('e')})`;
  oracles[0]!.literal = imageTerminal;
});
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
    expect(total).toBe(0);
  });
});
