import { describe, expect, test } from 'vitest';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/planning/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const sha = (text: string) => createHash('sha256').update(text).digest('hex');
const norm = (text: string) => text.replace(/\s+/g, ' ').trim();

// Native precedent (r26 pin): the scoped oracle is the registered Rust
// statement, not a TS builder. Byte-identity oracles only, never live sources.
const registry = readFileSync(resolve(srcRoot, 'public/read_source.rs'), 'utf8');
const registrySql = (name: string) => {
  const start = registry.indexOf(`const ${name}: &str`);
  const body = registry.slice(start, registry.indexOf(';', start));
  return (body.match(/"([^"]*)"/g) ?? []).map(p => p.slice(1, -1)).join('');
};
const SPEC = 'JOIN manufacturing_specifications s ON s.id=p.specification_id';
const CALENDAR = 'SELECT version FROM production_resource_calendar WHERE resource_id=? AND work_date=?';
const SCOPED = `SELECT p.*,s.name specification_name FROM planning_scenarios p ${SPEC} WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) ORDER BY p.updated_at DESC`;
const OPERATIONS = norm('SELECT o.*,r.version resource_version,r.status,r.daily_minutes,r.work_weekdays_json,r.branch_id FROM manufacturing_specification_operations o JOIN production_resources r ON r.id=o.resource_id\n        WHERE o.specification_id=? AND r.company_id=? ORDER BY o.ordinal');

describe('Planning r28 calendar/guard SELECT head retirement', () => {
  test('registered native statements reproduce every retired statement', () => {
    const calendarGuard = registrySql('SQL_GUARD_CALENDAR_VERSION');
    const scoped = registrySql('SQL_SCENARIOS');
    const operations = registrySql('SQL_CAPACITY_OPERATIONS');
    expect(calendarGuard).toBe(`COALESCE((${CALENDAR}),0)=?`);
    expect(scoped).toBe(SCOPED);
    // The capacity read folds the former newline/indent before WHERE into the
    // generalized builder's single space; only whitespace changes.
    expect(norm(operations)).toBe(OPERATIONS);
    expect([CALENDAR, scoped, norm(operations)].map(sha)).toEqual([
      'a4a18aec1fbf256f0c88041e6dfd187c1a2b4c0286dce04e45e875249fd11678',
      '4b3111b7460f0865154d54119e0634c4909299eafa8b15638f6cb56342eebd9e',
      '8174303913dc27c2c4a59a12a2b93d4406fd7a6171201cbbea7fc645a56f5e30',
    ]);
    for (const sql of [CALENDAR, scoped, operations]) {
      expect(selectCount(sql)).toBe(1);
      expect(sql.toUpperCase()).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('the retired head, scoped-list helper and calendar wrapper are deleted', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-select-columns-sql.ts'))).toBe(false);
    expect(readdirSync(resolve(srcRoot, 'adapters'))).not.toContain('planning-select-columns-sql.ts');
    expect(existsSync(resolve(srcRoot, 'adapters/planning-scoped-list-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-calendar-source-sql.ts'))).toBe(false);
    expect(readdirSync(resolve(srcRoot, 'adapters'))).not.toContain('planning-calendar-source-sql.ts');
    expect(src('capacity.ts')).toContain('"capacity.operations"');
    expect(src('capacity.ts')).not.toContain('planningSelectColumnsFrom');
  });

  test('transaction-bound guards keep their exact predicates on the caller connection', () => {
    const resources = src('resources.rs');
    expect(registry).toContain('resources.guard-calendar-version');
    expect(resources).toContain('PgPlanningResources');
    expect(src('scenarios.ts')).toContain('function planningContextGuards(');
    expect(existsSync(resolve(srcRoot, 'adapters/planning-guard-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-command-guard-sql.ts'))).toBe(false);
    expect(src('native-planning-read.ts')).not.toContain('PLANNING_GUARD_CALENDAR_VERSION'); expect(src('native-planning-read.ts')).not.toContain("'resources.guard-calendar-version'");
  });

  test('retirement:ts-statements drops 12 -> 11', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBe(0); // final TS SELECT builder deleted with the *-sql wrappers
    expect(total).toBeLessThan(12);
  });
});
