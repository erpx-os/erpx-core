import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync } from 'node:fs';

const src = (name: string) => readFileSync(new URL(`../../../modules/benefits/server/src/adapters/${name}`, import.meta.url), 'utf8');
const registrySql = (name: string) => {
  const match = src('native_owner_read_sql.rs').match(new RegExp(`const SQL_${name}: &str = r#"([\\s\\S]*?)"#;`));
  if (!match) throw new Error(`missing SQL_${name}`);
  return match[1];
};
const peopleFactsSql = () => registrySql('PEOPLE_PACKAGE_OBLIGATIONS');
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

describe('Benefits read-tail r8 byte-identical dedupe', () => {
  test('scope CTE prefix is the exact shared literal and is read-only', () => {
    const sql = peopleFactsSql();
    expect(sql.startsWith('WITH scope AS(SELECT ?::text company_id,')).toBe(true);
    readOnly('WITH scope AS(SELECT ?::text company_id,');
  });

  test('scope CTE prefix keeps one owner literal and the remaining People caller', () => {
    const registry = src('native_owner_read_sql.rs');
    expect(registry).toContain('pub const RD_BENEFITS_PEOPLE_PACKAGE_OBLIGATIONS: &str = "benefits_rd_people_package_obligations"');
    for (const [name, count] of [['package-obligations.ts', 0], ['people-package-obligations.ts', 1]] as const) {
      const text = src(name);
      expect(text.match(/benefits_rd_people_package_obligations/g) ?? [], name).toHaveLength(count);
    }
    expect(existsSync(new URL('../../../modules/benefits/server/src/adapters/benefits-read-sql.ts', import.meta.url))).toBe(false);
  });

  test('the remaining People SQL stays byte-identical to the pre-dedupe literal', () => {
    const scopeLiteral = "WITH scope AS(SELECT ?::text company_id,?::boolean is_base,to_char(to_timestamp(?::bigint/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD') today)";
    expect(peopleFactsSql().startsWith(scopeLiteral)).toBe(true);
    const people = src('people-package-obligations.ts');
    expect(people).toContain('"benefits_rd_people_package_obligations",[input.companyId,input.packageId===\'people\',input.now],database');
  });
});

describe('Benefits read-tail r9 byte-identical dedupe', () => {
  const windowLiteral = "UNION ALL SELECT 'window',w.id,w.version,w.status,to_jsonb(w),w.status IN ('draft','open') FROM benefit_enrollment_windows w,scope WHERE w.company_id=scope.company_id";

  test('window fact prefix is the exact shared literal and is read-only', () => {
    expect(peopleFactsSql()).toContain(windowLiteral);
    readOnly(windowLiteral);
  });

  test('window fact prefix keeps one owner literal and the remaining People caller', () => {
    expect(src('native_owner_read_sql.rs')).toContain(windowLiteral);
    for (const [name, count] of [['package-obligations.ts', 0], ['people-package-obligations.ts', 1]] as const) {
      const text = src(name);
      expect(text.match(/benefits_rd_people_package_obligations/g) ?? [], name).toHaveLength(count);
    }
    expect(existsSync(new URL('../../../modules/benefits/server/src/adapters/benefits-read-sql.ts', import.meta.url))).toBe(false);
  });

  test('the remaining People SQL stays byte-identical to the pre-dedupe literal', () => {
    expect(peopleFactsSql()).toContain(` ${windowLiteral}`);
    const people = src('people-package-obligations.ts');
    expect(people).not.toContain('benefitWindowFactPrefix');
    expect(people).toContain('nativeBenefitReadAll');
  });
});

describe('Benefits read-tail r10 byte-identical dedupe', () => {
  const dependentLiteral = "UNION ALL SELECT 'dependent',d.id,d.version,d.status,to_jsonb(d),d.status='pending' OR NOT EXISTS(SELECT 1 FROM (SELECT id,company_id,user_id,status,version,merged_into_id FROM hr_people) p WHERE p.id=d.person_id AND p.company_id=d.company_id) FROM benefit_dependents d,scope WHERE d.company_id=scope.company_id";

  test('dependent fact prefix is the exact shared literal and is read-only', () => {
    expect(peopleFactsSql()).toContain(dependentLiteral);
    readOnly(dependentLiteral);
  });

  test('dependent fact prefix keeps one owner literal and the remaining People caller', () => {
    expect(src('native_owner_read_sql.rs')).toContain(dependentLiteral);
    for (const [name, count] of [['package-obligations.ts', 0], ['people-package-obligations.ts', 1]] as const) {
      const text = src(name);
      expect(text.match(/benefits_rd_people_package_obligations/g) ?? [], name).toHaveLength(count);
    }
    expect(existsSync(new URL('../../../modules/benefits/server/src/adapters/benefits-read-sql.ts', import.meta.url))).toBe(false);
  });

  test('the remaining People SQL stays byte-identical to the pre-dedupe literal', () => {
    expect(peopleFactsSql()).toContain(` ${dependentLiteral}`);
    const people = src('people-package-obligations.ts');
    expect(people).not.toContain('benefitDependentFactPrefix');
    expect(people).toContain('benefits_rd_people_package_obligations');
  });
});
