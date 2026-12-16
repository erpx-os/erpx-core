import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const count = (text: string, symbol: string) => text.split(symbol).length - 1;

/** Every former constant of this module, now retired to a native read/guard kind. */
const retiredSymbols = [
  'PP_RD23_HR_PEOPLE_APPROVER_LEGAL_NAME_SQL',
  'PP_RD23_FINANCE_EXPENSE_DRAFT_REJECTED_GUARD',
  'PP_RD23_HR_COMP_REVISIONS_SQL',
  'PP_RD23_HR_TIME_ENTRIES_OVERTIME_SQL',
  'PP_RD23_OVERTIME_PAYROLL_HANDOFFS_SQL',
  'PP_RD23_HR_PAYROLL_COST_ASSIGNMENTS_SQL',
  'PP_RD23_HR_PAY_GROUPS_ACTIVE_CURRENCY_GUARD',
  'PP_RD23_HR_ENGAGEMENTS_ACTIVE_FOR_PERSON_NOT_EXISTS',
  'PP_RD23_EVAL_ASSESSMENT_VERSION_GUARD',
  'PP_RD23_LEAVE_TYPES_ID_COMPANY_EXISTS',
  'PP_RD23_HR_ENGAGEMENTS_ID_COMPANY_EXISTS',
  'PP_RD23_HR_PAY_GROUPS_IMAGE_SQL',
  'PP_RD23_RECOVERY_FIRST_PERIOD_GUARD',
  'PP_RD23_POSTED_PAYROLL_RUN_GUARD',
  'PP_RD23_IAM_REVIEWS_BY_ID_SQL',
  'PP_RD23_PROJECT_WORKER_ENGAGEMENT_SQL',
];

/** Kind, exact retired literal and bind count for each retired read family. The four
 * former dead SELECT constants already had byte-identical native source twins. */
const retiredReads: [string, string, number][] = [
  ['people_payroll_rd_department_override_approver_name', 'SELECT legal_name FROM hr_people WHERE company_id=? AND iam_same_person(user_id,?,company_id) AND merged_into_id IS NULL LIMIT 1', 2],
  ['people_payroll_rd_pay_group_image', 'SELECT to_jsonb(g)::text image FROM hr_pay_groups g WHERE g.id=? AND g.company_id=?', 2],
  ['people_payroll_rd_project_worker_engagement', 'SELECT * FROM hr_engagements WHERE id=? AND person_id=? AND company_id=?', 3],
  ['people_payroll_rd_leave_type_id_company_exists', 'SELECT 1 FROM leave_types WHERE id=? AND company_id=?', 2],
  ['people_payroll_rd_hr_engagement_id_company_exists', 'SELECT 1 FROM hr_engagements WHERE id=? AND company_id=?', 2],
  ['people_payroll_rd_iam_review_by_id', 'SELECT id,kind,payload,created_by,created_person FROM iam_reviews WHERE id=? AND company_id=?', 2],
  ['people_payroll_rd_payroll_source_compensation', "SELECT * FROM hr_compensation_revisions WHERE engagement_id=? AND status IN ('active','approved') AND effective_from<=? AND (effective_to IS NULL OR effective_to>=?) ORDER BY effective_from DESC LIMIT 1", 3],
  ['people_payroll_rd_payroll_source_entries', "SELECT id,version,work_date,regular_hours,overtime_hours,cost_assignment_id,cost_branch_id,cost_department_id FROM hr_time_entries WHERE engagement_id=? AND work_date BETWEEN ? AND ? AND status='approved' ORDER BY id", 3],
  ['people_payroll_rd_payroll_source_handoffs', 'SELECT id,request_id,request_version,minutes,work_date FROM overtime_payroll_handoffs WHERE engagement_id=? AND work_date BETWEEN ? AND ? ORDER BY id', 3],
  ['people_payroll_rd_payroll_source_cost_assignments', "SELECT id,effective_from,effective_to,branch_id,department_id,evidence_status,version FROM hr_payroll_cost_assignments WHERE engagement_id=? AND company_id=? AND status='active' AND effective_from<=? AND (effective_to IS NULL OR effective_to>=?) ORDER BY effective_from,id", 4],
];

/** Kind, exact retired guard condition and bind count for each retired guard family. */
const retiredGuards: [string, string, number][] = [
  ['pp_guard_expense_draft_rejected', "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND cancelled_at IS NULL AND status IN ('draft','rejected'))", 3],
  ['pp_guard_recovery_first_period', "NOT EXISTS(SELECT 1 FROM hr_payroll_runs WHERE company_id=? AND pay_group_id=? AND adjustment_of_run_id IS NULL AND status='posted' AND period_start<=? AND period_end>=?)", 4],
  ['pp_guard_pay_group_currency', "EXISTS(SELECT 1 FROM hr_pay_groups WHERE id=? AND company_id=? AND currency=? AND status='active')", 3],
  ['pp_guard_engagement_active_for_person', "NOT EXISTS(SELECT 1 FROM hr_engagements WHERE company_id=? AND person_id=? AND status!='ended')", 2],
  ['pp_guard_eval_assessment_version_status', 'EXISTS(SELECT 1 FROM hr_evaluation_assessments WHERE id=? AND version=? AND status=?)', 3],
  ['pp_guard_posted_payroll_run', "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=? AND company_id=? AND status='posted')", 2],
];

/** The registered literal must appear with the declared bind count right after it. */
const owns = (text: string, field: 'sql' | 'condition', literal: string, binds: number) => {
  const at = text.indexOf(`${field}: "${literal}"`);
  expect(at, literal).toBeGreaterThanOrEqual(0);
  expect(text.slice(at, at + literal.length + 120), literal).toContain(`bind_count: ${binds},`);
};

describe('People Payroll read-tail r23 native retirement', () => {
  test('the retired r23 sources module and its expense-AI fragment are absent from TypeScript', () => {
    expect(existsSync(new URL('../../../modules/people-payroll/server/src/adapters/pp-read-tail-r23-sources.ts', import.meta.url))).toBe(false);
    const root = new URL('../../../modules/people-payroll/server/src/adapters/', import.meta.url);
    for (const entry of readdirSync(root, { withFileTypes: true }) as Dirent[]) {
      if (!entry.name.endsWith('.ts')) continue;
      const text = readFileSync(new URL(entry.name, root), 'utf8');
      expect(text, entry.name).not.toContain('PP_RD23_EXPENSE_AI_USAGE_MONTHS_SQL');
      for (const symbol of retiredSymbols) expect(text, `${entry.name} ${symbol}`).not.toContain(symbol);
    }
    expect(src('native_read_sql.rs')).toContain('expense_ai_usage');
  });

  test('the native read registry owns every retired read literal byte-identically', () => {
    const rs = src('native_read_sql.rs');
    for (const [kind, literal, binds] of retiredReads) {
      expect(rs, kind).toContain(`"${kind}"`);
      owns(rs, 'sql', literal, binds);
    }
  });

  test('the native guard registry owns every retired guard condition byte-identically', () => {
    const gs = src('native_guard_sql.rs');
    for (const [kind, literal, binds] of retiredGuards) {
      expect(gs, kind).toContain(`"${kind}"`);
      owns(gs, 'condition', literal, binds);
    }
  });

  test('composed callers reference the native kinds and keep no retired symbol or literal', () => {
    const callers: [string, string[]][] = [
      ['department-override-facts.ts', ['people_payroll_rd_department_override_approver_name']],
      ['payroll-readiness.ts', ['people_payroll_rd_pay_group_image', 'people_payroll_rd_pay_group_image']],
      ['project-worker-startup-jobs.ts', ['people_payroll_rd_project_worker_engagement', 'people_payroll_rd_project_worker_engagement']],
      ['leave-self-service.ts', ['people_payroll_rd_leave_type_id_company_exists', 'people_payroll_rd_leave_type_id_company_exists', 'people_payroll_rd_hr_engagement_id_company_exists', 'people_payroll_rd_hr_engagement_id_company_exists']],
      ['people-iam-purchases.ts', ['people_payroll_rd_iam_review_by_id', 'people_payroll_rd_iam_review_by_id']],
      ['expense-workflow.ts', ['"pp_guard_expense_draft_rejected"']],
      ['expense-drafts.ts', ['"pp_guard_expense_draft_rejected"']],
      ['people-handoffs.ts', ['"pp_guard_pay_group_currency"']],
      ['people-directory.ts', ['"pp_guard_engagement_active_for_person"']],
      ['payroll-recoveries.ts', ['"pp_guard_recovery_first_period"', '"pp_guard_recovery_first_period"']],
      ['people-payroll.ts', ['"pp_guard_pay_group_currency"', '"pp_guard_posted_payroll_run"']],
      ['people-evaluation.ts', ['"pp_guard_eval_assessment_version_status"']],
      ['people-lifecycle.ts', ['"pp_guard_engagement_active_for_person"']],
    ];
    for (const [name, symbols] of callers) {
      const s = src(name);
      for (const symbol of symbols) expect(count(s, symbol), `${name} ${symbol}`).toBeGreaterThan(0);
      for (const retired of retiredSymbols) expect(s, `${name} ${retired}`).not.toContain(retired);
      // Quoted-form check: payroll-readiness keeps a distinct FOR SHARE locking read
      // whose text merely starts with the retired image literal as a prefix.
      for (const [, literal] of [...retiredReads, ...retiredGuards]) {
        expect(s, `${name} ${literal}`).not.toContain(`"${literal}"`);
        expect(s, `${name} ${literal}`).not.toContain(`'${literal}'`);
      }
    }
  });

  test('worktree read-only SELECT count is strictly lower than the recorded 1485 r22 baseline', () => {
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
    expect(total).toBeLessThan(1485);
    expect(total).toBeLessThanOrEqual(962);
  });
});
