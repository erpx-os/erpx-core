import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const financeIntercompany = read('finance-intercompany-sources.ts');
const attachmentMigration = read('attachment-migration-owner.ts');
const posDaily = read('pos-daily-facts.ts');
const staffSettings = read('operations-staff-settings-facts.ts');
const peopleDirectory = read('people-directory-facts.ts');
const attachmentService = read('attachments-service-facts.ts');
const orgSources = read('org-sources.ts');
const productCompany = read('product-company.ts');

describe('Organization read-tail r27 column/kind-parameterized families', () => {
  test('retired: deleted TS helpers are absent and the native Rust owner keeps the kinds', () => {
    for (const gone of [
      'adapters/organization-column-alias-families.ts',
      'adapters/organization-column-alias-families-r27.ts',
      'adapters/organization-column-alias-families-r28.ts',
      'adapters/organization-column-alias-families-r29.ts',
      'adapters/organization-column-alias-families-r30.ts',
      'adapters/organization-column-alias-families-r31.ts',
      'adapters/organization-column-alias-families-r37.ts',
      'adapters/organization-read-tail-sources-r40.ts',
      'adapters/organization-read-tail-sources-r41.ts',
      'adapters/organization-read-tail-sources-r42.ts',
      'adapters/organization-read-tail-sources-r43.ts',
      'adapters/organization-read-tail-sources-r44.ts',
      'adapters/organization-read-tail-sources-r45.ts',
      'adapters/organization-read-tail-sources-r48.ts',
      'adapters/organization-read-tail-sources-r49.ts',
      'adapters/organization-read-tail-sources-r50.ts',
      'adapters/organization-read-tail-sources-r51.ts',
      'adapters/organization-read-tail-sources-r55.ts',
      'adapters/organization-read-tail-sources-r56.ts',
      'adapters/organization-read-tail-sources-r57.ts',
      'adapters/organization-read-tail-sources-r59.ts',
      'adapters/organization-read-tail-sources-r60.ts',
      'adapters/organization-read-tail-sources-r61.ts',
      'adapters/organization-read-tail-sources-r62.ts',
      'adapters/organization-read-tail-sources-r63.ts',
      'adapters/inventory-executive-owner-projections.ts',
      'adapters/learning-talent-snapshot-sources.ts',
      'adapters/production-read-projections.ts',
      'adapters/collaboration-messaging-projections.ts',
      'public/inventory-executive-owner-projections.ts',
      'public/learning-talent-snapshot-sources.ts',
      'public/production-read-projections.ts',
      'public/collaboration-messaging-projections.ts',
    ]) {
      expect(existsSync(resolve(srcRoot, gone))).toBe(false);
    }
    let nativeRs = '';
    const walkRs = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walkRs(path);
        else if (entry.name.endsWith('.rs')) nativeRs += readFileSync(path, 'utf8');
      }
    };
    walkRs(srcRoot);
    for (const kind of ['company_id', 'branch_id', 'department']) expect(nativeRs).toContain(kind);
    expect(nativeRs).toContain("kind='company'");
    expect(nativeRs).toContain('org_read_branch_by_id_company');
    expect(nativeRs).toContain("SELECT id FROM organization_nodes WHERE id=? AND company_id=? AND kind='branch'");
    expect(nativeRs).toContain("SELECT branch_id FROM organization_nodes WHERE id=? AND company_id=? AND kind='department'");
  });

  test('retired: nodeKindByIdCompany helper is absent and the native Rust owner keeps both literals', () => {
    expect(existsSync(resolve(adapters, 'organization-column-alias-families-r27.ts'))).toBe(false);
    expect(existsSync(resolve(adapters, 'organization-read-tail-sources-r42.ts'))).toBe(false);
    let nativeRs = '';
    const walkRs = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walkRs(path);
        else if (entry.name.endsWith('.rs')) nativeRs += readFileSync(path, 'utf8');
      }
    };
    walkRs(srcRoot);
    expect(nativeRs).toContain("SELECT id FROM organization_nodes WHERE id=? AND company_id=? AND kind='branch'");
    expect(nativeRs).toContain("SELECT branch_id FROM organization_nodes WHERE id=? AND company_id=? AND kind='department'");
  });



});

describe('Organization read-tail r27 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r27 BEFORE=303 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r28 cut two further families below the r27 count; family assertions above are unchanged.
    expect(total).toBeLessThanOrEqual(277);
    expect(total).toBeLessThan(303);
  });
});
