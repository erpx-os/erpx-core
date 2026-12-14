import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const adapters = resolve(__dirname, '../../../modules/talent/server/src/adapters');
const src = (name: string) => readFileSync(resolve(adapters, name), 'utf8');

// Cross-owner dynamic builders stay in TypeScript because their inputs are
// owner-owned fragments or environment-dependent predicates. This round keeps
// them intact while the fixed application projections move to the native
// registry. The attachment-read jsonb sibling builders retired with their
// sole caller: the hired-people subquery was a fixed const, so both target
// variants are now fixed native plans. The metric-purchases builder retired
// the same way: talentMetricSource composed SQL no caller executed (both
// exec callers run native RD_EXEC_* kinds and read only source.args), so the
// purchase predicate and clock composition now live only in the registry.
const RETAINED: Array<[string, string]> = [];

describe('Talent read-tail r39 straggler projection-head family', () => {
  test('retains only the genuine cross-owner dynamic builders', () => {
    for (const [name, anchor] of RETAINED) {
      const text = src(name);
      expect(text, `${name}:${anchor}`).toContain(anchor);
      expect(text, name).toContain('selectProjection(');
      expect(text, name).toMatch(/from ['"]\.\/talent-read-tail-r37-sources['"]/);
    }
    expect(existsSync(resolve(adapters, 'metric-purchases.ts'))).toBe(false);
    expect(src('native-metric-gate.ts')).not.toContain('purchasedCapabilityPredicate');
    expect(src('native-metric-gate.ts')).not.toContain('selectProjection(');
    expect(src('native_talent_read_sql.rs')).toContain("SELECT talent_metric_owned.* FROM (SELECT * FROM talent_requisitions) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=talent_metric_owned.company_id");
    expect(src('attachment-read-sources.ts')).not.toContain('existsSourceWitness(');
    expect(src('attachment-read-sources.ts')).not.toContain('jsonbAgg');
    expect(src('attachment-read-sources.ts')).not.toContain('EXISTS(SELECT 1 FROM talent_offers selected');
    expect(src('attachment-read-sources.ts')).toContain("'talent_rd_attachment_read_candidate'");
    expect(src('attachment-read-sources.ts')).toContain("'talent_rd_attachment_read_offer'");
    expect(src('native_talent_read_sql.rs')).toContain('EXISTS(SELECT 1 FROM talent_offers selected JOIN talent_applications a ON a.id=selected.application_id AND a.company_id=selected.company_id WHERE selected.id=? AND selected.company_id=c.company_id AND a.candidate_id=c.id)');
    // The closed current-actor scope variants moved to the native registry.
    expect(src('attachment-read.ts')).toContain('nativeTalentActorScopeExists(database,actor)');
    expect(src('attachment-read.ts')).not.toContain('currentScope.where');
    expect(src('native-talent-scope.ts')).toContain('talent_rd_workforce_actor_scope_base');
    expect(src('native-talent-scope.ts')).toContain('talent_rd_workforce_actor_scope_authority');
    expect(src('native-talent-scope.ts')).toContain('talent_rd_workforce_actor_scope_hr');
    expect(src('native-talent-scope.ts')).toContain('talent_rd_workforce_actor_scope_authority_hr');
  });

  test('talent workspace reads now plan fixed projections natively', () => {
    // adapters/talent.ts retired with the talentWork stub: the
    // workspace/work kinds live only in the native registry (r35 pins
    // the same absence).
    expect(existsSync(resolve(adapters, 'talent.ts'))).toBe(false);
    const rust = src('native_talent_read_sql.rs');
    expect(rust).toContain('pub const RD_WORKSPACE_APPLICATIONS: &str = "talent_rd_workspace_applications"');
    expect(rust).toContain('pub const RD_WORK_APPLICATIONS: &str = "talent_rd_work_applications"');
    expect(rust).toContain('pub const RD_RECRUITER_REFERENCES: &str = "talent_rd_recruiter_references"');
  });

  test('no universal head remains, native locks and owner boundary stay in place', () => {
    expect(existsSync(resolve(adapters, 'talent-read-tail-r37-sources.ts'))).toBe(false);
    expect(existsSync(resolve(adapters, 'talent-scope-sql.ts'))).toBe(false);
    expect(src('attachment-read-sources.ts')).toContain('talent_rd_attachment_source_locks');
    expect(src('attachment-purchases.ts')).toContain('talent_rd_assignment_share_lock');
    expect(readFileSync(resolve(__dirname, '../../../modules/people-payroll/server/src/adapters/people-handoffs.ts'), 'utf8')).toContain('talent_rd_consume_hire_candidate_lock');
    expect(src('native-talent-read.ts')).toContain('nativeTalentReadFirst');
    expect(existsSync(resolve(adapters, 'talent-read-tail-r36-sources.ts'))).toBe(false);
    expect(src('package-obligations.ts')).toContain('talent_rd_package_obligation_locks');
  });

  test('lowers the talent owner SELECT KPI from BEFORE=27 to 0', () => {
    const files: string[] = [];
    const walk = (d: string) => {
      for (const e of readdirSync(d, { withFileTypes: true }) as Dirent[]) {
        const p = resolve(d, e.name);
        if (e.isDirectory()) walk(p);
        else if (e.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(resolve(__dirname, '../../../modules/talent/server/src'));
    const contents = files.map((f) => readFileSync(f, 'utf8'));
    const matchCount = (re: RegExp) => contents.reduce((n, text) => n + (text.match(re) ?? []).length, 0);
    const splitCount = contents.reduce((n, text) => n + text.split('SELECT ').length - 1, 0);
    for (const count of [matchCount(/SELECT/g), matchCount(/\bSELECT\b/g), splitCount]) {
      expect(count).toBe(0);
      expect(count).toBeLessThan(27);
    }
  });
});
