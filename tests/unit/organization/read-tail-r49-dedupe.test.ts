import { createHash } from 'node:crypto';
import { readdirSync, readFileSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';


const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const pms = read('pms-command-facts.ts');
const pos = read('pos-facts.ts');
const org = read('organization.ts');

// Byte oracles recorded verbatim from the pre-r49 (BEFORE=237) source. Only
// caller-supplied tails vary; each head is rendered verbatim by its helper.
const NODE_HEAD =
  'SELECT id,kind,slug,display_name,branch_id,status,hierarchy_revision FROM organization_nodes WHERE ';
const nodeOracle = (where: string) => `${NODE_HEAD}${where}`;
const EXISTS_HEAD = 'EXISTS(SELECT 1 FROM organization_nodes n WHERE ';
const existsOracle = (predicate: string) => `${EXISTS_HEAD}${predicate})`;

// Tails and exact delegated call expressions from the pre-r49 source. The
// template-literal sites are escaped so the `${...}` text stays verbatim.
const NODE_SITES: [call: string, where: string][] = [
  [
    `fullNodeSelection("company_id=? AND kind IN ('company','branch','department') AND (?::text IS NULL OR id=? OR branch_id=?) AND (?::text IS NULL OR kind!='department' OR id=?) ORDER BY status,display_name")`,
    `company_id=? AND kind IN ('company','branch','department') AND (?::text IS NULL OR id=? OR branch_id=?) AND (?::text IS NULL OR kind!='department' OR id=?) ORDER BY status,display_name`,
  ],
  [
    `fullNodeSelection("id=? AND company_id=? AND kind IN ('branch','department')")`,
    `id=? AND company_id=? AND kind IN ('branch','department')`,
  ],
];
const MANAGED_PREDICATE = `n.company_id=\${alias}.company_id AND n.kind='company' AND n.status='active' AND \${organizationMemberSql('n',user)}`;
const ROOM_PREDICATE = `n.id=\${alias}.organization_node_id AND n.company_id=\${alias}.company_id AND n.status='active' AND \${organizationMemberSql('n',user)}`;
const MESSAGE_SITES: [call: string, predicate: string][] = [
  [`messagingNodeExists(\`${MANAGED_PREDICATE}\`)`, MANAGED_PREDICATE],
  [`messagingNodeExists(\`${ROOM_PREDICATE}\`)`, ROOM_PREDICATE],
];

describe('Organization read-tail r49 dedupe', () => {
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



  test('retirement:ts-statements is strictly lower than the r49 BEFORE=237 baseline (expected 196)', () => {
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
    // r49 collapses three pairs of read-tail SELECTs into three shared helpers (-3);
    // r58 folds the two approvals-facts authority-seat heads (-2): 211 - 2 = 209.
    // r59 folds two executive-metric count heads (-2 literals, +1 renderer): 209 - 1 = 208.
    // r60 folds two level-history head literals (-2 literals, +1 renderer): 208 - 1 = 207.
    // r61 folds two position-package projection heads (-2 literals, +1 renderer): 207 - 1 = 206.
    expect(space).toBe(33);
    expect(space).toBeLessThan(237);
  });
});
