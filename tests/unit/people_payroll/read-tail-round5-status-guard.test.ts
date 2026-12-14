import { describe, expect, test } from 'vitest';
import { readdirSync, readFileSync } from 'node:fs';
import { ppRdRound5ExistsByIdAndStatus } from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-round5-sources';
import { PP_RD19_ACTIVE_ENGAGEMENT_EXISTS_SQL } from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r19-sources';

const src = (name: string) => readFileSync(
  new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8',
);

/** The retired r23 posted-run guard now lives in the native guard registry. */
const retiredGuardLiteral = "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=? AND company_id=? AND status='posted')";

describe('People Payroll round-5 by-id/status guard family', () => {
  test('one canonical builder renders both former constants byte-identically', () => {
    expect(ppRdRound5ExistsByIdAndStatus('hr_engagements', 'version', 'active')).toBe(
      "EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND version=? AND status='active')",
    );
    expect(ppRdRound5ExistsByIdAndStatus('hr_payroll_runs', 'company_id', 'posted')).toBe(
      "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=? AND company_id=? AND status='posted')",
    );
    expect(PP_RD19_ACTIVE_ENGAGEMENT_EXISTS_SQL).toBe("EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND version=? AND status='active')");
    const gs = src('native_guard_sql.rs');
    const at = gs.indexOf(`condition: "${retiredGuardLiteral}"`);
    expect(at).toBeGreaterThanOrEqual(0);
    expect(gs.slice(at, at + retiredGuardLiteral.length + 120)).toContain('bind_count: 2,');
    for (const sql of [PP_RD19_ACTIVE_ENGAGEMENT_EXISTS_SQL, retiredGuardLiteral]) {
      expect((sql.match(/\?/g) ?? []).length).toBe(2);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('the r19 constant still delegates while the retired r23 guard moved to the native registry', () => {
    expect(src('pp-read-tail-r19-sources.ts')).toContain("from './pp-read-tail-round5-sources'");
    expect(src('pp-read-tail-r19-sources.ts')).toContain("ppRdRound5ExistsByIdAndStatus('hr_engagements', 'version', 'active')");
    const r23 = src('pp-read-tail-r23-sources.ts');
    expect(r23).not.toContain("from './pp-read-tail-round5-sources'");
    expect(r23).not.toContain('PP_RD23_POSTED_PAYROLL_RUN_GUARD');
    for (const name of ['people-evaluation.ts', 'expense-routing.ts']) {
      expect(src(name)).toContain('PP_RD19_ACTIVE_ENGAGEMENT_EXISTS_SQL');
    }
    expect(src('people-payroll.ts')).toContain('"pp_guard_posted_payroll_run"');
    const canonical = src('pp-read-tail-round5-sources.ts');
    expect((canonical.match(/export const /g) ?? []).length).toBe(1);
    expect((canonical.match(/SELECT /g) ?? []).length).toBe(0);
    expect(canonical).not.toContain('@erpx/server-');
  });

  test('the fold lowers the owner SELECT count below 1142', () => {
    const root = new URL('../../../modules/people-payroll/server/src/', import.meta.url);
    const files: URL[] = [];
    const walk = (dir: URL) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = new URL(entry.name + (entry.isDirectory() ? '/' : ''), dir);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) files.push(path);
      }
    };
    walk(root);
    const total = files.reduce((n, path) => n + (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length, 0);
    expect(total).toBeLessThan(1142);
    expect(total).toBeLessThanOrEqual(1141);
  });
});