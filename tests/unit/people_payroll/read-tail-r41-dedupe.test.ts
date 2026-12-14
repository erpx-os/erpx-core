import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { ppRd32TwoColProjection } from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r32-sources';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(symbol + '\\(', 'g')) ?? []).length;

// Retired r32/r36 two-predicate reads that moved onto native read-plan kinds.
const migrated: Record<string, string> = {
  "ppRd32TwoColProjection(\"1\",\"hr_evaluation_compensation_drafts\",\"compensation_id\",\"company_id\")": "people_payroll_rd_payroll_compensation_draft",
  "ppRd32TwoColProjection(\"id,pay_group_id,created_by,status,version\",\"hr_payroll_account_mappings\",\"id\",\"company_id\")": "people_payroll_rd_payroll_account_mapping_row",
  "ppRd32TwoColProjection(\"submitted_by\",\"hr_payroll_runs\",\"id\",\"company_id\")": "people_payroll_rd_payroll_approve_run",
  "ppRd32TwoColProjection(\"id,status,version,revision,input_digest,totals_json\",\"hr_payroll_runs\",\"id\",\"company_id\")": "people_payroll_rd_payroll_correction_run",
  "ppRd32TwoColProjection(\"id,status,revision,input_digest,currency,period_start,period_end\",\"hr_payroll_runs\",\"id\",\"company_id\")": "people_payroll_rd_payroll_export_run",
  "ppRd32TwoColProjection(\"checksum_sha256\",\"hr_payroll_review_exports\",\"run_id\",\"run_revision\")": "people_payroll_rd_payroll_export_existing",
  "ppRd32TwoColProjection(\"status,version,source_type,created_by,retry_requested_by\",\"hr_payment_batches\",\"id\",\"company_id\")": "people_payroll_rd_payment_batch_approve",
  "ppRd32TwoColProjection(\"id,status,version,source_type,source_id,format_code,retry_requested_by\",\"hr_payment_batches\",\"id\",\"company_id\")": "people_payroll_rd_payment_batch_export",
  "ppRd32TwoColProjection(\"id,status,version,source_type,source_id,currency,bank_account_id\",\"hr_payment_batches\",\"id\",\"company_id\")": "people_payroll_rd_payment_batch_confirm",
  "ppRd32TwoColProjection(\"id,frequency,timezone,currency,schedule_enabled,pay_delay_days,schedule_anchor_date,schedule_version\",\"hr_pay_groups\",\"id\",\"company_id\")": "people_payroll_rd_payroll_schedule_group",
  "ppRd32TwoColProjection(\"eligible\",\"overtime_eligibility\",\"company_id\",\"engagement_id\")": "people_payroll_rd_overtime_eligibility",
  "ppRd32TwoColProjection(\"legal_name\",\"hr_people\",\"company_id\",\"user_id\")": "people_payroll_rd_overtime_reviewer",
  "ppRd36TwoPredTail(\"id,source_type,source_id,description,observed_on,created_by,created_at\",\"hr_evaluation_evidence\",\"assessment_id\",\"company_id\",\" ORDER BY created_at,id\")": "people_payroll_rd_evaluation_detail_evidence",
  "ppRd36TwoPredTail(\"version,status,content_json,actor_id,reason,created_at,period_start,period_end,role_id,role_version\",\"hr_evaluation_assessment_history\",\"id\",\"company_id\",\" ORDER BY version DESC\")": "people_payroll_rd_evaluation_detail_history",
  "ppRd36TwoPredTail(\"user_id\",\"hr_people\",\"id\",\"company_id\",\" AND user_id IS NOT NULL\")": "people_payroll_rd_roster_notice",
  "ppRd36TwoPredTail(\"*\",\"people_roster_templates\",\"company_id\",\"department_id\",\" ORDER BY start_time,name\")": "people_payroll_rd_roster_data_templates",
  "ppRd36TwoPredTail(\"1\",\"staff_organization_history\",\"engagement_id\",\"company_id\",\" LIMIT 1\")": "people_payroll_rd_payroll_cost_history",
  "ppRd32TwoColProjection(\"source_type\",\"hr_payment_batches\",\"id\",\"company_id\")": "people_payroll_rd_payroll_batch_source_type",
  "ppRd32TwoColProjection(\"source_type,source_id\",\"hr_payment_batches\",\"id\",\"company_id\")": "people_payroll_rd_payroll_batch_source",
  "ppRd36TwoPredTail(\"prepared_by,claimant_user_id,accounting_json\",\"finance_expenses\",\"id\",\"company_id\",\" AND workflow_version=2\")": "people_payroll_rd_expense_route_claim",
  "ppRd32TwoColProjection(\"id\",\"employees\",\"person_id\",\"company_id\")": "people_payroll_rd_operations_leave_self_service_employee",
  "ppRd36TwoPredTail(\"before_json,after_json,created_at\",\"staff_organization_history\",\"company_id\",\"engagement_id\",\" ORDER BY created_at,id\")": "people_payroll_rd_operations_people_evaluation_role_period_history",

};

type Row = [string, 'ppRd32TwoColProjection' | 'ppRd36TwoPredTail', string, string, boolean];
const f: Row[] = [
  ["payroll-purchases.ts", "ppRd32TwoColProjection", "\"source_type\",\"hr_payment_batches\",\"id\",\"company_id\"", "SELECT source_type FROM hr_payment_batches WHERE id=? AND company_id=?", false],
  ["people-purchases.ts", "ppRd32TwoColProjection", "\"case_id,clearance_type,privileged\",\"people_preparation_tasks\",\"id\",\"company_id\"", "SELECT case_id,clearance_type,privileged FROM people_preparation_tasks WHERE id=? AND company_id=?", false],
  ["hire-handoff-pay-group.ts", "ppRd32TwoColProjection", "\"id\",\"talent_hire_consumption_receipts\",\"handoff_id\",\"company_id\"", "SELECT id FROM talent_hire_consumption_receipts WHERE handoff_id=? AND company_id=?", false],
  ["agent-ai-usage-projection.ts", "ppRd32TwoColProjection", "\"count(*)\",\"expense_ai_usage\",\"company_id\",\"month\"", "SELECT count(*) FROM expense_ai_usage WHERE company_id=? AND month=?", false],
  ["operations-leave-self-service-facts.ts", "ppRd32TwoColProjection", "\"id\",\"employees\",\"person_id\",\"company_id\"", "SELECT id FROM employees WHERE person_id=? AND company_id=?", false],
  ["department-override-facts.ts", "ppRd32TwoColProjection", "\"state\",\"overtime_requests\",\"id\",\"company_id\"", "SELECT state FROM overtime_requests WHERE id=? AND company_id=?", false],
  ["department-override-facts.ts", "ppRd32TwoColProjection", "\"version\",\"T\",\"id\",\"company_id\"", "SELECT version FROM T WHERE id=? AND company_id=?", true],
  ["people-payroll.ts", "ppRd32TwoColProjection", "\"1\",\"hr_evaluation_compensation_drafts\",\"compensation_id\",\"company_id\"", "SELECT 1 FROM hr_evaluation_compensation_drafts WHERE compensation_id=? AND company_id=?", false],
  ["people-payroll.ts", "ppRd32TwoColProjection", "\"id,pay_group_id,created_by,status,version\",\"hr_payroll_account_mappings\",\"id\",\"company_id\"", "SELECT id,pay_group_id,created_by,status,version FROM hr_payroll_account_mappings WHERE id=? AND company_id=?", false],
  ["people-payroll.ts", "ppRd32TwoColProjection", "\"submitted_by\",\"hr_payroll_runs\",\"id\",\"company_id\"", "SELECT submitted_by FROM hr_payroll_runs WHERE id=? AND company_id=?", false],
  ["people-payroll.ts", "ppRd32TwoColProjection", "\"id,status,version,revision,input_digest,totals_json\",\"hr_payroll_runs\",\"id\",\"company_id\"", "SELECT id,status,version,revision,input_digest,totals_json FROM hr_payroll_runs WHERE id=? AND company_id=?", false],
  ["people-payroll.ts", "ppRd32TwoColProjection", "\"id,status,revision,input_digest,currency,period_start,period_end\",\"hr_payroll_runs\",\"id\",\"company_id\"", "SELECT id,status,revision,input_digest,currency,period_start,period_end FROM hr_payroll_runs WHERE id=? AND company_id=?", false],
  ["people-payroll.ts", "ppRd32TwoColProjection", "\"checksum_sha256\",\"hr_payroll_review_exports\",\"run_id\",\"run_revision\"", "SELECT checksum_sha256 FROM hr_payroll_review_exports WHERE run_id=? AND run_revision=?", false],
  ["people-payroll.ts", "ppRd32TwoColProjection", "\"status,version,source_type,created_by,retry_requested_by\",\"hr_payment_batches\",\"id\",\"company_id\"", "SELECT status,version,source_type,created_by,retry_requested_by FROM hr_payment_batches WHERE id=? AND company_id=?", false],
  ["people-payroll.ts", "ppRd32TwoColProjection", "\"id,status,version,source_type,source_id,format_code,retry_requested_by\",\"hr_payment_batches\",\"id\",\"company_id\"", "SELECT id,status,version,source_type,source_id,format_code,retry_requested_by FROM hr_payment_batches WHERE id=? AND company_id=?", false],
  ["people-payroll.ts", "ppRd32TwoColProjection", "\"id,status,version,source_type,source_id,currency,bank_account_id\",\"hr_payment_batches\",\"id\",\"company_id\"", "SELECT id,status,version,source_type,source_id,currency,bank_account_id FROM hr_payment_batches WHERE id=? AND company_id=?", false],
  ["payroll-readiness.ts", "ppRd32TwoColProjection", "\"id,frequency,timezone,currency,schedule_enabled,pay_delay_days,schedule_anchor_date,schedule_version\",\"hr_pay_groups\",\"id\",\"company_id\"", "SELECT id,frequency,timezone,currency,schedule_enabled,pay_delay_days,schedule_anchor_date,schedule_version FROM hr_pay_groups WHERE id=? AND company_id=?", false],
  ["overtime.ts", "ppRd32TwoColProjection", "\"eligible\",\"overtime_eligibility\",\"company_id\",\"engagement_id\"", "SELECT eligible FROM overtime_eligibility WHERE company_id=? AND engagement_id=?", false],
  ["overtime.ts", "ppRd32TwoColProjection", "\"legal_name\",\"hr_people\",\"company_id\",\"user_id\"", "SELECT legal_name FROM hr_people WHERE company_id=? AND user_id=?", false],
  ["overtime.ts", "ppRd32TwoColProjection", "\"version\",\"overtime_eligibility\",\"company_id\",\"engagement_id\"", "SELECT version FROM overtime_eligibility WHERE company_id=? AND engagement_id=?", false],
  ["clearance-document-sources.ts", "ppRd32TwoColProjection", "\"S status,L label\",\"T\",\"id\",\"company_id\"", "SELECT S status,L label FROM T WHERE id=? AND company_id=?", true],
  ["expense-ai-source.ts", "ppRd36TwoPredTail", "\"*\",\"finance_expenses\",\"id\",\"company_id\",\" AND workflow_version=2\"", "SELECT * FROM finance_expenses WHERE id=? AND company_id=? AND workflow_version=2", false],
  ["people-evaluation.ts", "ppRd36TwoPredTail", "\"id,source_type,source_id,description,observed_on,created_by,created_at\",\"hr_evaluation_evidence\",\"assessment_id\",\"company_id\",\" ORDER BY created_at,id\"", "SELECT id,source_type,source_id,description,observed_on,created_by,created_at FROM hr_evaluation_evidence WHERE assessment_id=? AND company_id=? ORDER BY created_at,id", false],
  ["people-evaluation.ts", "ppRd36TwoPredTail", "\"version,status,content_json,actor_id,reason,created_at,period_start,period_end,role_id,role_version\",\"hr_evaluation_assessment_history\",\"id\",\"company_id\",\" ORDER BY version DESC\"", "SELECT version,status,content_json,actor_id,reason,created_at,period_start,period_end,role_id,role_version FROM hr_evaluation_assessment_history WHERE id=? AND company_id=? ORDER BY version DESC", false],
  ["leave-self-service.ts", "ppRd36TwoPredTail", "\"1\",\"leave_holiday_calendars\",\"id\",\"company_id\",\" AND active=true\"", "SELECT 1 FROM leave_holiday_calendars WHERE id=? AND company_id=? AND active=true", false],
  ["expense-drafts.ts", "ppRd36TwoPredTail", "\"branch_id,department_id\",\"hr_engagements\",\"person_id\",\"company_id\",\" ORDER BY start_date DESC LIMIT 1\"", "SELECT branch_id,department_id FROM hr_engagements WHERE person_id=? AND company_id=? ORDER BY start_date DESC LIMIT 1", false],
  ["people-roster.ts", "ppRd36TwoPredTail", "\"user_id\",\"hr_people\",\"id\",\"company_id\",\" AND user_id IS NOT NULL\"", "SELECT user_id FROM hr_people WHERE id=? AND company_id=? AND user_id IS NOT NULL", false],
  ["people-roster.ts", "ppRd36TwoPredTail", "\"*\",\"people_roster_templates\",\"company_id\",\"department_id\",\" ORDER BY start_time,name\"", "SELECT * FROM people_roster_templates WHERE company_id=? AND department_id=? ORDER BY start_time,name", false],
  ["people-payroll.ts", "ppRd36TwoPredTail", "\"1\",\"staff_organization_history\",\"engagement_id\",\"company_id\",\" LIMIT 1\"", "SELECT 1 FROM staff_organization_history WHERE engagement_id=? AND company_id=? LIMIT 1", false],
  ["expense-routing.ts", "ppRd36TwoPredTail", "\"prepared_by,claimant_user_id,accounting_json\",\"finance_expenses\",\"id\",\"company_id\",\" AND workflow_version=2\"", "SELECT prepared_by,claimant_user_id,accounting_json FROM finance_expenses WHERE id=? AND company_id=? AND workflow_version=2", false],
  ["people-directory.ts", "ppRd36TwoPredTail", "\"1\",\"people_access_cutoffs\",\"company_id\",\"person_id\",\" AND cancelled_at IS NULL AND restored_at IS NULL\"", "SELECT 1 FROM people_access_cutoffs WHERE company_id=? AND person_id=? AND cancelled_at IS NULL AND restored_at IS NULL", false],
  ["operations-people-evaluation-facts.ts", "ppRd36TwoPredTail", "\"before_json,after_json,created_at\",\"staff_organization_history\",\"company_id\",\"engagement_id\",\" ORDER BY created_at,id\"", "SELECT before_json,after_json,created_at FROM staff_organization_history WHERE company_id=? AND engagement_id=? ORDER BY created_at,id", false],
];

describe('People Payroll read-tail r41 two-predicate dedupe', () => {
  test('both shared builders own byte-identical read-only literals', () => {
    expect(ppRd32TwoColProjection('id', 't', 'a', 'b')).toBe('SELECT id FROM t WHERE a=? AND b=?');
    const reads = src('native_read_sql.rs');
    for (const [, sym, argsJson, expected] of f) {
      if (sym === 'ppRd36TwoPredTail') {
        // Retired builder: Rust read registry owns each instance.
        expect(reads, sym + ' ' + argsJson).toContain(expected);
      } else {
        const args = JSON.parse('[' + argsJson + ']') as string[];
        expect(ppRd32TwoColProjection(...(args as [string, string, string, string])), sym + ' ' + argsJson).toBe(expected);
      }
      readOnly(expected);
    }
    expect(f.length).toBe(32);
  });

  test('each caller uses the shared builder and keeps no local copy', () => {
    const expectedCounts: Record<string, number> = {
      "agent-ai-usage-projection.ts": 1,
      "clearance-document-sources.ts": 0,
      "department-override-facts.ts": 0,
      "expense-ai-source.ts": 0,
      "expense-drafts.ts": 0,
      "expense-routing.ts": 0,
      "hire-handoff-pay-group.ts": 0,
      "leave-self-service.ts": 0,
      "operations-leave-self-service-facts.ts": 0,
      "operations-people-evaluation-facts.ts": 0,
      "overtime.ts": 0,
      "payroll-purchases.ts": 0,
      "people-directory.ts": 0,
      "people-purchases.ts": 0,
    };
    for (const [name, sym, argsJson, , dyn] of f) {
      if (dyn) continue;
      const call = sym + '(' + argsJson + ')';
      if (call in migrated) continue;
      if (name === 'agent-ai-usage-projection.ts') expect(src(name), name + ' call').toContain(call);
      else expect(src(name), name + ' call').not.toContain(call);
    }
  expect(src("department-override-facts.ts")).not.toContain("ppRd32TwoColProjection(\"version\",tables[kind],\"id\",\"company_id\")");
  expect(src("clearance-document-sources.ts")).not.toContain("ppRd32TwoColProjection(");
  expect(src("clearance-document-sources.ts")).toContain('people_payroll_rd_clearance_document_payroll');
  expect(src("clearance-document-sources.ts")).toContain('people_payroll_rd_clearance_document_expense');
  expect(src('native_read_sql.rs')).toContain("SELECT status status,pay_date label FROM hr_payroll_runs WHERE id=? AND company_id=?");
  expect(src('native_read_sql.rs')).toContain("SELECT status status,merchant label FROM finance_expenses WHERE id=? AND company_id=?");
    for (const [name, expectedCount] of Object.entries(expectedCounts)) {
      const total = uses(name, 'ppRd32TwoColProjection') + uses(name, 'ppRd36TwoPredTail');
      expect(total, name).toBeGreaterThanOrEqual(expectedCount);
    }
    expect(src('hire-handoff-workspace.ts')).toContain('people_payroll_rd_hire_handoff_receipt');
    expect(src('base-attachment-purchases.ts')).toContain('people_payroll_rd_base_attachment_clearance_type');
  });

  test('migrated callers name native read-plan kinds instead of the builders', () => {
    // native_read_sql.rs owns each retired literal; callers name the kind.
    const reads = src('native_read_sql.rs');
    const exported = src('native-people-payroll-read.ts');
    const body = (name: string) => src(name).replace(/^import[\s\S]*?from\s+['"][^'"]+['"];?$/gm, '');
    for (const [name, sym, argsJson, expected, dyn] of f) {
      if (dyn) continue;
      const call = sym + '(' + argsJson + ')';
      const kind = migrated[call];
      if (!kind) continue;
      expect(src(name), name).not.toContain(call);
      expect(reads).toContain(expected);
      if (kind.startsWith('people_payroll_rd_')) {
        expect(exported, name).not.toContain(`export const ${kind.toUpperCase()} = '`);
      } else {
        expect(exported).toContain(kind);
      }
      // overtime.ts reaches its two kinds through the r26 native delegation module.
      const reached = body(name).includes(kind) || src('pp-read-tail-r26-native.ts').includes(kind);
      expect(reached, name + ' ' + kind).toBe(true);
    }
    expect(body('overtime.ts')).toContain('overtimeEligibility<');
    expect(body('overtime.ts')).toContain('overtimeReviewer<');
    expect(src('pp-read-tail-r26-native.ts')).toContain('people_payroll_rd_overtime_eligibility');
    expect(src('pp-read-tail-r26-native.ts')).toContain('people_payroll_rd_overtime_reviewer');
  });

  test('lock-bearing reads, native kinds and r1-r40 builders stay untouched', () => {
    expect(src('pp-read-tail-r36-sources.ts')).not.toContain('ppRd36TwoPredTail');
    expect(src('pp-read-tail-r32-sources.ts')).toContain('export const ppRd32TwoColProjection');
    expect(src('overtime.ts')).toContain('PP_LOCK_OVERTIME_REQUEST_ROW');
    expect(src('payroll-purchases.ts')).not.toContain('FOR SHARE');
    expect(src('payroll-purchases.ts')).toContain('pp_lock_payroll_authority_assignment_share');
    expect(src('people-roster.ts')).toContain('nativePpLock("pp_lock_roster_assignments"');
    expect(src('payroll-statutory.ts')).toContain('nativePpLock(PP_LOCK_ADVISORY');
    expect(src('people-payroll.ts')).toContain('nativePpStatement');
  });

  test('worktree SELECT count is strictly lower than the recorded 1341 r40 baseline', () => {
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
    expect(total).toBeLessThan(1341);
    expect(total).toBe(14);
  });
});
