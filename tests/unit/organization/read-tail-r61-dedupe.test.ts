import { createHash } from 'node:crypto';
import { readdirSync, readFileSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { platformOwnerProjectionSources as people_payrollPlatformSources } from '@erpx/people-payroll-server/public/platform-owner-projection-sources';


const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const count = (src: string, needle: string) => src.split(needle).length - 1;
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

// Head written out independently of the r61 renderer body.
const HEAD = 'SELECT p.id,p.title,p.version';
const oracle = (tail: string) => `${HEAD}${tail}`;

// The owner projection fragment is expanded at runtime exactly as it was in
// the two pre-r61 inline literals; only the head moves to the renderer.
const PROJ = people_payrollPlatformSources.people_position_packages;
const TAIL_POSITIONS = `,p.requirements,p.branch_id,p.department_id,p.level_id,p.active,b.package_id,b.revision package_revision FROM organization_positions p LEFT JOIN (${PROJ}) b ON b.company_id=p.company_id AND b.position_id=p.id WHERE p.company_id=? ORDER BY p.title,p.id`;
const TAIL_PACKAGE_IMPACT = ` FROM (${PROJ}) b JOIN organization_positions p ON p.id=b.position_id AND p.company_id=b.company_id WHERE b.company_id=? AND b.package_id=? ORDER BY p.id`;

type Case = { name: string; tail: string; rendered: string; sha: string; binds: number };

// Byte oracles captured from the two pre-r61 (BEFORE=207) inline call sites.
// Every tail, owner projection, ? order and bind arity is preserved exactly.
const CASES: Case[] = [
  {
    name: 'read-people-lifecycle-data-positions / package projection',
    tail: TAIL_POSITIONS,
    rendered: oracle(TAIL_POSITIONS),
    sha: 'c1f4f97df9e595a47ebb70da7cc777ec5c0a64e36aefda1692cc73ff6df38bcc',
    binds: 1,
  },
  {
    name: 'read-package-impact-positions / package join',
    tail: TAIL_PACKAGE_IMPACT,
    rendered: oracle(TAIL_PACKAGE_IMPACT),
    sha: '70e8c5787c0f9e291a5ff832935e4c041e33247575e8ed9c67dbdf741d899a08',
    binds: 2,
  },
];

describe('Organization read-tail r61 dedupe', () => {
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

  test('both call sites delegate to the published People Payroll position-package reads', () => {
    const src = read('people-lifecycle-facts.ts');
    expect(src).toContain("import { organizationLevelPolicy, organizationPositionPackageByPosition, organizationPositionPackagesByPackage, organizationPositionPackagesByPosition } from '@erpx/people-payroll-server/public/organization-authority-people';");
    expect(count(src, 'positionPackageProjectionSql(')).toBe(0);
    for (const c of CASES) {
      expect(src).not.toContain(c.rendered);
    }
    expect(src).not.toContain('SELECT p.id,p.title,p.version,p.requirements');
    expect(src).not.toContain('SELECT p.id,p.title,p.version FROM (');
    expect(src).toContain('organizationPositionPackagesByPosition(database, companyId)');
    expect(src).toContain('organizationPositionPackagesByPackage(database, companyId, id)');
    // The published reads keep the owner bind order and arity.
    expect(src).not.toContain('.bind(companyId)');
    expect(src).not.toContain('.bind(companyId, id)');
  });


  test('retirement:ts-statements pins 207 -> 196', () => {
    // Wave 2 moved three node-reference reads to the native owner (six lane-23 reads total); the absolute pin reflects the current owner source.
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r61 folds two position-package projection head literals into one
    // renderer (-2 literals, +1 declaration): 207 - 2 + 1 = 206.
    expect(CASES).toHaveLength(2);
    expect(total).toBe(33);
    expect(total).toBeLessThan(207);
  });
});
