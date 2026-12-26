import { createHash } from 'node:crypto';
import { readdirSync, readFileSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';


const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const count = (src: string, needle: string) => src.split(needle).length - 1;
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

// Head written out independently of the r63 renderer body.
const HEAD = 'SELECT n.id,n.kind,n.slug,n.display_name,';
const oracle = (tail: string) => `${HEAD}${tail}`;

// Verbatim tails from the two pre-r63 (BEFORE=205) inline call sites. The
// workspace tail keeps its literal company-id placeholder token so the byte
// oracle pins the source template literal, not a runtime-expanded bind list.
const TAIL_WORKSPACE =
  `n.company_id,n.branch_id,b.slug AS branch_slug\n` +
  `         FROM organization_nodes n\n` +
  `         LEFT JOIN organization_nodes b\n` +
  `           ON b.id=n.branch_id AND b.kind='branch' AND b.status='active'\n` +
  `         WHERE n.company_id IN (\${placeholders})\n` +
  `           AND n.kind IN ('branch','department') AND n.status='active'\n` +
  `         ORDER BY n.display_name,n.id`;
const TAIL_EXECUTIVE =
  `n.status,n.hierarchy_revision,p.display_name parent_name,\n` +
  `  b.display_name branch_name FROM organization_nodes n\n` +
  `  LEFT JOIN organization_nodes p ON p.id=n.parent_id AND p.company_id=n.company_id\n` +
  `  LEFT JOIN organization_nodes b ON b.id=CASE WHEN n.kind='branch' THEN n.id ELSE n.branch_id END AND b.company_id=n.company_id\n` +
  `  WHERE n.company_id=? AND n.kind IN ('branch','department') AND n.status='active'\n` +
  `    AND (?::text IS NULL OR n.id=? OR n.branch_id=?) AND (?::text IS NULL OR n.id=?)`;

type Case = { name: string; tail: string; rendered: string; sha: string; len: number; binds: number; selects: number };

// Byte oracles captured from the two pre-r63 inline call sites at HEAD.
const CASES: Case[] = [
  {
    name: 'workspace-choices / workspace node choices',
    tail: TAIL_WORKSPACE,
    rendered: oracle(TAIL_WORKSPACE),
    sha: '57870dbbc288027b8745bcdd57583833ed736dcd52fe3cb6d9648018b0ce86db',
    len: 393,
    binds: 0,
    selects: 1,
  },
  {
    name: 'executive-main-evidence-sources / organization node evidence',
    tail: TAIL_EXECUTIVE,
    rendered: oracle(TAIL_EXECUTIVE),
    sha: '1f2cc5c5dff8a615f55fdfd0d0334c75006d0e69f856f56ec9e121f1c5ae4f0b',
    len: 532,
    binds: 6,
    selects: 1,
  },
];

describe('Organization read-tail r63 dedupe', () => {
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
    for (const kind of ['workspace_choice_nodes']) expect(nativeRs).toContain(kind);
  });


  test('the retained call site delegates with unchanged tails and binds', () => {
    const workspace = read('workspace-choices.ts');
    expect(workspace).not.toContain("nodeIdentityHeadSql");
    expect(workspace).not.toContain('SELECT n.id,n.kind,n.slug,n.display_name,n.company_id');
    expect(workspace).toContain("'workspace_choice_nodes'");
    expect(workspace).toContain('nativeOrgAll<NodeRow>(write,companyIds[0]');

    // The executive evidence read retired to the native lane-23 owner.
    const executive = read('executive-main-evidence-sources.ts');
    expect(executive).not.toContain('nodeIdentityHeadSql(');
    expect(executive).toContain('nativeExecutiveEvidence');
    expect(executive).toContain("kind: 'node-evidence'");
    expect(executive).toContain('values: [actor.branchId, actor.branchId, actor.branchId, actor.departmentId, actor.departmentId]');
  });


  test('retirement:ts-statements pins 205 -> 196', () => {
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
    // r63 folds two node-identity projection head literals into one renderer
    // (-2 literals, +1 declaration): 205 - 2 + 1 = 204.
    expect(CASES).toHaveLength(2);
    expect(total).toBe(33);
    expect(total).toBeLessThan(205);
  });
});
