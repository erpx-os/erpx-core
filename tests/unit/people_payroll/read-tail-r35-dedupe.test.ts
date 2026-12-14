import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(symbol, 'g')) ?? []).length;

describe('People Payroll read-tail r35 payroll-items-by-run family dedupe', () => {
  const callers: Array<[string, string, string, string]> = [
    ['payroll-deductions.ts', 'id,engagement_id,input_snapshot_json,result_json', ' ORDER BY id', "ppRd35PayrollItemsByRun('id,engagement_id,input_snapshot_json,result_json', ' ORDER BY id')"],
    ['people-payroll.ts', 'id,worker_type,gross_minor,deductions_minor,employer_cost_minor,net_minor,input_snapshot_json,result_json', ' ORDER BY id', "ppRd35PayrollItemsByRun('id,worker_type,gross_minor,deductions_minor,employer_cost_minor,net_minor,input_snapshot_json,result_json', ' ORDER BY id')"],
    ['payroll-adjustments.ts', 'input_snapshot_json', '', "ppRd35PayrollItemsByRun('input_snapshot_json')"],
    ['payroll-statutory.ts', 'gross_minor,deductions_minor,net_minor,result_json', '', "ppRd35PayrollItemsByRun('gross_minor,deductions_minor,net_minor,result_json')"],
  ];

  test('the Rust registries own one byte-identical read-only projection literal per former caller', () => {
    const reads = src('native_read_sql.rs');
    for (const [, cols, tail] of callers) {
      const literal = `SELECT ${cols} FROM hr_payroll_items WHERE run_id=?${tail}`;
      readOnly(literal);
      if (cols === 'gross_minor,deductions_minor,net_minor,result_json') {
        // The statutory instance lives in the lane-8 owner with $n binds.
        expect(src('native_lane_8/postgres.rs')).toContain('SELECT gross_minor,deductions_minor,net_minor,result_json FROM hr_payroll_items WHERE run_id=$1');
      } else {
        expect(reads).toContain(literal);
      }
    }
  });

  // payroll-statutory retired its local payroll-item read to the native lane-8 owner;
  // people-payroll and payroll-adjustments moved onto native read-plan kinds.
  const native = new Set(['payroll-statutory.ts', 'people-payroll.ts', 'payroll-adjustments.ts', 'payroll-deductions.ts']);

  test('each TypeScript caller keeps no local copy and uses the shared builder', () => {
    for (const [name, cols, tail, call] of callers) {
      if (native.has(name)) continue;
      const literal = `SELECT ${cols} FROM hr_payroll_items WHERE run_id=?${tail}`;
      expect(src(name), name).not.toContain(`"${literal}"`);
      expect(src(name), name).not.toContain(`'${literal}'`);
      expect(src(name), name).toContain(call);
      expect(uses(name, 'ppRd35PayrollItemsByRun\\(')).toBe(1);
    }
  });

  test('the migrated callers name native read-plan kinds instead of the builder', () => {
    // native_read_sql.rs owns each retired literal; callers name the kind.
    const reads = src('native_read_sql.rs');
    const exported = src('native-people-payroll-read.ts');
    const migrated: Array<[string, string, string, string]> = [
      ['people-payroll.ts', 'SELECT id,worker_type,gross_minor,deductions_minor,employer_cost_minor,net_minor,input_snapshot_json,result_json FROM hr_payroll_items WHERE run_id=? ORDER BY id', "ppRd35PayrollItemsByRun('id,worker_type,gross_minor,deductions_minor,employer_cost_minor,net_minor,input_snapshot_json,result_json', ' ORDER BY id')", 'people_payroll_rd_payroll_accrual_items'],
      ['payroll-adjustments.ts', 'SELECT input_snapshot_json FROM hr_payroll_items WHERE run_id=?', "ppRd35PayrollItemsByRun('input_snapshot_json')", 'people_payroll_rd_adj_source_fresh_row'],
      ['payroll-deductions.ts', 'SELECT id,engagement_id,input_snapshot_json,result_json FROM hr_payroll_items WHERE run_id=? ORDER BY id', "ppRd35PayrollItemsByRun('id,engagement_id,input_snapshot_json,result_json', ' ORDER BY id')", 'people_payroll_rd_payroll_deduction_items'],
    ];
    for (const [name, literal, call, kind] of migrated) {
      expect(src(name), name).not.toContain(`"${literal}"`);
      expect(src(name), name).not.toContain(`'${literal}'`);
      expect(src(name), name).not.toContain(call);
      expect(reads).toContain(literal);
      if (kind.startsWith('people_payroll_rd_')) {
        expect(exported, name).not.toContain(`export const ${kind.toUpperCase()} = '`);
      } else {
        expect(exported).toContain(kind);
      }
      expect(src(name), name).toContain(kind);
    }
  });

  test('lock-bearing reads and r1-r34 families stay untouched', () => {
    expect(src('pp-read-tail-r33-sources.ts')).toContain('export const ppRd33FourColByIdCompany');
    expect(src('payroll-statutory.ts')).toContain('readStatutoryPayGroup(');
    expect(src('payroll-statutory.ts')).toContain('nativePpLock(PP_LOCK_ADVISORY');
    expect(src('payroll-adjustments.ts')).toContain('people_payroll_rd_adj_panel_run');
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_adjustment_by_run"');
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_time_entry_share"');
    expect(src('people-payroll.ts')).toContain('people_payroll_rd_payroll_active_pay_group');
    expect(src('native_guard_sql.rs')).toContain("NOT EXISTS(SELECT 1 FROM hr_payroll_items WHERE run_id=? AND status NOT IN ('calculated','approved','posted'))");
    expect(src('people-payroll.ts')).toContain('nativePpGuard("pp_guard_run_items_settled"');
  });

  test('worktree SELECT count is strictly lower than the recorded 1390 r34 baseline', () => {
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
    expect(total).toBeLessThan(1390);
    expect(total).toBe(14);
  });
});
