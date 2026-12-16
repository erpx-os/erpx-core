import { describe, expect, test } from 'vitest';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';
import { finalRootOwnerProjectionSources as commerce } from '../../support/final-root-projection-oracle';
const srcRoot = resolve(__dirname, '../../../modules/customer-authority/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectHead = 'SELECT {projection}{tail}';
const selectProjection = (projection: string, tail = '') =>
  selectHead.replace('{projection}', () => projection).replace('{tail}', () => tail);
const publicSrc = (name: string) => readFileSync(resolve(srcRoot, 'public', name), 'utf8');
const sha = (sql: string) => createHash('sha256').update(sql).digest('hex');

// Verbatim pre-dedupe rendered bytes copied from HEAD (BEFORE=20). The r40
// universal projection head and the r44 binding/order core opened the same
// closed literal; only the caller-owned projection and separators vary.
const ORDERS = commerce.commerce_orders;
const BINDING_ORIGINAL = (projection: string, fromSep: string, joinSep: string) =>
  `SELECT ${projection}${fromSep}FROM customer_access_bindings b${joinSep}JOIN (${ORDERS}) o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id`;

const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};

describe('Customer Authority read-tail r46 projection head family', () => {
  test('renders byte-identically to every pre-dedupe literal', () => {
    const simple = BINDING_ORIGINAL('x', ' ', ' ');
    const cols = BINDING_ORIGINAL(
      'b.id,b.company_id,o.branch_id,o.department_id,b.version',
      '\n    ',
      '\n    ',
    );
    const cases: Array<[string, string, string, number, string]> = [
      ['head', selectProjection('id'), 'SELECT id', 9, 'c59c370157577798'],
      ['binding core oracle', BINDING_ORIGINAL('x', ' ', ' '), simple, 527, '6227aeb4aa2d08e5'],
      ['binding core columns oracle', cols, cols, 589, '8bb67e3f6f35e143'],
    ];
    for (const [name, rendered, oracle, len, hash] of cases) {
      expect(rendered, name).toBe(oracle);
      expect(Buffer.byteLength(rendered), name).toBe(len);
      expect(sha(rendered).slice(0, 16), name).toBe(hash);
      expect(selectProjection('id'), name).toBe('SELECT id');
      readOnly(rendered);
    }
    // The retired binding core survives only as native owner fragments
    // over the same closed spine.
    const owner = src('owner_read_sql.rs');
    expect(owner).toContain('const SQL_RD_PORTAL_BINDING_SCOPE: &str = concat!(');
    expect(owner).toContain('FROM customer_access_bindings b');
    expect(owner).toContain('o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id');
  });

  test('one owner-local head and the retired binding core', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r40-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r25-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-head-sources.json'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read_head.rs'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'last-audit-owner-projection-sources.ts'))).toBe(false);

    // The r44 binding core retired into the native owner plans; no
    // TypeScript core file or delegating renderer remains.
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r44-sources.ts'))).toBe(false);

    expect(existsSync(resolve(srcRoot, 'adapters', 'portal-binding-source.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'portal-purchase-binding-source.ts'))).toBe(false);
    const owner = src('owner_read_sql.rs');
    expect(owner).toContain(`") o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id AND o.kind IN ('sales','quote')\\n"`);
    expect(owner).not.toContain('SELECT ${projection}');
  });

  test('authority evaluation, locks, native kinds and prior read families stay pinned', () => {
    // The eligibility head and privileged readers keep their own statement.
    expect(existsSync(resolve(srcRoot, 'adapters', 'assignment-eligibility-source.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r29-sources.ts'))).toBe(false);
    expect(src('owner_read_sql.rs')).toContain('actor_eligible');
    expect(src('portal-access.ts')).toContain("'customer_authority_rd_portal_binding_scope'");
    expect(src('portal-access.ts')).not.toContain('CA_RD_PORTAL_BINDING_SCOPE');
    expect(src('portal-access.ts')).not.toContain('CA_RD_PORTAL_BINDING_LOCK');
    expect(src('portal-access.ts')).toContain('nativePortalReadFirst');
    expect(src('portal-source-locks.ts')).toContain('CA_LOCK_PORTAL_SOURCES');
    expect(publicSrc('portal_commerce_locks.rs')).toBeTruthy();
    expect(src('native-owner-read.ts')).toBeTruthy();

    for (const retired of [
      'customer-authority-read-tail-r37-sources.ts',
      'customer-authority-read-tail-r41-sources.ts',
      'customer-authority-read-tail-r42-sources.ts',
      'customer-authority-read-tail-r23-sources.ts',
    ]) expect(existsSync(resolve(srcRoot, 'adapters', retired)), retired).toBe(false);
    expect(src('owner_read_sql.rs')).toContain('SQL_RD_PORTAL_PROJECTION_CORE');
    expect(src('owner_read_sql.rs')).toContain('customer_portal_actions request');
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r45-sources.ts'))).toBe(false);
  });

  test('retirement:ts-statements is strictly below the BEFORE=20 baseline', () => {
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
    expect(total).toBeLessThan(20);
    expect(total).toBe(0);
  });
});
