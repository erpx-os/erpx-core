import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import {
  ppRd28SourceExistsByIdSql,
} from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r28-sources';

// Retired fragments now owned by the Rust registries. Byte-identity oracles only.
const ADVANCE_REPAYMENTS = `SELECT r.id,r.version,r.amount_minor,r.due_period_start,r.due_period_end,a.reason
      FROM hr_payroll_advance_repayments r JOIN hr_payroll_advances a ON a.id=r.advance_id
      WHERE r.company_id=? AND a.engagement_id=? AND a.status='approved' AND r.status IN ('open','reserved')
        AND r.due_period_start<=? AND r.due_period_end>=? AND (r.payroll_run_id IS NULL OR r.payroll_run_id=?)
      ORDER BY r.sequence`;
const CONTRACTOR_COUNT = `SELECT COUNT(*) AS count FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id WHERE e.company_id=? AND e.pay_group_id=? AND e.worker_type='contractor' AND e.status IN ('active','ended') AND p.status='active' AND e.start_date<=? AND (e.end_date IS NULL OR e.end_date>=?)`;
const PENDING_TIME_COUNT = `SELECT COUNT(*) AS count FROM hr_time_entries t JOIN hr_engagements e ON e.id=t.engagement_id WHERE e.company_id=? AND e.pay_group_id=? AND t.work_date BETWEEN ? AND ? AND t.status IN ('draft','submitted')`;

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(symbol, 'g')) ?? []).length;

describe('People Payroll read-tail r28 parameterized family dedupe', () => {
  test('canonical builders own the exact read-only fragments', () => {
    const reads = src('native_read_sql.rs');
    expect(src('native_guard_sql.rs')).toContain('EXISTS(WITH RECURSIVE chain AS (');
    expect(reads).toContain('SELECT c.id,c.version,c.status,to_jsonb(c)::text image,source.proof FROM people_lifecycle_cases c JOIN (');
    expect(reads).toContain('SELECT user_id,legal_name FROM hr_people WHERE company_id=? AND merged_into_id IS NULL');

    const exists = ppRd28SourceExistsByIdSql('hr_people', 'workspace_records.id', '');
    expect(exists).toBe('EXISTS(SELECT 1 FROM hr_people s WHERE s.id=workspace_records.id)');
    const existsExtra = ppRd28SourceExistsByIdSql('hr_people', 'payroll_input.id', " AND s.clearance_type IS NOT NULL");
    expect(existsExtra).toBe('EXISTS(SELECT 1 FROM hr_people s WHERE s.id=payroll_input.id AND s.clearance_type IS NOT NULL)');

    const constants: string[] = [
      ADVANCE_REPAYMENTS,
      CONTRACTOR_COUNT,
      PENDING_TIME_COUNT,
    ];
    expect(constants[0]).toContain('FROM hr_payroll_advance_repayments r JOIN hr_payroll_advances a ON a.id=r.advance_id');
    expect(constants[1]).toContain("e.worker_type='contractor' AND e.status IN ('active','ended')");
    expect(constants[2]).toContain("t.status IN ('draft','submitted')");
    for (const literal of [exists, existsExtra, ...constants]) readOnly(literal);
  });

  test('each caller keeps no local copy and uses the shared symbol', () => {
    expect(src('workflow-approvals-facts.ts')).not.toContain('EXISTS(WITH RECURSIVE chain AS (');
    expect(uses('workflow-approvals-facts.ts', 'ppRd28ApprovalChainSql\\(')).toBe(0);
    expect(src('workflow-approvals-facts.ts')).toContain('nativePeoplePayrollReadAll');

    for (const name of ['project-package-obligations.ts', 'learning-package-obligations.ts']) {
      expect(src(name), name).not.toContain('to_jsonb(c)::text image,source.proof');
      expect(uses(name, 'ppRd28LifecycleCasesProjectionSql\\('), name).toBe(0);
    }

    // The advance/contractor/pending-time fragments moved out of TS into the
    // native read plan (native_read_sql.rs); callers keep only the kind names.
    const read = src('native_read_sql.rs');
    expect(read).toContain('SELECT r.id,r.version,r.amount_minor,r.due_period_start,r.due_period_end,a.reason FROM hr_payroll_advance_repayments r JOIN hr_payroll_advances a ON a.id=r.advance_id');
    expect(read).toContain(CONTRACTOR_COUNT.split(' WHERE ')[0]);
    expect(read).toContain(PENDING_TIME_COUNT.split(' WHERE ')[0]);
    for (const name of ['people-payroll.ts', 'payroll-readiness.ts']) {
      expect(src(name), name).not.toContain('SELECT r.id,r.version,r.amount_minor,r.due_period_start,r.due_period_end,a.reason FROM hr_payroll_advance_repayments');
      expect(src(name), name).not.toContain('PP_RD28_ADVANCE_REPAYMENTS_SQL');
      expect(src(name), name).not.toContain('PP_RD28_CONTRACTOR_COUNT_SQL');
      expect(src(name), name).not.toContain('PP_RD28_PENDING_TIME_COUNT_SQL');
    }
    expect(src('people-payroll.ts')).toContain('people_payroll_rd_payroll_calc_advance_repayments');
    const readiness = src('payroll-readiness.ts');
    expect(readiness).toContain('people_payroll_rd_payroll_readiness_contractors');
    expect(readiness).toContain('people_payroll_rd_payroll_readiness_pending_time');
    expect(readiness).toContain('people_payroll_rd_payroll_source_advances');

    for (const name of ['finance-group-person-facts.ts', 'records-request-preview-facts.ts']) {
      expect(src(name), name).not.toContain('user_id,legal_name FROM hr_people WHERE company_id=? AND merged_into_id');
      expect(uses(name, 'ppRd28PersonLegalNamesSql\\('), name).toBe(0);
      expect(src(name), name).toContain('people_payroll_rd_records_request_legal_names_any');
    }

    expect(src('record-purchases.ts')).not.toContain('EXISTS(SELECT 1 FROM ${tables[kind]} s WHERE s.id=${id}');
    expect(src('record-purchases.ts')).not.toContain('EXISTS(SELECT 1 FROM ${peopleSourceTables[kind]} s WHERE s.id=${id}');
    expect(uses('record-purchases.ts', 'ppRd28SourceExistsByIdSql\\(')).toBe(2);
  });

  test('the shared module declares each retained fragment exactly once', () => {
    const s = src('pp-read-tail-r28-sources.ts');
    const json = src('pp-read-tail-r28-sources.json');
    expect((s.match(/export const /g) ?? []).length).toBe(1);
    // The Rust JSON contract owns the template bytes; the TS adapter carries no copy.
    expect(s).not.toContain('SELECT ');
    expect(s).toContain("from './pp-read-tail-r28-sources.json'");
    expect(s).toContain('ppRd28SourceExistsByIdSql');
    const contract = JSON.parse(json) as Record<string, string>;
    expect(Object.keys(contract)).toEqual(['ppRd28SourceExistsById']);
    expect(contract.ppRd28SourceExistsById).toBe('EXISTS(SELECT 1 FROM {table} s WHERE s.id={idSql}{extra})');
    expect(src('pp_read_tail_r28_sources.rs')).toContain('render_pp_rd28_source_exists_by_id');
    for (const symbol of ['ppRd28ApprovalChainSql', 'ppRd28LifecycleCasesProjectionSql', 'PP_RD28_ADVANCE_REPAYMENTS_SQL', 'PP_RD28_CONTRACTOR_COUNT_SQL', 'PP_RD28_PENDING_TIME_COUNT_SQL', 'ppRd28PersonLegalNamesSql']) {
      expect(s).not.toContain(symbol);
    }
  });

  test('lock-bearing reads in touched owners remain untouched', () => {
    expect(src('payroll-readiness.ts')).toContain('PP_LOCK_PAYROLL_PREVIEW_RUN');
    expect(src('payroll-readiness.ts')).toContain('PP_LOCK_PAY_GROUP_IMAGE_SCHEDULE');
    expect(src('project-package-obligations.ts')).toContain('PP_LOCK_TABLE_LIFECYCLE_COMMAND');
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_engagement"');
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_definition"');
  });

  test('worktree SELECT count is strictly lower than the recorded 1432 r27 baseline', () => {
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
    expect(total).toBeLessThan(1432);
    expect(total).toBe(69);
  });
});
