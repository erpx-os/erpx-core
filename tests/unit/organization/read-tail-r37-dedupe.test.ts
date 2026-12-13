import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';


const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const staff = read('staff-defaults.ts');
const worker = read('people-lifecycle-worker-effects.ts');

// The two inline literals differ only in placeholder style ($1/$2 vs ?).
const SOURCE = '${people_payrollPlatformSources.leave_policy_versions}';
const WORKER_LITERAL = 'SELECT d.policy_version_id,p.effective_from FROM level_leave_defaults d JOIN (${people_payrollPlatformSources.leave_policy_versions}) p ON p.id=d.policy_version_id WHERE d.company_id=$1 AND d.level_id=$2 ORDER BY d.version DESC LIMIT 1';
const STAFF_LITERAL = 'SELECT d.policy_version_id,p.effective_from FROM level_leave_defaults d JOIN (${people_payrollPlatformSources.leave_policy_versions}) p ON p.id=d.policy_version_id WHERE d.company_id=? AND d.level_id=? ORDER BY d.version DESC LIMIT 1';

describe('Organization read-tail r37 leave-policy version family', () => {
  test('retired: deleted TS helpers are absent and the native Rust owner keeps the kinds', () => {
    for (const gone of [
      'adapters/organization-column-alias-families.ts',
      'adapters/organization-column-alias-families-r28.ts',
      'adapters/organization-column-alias-families-r29.ts',
      'adapters/organization-column-alias-families-r30.ts',
      'adapters/organization-column-alias-families-r31.ts',
      'adapters/organization-column-alias-families-r37.ts',
      'adapters/organization-read-tail-sources-r40.ts',
      'adapters/organization-read-tail-sources-r41.ts',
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
    for (const kind of ['lifecycle_read_leave_default', 'staff_default_leave_version', 'org_lock_pms_branch_active', 'display_name', 'parent_id', 'company_id', 'branch_id', 'hierarchy_revision']) expect(nativeRs).toContain(kind);
  });


  test('inline family literals are gone, sources delegate, locks and spaced JOIN constants are retained', async () => {
    expect(worker).not.toContain(WORKER_LITERAL);
    expect(staff).not.toContain(STAFF_LITERAL);
    // Landed cutovers (d9a8c25f3 lifecycle worker reads, 305950cf7 staff
    // default leave reads): both readers now plan through native kinds.
    expect(worker.split('leavePolicyVersionLookup(').length - 1).toBe(0);
    expect(staff.split('leavePolicyVersionLookup(').length - 1).toBe(0);
    expect(worker).toContain("'lifecycle_read_leave_default'");
    expect(staff).toContain("'staff_default_leave_version'");
    // No locks were added to this family; the PMS branch lock is a different
    // statement planned by the native lock registry.
    expect(worker).not.toContain('FOR SHARE');
    expect(staff).not.toContain('FOR SHARE');
    const pms = read('pms-command-facts.ts');
    expect(pms).toContain("'org_lock_pms_branch_active'");
    const spaced = await import('../../../modules/organization/server/src/adapters/organization-nodes-spaced-projections');
    expect(spaced.ORG_NODES_SPACED_CLAUSE('JOIN', 'c')).toBe('JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) c');
    expect(spaced.ORG_NODES_SPACED_CLAUSE('JOIN', 'n')).toBe('JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n');
    expect(spaced.ORG_NODES_SPACED_CLAUSE('JOIN', 'b')).toBe('JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b');
  });

});
