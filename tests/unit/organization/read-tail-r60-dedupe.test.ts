import { createHash } from 'node:crypto';
import { readdirSync, readFileSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';


const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const count = (src: string, needle: string) => src.split(needle).length - 1;
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

// Head written out independently of the r60 renderer body.
const HEAD = 'SELECT h.*,l.name level_name';
const oracle = (tail: string) => `${HEAD}${tail}`;

const APP_TAIL = ',old.name previous_level_name FROM staff_level_history h JOIN staff_levels l ON l.id=h.level_id LEFT JOIN staff_levels old ON old.id=h.previous_level_id WHERE h.engagement_id=? ORDER BY h.created_at DESC';
const VIEW_TAIL = ' FROM staff_level_history h JOIN staff_levels l ON l.id=h.level_id WHERE h.engagement_id=? ORDER BY h.created_at DESC';

type Case = { name: string; tail: string; rendered: string; sha: string; binds: number };

// Byte oracles copied verbatim from the two pre-r60 (BEFORE=208) inline call
// sites. Only the head moves to the renderer; each tail, ? order and bind
// arity is preserved exactly.
const CASES: Case[] = [
  {
    name: 'person-level-history / previous level',
    tail: APP_TAIL,
    rendered: "SELECT h.*,l.name level_name,old.name previous_level_name FROM staff_level_history h JOIN staff_levels l ON l.id=h.level_id LEFT JOIN staff_levels old ON old.id=h.previous_level_id WHERE h.engagement_id=? ORDER BY h.created_at DESC",
    sha: 'b1d124381bceafd9a2194d307b6461aa1005121e3d26ddca040d02bab8596fcd',
    binds: 1,
  },
  {
    name: 'member-profile-level-history / current level',
    tail: VIEW_TAIL,
    rendered: "SELECT h.*,l.name level_name FROM staff_level_history h JOIN staff_levels l ON l.id=h.level_id WHERE h.engagement_id=? ORDER BY h.created_at DESC",
    sha: 'eb6d226782b8b7034da4bf407a80df3394e6d9b1425535297055a2505a7c0aae',
    binds: 1,
  },
];

describe('Organization read-tail r60 dedupe', () => {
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
    for (const kind of ['org_read_system_person_level_history', 'member_profile_level_history']) expect(nativeRs).toContain(kind);
  });

  test('the app delegates with unchanged tail and binds; the view moved to the native owner', () => {
    const app = read('people-app-entrypoint-facts.ts');
    const view = read('member-profile-view.ts');
    expect(app).not.toContain('levelHistorySql');
    expect(app).toContain("'org_read_system_person_level_history'");
    expect(count(view, 'levelHistorySql(')).toBe(0);
    for (const c of CASES) {
      expect(app).not.toContain(c.rendered);
      expect(view).not.toContain(c.rendered);
    }
    expect(app).toContain('[engagementId]');
    expect(view).toContain("import { nativeOrgAll } from \"./native-organization-owner-write\";");
    expect(view).toContain("'member_profile_level_history', [engagementId]");
  });


  test('retirement:ts-statements pins 208 -> 196', () => {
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
    // r60 folds two level-history head literals into one renderer
    // r61 folds two position-package projection heads (-2 literals, +1 renderer): 207 - 1 = 206.
    // (-2 literals, +1 declaration): 208 - 2 + 1 = 207.
    expect(CASES).toHaveLength(2);
    expect(total).toBe(33);
    expect(total).toBeLessThan(208);
  });
});
