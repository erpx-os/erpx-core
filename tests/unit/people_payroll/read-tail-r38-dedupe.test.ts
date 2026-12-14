import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const quoted = (literal: string) => JSON.stringify(literal);
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(`${symbol}\\(`,'g')) ?? []).length;

// Retired builder instances now owned by the Rust read registry. Byte-identity oracles only.
// NB: the leave-self-service instance is stored in Rust in quoted-identifier form.
const instances: Array<[string, string]> = [
  ['leave-self-service.ts', "SELECT 'id,name,version,effective_from,effective_to' FROM 'leave_policy_versions' WHERE 'company_id'=?' ORDER BY name,version DESC'"],
  ['flow-settings-facts.ts', "SELECT name title,version,created_by actor,created_at at,'Leave policy' kind FROM leave_policy_versions WHERE company_id=? ORDER BY created_at DESC"],
  ['organization-draft-facts.ts', 'SELECT engagement_id,id,policy_version_id,effective_from,effective_to,version FROM leave_policy_assignments WHERE company_id=? ORDER BY engagement_id,id'],
];

describe('People Payroll read-tail r38 single-predicate-tail dedupe', () => {
  test('the Rust read registry owns one byte-identical read-only literal per former call', () => {
    const reads = src('native_read_sql.rs');
    for (const [, expected] of instances) {
      readOnly(expected);
      expect(reads).toContain(quoted(expected));
    }
  });

  test('each caller keeps no local copy and uses the shared builder', () => {
    const expectedCounts: Record<string, number> = {
      'leave-self-service.ts': 0, 'flow-settings-facts.ts': 0,
      'organization-draft-facts.ts': 0,
    };
    for (const [name, expected] of instances) expect(src(name), name).not.toContain(expected);
    for (const [name, expectedCount] of Object.entries(expectedCounts)) {
      expect(uses(name, 'ppRd38SinglePredTail'), name).toBe(expectedCount);
    }
    expect(src('leave-self-service.ts')).not.toContain('SELECT id,name,version,effective_from,effective_to FROM leave_policy_versions WHERE company_id=? ORDER BY name,version DESC');
  });

  test('lock-bearing reads, native kinds and r36 families stay untouched', () => {
    expect(src('pp-read-tail-r36-sources.ts')).not.toContain('ppRd36TwoPredTail');
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_engagement"');
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_definition"');
    expect(src('payroll-recoveries.ts')).toContain('nativePpLock(PP_LOCK_ADVISORY');
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_adjustment_by_run"');
    expect(src('people-lifecycle.ts')).toContain('nativePpStatement');
  });

  test('worktree SELECT count is strictly lower than the recorded 1351 r37 baseline', () => {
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
    expect(total).toBeLessThan(1351);
    expect(total).toBe(14);
  });
});
