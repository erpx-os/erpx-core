import { describe, expect, test } from 'vitest';
import { readdirSync, readFileSync } from 'node:fs';

const src = (name: string) => readFileSync(
  new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8',
);

/** The retired r22/r23 guards now live in the native guard registry. Byte-identity oracles only. */
const engagementGuardLiteral = 'EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND company_id=? AND version=?)';
const retiredGuardLiteral = 'EXISTS(SELECT 1 FROM hr_evaluation_assessments WHERE id=? AND version=? AND status=?)';

describe('People Payroll round-3 by-id/two-predicate exists family', () => {
  test('both former constants are owned byte-identically by the native guard registry', () => {
    const gs = src('native_guard_sql.rs');
    for (const literal of [engagementGuardLiteral, retiredGuardLiteral]) {
      const at = gs.indexOf(`condition: "${literal}"`);
      expect(at, literal).toBeGreaterThanOrEqual(0);
      expect(gs.slice(at, at + literal.length + 120)).toContain('bind_count: 3,');
      expect((literal.match(/\?/g) ?? []).length).toBe(3);
      expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('the r22 module no longer delegates and the retired builder is gone', () => {
    expect(src('pp-read-tail-r22-sources.ts')).not.toContain("from './pp-read-tail-round3-sources'");
    expect(src('pp-read-tail-r22-sources.ts')).not.toContain('PP_RD22_ENGAGEMENT_VERSION_GUARD');
    const r23 = src('pp-read-tail-r23-sources.ts');
    expect(r23).not.toContain("from './pp-read-tail-round3-sources'");
    expect(r23).not.toContain('PP_RD23_EVAL_ASSESSMENT_VERSION_GUARD');
    expect(src('people-evaluation.ts')).toContain('"pp_guard_eval_assessment_version_status"');
  });

  test('the fold lowers the owner SELECT count below 1145', () => {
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
    expect(total).toBeLessThan(1145);
    expect(total).toBeLessThanOrEqual(1144);
  });
});
