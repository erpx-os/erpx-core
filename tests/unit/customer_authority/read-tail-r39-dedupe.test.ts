import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/customer-authority/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

describe('Customer Authority read-tail r39 retired select-one probe family', () => {
  test('selectOneProbe wrappers are absent; the native owner carries the existence SQL', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r32-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'package-obligation-sql.ts'))).toBe(false);
    const owner = src('owner_read_sql.rs');
    expect(owner).toContain('customer-access-event-');
    expect(owner).toContain('FROM customer_access_identities');
    expect(owner).toContain('EXISTS(SELECT 1 FROM bindings b');
    expect(owner).toContain('SQL_RD_PACKAGE_OBLIGATION_FACTS');
    expect(owner).not.toContain('selectOneProbe');
    const facts = src('package-obligations.ts');
    expect(facts).toContain("nativeCustomerAuthorityLock(database,CA_LOCK_COMMAND_LEDGER).run()");
    expect(facts).not.toContain('selectOneProbe');
    const access = src('portal-access.ts');
    expect(access).toContain("'customer_authority_rd_portal_binding_scope'");
    expect(access).not.toContain('CA_RD_PORTAL_BINDING_SCOPE');
    expect(access).not.toContain('selectOneProbe');
    expect(src('portal-source-locks.ts')).not.toContain('selectOneProbe');
  });

  test('retirement:ts-statements is strictly below the recorded BEFORE=39', () => {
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
    expect(total).toBeLessThan(39);
    expect(total).toBe(0);
  });
});
