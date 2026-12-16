import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { ppRd33FourColByIdCompany } from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r33-sources';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(symbol, 'g')) ?? []).length;

describe('People Payroll read-tail r33 four-column and select-star family dedupe', () => {
  test('canonical builders own the exact read-only fragments', () => {
    const fourCol = ppRd33FourColByIdCompany('status,version,definition,review_snapshot', 'people_lifecycle_cases');
    expect(fourCol).toBe('SELECT status,version,definition,review_snapshot FROM people_lifecycle_cases WHERE id=? AND company_id=?');
    readOnly(fourCol);
    const reads = src('native_read_sql.rs');
    const star = 'SELECT * FROM overtime_payroll_handoffs WHERE request_id=? AND company_id=?';
    expect(reads).toContain(star);
    readOnly(star);
    const reversed = 'SELECT * FROM people_lifecycle_cases WHERE company_id=? AND id=?';
    expect(reads).toContain(reversed);
    readOnly(reversed);
  });

  test('the composing callers keep no local copy and use a shared builder', () => {
    const callers: Array<[string, string, string]> = [
      ['project-worker-startup-jobs.ts', 'SELECT status,version,definition,review_snapshot FROM people_lifecycle_cases WHERE id=? AND company_id=?', "ppRd33FourColByIdCompany('status,version,definition,review_snapshot', 'people_lifecycle_cases')"],
      ['overtime-read.ts', 'SELECT * FROM overtime_payroll_handoffs WHERE request_id=? AND company_id=?', "ppRd33StarByTwoPredicates('overtime_payroll_handoffs', 'request_id', 'company_id')"],
    ];
    for (const [name, literal, call] of callers) {
      expect(src(name), name).not.toContain(`"${literal}"`);
      expect(src(name), name).not.toContain(`'${literal}'`);
      expect(src(name), name).not.toContain(call);
    }
    expect(src('project-worker-startup-jobs.ts')).toContain('people_payroll_rd_project_worker_job_source');
    expect(src('overtime-read.ts')).toContain("'people_payroll_rd_overtime_handoff'");
    expect(uses('project-worker-startup-jobs.ts', 'ppRd33FourColByIdCompany\\(')).toBe(0);
    expect(uses('overtime-read.ts', 'ppRd33StarByTwoPredicates\\(')).toBe(0);
  });

  test('the migrated callers name native read-plan kinds instead of the builders', () => {
    // native_read_sql.rs owns each retired literal; callers name the kind.
    const reads = src('native_read_sql.rs');
    const exported = src('native-people-payroll-read.ts');
    const migrated: Array<[string, string, string, string, string?]> = [
      ['people-payroll.ts', 'SELECT source_type,source_id,status,version FROM hr_payment_batches WHERE id=? AND company_id=?', "ppRd33FourColByIdCompany('source_type,source_id,status,version', 'hr_payment_batches')", 'people_payroll_rd_payment_batch_retry'],
      ['payroll-readiness.ts', 'SELECT id,status,version,input_digest FROM hr_payroll_runs WHERE id=? AND company_id=?', "ppRd33FourColByIdCompany('id,status,version,input_digest', 'hr_payroll_runs')", 'people_payroll_rd_payroll_submit_review_run'],
      ['payroll-adjustments.ts', 'SELECT * FROM hr_payroll_runs WHERE id=? AND company_id=?', "ppRd25ByIdCompany('hr_payroll_runs')", 'people_payroll_rd_adj_panel_run'],
      ['payroll-recoveries.ts', 'SELECT * FROM hr_payroll_recoveries WHERE id=? AND company_id=?', "ppRd25ByIdCompany('hr_payroll_recoveries')", 'people_payroll_rd_recovery_row', 'pp-read-tail-r67-native.ts'],
      ['people-lifecycle.ts', 'SELECT * FROM people_lifecycle_cases WHERE company_id=? AND id=?', "ppRd33StarByTwoPredicates('people_lifecycle_cases', 'company_id', 'id')", 'people_payroll_rd_lifecycle_case_row'],
    ];
    for (const [name, literal, call, kind, delegate] of migrated) {
      expect(src(name), name).not.toContain(`"${literal}"`);
      expect(src(name), name).not.toContain(`'${literal}'`);
      expect(src(name), name).not.toContain(call);
      expect(reads).toContain(literal);
      if (kind.startsWith('people_payroll_rd_')) {
        expect(exported, name).not.toContain(`export const ${kind.toUpperCase()} = '`);
      } else {
        expect(exported).toContain(kind);
      }
      const reached = src(name).includes(kind) || (delegate ? src(delegate).includes(kind) : false);
      expect(reached, name + ' ' + kind).toBe(true);
    }
    expect(src('pp-read-tail-r67-native.ts')).toContain('people_payroll_rd_recovery_row');
  });

  test('the shared module delegates the id/company head and declares no star head', () => {
    const s = src('pp-read-tail-r33-sources.ts');
    expect((s.match(/export const /g) ?? []).length).toBe(1);
    expect(s).not.toContain('ppRd33StarByTwoPredicates');
    expect(s).toContain("from './pp-read-tail-round4-sources'");
    expect(s).toContain('ppRdRound4ByProjectionIdCompany(cols, table)');
  });

  test('lock-bearing and advisory reads in touched files remain untouched', () => {
    expect(src('payroll-readiness.ts')).toContain('PP_LOCK_PAY_GROUP_IMAGE_SCHEDULE');
    expect(src('people-handoffs.ts')).toContain('nativePpLock(PP_LOCK_ADVISORY');
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_adjustment_by_run"');
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_time_entry_share"');
    expect(src('payroll-recoveries.ts')).toContain('nativePpLock(PP_LOCK_RECOVERY_ROW');
    expect(src('people-lifecycle.ts')).toContain('PP_LOCK_LIFECYCLE_CASE_ROW');
  });

  test('worktree SELECT count is strictly lower than the recorded 1399 r32 baseline', () => {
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
    expect(total).toBeLessThan(1399);
    expect(total).toBeLessThanOrEqual(1139);
  });
});
