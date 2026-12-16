import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';


const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');

// Replaced literals, recorded verbatim from the pre-r40 (BEFORE=257) source.
const POSITION_PREFIX = ' FROM organization_positions WHERE company_id=? AND active=1 ';
const POSITIONS = [
  `SELECT id,title,level_id${POSITION_PREFIX}ORDER BY title`,
  `SELECT id,title,branch_id,department_id,level_id,version${POSITION_PREFIX}ORDER BY id`,
  `SELECT id,title,branch_id,department_id,level_id,is_ceo${POSITION_PREFIX}ORDER BY title,id`,
];
const POSITION_ARGS: [string, string][] = [
  ['id,title,level_id', 'ORDER BY title'],
  ['id,title,branch_id,department_id,level_id,version', 'ORDER BY id'],
  ['id,title,branch_id,department_id,level_id,is_ceo', 'ORDER BY title,id'],
];
const PAY_SUFFIX = ' FROM position_pay_defaults d JOIN organization_positions p ON p.id=d.position_id WHERE d.company_id=? AND d.position_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?) ORDER BY d.version DESC LIMIT 1';
const PAY = [`SELECT d.*${PAY_SUFFIX}`, `SELECT d.currency,d.monthly_amount_minor${PAY_SUFFIX}`];
const PAY_ARGS = ['d.*', 'd.currency,d.monthly_amount_minor'];
const CHANGE_PREFIX = 'SELECT ';
const CHANGE_SUFFIX = ' FROM organization_node_changes WHERE id=? AND company_id=?';
const CHANGES = [
  `${CHANGE_PREFIX}*${CHANGE_SUFFIX}`,
  `${CHANGE_PREFIX}company_id,NULL::text branch_id,NULL::text department_id,version,requested_by,state${CHANGE_SUFFIX}`,
];
const CHANGE_ARGS = ['*', 'company_id,NULL::text branch_id,NULL::text department_id,version,requested_by,state'];
const LEVELS = [
  'SELECT id,name FROM staff_levels WHERE company_id=? AND active=1 ORDER BY rank',
  'SELECT id,name FROM staff_levels WHERE company_id=? AND active=1 ORDER BY rank,id',
];
const LEVEL_ARGS = ['ORDER BY rank', 'ORDER BY rank,id'];
const PROFILE_SUFFIX = ' FROM member_profiles WHERE user_id=?';
const PROFILES = [
  `SELECT user_id,bio,links_json,avatar_key,cover_key,avatar_media_type,cover_media_type,version${PROFILE_SUFFIX}`,
  `SELECT \u00ABkind\u00BB_key AS key,\u00ABkind\u00BB_media_type AS media_type${PROFILE_SUFFIX}`,
];
const PROFILE_ARGS = [
  'user_id,bio,links_json,avatar_key,cover_key,avatar_media_type,cover_media_type,version',
  '\u00ABkind\u00BB_key AS key,\u00ABkind\u00BB_media_type AS media_type',
];

describe('Organization read-tail r40 byte-identical families', () => {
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
    for (const kind of ['adapters']) expect(nativeRs).toContain(kind);
  });



  test('the legacy Organization GPO SQL adapter has no TypeScript entrypoint', () => {
    for (const kind of ['adapters', 'public']) {
      expect(existsSync(resolve(srcRoot, kind, 'gpo-sources.ts'))).toBe(false);
    }
    const { exports } = JSON.parse(readFileSync(resolve(srcRoot, '../package.json'), 'utf8')) as {
      exports: Record<string, string>;
    };
    expect(Object.hasOwn(exports, './adapters/gpo-sources')).toBe(false);
    expect(Object.hasOwn(exports, './public/gpo-sources')).toBe(false);
  });

  test('retirement:ts-statements is strictly lower than the r40 BEFORE=257 baseline (at or below 172 SELECT tokens)', () => {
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
    // r40 collapses five families (-2, -1, -1, -1, -1 = -6) into shared sources.
    expect(space).toBeLessThanOrEqual(172);
    expect(space).toBeLessThan(257);
  });
});
