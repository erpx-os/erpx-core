import { describe, expect, test, vi } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/benefits/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const sha = (sql: string) => createHash('sha256').update(sql).digest('hex');
const registrySql = (name: string) => {
  const match = src('native_owner_read_sql.rs').match(new RegExp(`const SQL_${name}: &str = r#"([\\s\\S]*?)"#;`));
  if (!match) throw new Error(`missing SQL_${name}`);
  return match[1];
};

// Byte oracles captured at HEAD before the r28 fold. The byte-identical
// head `EXISTS(SELECT 1 FROM ${table} ${tail})` was duplicated across two
// owner-local renderers: the owner existence guard (`WHERE id=? AND ...`)
// and the settlement terminal predicate (`event JOIN command_receipts ...`).
// The settlement predicate still routes through the owner-local
// benefitExistsHead renderer; the guard family is retired and the native
// Benefits owner registry carries each condition byte for byte. Rendered
// SQL, bind order, column references and source locks must be unchanged.
const preDedupe = {
  versionGuard: (table: string) => `EXISTS(SELECT 1 FROM ${table} WHERE id=? AND company_id=? AND version=?)`,
  payrollGuard: `EXISTS(SELECT 1 FROM benefit_payroll_inputs WHERE id=? AND engagement_id=? AND status='released' AND employee_deduction_minor=? AND employer_cost_minor=?)`,
  terminal: (table: string, id: string, kind: string) => `EXISTS(SELECT 1 FROM ${table} event JOIN command_receipts command ON command.record_id=${id}.id
 AND command.operation='benefits.${kind}.'||CASE WHEN event.action IN ('create','elect') THEN 'create' ELSE event.action END
 AND command.actor_id=event.actor_id AND command.authority_json::jsonb->>'companyId'=${id}.company_id
 AND command.result_json::jsonb->>'id'=${id}.id AND command.result_json::jsonb->>'status'=event.status
 AND command.result_json::jsonb->>'version'=event.version::text
 WHERE event.${kind === 'window' ? 'window' : kind}_id=${id}.id AND event.status=${id}.status AND event.version<=${id}.version)`,
} as const;

const kinds = [
  ['plans', 'benefit_plan_events', 'p', 'plan', 'benefit_plans', '97b5421d5d4c4a09eb502787a4e6b58aab8aaeaea30afa3502ec761b22db3bc8'],
  ['windows', 'benefit_window_events', 'w', 'window', 'benefit_enrollment_windows', '0bbbcbf19683b66a5aa9bab9a151c9fe33d56bf3cb38de9dc2b267f1f347e6bf'],
  ['dependents', 'benefit_dependent_events', 'd', 'dependent', 'benefit_dependents', '815e70fc0c27e3542558d6ddd65624b386129b53a2b8d418458fb13f027cb760'],
  ['elections', 'benefit_election_events', 'e', 'election', 'benefit_elections', 'a2554a230dbe096c5fc6027190dc5ec31ac6cd8e668ba9f3bec59b898b96628a'],
] as const;

const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

const kpi = () => {
  let total = 0;
  const walk = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) walk(path);
      else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
    }
  };
  walk(srcRoot);
  return total;
};

describe('benefits read-tail r28 exists-head dedupe', () => {
  test.each([
    ['plan version guard', registrySql('GUARD_ATTACHMENT_PLAN_VERSION'), preDedupe.versionGuard('benefit_plans'), '44d2905bd272562514d4016ee8ec9d9d4cf1880236f81eb0cdb6eb0ce399d792', 3],
    ['dependent version guard', registrySql('GUARD_ATTACHMENT_DEPENDENT_VERSION'), preDedupe.versionGuard('benefit_dependents'), '5c03ed75728d8d36ac88e279da49e4bc2d9a595f3408d7dffd95b8aba6957148', 3],
    ['election version guard', registrySql('GUARD_ATTACHMENT_ELECTION_VERSION'), preDedupe.versionGuard('benefit_elections'), '6aae10c24b924da3b656713c9280acdd086931d294d320d0374121517fe5f4a3', 3],
    ['payroll guard', registrySql('GUARD_PAYROLL_INPUT_ROW'), preDedupe.payrollGuard, '768a133a81160706d8fd3158a1b183100f962ead0578ac930f9ae5aa86ce5ff6', 4],
  ] as const)('%s rendering is byte-identical to the pre-dedupe literal', (_name, rendered, before, digest, binds) => {
    expect(rendered).toBe(before);
    expect(sha(rendered)).toBe(digest);
    expect(Buffer.from(rendered)).toEqual(Buffer.from(before));
    expect(rendered.match(/\?/g)).toHaveLength(binds);
    readOnly(rendered);
  });

  // benefitPackageSettlementSources and benefitExistsHead retired (lane
  // 208): the settlement terminal predicate is owned by the native
  // 'benefits_rd_package_obligation_facts' arms; the TS renderer family is absent.
  test.each(kinds)('%s settlement terminal predicate is owned by the native registry', (_key, events, alias, kind, table, _digest) => {
    const before = `SELECT ${alias}.*,${preDedupe.terminal(events, alias, kind)} terminal_proven FROM ${table} ${alias}`;
    readOnly(before);
    const obligations = src('package-obligations.ts');
    expect(obligations).not.toContain('benefitPackageSettlementSources');
    expect(obligations).not.toContain('settlementSource');
    expect(obligations).not.toContain('benefitExistsHead');
    const registry = src('native_owner_read_sql.rs');
    expect(registry).toContain(preDedupe.terminal(events, alias, kind));
    expect(registry).toContain(`WHERE event.${kind === 'window' ? 'window' : kind}_id=${alias}.id AND event.status=${alias}.status AND event.version<=${alias}.version) terminal_proven FROM ${table} ${alias}`);
  });

  test('the shared renderer is absent and the registry owns both head families', () => {
    const head = src('benefits-read-sql.ts');
    expect(head).not.toContain('benefitExistsHead');
    expect(head.match(/`SELECT 1 FROM \$\{source\}\$\{tail\}`/g) ?? []).toHaveLength(1);
    expect(registrySql('GUARD_ATTACHMENT_PLAN_VERSION')).toBe(preDedupe.versionGuard('benefit_plans'));
    expect(sha(preDedupe.versionGuard('benefit_plans'))).toBe('44d2905bd272562514d4016ee8ec9d9d4cf1880236f81eb0cdb6eb0ce399d792');
    expect(src('native_owner_read_sql.rs')).toContain(preDedupe.terminal('benefit_plan_events', 'p', 'plan'));
  });

  test('no EXISTS head renderer or settlement caller remains in TypeScript', () => {
    const head = src('benefits-read-sql.ts');
    expect(head).not.toContain('benefitOwnerExistsGuard');
    expect(head.match(/benefitExistsHead/g) ?? []).toHaveLength(0);
    const obligations = src('package-obligations.ts');
    expect(obligations).not.toContain('benefitExistsHead');
    expect(obligations).not.toContain('`EXISTS(SELECT 1 FROM ${table} event JOIN');
    expect(obligations.match(/benefitExistsHead\(/g) ?? []).toHaveLength(0);
    expect(obligations).toContain('benefits_rd_package_obligation_facts');
  });

  test('the fold adds no write, row-lock, FOR UPDATE, FOR SHARE, native registry or cross-owner consumer', () => {
    for (const name of ['benefits-read-sql.ts', 'package-obligations.ts']) {
      expect(src(name), name).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE/i);
      // Wave-3 documents the retired payroll-input SELECT's Rust successor; no import follows.
      expect((src(name).match(/native_/g) ?? []).length, name).toBeLessThanOrEqual(name === 'benefits-read-sql.ts' ? 1 : 0);
      expect(src(name), name).not.toContain('@erpx/benefits-server/adapters/benefits-native-read');
    }
    for (const [name, kind] of [
      ['purchases.ts', 'benefits_lk_source_read_share_row_exclusive'],
      ['package-obligations.ts', 'benefits_lk_package_obligations_share'],
      ['people-package-obligations.ts', 'benefits_lk_people_package_obligations_share'],
    ] as const) {
      expect(src(name).match(/LOCK\s+TABLE/g) ?? [], name).toHaveLength(0);
      expect(src(name), name).toContain(kind);
    }
  });

  test('retirement:ts-statements is 10, strictly below the r28 BEFORE=32 baseline', () => {
    expect(kpi()).toBe(10);
    expect(kpi()).toBeLessThan(32);
  });
});
