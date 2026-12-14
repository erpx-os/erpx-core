import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';
const srcRoot = resolve(__dirname, '../../../modules/customer-authority/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const contract = JSON.parse(src('read-head-sources.json')) as { selectHead: string };
const selectProjection = (projection: string, tail = '') =>
  contract.selectHead.replace('{projection}', () => projection).replace('{tail}', () => tail);
const ownerColumnProjection = (columns: string, table: string) => `${selectProjection(columns)} FROM ${table}`;

// Exact r25/r34 projection/source heads are byte-identical parameterizations of
// `SELECT <projection> FROM <source>`; the r38 family owns one canonical head.
const BINDINGS_COLS = `"id","company_id","order_id","customer_id","email","expires_at","status","reason","created_by","approved_by","reviewed_at","version","created_at","updated_at"`;
const IDENTITIES_COLS = `"binding_id","user_id","email","bound_at"`;
const HEADS: Array<[string, string]> = [
  [BINDINGS_COLS, 'customer_access_bindings'],
  [IDENTITIES_COLS, 'customer_access_identities'],
  [`'binding' kind,binding.id,to_jsonb(binding) fact,PENDING pending`, 'bindings binding LEFT JOIN commerce_orders original ON original.id=binding.order_id'],
  [`'closure',closure.id,to_jsonb(closure),PENDING`, 'customer_portal_support_closures closure CROSS JOIN scope LEFT JOIN customer_access_bindings binding ON binding.id=closure.binding_id'],
];

const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};

describe('Customer Authority read-tail r38 canonical projection/source head family', () => {
  test('r25 and r34 render byte-identically through one canonical head', () => {
    for (const [projection, source] of HEADS) {
      const expected = `SELECT ${projection} FROM ${source}`;
      expect(ownerColumnProjection(projection, source)).toBe(expected);
      readOnly(expected);
    }
  });

  test('one canonical head, r34 delegates, and r21-r37 builders stay intact', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r25-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r40-sources.ts'))).toBe(false);
    expect(src('read_head.rs')).toContain('pub fn render_select');
    expect(src('last-audit-owner-projection-sources.ts')).toContain("from './read-head-sources.json' with { type: 'json' }");

    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r34-sources.ts'))).toBe(false);
    const owner34 = src('owner_read_sql.rs');
    expect(owner34).toContain('SQL_RD_PORTAL_BINDING_SCOPE');
    expect(owner34).toContain('SQL_RD_PACKAGE_OBLIGATION_FACTS');
    expect(owner34).toContain('o.id=b.order_id AND o.company_id=b.company_id');

    for (const retired of [
      'customer-authority-read-sql.ts',
      'package-obligation-sql.ts',
      'customer-authority-read-tail-r31-sources.ts',
      'customer-authority-read-tail-r32-sources.ts',
    ]) expect(existsSync(resolve(srcRoot, 'adapters', retired)), retired).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r25-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r40-sources.ts'))).toBe(false);
  });

  test('locks, source locks, native kinds and eligibility helpers are untouched', () => {
    const access = src('portal-access.ts');
    expect(access).toContain("'customer_authority_rd_portal_binding_scope'");
    expect(access).not.toContain('CA_RD_PORTAL_BINDING_SCOPE');
    expect(access).not.toContain('CA_RD_PORTAL_BINDING_LOCK');
    expect(access).toContain('nativePortalReadFirst');
    expect(access).not.toContain('ownerColumnProjection');
    expect(access).not.toContain('unionFactRow');

    const locks = src('portal-source-locks.ts');
    expect(locks).toContain('CA_LOCK_PORTAL_SOURCES');
    expect(locks).not.toContain('ownerColumnProjection');
    expect(locks).not.toContain('unionFactRow');

    expect(existsSync(resolve(srcRoot, 'adapters', 'portal-purchase-binding-source.ts'))).toBe(false);
    const owner = src('owner_read_sql.rs');
    expect(owner).toContain(`AND o.kind IN ('sales','quote') `);
    expect(owner).not.toContain('ownerColumnProjection');
    expect(owner).not.toContain('unionFactRow');

    expect(existsSync(resolve(srcRoot, 'adapters', 'assignment-eligibility-source.ts'))).toBe(false);
    expect(owner).toContain('actor_eligible');
    expect(owner).not.toContain('ownerColumnProjection');
    expect(owner).not.toContain('unionFactRow');

    const lastAudit = src('last-audit-owner-projection-sources.ts');
    expect(lastAudit.match(/ownerColumnProjection\(/g) ?? []).toHaveLength(0);
    expect(lastAudit).toContain('customer_access_bindings: heads.customerAccessBindings');
    expect(lastAudit).toContain('customer_access_identities: heads.customerAccessIdentities');
    const facts = src('package-obligations.ts');
    expect(facts.match(/unionFactRow\(/g) ?? []).toHaveLength(0);
    expect(facts).toContain("'customer_authority_rd_package_obligation_facts'");
    expect(facts).not.toContain('CA_RD_PACKAGE_OBLIGATION_FACTS');
    expect(facts).toContain("nativeCustomerAuthorityLock(database,CA_LOCK_COMMAND_LEDGER).run()");
  });

  test('retirement:ts-statements is strictly below the recorded BEFORE=40', () => {
    const files: string[] = [];
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(srcRoot);
    const total = files.reduce((n, p) => n + (readFileSync(p, 'utf8').match(/SELECT/g) ?? []).length, 0);
    expect(total).toBeLessThan(40);
    expect(total).toBe(0);
  });
});
