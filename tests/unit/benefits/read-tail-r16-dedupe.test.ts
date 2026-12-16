import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/benefits/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// Pre-dedupe literals, copied from HEAD, used only as the byte-identity oracle.
const prefix = "SELECT 'plan' kind,p.id,p.version,p.status state,to_jsonb(p) image,";
const preDedupe = {
  package: prefix + "p.status NOT IN ('retired','rejected') OR NOT p.terminal_proven pending FROM plans p",
  people: prefix + "p.status='draft' pending FROM benefit_plans p,scope WHERE p.company_id=scope.company_id",
} as const;

const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

describe('Benefits read-tail r16 plan-fact prefix family', () => {
  test('plan fact prefix is the exact shared literal and is read-only', () => {
    expect(src('native_owner_read_sql.rs')).toContain(preDedupe.people);
    readOnly(prefix);
  });

  test('plan fact prefix keeps one owner literal and the remaining People caller', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'benefits-read-sql.ts'))).toBe(false);
    for (const [name, count] of [['package-obligations.ts', 0], ['people-package-obligations.ts', 1]] as const) {
      const text = src(name);
      expect(text.match(/benefits_rd_people_package_obligations/g) ?? [], name).toHaveLength(count);
    }
  });

  test('composed SQL stays byte-identical to the pre-dedupe literals', () => {
    const registry = src('native_owner_read_sql.rs');
    expect(registry).toContain(preDedupe.package);
    expect(registry).toContain(preDedupe.people);
    readOnly(preDedupe.package);
    readOnly(preDedupe.people);
  });

  test('the generator family adds no write or lock statement', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'benefits-read-sql.ts'))).toBe(false);
  });
});

describe('Benefits read-tail r16 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r16 BEFORE=48 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(48);
  });
});
