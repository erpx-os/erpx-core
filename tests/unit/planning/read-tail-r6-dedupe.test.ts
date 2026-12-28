import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/planning/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const registry = readFileSync(resolve(srcRoot, 'public/read_source.rs'), 'utf8');
const registrySql = (name: string) => { const start = registry.indexOf(`const ${name}: &str`); const body = registry.slice(start, registry.indexOf(';', start)); return (body.match(/"([^"]*)"/g) ?? []).map(p => p.slice(1, -1)).join(''); };

// Verbatim pre-dedupe renderings from HEAD, evaluated for the planning_scenario
// target. Byte-identity oracles only, never live query sources.
const ROW_OPERATIONAL = 'SELECT company_id,branch_id branch_id,NULL::text department_id,version FROM planning_scenarios WHERE id=? AND company_id=?';
const ROW_POLICY = 'SELECT company_id,branch_id AS branch_id,NULL AS department_id,version AS version FROM planning_scenarios WHERE id=? AND company_id=?';
const VERSION_NO_EXTRA = 'EXISTS(SELECT 1 FROM planning_scenarios WHERE id=? AND company_id=? AND version=?)';

const readOnly = (sql: string) => {
  expect(sql.toUpperCase()).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};

describe('Planning read-tail r6 parameterized attachment-target family', () => {
  test('target-row builders are now the registered native statements', () => {
    expect(registrySql('SQL_ATTACHMENT_SCENARIO_OPERATIONAL')).toBe(ROW_OPERATIONAL);
    expect(registrySql('SQL_ATTACHMENT_SCENARIO_DESCRIPTOR')).toBe(ROW_POLICY);
    [ROW_OPERATIONAL, ROW_POLICY].forEach(readOnly);
  });

  test('target-version guard is now the registered native guard', () => {
    expect(registrySql('SQL_GUARD_ATTACHMENT_SCENARIO_VERSION')).toBe(VERSION_NO_EXTRA);
    [VERSION_NO_EXTRA].forEach(readOnly);
  });

  test('every former site selects a fixed native kind and keeps its binds', () => {
    const planningFacts = readFileSync(resolve(__dirname, '../../../modules/files/server/src/adapters/attachments/native-planning-facts.ts'), 'utf8');
    const op = planningFacts;
    expect(op).toContain('"attachments.planning-scenario-operational"');
    expect(op).not.toContain('planningAttachmentTarget');
    expect(op).not.toContain('SELECT ');
    expect(op).toContain('[facts.targetId, facts.companyId]');

    const policy = planningFacts;
    expect(policy).toContain('"attachments.planning-scenario-descriptor"');
    expect(policy).not.toContain('planningAttachmentTarget');
    expect(policy).not.toContain('SELECT ');
    expect(policy).toContain('[facts.targetId, facts.companyId]');

    const service = planningFacts;
    expect(service).toContain("'attachments.planning-scenario-version-guard'");
    expect(service).toContain("'attachments.planning-scenario-version-step'");
    expect(service).not.toContain('planningAttachmentTarget');
    expect(service).not.toContain('SELECT ');
    expect(service).toContain('[targetId, actor.companyId, version]');
  });

  test('r4/r5 helpers and all lock statements stay untouched', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-guard-sql.ts'))).toBe(false);
    expect(src('native-planning-read.ts')).toContain('resources.guard-resource-version');
    expect(src('native-planning-read.ts')).not.toContain('resources.guard-calendar-version');
    const purchaseLocks = readFileSync(resolve(__dirname, '../../../modules/manufacturing/server/src/adapters/purchases.ts'), 'utf8');
    expect(purchaseLocks).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources",[],database)');
    expect(purchaseLocks).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources_row_share",[],database)');
  });

  test('shared TS target module is deleted; native kinds own the statements', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-attachment-target-sql.ts'))).toBe(false);
    expect(registrySql('SQL_ATTACHMENT_SCENARIO_DESCRIPTOR')).toBe(ROW_POLICY);
  });

  test('retirement:ts-statements stays strictly below the r6 BEFORE=39 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(39);
    expect(total).toBeLessThanOrEqual(37);
  });
});
