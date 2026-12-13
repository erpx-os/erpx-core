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

// Verbatim pre-r31 guards. Byte-identity oracles only, never live query sources.
const SUM = 'COALESCE((SELECT sum(minutes) FROM planning_resource_allocations WHERE resource_id=? AND work_date=? AND released_at IS NULL),0)';

describe('Planning r31 allocated-minutes sum head retirement', () => {
  test('registered native guards reproduce the retired sum guard byte-for-byte', () => {
    const sum = registrySql('SQL_GUARD_RELEASED_CAPACITY');
    expect(sum).toBe(`${SUM}<=?`);
    expect(registrySql('SQL_GUARD_CAPACITY_RESERVATION')).toBe(`${SUM}+?<=?`);
    expect([SUM].map(sha)).toEqual([
      'b761f6facdf6bf2f5622aa9662c87e388f0170beb45126e16dca8196fbf79b5f',
    ]);
    for (const sql of [SUM]) {
      expect(selectCount(sql)).toBe(1);
      expect(sql.toUpperCase()).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('the replaced SELECT literal is deleted; the TS wrapper is deleted', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-guard-sql.ts'))).toBe(false);
    expect(readdirSync(resolve(srcRoot, 'adapters'))).not.toContain('planning-guard-sql.ts');
    for (const [name, kind] of [['scenarios.ts', 'command-sources.guard-capacity-reservation']] as const)
      expect(src(name)).toContain(kind);
    expect(registry).toContain('resources.guard-released-capacity');
    expect(src('native-planning-read.ts')).not.toContain("'resources.guard-released-capacity'");
    expect(src('resources.rs')).toContain('released_capacity');
  });

  test('retirement:ts-statements drops 9 -> 8', () => {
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
    expect(total).toBeLessThan(9);
  });
});
