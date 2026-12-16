import { readdirSync, readFileSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';


const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const org = read('organization.ts');
const placement = read('people-hire-placement-facts.ts');
const directory = read('people-directory-facts.ts');
const staff = read('staff-defaults.ts');
const evaluation = read('people-evaluation-facts.ts');

// Byte oracles recorded verbatim from the pre-r50 (BEFORE=234) source. Only
// caller-supplied tails and projections vary; each head is rendered verbatim
// by its helper. The active-position family's literal head is
// `FROM organization_positions WHERE id=? AND company_id=? AND ` — the
// people-evaluation site puts `level_id=?` before `active=1`, so `active=1`
// belongs to its tail, not to the byte-shared head.
const NODE_HEAD = 'EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND ';
const nodeOracle = (tail: string) => `${NODE_HEAD}${tail})`;
const POS_HEAD = ' FROM organization_positions WHERE id=? AND company_id=? AND ';
const posOracle = (projection: string, tail: string) => `SELECT ${projection}${POS_HEAD}${tail}`;

const NODE_SITES: [file: string, tail: string, source: string][] = [
  ['organization.ts', 'hierarchy_revision=? AND kind=? AND branch_id IS NOT DISTINCT FROM ?', org],
  ['people-hire-placement-facts.ts', "status='active'", placement],
  ['people-hire-placement-facts.ts', "branch_id=? AND status='active'", placement],
  ['people-directory-facts.ts', "branch_id=? AND kind='department' AND status='active'", directory],
];
const POS_SITES: [file: string, projection: string, tail: string, source: string][] = [
  ['staff-defaults.ts', 'id', 'active=1 AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?)', staff],
];

describe('Organization read-tail r50 dedupe', () => {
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
      'adapters/planning-resource-sources.ts',
      'public/planning-resource-sources.ts',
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
    for (const kind of ['org_read_', 'planning_resource_branch_guard', "kind IN ('branch','headquarters') AND status='active'"]) expect(nativeRs).toContain(kind);
  });



  test('retirement:ts-statements is strictly lower than the r50 BEFORE=234 baseline (at or below 172 SELECT tokens)', () => {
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
    // r50 collapsed three node-existence guards and three active-position
    // lookups into two shared helpers (-2, -2 = -4); r53 routes the two
    // remaining inline node-EXISTS bodies through nodeExistsGuard (-2).
    expect(space).toBeLessThanOrEqual(172);
    expect(space).toBeLessThan(234);
  });
});
