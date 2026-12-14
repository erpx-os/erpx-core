import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/customer-authority/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

describe('Customer Authority read-tail r31 retired support-conclusion identity', () => {
  test('supportConclusionIdentity and the conclusions projection are absent; the native owner carries the SQL', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r31-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'package-obligation-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-sql.ts'))).toBe(false);
    const caller = src('package-obligations.ts');
    expect(caller).not.toContain('supportConclusionIdentity');
    expect(caller).not.toContain('portalSupportConclusions');
    expect(caller).toContain("nativeCustomerAuthorityLock(database,CA_LOCK_COMMAND_LEDGER).run()");
    expect(caller).toContain("'customer_authority_rd_package_obligation_facts'");
    expect(caller).not.toContain('CA_RD_PACKAGE_OBLIGATION_FACTS');
    const owner = src('owner_read_sql.rs');
    expect(owner).toContain("SELECT ack.request_id,ack.company_id,ack.id,'acknowledged' outcome");
    expect(owner).toContain("closed_without_customer_acknowledgement");
    expect(owner).toContain('SQL_RD_PACKAGE_OBLIGATION_FACTS');
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r25-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r40-sources.ts'))).toBe(false);
    expect(src('last-audit-owner-projection-sources.ts')).toContain('customer_access_bindings: heads.customerAccessBindings');
  });

  test('retirement:ts-statements stays strictly below the recorded BEFORE=53', () => {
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
    expect(total).toBeLessThan(53);
    expect(total).toBe(0);
  });
});
