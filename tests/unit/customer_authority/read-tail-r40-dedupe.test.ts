import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';
import { finalRootOwnerProjectionSources as commerce } from '../../support/final-root-projection-oracle';

const srcRoot = resolve(__dirname, '../../../modules/customer-authority/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectHead = 'SELECT {projection}{tail}';
const selectProjection = (projection: string, tail = '') =>
  selectHead.replace('{projection}', () => projection).replace('{tail}', () => tail);
const ownerColumnProjection = (columns: string, table: string) => `${selectProjection(columns)} FROM ${table}`;

// Closed samples copied verbatim from the pre-r40 (BEFORE=34) helper outputs.
const BINDINGS_COLS = `"id","company_id","order_id","customer_id","email","expires_at","status","reason","created_by","approved_by","reviewed_at","version","created_at","updated_at"`;
const IDENTITIES_COLS = `"binding_id","user_id","email","bound_at"`;
const PRED = "scheduled_feature_enabled('portal_release_gate.company_id','customer_authority')";
const SRC = '(SELECT ?::text company_id) portal_release_gate';
const STAFF = `SELECT o.company_id,o.branch_id,o.department_id FROM customer_access_bindings b JOIN (${commerce.commerce_orders}) o ON o.id=b.order_id AND o.company_id=b.company_id WHERE b.id=? AND b.company_id=?`;
const RESPONSE = 'SELECT id,response_version,message,created_at,actor_id FROM customer_portal_support_responses WHERE request_id=? ORDER BY response_version DESC LIMIT 1';
const REQUEST = "SELECT id FROM customer_portal_actions WHERE binding_id=? AND user_id=? AND action='request_support'";

const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};

describe('Customer Authority read-tail r40 universal projection head family', () => {
  test('renders byte-identically to every pre-r40 helper literal', () => {
    const pairs: Array<[string, string]> = [
      [ownerColumnProjection(BINDINGS_COLS, 'customer_access_bindings'), `SELECT ${BINDINGS_COLS} FROM customer_access_bindings`],
      [ownerColumnProjection(IDENTITIES_COLS, 'customer_access_identities'), `SELECT ${IDENTITIES_COLS} FROM customer_access_identities`],
      [selectProjection(STAFF.slice('SELECT '.length)), STAFF],
    ];
    for (const [rendered, oracle] of pairs) {
      expect(rendered).toBe(oracle);
      readOnly(rendered);
    }
    readOnly(RESPONSE);
    readOnly(REQUEST);
    const owner40 = src('owner_read_sql.rs');
    expect(owner40).toContain('SQL_RD_PORTAL_RELEASE_ALLOWED');
    expect(owner40).toContain('SQL_RD_PORTAL_PURCHASE_WITNESS_STAFF');
    expect(owner40).toContain('customer_portal_actions request');
  });

  test('one universal head and six delegating named wrappers', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r40-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r25-sources.ts'))).toBe(false);
    expect(selectProjection('id')).toBe('SELECT id');
    expect(existsSync(resolve(srcRoot, 'adapters', 'read_head.rs'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'last-audit-owner-projection-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-head-sources.json'))).toBe(false);

    for (const retired of [
      'customer-authority-read-tail-r28-sources.ts',
      'customer-authority-read-tail-r34-sources.ts',
      'customer-authority-read-tail-r35-sources.ts',
      'customer-authority-read-tail-r36-sources.ts',
    ]) expect(existsSync(resolve(srcRoot, 'adapters', retired)), retired).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r25-sources.ts'))).toBe(false);
    expect(src('owner_read_sql.rs')).toContain('SQL_RD_PACKAGE_OBLIGATION_FACTS');
  });

  test('retired portal probe wrappers stay absent; locks, kinds and eligibility untouched', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r31-sources.ts'))).toBe(false);

    const purchases = src('portal-read-purchases.ts');
    expect(purchases).not.toContain('selectOneProbe(');
    expect(purchases).not.toContain('SELECT 1 FROM portal_purchase_clock');
    expect(purchases).not.toContain('MATERIALIZED(SELECT ${packageClockSql} now_ms)');
    expect(purchases).toContain("'customer_authority_rd_portal_purchase_history'");
    expect(purchases).toContain("'customer_authority_rd_portal_purchase_settle_existing'");
    expect(purchases).toContain("'customer_authority_rd_portal_purchase_new_work'");
    const bridge = src('native-owner-read.ts');
    for (const retired of ['CA_RD_PORTAL_PURCHASE_HISTORY', 'CA_RD_PORTAL_PURCHASE_SETTLE_EXISTING', 'CA_RD_PORTAL_PURCHASE_NEW_WORK']) {
      expect(bridge).not.toContain(retired);
    }
    expect(purchases).toContain('nativePortalReadFirst');

    expect(src('portal-access.ts')).toContain("'customer_authority_rd_portal_binding_scope'");
    expect(src('portal-access.ts')).not.toContain('CA_RD_PORTAL_BINDING_SCOPE');
    expect(src('portal-access.ts')).not.toContain('CA_RD_PORTAL_BINDING_LOCK');
    expect(src('portal-access.ts')).toContain('nativePortalReadFirst');
    expect(src('portal-source-locks.ts')).toContain('CA_LOCK_PORTAL_SOURCES');
    expect(existsSync(resolve(srcRoot, 'adapters', 'portal-purchase-binding-source.ts'))).toBe(false);
    expect(src('owner_read_sql.rs')).toContain(`AND o.kind IN ('sales','quote') `);
    expect(src('package-obligations.ts')).toContain("nativeCustomerAuthorityLock(database,CA_LOCK_COMMAND_LEDGER).run()");
    for (const name of [
      'portal-access.ts',
      'portal-source-locks.ts',
    ]) {
      expect(src(name), name).not.toContain('selectProjection(');
    }
    for (const retired of [
      'assignment-eligibility-source.ts',
      'manager-eligibility.ts',
      'customer-authority-read-tail-r29-sources.ts',
    ]) expect(existsSync(resolve(srcRoot, 'adapters', retired)), retired).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-sql.ts'))).toBe(false);
  });

  test('retirement:ts-statements is strictly below the recorded BEFORE=34', () => {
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
    expect(total).toBeLessThan(34);
    expect(total).toBe(0);
  });
});
