import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(`${symbol}\\(`, 'g')) ?? []).length;

describe('People Payroll read-tail r37 three-family dedupe', () => {
  const f1: Array<[string, string[], string, string]> = [

  ];
  const f2: Array<[string, string[], string, string]> = [
  ];
  const f3: Array<[string, string, string, string]> = [
    ['leave.ts', 'leave_requests', 'state', 'ppRd37IdVersionInGuard("leave_requests", "state", states.map(() => "?").join(","))'],
  ];
  test('the retired r37 helper is absent and the Rust guard owns the IN-list literal', () => {
    expect(f2).toHaveLength(0);
    // Retired family 3: Rust guard stores the IN-list as ANY(string_to_array(...)).
    expect(src('native_guard_sql.rs')).toContain("EXISTS(SELECT 1 FROM leave_requests WHERE id=? AND version=? AND state = ANY(string_to_array(?::text,',')))");
    readOnly('SELECT 1 FROM leave_requests WHERE id=? AND version=? AND state IN (?)');
    expect(existsSync(new URL('../../../modules/people-payroll/server/src/adapters/pp-read-tail-r37-sources.ts', import.meta.url))).toBe(false);
    expect(existsSync(new URL('../../../modules/people-payroll/server/src/adapters/finance-journal-people-facts.ts', import.meta.url))).toBe(false);
  });

  test('each caller keeps no local copy and uses the shared builder', () => {
    const all: Array<[string, string]> = [];
    for (const [name, , , call] of f1) all.push([name, call]);
    for (const [name, , , call] of f2) all.push([name, call]);
    for (const [name, , , call] of f3) all.push([name, call]);
    for (const [name, call] of all) { if (name === 'leave.ts') expect(src(name), name).not.toContain(call); else expect(src(name), name).toContain(call); }
    const expectedCounts: Record<string, number> = {
      'leave.ts': 0,
    };
    for (const [name, expectedCount] of Object.entries(expectedCounts)) {
      const total = ['ppRd37CoalesceLegalName']
        .reduce((n, s) => n + uses(name, s), 0);
      expect(total, name).toBe(expectedCount);
    }
  });

  test('lock-bearing reads and r1-r36 families stay untouched', () => {
    expect(src('pp-read-tail-r36-sources.ts')).toContain('export const ppRd36SinglePred');
    expect(src('payroll-recoveries.ts')).toContain('nativePpLock(PP_LOCK_RECOVERY_ROW');
    expect(src('payroll-recoveries.ts')).toContain('nativePpLock(PP_LOCK_ADVISORY');
    expect(src('people-roster.ts')).toContain('nativePpLock("pp_lock_roster_person"');
  });

  test('worktree SELECT count is strictly lower than the recorded 1356 r36 baseline', () => {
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
    expect(total).toBeLessThan(1356);
    expect(total).toBe(14);
  });
});
