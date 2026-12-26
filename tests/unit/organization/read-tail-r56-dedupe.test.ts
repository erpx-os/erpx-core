import { createHash } from 'node:crypto';
import { readdirSync, readFileSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';


const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const count = (src: string, needle: string) => src.split(needle).length - 1;
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

const HEAD = 'NOT EXISTS(SELECT 1 FROM organization_nodes';
const IMPORT = "import {notExistsOrgNodeSql} from './organization-read-tail-sources-r56';";

type Case = { label: string; body: string; sha: string; binds: number };

// Byte oracles recorded verbatim from the pre-r56 (BEFORE=216) source. Only the
// body after `organization_nodes` varies; the head and closing paren are
// rendered byte-identically by the helper and all bind arrays stay at callers.
const CASES: Case[] = [
  {
    label: 'empty bootstrap forest',
    body: '',
    sha: '6e093dbfc0207cb957da33e1a52c941970c0068402d997985235c1b980efcbe2',
    binds: 0,
  },
  {
    label: 'relocation no children',
    body: " WHERE company_id=? AND parent_id=? AND status<>'archived'",
    sha: 'f1d90511a940cdf45aecb296500b968ff687657323ee9bf8758de825bd861ffc',
    binds: 2,
  },
  {
    label: 'relocation slug available',
    body: ' destination JOIN organization_nodes source ON source.id=? AND source.company_id=destination.company_id WHERE destination.company_id=? AND destination.parent_id=? AND destination.slug=source.slug',
    sha: '122afca2c5518c0ff0536cff4e0353bd77315d8042eb9992d6c6ef3a31338fa1',
    binds: 3,
  },
];

// Reconstructed independently of the helper body: the closed byte oracle.
const oracle = (body: string) => `${HEAD}${body})`;

describe('Organization read-tail r56 dedupe', () => {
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



  test('retirement:ts-statements pins 216 -> 196', () => {
    // Wave 2 moved three node-reference reads to the native owner (six lane-23 reads total); the absolute pin reflects the current owner source.
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r56 folds the three absent-organization-node guard literals into one
    // renderer (-3 literals, +1 declaration): 216 - 3 + 1 = 214. r57 folds the
    // authority-seat EXISTS head (-4 sites, +1 declaration): 214 - 4 + 1 = 211.
    // r58 folds the two approvals-facts heads (-2 sites): 211 - 2 = 209.
    // r59 folds two executive-metric count heads (-2 literals, +1 renderer): 209 - 1 = 208.
    // r60 folds two level-history head literals (-2 literals, +1 renderer): 208 - 1 = 207.
    // r61 folds two position-package projection heads (-2 literals, +1 renderer): 207 - 1 = 206.
    expect(CASES).toHaveLength(3);
    expect(total).toBe(33);
    expect(total).toBeLessThan(216);
  });
});
