import { describe, expect, test } from 'vitest';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/planning/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const registry = readFileSync(resolve(srcRoot, 'public/read_source.rs'), 'utf8');
const registrySql = (name: string) => { const start = registry.indexOf(`const ${name}: &str`); const body = registry.slice(start, registry.indexOf(';', start)); return (body.match(/"([^"]*)"/g) ?? []).map(p => p.slice(1, -1)).join(''); };
const sha = (text: string) => createHash('sha256').update(text).digest('hex');

// Verbatim pre-r30 EXISTS guards. Byte-identity oracles only, never live sources.
const COMPARISON = 'EXISTS(SELECT 1 FROM planning_scenarios WHERE id=? AND company_id=? AND branch_id=? AND specification_id=? AND version=?)';
const UNRELEASED = "EXISTS(SELECT 1 FROM planning_scenarios WHERE id=? AND company_id=? AND version=? AND status='calculated')";
const INDEPENDENT = "EXISTS(SELECT 1 FROM planning_recommendations WHERE id=? AND version=? AND status='proposed' AND created_by<>?)";
const RESOURCE = "EXISTS(SELECT 1 FROM production_resources WHERE id=? AND company_id=? AND status='active' AND (?::text IS NULL OR branch_id=?))";

describe('Planning r30 command-guard EXISTS head retirement', () => {
  test('registered native guards reproduce every retired EXISTS guard byte-for-byte', () => {
    const guards = [
      registrySql('SQL_GUARD_COMPARISON'),
      registrySql('SQL_GUARD_UNRELEASED_SCENARIO'),
      registrySql('SQL_GUARD_INDEPENDENT_RECOMMENDATION'),
      registrySql('SQL_GUARD_ROUTING_RESOURCE'),
    ];
    expect(guards).toEqual([COMPARISON, UNRELEASED, INDEPENDENT, RESOURCE]);
    expect(guards.map(sha)).toEqual([
      '3c5bbfc5e330952166087198a82d651f7b389dade5bd91a6b867726d512e3845',
      'fc0b624b23a008d245082eb00794959846595dd1bdd03eb9b4a419f41aa443f3',
      '659f4e8917eb7f3e8f5417dfc8d2a6b248ea70bba024ae533f8407c9f7255f66',
      '4520956e7550a538ed28fe0fcebd5d59591daac330f750f2507ce6e00f72d4e4',
    ]);
    for (const sql of guards) {
      expect(selectCount(sql)).toBe(1);
      expect(sql.startsWith('EXISTS(')).toBe(true);
      expect(sql.toUpperCase()).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('the replaced EXISTS literal is deleted; wrapper modules are deleted and call sites are native', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-command-guard-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-guard-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-attachment-target-sql.ts'))).toBe(false);
    expect(src('scenarios.ts')).toContain('nativePlanningGuard(');
  });

  test('retirement:ts-statements drops 10 -> 9', () => {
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
    expect(total).toBeLessThan(10);
  });
});
