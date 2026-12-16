import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/customer-authority/server/src');
const adapter = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

describe('Customer Authority read-tail r22 retired TS builders', () => {
  test('package-obligation-sql builders are absent and package obligations delegate to the native fact read', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'package-obligation-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-sql.ts'))).toBe(false);
    const pkg = adapter('package-obligations.ts');
    expect(pkg).not.toContain('latestSupportVersion');
    expect(pkg).not.toContain('supportAbsent');
    expect(pkg).not.toContain('commandAuditProbe');
    expect(pkg).not.toContain('portalSupportConclusions');
    expect(pkg).toContain('export async function portalAuthorityPackageObligations');
    expect(pkg).toContain('lockPortalAuthorityPackageObligationSources');
    expect(pkg).toContain("nativeCustomerAuthorityLock(database,CA_LOCK_COMMAND_LEDGER).run()");
    expect(pkg).toContain('portalFilePackageObligationFacts');
    expect(pkg).toContain('outstanding:');
    // The source lock is planned by the owner registry; the fact read is native.
    expect(pkg).toContain('nativeCustomerAuthorityLock(');
    expect(pkg).toContain("'customer_authority_rd_package_obligation_facts'");
    expect(pkg).not.toContain('CA_RD_PACKAGE_OBLIGATION_FACTS');
    const owner = adapter('owner_read_sql.rs');
    expect(owner).toContain('SQL_RD_PACKAGE_OBLIGATION_FACTS');
    expect(owner).toContain('max(latest.response_version)');
    expect(owner).toContain('max(response.response_version)');
    expect(owner).toContain('NOT EXISTS(SELECT 1 FROM customer_portal_support_closures');
    expect(owner).toContain('FROM command_receipts receipt JOIN audit_events audit');
  });

  test('retirement:ts-statements stays strictly below the r22 BEFORE=70 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(70);
    expect(total).toBe(0);
  });
});
