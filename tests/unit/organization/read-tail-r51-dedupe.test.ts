import { readdirSync, readFileSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';


const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const org = read('organization.ts');
const companies = read('commercial-companies.ts');
const approvals = read('workflow-approvals-facts.ts');

// Byte oracles recorded verbatim from the pre-r51 (BEFORE=230) source. Only
// owner-supplied tails and closed projections vary; each head is rendered
// verbatim by its helper. The department-active organization port keeps its
// branch predicate in the caller tail; the media-removal guard keeps its key
// predicate in the caller tail.
const SEAT_HEAD = ' FROM authority_seats WHERE company_id=? AND ';
const seatOracle = (projection: string, tail: string) => `SELECT ${projection}${SEAT_HEAD}${tail}`;
const SEAT_SITES: [file: string, projection: string, tail: string, source: string][] = [
  ['organization.ts', 'version,position_id,person_id,effective_at', "kind='head' AND scope_id=?", org],
  ['commercial-companies.ts', 'min(effective_at) AS deadline', "kind='hr' AND scope_id=? AND effective_at>?", companies],
  ['workflow-approvals-facts.ts', '1', "person_id=? AND kind IN ('ceo','hr') AND effective_at<=? LIMIT 1", approvals],
];

const DEPT_HEAD = " FROM organization_nodes WHERE company_id=? AND id=? AND kind='department' AND status='active'";
const deptOracle = (projection: string) => `SELECT ${projection}${DEPT_HEAD}`;
const DEPT_SITES: [file: string, projection: string, source: string][] = [
  ['organization.ts', '1', org],
];


describe('Organization read-tail r51 dedupe', () => {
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



  test('retirement:ts-statements is strictly lower than the r51 BEFORE=230 baseline (at or below 172 SELECT tokens)', () => {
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
    // r51 collapses three authority-seat reads, two department-node reads and
    // two member-profile guards into three shared helpers (-2, -1, -1 = -4).
    expect(space).toBeLessThanOrEqual(172);
    expect(space).toBeLessThan(230);
  });
});
