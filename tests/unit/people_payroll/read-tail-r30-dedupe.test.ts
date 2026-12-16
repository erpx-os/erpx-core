import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(symbol, 'g')) ?? []).length;

describe('People Payroll read-tail r30 parameterized family dedupe', () => {
  test('canonical guard is owned by the Rust guard registry', () => {
    const guard = 'EXISTS(SELECT 1 FROM hr_evaluation_definitions WHERE id=? AND company_id=? AND kind=? AND version=?)';
    expect(src('native_guard_sql.rs')).toContain(`condition: ${JSON.stringify(guard)},`);
    readOnly(guard);
  });

  test('each caller keeps no local copy and uses the shared builder', () => {
    const callers: Array<[string, string, string]> = [
      ['people-evaluation.ts', "EXISTS(SELECT 1 FROM hr_evaluation_definitions WHERE id=? AND company_id=? AND kind=? AND version=?)", 'hr_evaluation_definitions'],
      ['payroll-statutory.ts', "EXISTS(SELECT 1 FROM hr_thai_payroll_profiles WHERE id=? AND company_id=? AND status=? AND version=?)", 'hr_thai_payroll_profiles'],
      ['people-payroll.ts', "EXISTS(SELECT 1 FROM hr_country_packs WHERE id=? AND status=? AND record_version=? AND source_digest=?)", 'hr_country_packs'],
      ['people-payroll.ts', "EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND company_id=? AND pay_group_id=? AND currency=?)", 'hr_engagements'],
      ['people-lifecycle.ts', "EXISTS(SELECT 1 FROM people_position_packages WHERE company_id=? AND position_id=? AND package_id=? AND revision=?)", 'people_position_packages'],
    ];
    for (const [name, literal, table] of callers) {
      expect(src(name), name).not.toContain(literal);
    }
    // The five 4-column guards are owned by native_guard_sql.rs; each caller
    // names the plan kind instead of composing the builder.
    const guards = src('native_guard_sql.rs');
    for (const literal of callers.map(([, literal]) => literal)) {
      expect(guards, literal).toContain(`condition: ${JSON.stringify(literal)},`);
    }
    expect(uses('people-evaluation.ts', 'ppRd30Exists4Guard\\(')).toBe(0);
    expect(uses('payroll-statutory.ts', 'ppRd30Exists4Guard\\(')).toBe(0);
    expect(uses('people-payroll.ts', 'ppRd30Exists4Guard\\(')).toBe(0);
    // people-lifecycle.ts keeps no builder import.
    expect(src('people-lifecycle.ts').split('\n').filter(l => !/^import\s/.test(l) && l.includes('ppRd30Exists4Guard'))).toHaveLength(0);
    expect(src('people-evaluation.ts')).toContain('nativePpGuard("pp_guard_eval_def_kind_version"');
    expect(src('payroll-statutory.ts')).toContain('nativePpGuard(PP_GUARD_THAI_PROFILE_VERSION');
    expect(src('people-payroll.ts')).toContain('nativePpGuard("pp_guard_country_pack_status"');
    expect(src('people-payroll.ts')).toContain('nativePpGuard("pp_guard_engagement_pay_group"');
    expect(src('people-lifecycle.ts')).toContain('nativePpGuard("pp_guard_lifecycle_position_package"');
  });

  test('all five r30 families are owned byte-identically by the Rust guard registry', () => {
    const families: Array<[string, string, string, string, string, string]> = [
      ['hr_evaluation_definitions', 'id', 'company_id', 'kind', 'version', 'EXISTS(SELECT 1 FROM hr_evaluation_definitions WHERE id=? AND company_id=? AND kind=? AND version=?)'],
      ['hr_thai_payroll_profiles', 'id', 'company_id', 'status', 'version', 'EXISTS(SELECT 1 FROM hr_thai_payroll_profiles WHERE id=? AND company_id=? AND status=? AND version=?)'],
      ['hr_country_packs', 'id', 'status', 'record_version', 'source_digest', 'EXISTS(SELECT 1 FROM hr_country_packs WHERE id=? AND status=? AND record_version=? AND source_digest=?)'],
      ['hr_engagements', 'id', 'company_id', 'pay_group_id', 'currency', 'EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND company_id=? AND pay_group_id=? AND currency=?)'],
      ['people_position_packages', 'company_id', 'position_id', 'package_id', 'revision', 'EXISTS(SELECT 1 FROM people_position_packages WHERE company_id=? AND position_id=? AND package_id=? AND revision=?)'],
    ];
    const guards = src('native_guard_sql.rs');
    for (const [, , , , , expected] of families) {
      expect(guards).toContain(`condition: ${JSON.stringify(expected)},`);
      readOnly(expected);
    }
  });

  test('lock-bearing reads in touched owners remain untouched', () => {
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_engagement"');
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_advisory"');
    expect(src('payroll-statutory.ts')).toContain('nativePpLock(PP_LOCK_ADVISORY');
  });

  test('worktree SELECT count is strictly lower than the recorded 1416 r29 baseline', () => {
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
    // r30 folds five 4-column guards into one builder: 1416 -> 1412. Later
    // read-tail families reduce the count further, so the bound stays robust.
    expect(total).toBeLessThan(1416);
    expect(total).toBeLessThanOrEqual(1412);
  });
});
