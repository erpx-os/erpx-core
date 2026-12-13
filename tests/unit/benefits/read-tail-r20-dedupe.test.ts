import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';

const srcRoot = resolve(__dirname, '../../../modules/benefits/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const sha = (sql: string) => createHash('sha256').update(sql).digest('hex');

// Pre-dedupe literals, copied from HEAD, used only as the byte-identity oracle.
// The guard family is retired: the native Benefits owner registry carries each
// condition byte for byte and no adapter composes guard SQL of its own.
const preDedupe = {
  versionGuard: (table: string) => `EXISTS(SELECT 1 FROM ${table} WHERE id=? AND company_id=? AND version=?)`,
  payrollGuard: `EXISTS(SELECT 1 FROM benefit_payroll_inputs WHERE id=? AND engagement_id=? AND status='released' AND employee_deduction_minor=? AND employer_cost_minor=?)`,
} as const;
const registrySql = (name: string) => {
  const match = src('native_owner_read_sql.rs').match(new RegExp(`const SQL_${name}: &str = r#"([\\s\\S]*?)"#;`));
  if (!match) throw new Error(`missing SQL_${name}`);
  return match[1];
};

const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

describe('Benefits read-tail r20 parameterized owner existence-guard family', () => {
  test('the registry reproduces both pre-dedupe guard SELECTs byte-for-byte', () => {
    for (const [name, table, digest] of [
      ['GUARD_ATTACHMENT_PLAN_VERSION', 'benefit_plans', '44d2905bd272562514d4016ee8ec9d9d4cf1880236f81eb0cdb6eb0ce399d792'],
      ['GUARD_ATTACHMENT_DEPENDENT_VERSION', 'benefit_dependents', '5c03ed75728d8d36ac88e279da49e4bc2d9a595f3408d7dffd95b8aba6957148'],
      ['GUARD_ATTACHMENT_ELECTION_VERSION', 'benefit_elections', '6aae10c24b924da3b656713c9280acdd086931d294d320d0374121517fe5f4a3'],
    ] as const) {
      expect(registrySql(name), table).toBe(preDedupe.versionGuard(table));
      expect(sha(registrySql(name)), name).toBe(digest);
    }
    expect(registrySql('GUARD_PAYROLL_INPUT_ROW')).toBe(preDedupe.payrollGuard);
    expect(sha(preDedupe.payrollGuard)).toBe('768a133a81160706d8fd3158a1b183100f962ead0578ac930f9ae5aa86ce5ff6');
    readOnly(preDedupe.versionGuard('benefit_plans'));
    readOnly(preDedupe.payrollGuard);
  });

  test('the retired renderer is gone and both composed callers delegate to the native plan', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'benefits-read-sql.ts'))).toBe(false);
    const sensitive = src('attachments-sensitive-facts.ts');
    expect(sensitive).not.toContain('EXISTS(SELECT 1 FROM ${table} WHERE id=?');
    expect(sensitive.match(/benefitOwnerExistsGuard\(/g) ?? []).toHaveLength(0);
    expect(sensitive).toContain('benefits_guard_attachment_plan_version');
    expect(sensitive).toContain('benefits_guard_attachment_dependent_version');
    expect(sensitive).toContain('benefits_guard_attachment_election_version');
    const payroll = src('payroll-source-facts.ts');
    expect(payroll).not.toContain("EXISTS(SELECT 1 FROM benefit_payroll_inputs WHERE id=?");
    expect(payroll.match(/benefitOwnerExistsGuard\(/g) ?? []).toHaveLength(0);
    expect(payroll).toContain('nativeBenefitGuard(database,"benefits_guard_payroll_input_count",key,value,[engagement_id,currency,period_end,period_start,length])');
    expect(payroll).toContain('nativeBenefitGuard(database,"benefits_guard_payroll_input_row",key,value,[id,engagement_id,employee_deduction_minor,employer_cost_minor])');
    expect(payroll).not.toContain('assertion(');
  });

  test('the generator family adds no write or lock statement', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'benefits-read-sql.ts'))).toBe(false);
    for (const name of ['attachments-sensitive-facts.ts', 'payroll-source-facts.ts']) {
      expect(src(name), name).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
  });
});

describe('Benefits read-tail r20 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r20 BEFORE=44 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(44);
  });
});