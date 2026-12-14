import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import {
  ppRdRound9ProjectionFragment,
} from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-round9-sources';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};

const engagementCols = 'id,version,person_id,worker_type,employment_type,start_date,end_date,job_title,branch_id,department_id';
const runCols = '"id","company_id","pay_group_id","country_pack_id","period_start","period_end","pay_date","currency","mode","status","revision","totals_json","input_digest","error_message","version","created_by","approved_by","posted_by","created_at","updated_at","scope_engagement_id","submitted_by","submitted_digest","submitted_at","adjustment_of_run_id"';
const revisionCols = '"company_id", "package_id", "revision", "definition", "created_by", "created_at"';

// r46 retired: its sole surviving builder folded byte-identically into the canonical
// round9 renderer with the JOIN keyword; the r46 file is deleted. Literals below are
// byte-identity oracles only; they are never live query sources.
describe('People Payroll read-tail r46 retired (folded into round9 JOIN renderer)', () => {
  test('the r46 file is gone and the round9 JOIN renderer owns the former literals byte-identically', () => {
    expect(existsSync(new URL('../../../modules/people-payroll/server/src/adapters/pp-read-tail-r46-sources.ts', import.meta.url))).toBe(false);
    expect(ppRdRound9ProjectionFragment('JOIN', '"a"', 'hr_payroll_runs', 'r')).toBe('JOIN (SELECT "a" FROM hr_payroll_runs) r');
    const oracles = [
      `JOIN (SELECT ${runCols} FROM hr_payroll_runs) r`,
      `JOIN (SELECT ${revisionCols} FROM people_package_revisions) r`,
    ];
    expect(ppRdRound9ProjectionFragment('JOIN', runCols, 'hr_payroll_runs', 'r')).toBe(oracles[0]);
    expect(ppRdRound9ProjectionFragment('JOIN', revisionCols, 'people_package_revisions', 'r')).toBe(oracles[1]);
    for (const literal of oracles) {
      readOnly(literal);
      expect((literal.match(/\?/g) ?? []).length).toBe(0);
    }
  });

  test('the surviving consumer uses the round9 JOIN renderer and keeps no r46 symbol or inline head', () => {
    const identity = src('identity-snapshot-sources.ts');
    expect(identity).toContain("from './pp-read-tail-round9-sources'");
    expect(identity).toContain(`ppRdRound9ProjectionFragment('JOIN','${revisionCols}','people_package_revisions','r')`);
    expect(identity).not.toContain('ppRd46');
    expect(identity).not.toContain('pp-read-tail-r46-sources');
    expect(identity).not.toMatch(/"people_lifecycle_worker_effects_people_package_revisions_r_join": "JOIN \(SELECT/);
    expect(src('payroll-adjustments.ts')).not.toContain(`SELECT ${engagementCols} FROM hr_engagements`);
    expect(src('payroll-payslips.ts')).not.toContain(`SELECT * FROM hr_payroll_runs WHERE id=? AND company_id=? AND status IN ('approved','posted')`);
    expect(src('payroll-payslips.ts')).toContain('readIssuableRun');
  });

  test('the migrated adjustments caller names a native read-plan kind instead of the builder', () => {
    const reads = src('native_read_sql.rs');
    const text = src('payroll-adjustments.ts');
    expect(reads).toContain(`sql: "SELECT ${engagementCols} FROM hr_engagements WHERE id=? AND company_id=? AND status IN ('active','ended')"`);
    expect(text).toContain("nativePeoplePayrollReadAll<Row>('people_payroll_rd_adj_inputs_engagement', [engagement_id, company_id], database)");
    expect(text).not.toContain('ppRd46');
  });

  test('locks, advisory, native kinds and neighbouring builders stay untouched', () => {
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_adjustment_by_run"');
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_time_entry_share"');
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_advisory"');
    expect(src('payroll-adjustments.ts')).toContain("nativePpStatement('pp_payroll_adjustments_stmt_7')");
    expect(src('payroll-statutory.ts')).toContain('nativePpLock(PP_LOCK_ADVISORY');
    expect(src('identity-snapshot-sources.ts')).toContain('ppRd44NamedSourceProjection');
    expect(src('pp-read-tail-r45-sources.ts')).not.toContain('ppRd45RunByIdProjection');
    expect(src('pp-read-tail-r44-sources.ts')).toContain('export const ppRd44NamedSourceProjection');
    expect(src('pp-read-tail-round9-sources.ts')).toContain('export const ppRdRound9ProjectionFragment');
    for (const name of ['payroll-adjustments.ts', 'payroll-payslips.ts', 'identity-snapshot-sources.ts']) {
      expect(src(name), name + ' has no r46 symbol').not.toContain('ppRd46');
    }
  });

  test('retirement:ts-statements stays strictly below the recorded BEFORE=1265', () => {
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
    expect(total).toBeLessThan(1265);
    expect(total).toBe(14);
  });
});
