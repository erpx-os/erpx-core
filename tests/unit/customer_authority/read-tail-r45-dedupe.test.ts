import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/customer-authority/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

const IDENTITY_AGG = '(SELECT jsonb_agg(to_jsonb(i) ORDER BY i.user_id) FROM customer_access_identities i WHERE i.binding_id=b.id)';

describe('Customer Authority read-tail r45 retired JSONB aggregate head', () => {
  test('aggregate head builders are absent; the native attachment witness carries the exact SQL', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r45-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-sql.ts'))).toBe(false);
    const owner = src('owner_read_sql.rs');
    expect(owner).toContain('SQL_RD_PORTAL_ATTACHMENT_WITNESS');
    expect(owner).toContain(`" 'identities',${IDENTITY_AGG})::text image\\n"`);
    expect(owner).toContain('SQL_RD_PORTAL_PROJECTION_CORE');
    expect(owner).toContain('jsonb_agg(to_jsonb(b) ORDER BY b.id)');
  });

  test('prepared statements, binds, locks, native kinds and eligibility stay pinned', () => {
    const read = src('attachment-read.ts');
    expect(read).toContain('nativeOwnerReadFirst');
    expect(read).toContain("'customer_authority_rd_portal_identity_current'");
    expect(read).not.toContain('CA_RD_PORTAL_IDENTITY_CURRENT');
    expect(read).toContain("'customer_authority_rd_portal_attachment_witness'");
    expect(read).not.toContain('CA_RD_PORTAL_ATTACHMENT_WITNESS');
    expect(read).not.toContain('jsonbAggregateHead(');
    expect(read).not.toContain('jsonbAggFact(');
    expect(read).toContain('PORTAL_ATTACHMENT_TARGET_NOT_FOUND');
    expect(read).toContain('CA_LOCK_COMPANY_PACKAGE_GRANTS');
    expect(read).toContain('customerPortalSourceReadLocks(database)');
    expect(read).toContain('privateFileDenialAuthorityWitness(database,actor)');

    expect(existsSync(resolve(srcRoot, 'adapters', 'portal-projection-unit.ts'))).toBe(false);
    expect(src('portal-access.ts')).toContain("'customer_authority_rd_portal_binding_scope'");
    expect(src('portal-access.ts')).not.toContain('CA_RD_PORTAL_BINDING_SCOPE');
    expect(src('portal-access.ts')).not.toContain('CA_RD_PORTAL_BINDING_LOCK');
    expect(src('portal-access.ts')).toContain('nativePortalReadFirst');
    expect(src('portal-source-locks.ts')).toContain('CA_LOCK_PORTAL_SOURCES');
    expect(existsSync(resolve(srcRoot, 'adapters', 'assignment-eligibility-source.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'manager-eligibility.ts'))).toBe(false);
    expect(src('owner_read_sql.rs')).toContain('actor_eligible');
    expect(src('native-owner-read.ts')).toContain('export');
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r40-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r25-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r41-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r44-sources.ts'))).toBe(false);
    expect(src('owner_read_sql.rs')).toContain('const SQL_RD_PORTAL_BINDING_SCOPE: &str = concat!(');
  });

  test('retirement:ts-statements is strictly below the BEFORE=21 baseline', () => {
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
    expect(total).toBeLessThan(21);
    expect(total).toBe(0);
  });
});
