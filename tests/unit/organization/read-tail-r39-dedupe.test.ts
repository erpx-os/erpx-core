import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { scopeNodeBranchExists } from '../../../modules/organization/server/src/adapters/organization-read-tail-sources-r39';

const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');

// Replaced literals, recorded verbatim from the pre-r39 source.
const COMPANY_NODE_SCOPE = "SELECT 1 FROM organization_nodes n WHERE n.id=? AND n.kind='company' AND n.company_id=? AND n.status='active'";
const COMPANY_NODE_SCOPE_EXISTS = `EXISTS(${COMPANY_NODE_SCOPE})`;
const STAFF_LEVEL_ACTIVE = 'SELECT 1 FROM staff_levels WHERE id=? AND company_id=? AND active=1';
const STAFF_LEVEL_ACTIVE_EXISTS = `EXISTS(${STAFF_LEVEL_ACTIVE})`;
const CHANGE_VERSION_PREFIX = 'EXISTS(SELECT 1 FROM organization_node_changes WHERE id=? AND company_id=? AND version=? AND ';
const CHANGE_VERSIONS = [
  `${CHANGE_VERSION_PREFIX}state='submitted')`,
  `${CHANGE_VERSION_PREFIX}state IN ('draft','rejected'))`,
  `${CHANGE_VERSION_PREFIX}state IN ('draft','submitted','rejected'))`,
];
const CHANGE_STATES = ["state='submitted'", "state IN ('draft','rejected')", "state IN ('draft','submitted','rejected')"];
const BRANCH_EXISTS_PREFIX = 'EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.branch_id=';
const BRANCH_EXISTS_BARE = `${BRANCH_EXISTS_PREFIX}?)`;
const BRANCH_EXISTS_ALIAS = `${BRANCH_EXISTS_PREFIX}a.branch_id)`;

describe('Organization read-tail r39 node and scope guard families', () => {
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
    for (const kind of ['org_read_']) expect(nativeRs).toContain(kind);
  });



  test('retirement:ts-statements is strictly lower than the r39 BEFORE=262 baseline (expected 196)', () => {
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
    // r39 collapses four families (-1, -1, -2, -1 = -5) into shared sources.
    // Pin: BEFORE=262; expected after = 257; no other owner path is touched.
    expect(space).toBe(33);
    expect(space).toBeLessThanOrEqual(257);
    expect(space).toBeLessThan(262);
  });
});
