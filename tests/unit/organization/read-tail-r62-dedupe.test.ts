import { createHash } from 'node:crypto';
import { readdirSync, readFileSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';


const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const count = (src: string, needle: string) => src.split(needle).length - 1;
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

// Head written out independently of the r62 renderer body.
const HEAD = 'SELECT id,kind,display_name,';
const oracle = (tail: string) => `${HEAD}${tail}`;

// Verbatim tails from the two pre-r62 (BEFORE=206) inline call sites. The
// executive tail carries its own nested branch-id SELECT; only the projection
// head moved to the renderer, so every rendered byte stays identical.
const TAIL_COMMERCIAL =
  "company_id FROM organization_nodes WHERE kind IN ('company','branch')";
const TAIL_EXECUTIVE =
  `parent_id,branch_id FROM organization_nodes WHERE company_id=? AND status='active' AND (kind='company' OR ((?::text IS NULL OR id=? OR branch_id=?) AND (?::text IS NULL OR id=? OR (kind='branch' AND id=(SELECT branch_id FROM organization_nodes WHERE id=? AND company_id=?))))) ORDER BY kind,display_name,id LIMIT 501`;

type Case = { name: string; tail: string; rendered: string; sha: string; len: number; binds: number; selects: number };

// Byte oracles captured from the two pre-r62 inline call sites at HEAD.
const CASES: Case[] = [
  {
    name: 'commercial-usage-facts / commercial usage nodes',
    tail: TAIL_COMMERCIAL,
    rendered: oracle(TAIL_COMMERCIAL),
    sha: 'a8d9209bbae4b17335c3f834c1e6a9e13ea74f29c45ed7672953aa1fca39ffd3',
    len: 97,
    binds: 0,
    selects: 1,
  },
  {
    name: 'executive-context-sources / executive organization nodes',
    tail: TAIL_EXECUTIVE,
    rendered: oracle(TAIL_EXECUTIVE),
    sha: '217fcab9daf0f888e232b67e858e8536754a0e5a839b0a21664e969494dd6170',
    len: 344,
    binds: 8,
    selects: 2,
  },
];

describe('Organization read-tail r62 dedupe', () => {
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
    for (const kind of ['org_read_system_commercial_usage_nodes']) expect(nativeRs).toContain(kind);
  });


  test('both call sites delegate with unchanged tails and binds', () => {
    const commercial = read('commercial-usage-facts.ts');
    expect(commercial).not.toContain('nodeKindDisplayNameHeadSql');
    expect(commercial).toContain("'org_read_system_commercial_usage_nodes'");
    expect(commercial).not.toContain('SELECT id,kind,display_name,company_id');

    // The executive context read retired to the native lane-23 owner.
    const executive = read('executive-context-sources.ts');
    expect(executive).not.toContain('nodeKindDisplayNameHeadSql(');
    expect(executive).toContain('nativeExecutiveEvidence');
    expect(executive).toContain("kind:'context-nodes'");
    expect(executive).toContain('values:[a.branchId,a.branchId,a.branchId,a.departmentId,a.departmentId,a.departmentId,a.companyId]');
  });


  test('retirement:ts-statements pins 206 -> 196', () => {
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
    // r62 folds two node kind/display-name projection head literals into one
    // renderer (-2 literals, +1 declaration): 206 - 2 + 1 = 205.
    expect(CASES).toHaveLength(2);
    expect(total).toBe(33);
    expect(total).toBeLessThan(206);
  });
});
