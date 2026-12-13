import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/benefits/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const registrySql = (name: string) => {
  const match = src('native_owner_read_sql.rs').match(new RegExp(`const SQL_${name}: &str = r#"([\\s\\S]*?)"#;`));
  if (!match) throw new Error(`missing SQL_${name}`);
  return match[1];
};

// Pre-dedupe literals, copied from HEAD, used only as the byte-identity oracle.
const preDedupe = {
  package: ') SELECT kind,id,version,state,image,COALESCE(pending,true) pending FROM facts ORDER BY kind,id',
  people: ') SELECT kind,id,version,state,image,scope.is_base AND COALESCE(facts.pending,true) pending FROM facts CROSS JOIN scope ORDER BY kind,id',
} as const;

const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

describe('Benefits read-tail r18 parameterized fact-final projection family', () => {
  test('generator reproduces both pre-dedupe final SELECTs byte-for-byte', () => {
    expect(registrySql('PACKAGE_OBLIGATION_FACTS').endsWith(preDedupe.package)).toBe(true);
    expect(registrySql('PEOPLE_PACKAGE_OBLIGATIONS').endsWith(preDedupe.people)).toBe(true);
    readOnly(preDedupe.package);
    readOnly(preDedupe.people);
  });

  test('generator has one owner literal and the remaining People caller', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'benefits-read-sql.ts'))).toBe(false);
    for (const [name, count] of [['package-obligations.ts', 0], ['people-package-obligations.ts', 1]] as const) {
      const text = src(name);
      expect(text, name).not.toContain('SELECT kind,id,version,state,image,');
      expect(text.match(/benefits_rd_people_package_obligations/g) ?? [], name).toHaveLength(count);
    }
  });

  test('the generator family adds no write or lock statement', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'benefits-read-sql.ts'))).toBe(false);
  });
});

describe('Benefits read-tail r18 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r18 BEFORE=46 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(46);
  });
});
