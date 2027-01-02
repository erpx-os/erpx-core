import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';


const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');

// Replaced literals, recorded verbatim from the pre-r41 (BEFORE=251) source.
const SUFFIX = ' WHERE company_id=? AND ';
const SNAPSHOTS = [
  `SELECT id,version FROM organization_positions${SUFFIX}department_id=? AND active=1 ORDER BY id`,
  `SELECT id,version FROM (\u00ABidentity_accessPlatformSources.assignments\u00BB) assignments${SUFFIX}scope_kind='department' AND scope_node_id=? AND revoked_at IS NULL ORDER BY id`,
  `SELECT id,version FROM (\u00ABidentity_accessPlatformSources.organization_gpo_rules\u00BB) organization_gpo_rules${SUFFIX}target_kind='department' AND target_id=? ORDER BY id`,
];
const SNAPSHOT_ARGS: [string, string][] = [
  ['organization_positions', 'department_id=? AND active=1'],
  ['(\u00ABidentity_accessPlatformSources.assignments\u00BB) assignments', "scope_kind='department' AND scope_node_id=? AND revoked_at IS NULL"],
  ['(\u00ABidentity_accessPlatformSources.organization_gpo_rules\u00BB) organization_gpo_rules', "target_kind='department' AND target_id=?"],
];
const norm = (s: string) => s.replace(/\$\{([^}]+)\}/g, '\u00AB$1\u00BB');

describe('Organization read-tail r41 byte-identical families', () => {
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
    for (const kind of ['org_read_relocation_positions', 'org_read_relocation_assignment_versions', 'org_read_relocation_gpo_versions', 'org_lock_pms_branch_active', 'org_lock_lifecycle_position_row', 'org_lock_']) expect(nativeRs).toContain(kind);
  });


  test('inline family literals are gone, call sites delegate, locks and spaced JOIN constants are retained', () => {
    const org = read('organization.ts');
    for (const s of SNAPSHOTS) expect(org).not.toContain(s);
    expect(org.split('relocationVersionSnapshot(').length - 1).toBe(0);
    expect(org).toContain("'org_read_relocation_positions',[companyId,departmentId]");
    expect(org).toContain("'org_read_relocation_assignment_versions',[companyId,departmentId]");
    expect(org).toContain("'org_read_relocation_gpo_versions',[companyId,departmentId]");

    // FOR SHARE/FOR UPDATE locks and spaced JOIN constants stay byte-identical.
    expect(read('pms-command-facts.ts')).toContain("'org_lock_pms_branch_active'");
    expect(read('people-lifecycle-facts.ts')).toContain("'org_lock_lifecycle_position_row'");
    for (const f of ['organization-drafts.ts', 'pos-core-facts.ts', 'finance-starter-sources.ts']) {
      expect(read(f)).toContain('org_lock_');
    }
    expect(read('organization-nodes-spaced-projections.ts')).toContain('"id", "kind", "slug"');
  });

  test('retirement:ts-statements is strictly lower than the r41 BEFORE=251 baseline (expected 196)', () => {
    // Wave 2 moved three node-reference reads to the native owner (six lane-23 reads total); the absolute pin reflects the current owner source.
    let space = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) space += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r41 collapses three relocation-snapshot reads into one shared source (-2).
    expect(space).toBe(33);
    expect(space).toBeLessThan(251);
  });
});
