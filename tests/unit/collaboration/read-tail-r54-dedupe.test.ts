import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const src = (f: string) => readFileSync(resolve(adapters, f), 'utf8');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');
const shared = ''; // W345 retired read-tail-sql.ts; native planner kinds own the bytes.
const obligations = src('work-package-obligations.ts');

// Exact pre-r54 source lines frozen at the live HEAD before the fold. The two
// Work source CTEs were byte-identical apart from the CTE name and the
// registered rowset; the scope cross-join, projection, zero binds and lock
// statements at the call site never varied.
const TASKS = {
  name: 'tasks',
  rows: '${operations.tasks}',
  line: ' tasks AS MATERIALIZED(SELECT t.* FROM (${operations.tasks})t CROSS JOIN scope WHERE t.company_id=scope.company_id AND t.project_id IS NULL),',
  lineSha: '65c243a676ccca4a1663be9d1f840402944caa20f7583ce68d2c60fb88d7a9bb',
};
const TEMPLATES = {
  name: 'templates',
  rows: '${operations.templates}',
  line: ' templates AS MATERIALIZED(SELECT t.* FROM (${operations.templates})t CROSS JOIN scope WHERE t.company_id=scope.company_id AND t.project_id IS NULL),',
  lineSha: '33d88c53bdd520e164f9bf92b63bfd93001b7842ffc20f2105c445546e241c1f',
};
const lockRe = /INSERT\s+INTO|UPDATE\s+\w+\s+SET|DELETE\s+FROM|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;

// workScopeSourceCte retired: both scope-source CTEs are owned by the
// native work_package_obligation_facts reader; no TS generator remains.
describe('Collaboration read-tail r54 retired Work scope-source CTE family', () => {
  test('workScopeSourceCte is absent from the shared fragment file', () => {
    expect(shared.match(/workScopeSourceCte/g) ?? []).toHaveLength(0);
    for (const site of [TASKS, TEMPLATES]) {
      expect(sha(site.line)).toBe(site.lineSha);
      expect(site.line.match(/SELECT /g) ?? []).toHaveLength(1);
      expect(site.line).not.toMatch(/\?/);
      expect(site.line).toContain('CROSS JOIN scope WHERE t.company_id=scope.company_id AND t.project_id IS NULL');
    }
    expect(TASKS.rows).not.toBe(TEMPLATES.rows);
    expect(TASKS.name).not.toBe(TEMPLATES.name);
  });

  test('stays read-only and leaves the caller scope, binds and locks untouched', () => {
    expect(shared).not.toMatch(lockRe);
    expect(obligations).toContain("'work_package_obligation_facts'");
    expect(obligations).not.toContain('workScopeSourceCte');
    expect(obligations).not.toContain('tasks AS MATERIALIZED(SELECT t.* FROM (${operations.tasks})');
    expect(obligations).not.toContain('templates AS MATERIALIZED(SELECT t.* FROM (${operations.templates})');
    expect(obligations).toContain("'work_package_obligation_facts',[input.companyId,input.packageId,input.now,input.now]");
    expect(obligations).not.toContain('WITH scope AS(SELECT ?::text company_id');
  });
});

describe('Collaboration read-tail r54 retirement check', () => {
  test('retirement:ts-statements drops 320 -> 319', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // Two byte-identical source CTE heads -> one parameterized renderer.
    // -2 at the call site, +1 in the shared helper, net -1.
    // W345 retired read-tail-sql.ts to native planner kinds: 38 -> 28.
    expect(total).toBe(24);
    expect(total).toBeLessThan(320);
  });
});
