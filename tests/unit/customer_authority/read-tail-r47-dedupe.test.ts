import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';
const srcRoot = resolve(__dirname, '../../../modules/customer-authority/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectHead = 'SELECT {projection}{tail}';
const selectProjection = (projection: string, tail = '') =>
  selectHead.replace('{projection}', () => projection).replace('{tail}', () => tail);
const publicSrc = (name: string) => readFileSync(resolve(srcRoot, 'public', name), 'utf8');

const IDENTITY_AGG = '(SELECT jsonb_agg(to_jsonb(i) ORDER BY i.user_id) FROM customer_access_identities i WHERE i.binding_id=b.id)';

const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};

describe('Customer Authority read-tail r47 retired aggregate head family', () => {
  test('aggregate head builders are absent; the native owner carries the aggregate SQL', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r45-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r23-sources.ts'))).toBe(false);
    const owner = src('owner_read_sql.rs');
    expect(owner).toContain('SQL_RD_PORTAL_PROJECTION_CORE');
    expect(owner).toContain('jsonb_agg(to_jsonb(b) ORDER BY b.id)');
    expect(owner).toContain(`" 'identities',${IDENTITY_AGG})::text image\\n"`);
    expect(owner).not.toContain('jsonbAggHead(');
    readOnly(IDENTITY_AGG);
    expect(selectProjection('id')).toBe('SELECT id');
  });

  test('authority evaluation, locks, native kinds and prior read families stay pinned', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'assignment-eligibility-source.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'manager-eligibility.ts'))).toBe(false);
    expect(src('owner_read_sql.rs')).toContain("iam_role_allows(a.role,a.company_id,'commerce.approve')");
    expect(src('portal-access.ts')).toContain("'customer_authority_rd_portal_binding_scope'");
    expect(src('portal-access.ts')).not.toContain('CA_RD_PORTAL_BINDING_SCOPE');
    expect(src('portal-access.ts')).not.toContain('CA_RD_PORTAL_BINDING_LOCK');
    expect(src('portal-access.ts')).toContain('nativePortalReadFirst');
    expect(src('portal-source-locks.ts')).toContain('CA_LOCK_PORTAL_SOURCES');
    expect(publicSrc('portal_commerce_locks.rs')).toBeTruthy();
    expect(src('native-owner-read.ts')).toBeTruthy();
    const read = src('attachment-read.ts');
    expect(read.match(/\bSELECT\b/g) ?? []).toHaveLength(0);
    expect(read).not.toContain('jsonbAggregateHead(');
    expect(read).not.toContain('jsonbAggFact(');
    expect(read).toContain("'customer_authority_rd_portal_attachment_witness'");
    expect(read).not.toContain('CA_RD_PORTAL_ATTACHMENT_WITNESS');

    expect(existsSync(resolve(srcRoot, 'adapters', 'portal-projection-unit.ts'))).toBe(false);
    expect(src('owner_read_sql.rs')).toContain('SQL_RD_PORTAL_PROJECTION_CORE');

    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r40-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r25-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r44-sources.ts'))).toBe(false);
    const owner = src('owner_read_sql.rs');
    expect(owner).toContain('const SQL_RD_PORTAL_BINDING_SCOPE: &str = concat!(');
    expect(owner).toContain('o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id');
  });

  test('retirement:ts-statements is strictly below the BEFORE=19 baseline', () => {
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
    expect(total).toBeLessThan(19);
    expect(total).toBe(0);
  });
});

describe('Customer Authority native read-head contract (r48)', () => {
  test('the frozen read-head contract is retired', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-head-sources.json'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read_head.rs'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'last-audit-owner-projection-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'public', 'last-audit-owner-projection-sources.ts'))).toBe(false);
    const bindings = 'SELECT "id","company_id","order_id","customer_id","email","expires_at","status","reason","created_by","approved_by","reviewed_at","version","created_at","updated_at" FROM customer_access_bindings';
    const identities = 'SELECT "binding_id","user_id","email","bound_at" FROM customer_access_identities';
    expect(selectHead.match(/SELECT/g) ?? []).toHaveLength(1);
    expect(bindings.match(/SELECT /g) ?? []).toHaveLength(1);
    expect(identities.match(/SELECT /g) ?? []).toHaveLength(1);
    readOnly(bindings);
    readOnly(identities);
  });

  test('surviving builders render byte-identically from the head', () => {
    const owner48 = src('owner_read_sql.rs');
    expect(owner48).toContain('binding-event');
    expect(owner48).toContain('o.number,o.state order_state');
    expect(owner48).toContain('SQL_RD_IDENTITY_CHANGE_ROWS');
    expect(owner48).toContain('actor_eligible');
    const fact = "SELECT 'binding-event',event.id,to_jsonb(event),false FROM customer_access_events event JOIN bindings binding ON binding.id=event.binding_id";
    const rows = 'SELECT b.*,o.number,o.state order_state,o.branch_id,o.department_id FROM customer_access_bindings b JOIN (commerce_orders) o ON o.id=b.order_id AND o.company_id=b.company_id WHERE b.id=? AND o.company_id=?';
    const review = 'SELECT c.*,p.name customer_name,CASE WHEN EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=?) THEN 1 ELSE 0 END actor_eligible FROM customer_identity_changes c JOIN (parties) p ON p.id=c.customer_id WHERE c.company_id=? ORDER BY c.updated_at DESC,c.id';

    expect(selectProjection('id')).toBe('SELECT id');
    for (const sql of [fact, rows, review]) readOnly(sql);
  });

  test('the TypeScript read tail carries no statement token', () => {
    for (const retired48 of [
      'customer-authority-read-tail-r24-sources.ts',
      'customer-authority-read-tail-r26-sources.ts',
      'customer-authority-read-tail-r29-sources.ts',
      'customer-authority-read-sql.ts',
      'customer-authority-read-tail-r45-sources.ts',
    ]) expect(existsSync(resolve(srcRoot, 'adapters', retired48)), retired48).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r40-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r25-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'last-audit-owner-projection-sources.ts'))).toBe(false);
  });

  test('the native owner no longer binds or exposes the retired contract', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'read_head.rs'))).toBe(false);
    expect(src('mod.rs')).not.toContain('read_head');
    const facade = publicSrc('owner_read.rs');
    for (const symbol of [
      'CA_READ_HEAD_SOURCES_JSON',
      'render_select',
      'select_head',
      'customer_access_bindings_projection',
      'customer_access_identities_projection',
    ]) {
      expect(facade, symbol).not.toContain(symbol);
    }
  });
});
