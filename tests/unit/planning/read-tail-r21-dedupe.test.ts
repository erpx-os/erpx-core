import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/planning/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const registry = readFileSync(resolve(srcRoot, 'public/read_source.rs'), 'utf8');
const registrySql = (name: string) => { const start = registry.indexOf(`const ${name}: &str`); const body = registry.slice(start, registry.indexOf(';', start)); return (body.match(/"([^"]*)"/g) ?? []).map(p => p.slice(1, -1)).join(''); };

// Verbatim pre-r21 renderings from HEAD, evaluated for the planning_scenario
// target. Byte-identity oracles only, never live query sources: the thin
// wrapper must emit these exactly after folding into the generalized guard.
const VERSION_NO_EXTRA = 'EXISTS(SELECT 1 FROM planning_scenarios WHERE id=? AND company_id=? AND version=?)';

const readOnly = (sql: string) => {
  expect(sql.toUpperCase()).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};

describe('Planning read-tail r21 attachment-target version guard dedupe', () => {
  test('registered guard reproduces the pre-r21 guard byte-identically', () => {
    const noExtra = registrySql('SQL_GUARD_ATTACHMENT_SCENARIO_VERSION');
    expect(noExtra).toBe(VERSION_NO_EXTRA);
    readOnly(noExtra);
  });

  test('wrapper modules are deleted; the registered guard owns the statement', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-attachment-target-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-command-guard-sql.ts'))).toBe(false);
    expect(registrySql('SQL_GUARD_ATTACHMENT_SCENARIO_VERSION')).toBe(VERSION_NO_EXTRA);
  });

  test('the closed target callers now select fixed native guard kinds', () => {
    const planningFacts = readFileSync(resolve(__dirname, '../../../modules/files/server/src/adapters/attachments/native-planning-facts.ts'), 'utf8');
    const op = planningFacts;
    expect(op).toContain('planningScenarioVersionGuard');
    expect(op).toContain('planningScenarioVersionStep');
    expect(op).not.toContain('versionOwners');
    expect(op).not.toContain('planningAttachmentTargetVersionExists');
    expect(op).not.toContain('SELECT ');
    const service = planningFacts;
    expect(service).toContain("'attachments.planning-scenario-version-guard'");
    expect(service).toContain("'attachments.planning-scenario-version-step'");
    expect(service).toContain('[targetId, actor.companyId, version]');
    expect(service).not.toContain('planningAttachmentTargetVersionExists');
    expect(service).not.toContain('SELECT ');
  });

  test('r1-r20 helpers, the single lock statement and native readers stay untouched', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-guard-sql.ts'))).toBe(false);
    expect(readdirSync(resolve(srcRoot, 'adapters'))).not.toContain('planning-guard-sql.ts');
    expect(readdirSync(resolve(srcRoot, 'adapters'))).not.toContain('planning-select-from-sql.ts');
    const purchaseLocks = readFileSync(resolve(__dirname, '../../../modules/manufacturing/server/src/adapters/purchases.ts'), 'utf8');
    expect(purchaseLocks).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources",[],database)');
    expect(purchaseLocks).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources_row_share",[],database)');
    let locks = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) locks += (readFileSync(path, 'utf8').match(/LOCK TABLE/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(locks).toBe(0);
    for (const name of ['scenarios.ts']) {
      const text = src(name);
      expect(text).not.toMatch(/LOCK TABLE|FOR UPDATE|FOR SHARE|pg_advisory/i);
      expect(text).toContain('nativePlanningGuard(');
    }
    expect(src('resources.rs')).toContain('PgPlanningResources');
    for (const entry of readdirSync(resolve(srcRoot, 'adapters'))) {
      if (entry.endsWith('.rs')) {
        const text = readFileSync(resolve(srcRoot, 'adapters', entry), 'utf8');
        expect(text).not.toContain('planningCommandExistsGuard');
        expect(text).not.toContain('planningAttachmentTargetVersionExists');
      }
    }
  });

  test('retirement:ts-statements strictly lowers the r20 BEFORE=18 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    // r22 folded the resource-allocation point lookup into the package fact builder (17 -> 16).
    // r23 folded the resource-calendar point lookup into the single-line projection/FROM builder (16 -> 15).
    // r24 folded the scoped single-row family into that same builder (15 -> 14).
    // r25 folded the scoped branch-list family into the single-line projection/FROM builder (14 -> 13).
    expect(total).toBe(0); // final TS SELECT builder deleted with the *-sql wrappers
    expect(total).toBeLessThan(17);
  });
});
