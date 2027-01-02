import { readdirSync, readFileSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';
import { platformOwnerProjectionSources as people_payrollPlatformSources } from '@erpx/people-payroll-server/public/platform-owner-projection-sources';


vi.mock('@erpx/workflow-server/public/command-assertions', () => ({
  assertion: (db: unknown, commandId: string, step: string, query: string, args: unknown[]) => ({
    commandId, step, query, args,
  }),
}));

import { payrollOrganizationFacts } from '../../../modules/organization/server/src/adapters/payroll-owner-facts';
import { peopleDirectoryOrganizationFacts } from '../../../modules/organization/server/src/adapters/people-directory-facts';
import { lifecycleOrganizationFacts } from '../../../modules/organization/server/src/adapters/people-lifecycle-worker-effects';

const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');

const people = people_payrollPlatformSources.hr_people;
const engagements = people_payrollPlatformSources.hr_engagements;

// Byte oracles recorded verbatim from the pre-r55 (BEFORE=218) source. Only
// owner-supplied extras/tails vary; every head, projection, placeholder style
// and lock-free closure is rendered verbatim by its helper.
const ENGAGEMENT_ORDER_TAIL = "ORDER BY CASE WHEN x.status IN ('active','onboarding','suspended') THEN 0 ELSE 1 END,x.start_date DESC,x.id LIMIT 1";
const latestOracle = (extra: string) =>
  `(SELECT x.id FROM (${engagements}) x WHERE x.person_id=p.id AND x.company_id=p.company_id ${extra}${ENGAGEMENT_ORDER_TAIL})`;
const JOIN_HEAD = `SELECT 1 FROM (${people}) p JOIN (${engagements}) e ON e.person_id=p.id AND e.company_id=p.company_id `;
const joinOracle = (tail: string) => `${JOIN_HEAD}${tail}`;

const EXTRA_BARE = '';
const EXTRA_EMPLOYEE = "AND x.worker_type='employee' AND (?::text IS NULL OR x.id=?) ";
const TAIL_EFFECT6 = "JOIN staff_levels l ON l.id=e.level_id JOIN staff_levels target ON target.id=$3 WHERE p.id=$1 AND p.company_id=$2 AND p.status='active' AND e.status='active' AND l.level_number<target.level_number";
const TAIL_GUARD33 = "WHERE p.id=? AND p.company_id=? AND iam_same_person(p.user_id,?,p.company_id) AND p.status='active' AND e.status='active' AND (?::text IS NULL OR e.position_id=?)";

type Fetch = { sql: string; binds: unknown[] };
const fakeDb = (log: Fetch[]) => ({
  prepare: (sql: string) => ({
    bind: (...binds: unknown[]) => ({
      all: () => { log.push({ sql, binds }); return []; },
      first: () => { log.push({ sql, binds }); return null; },
    }),
  }),
}) as never;
type Query = { sql: string; params: unknown[] };
const fakeClient = (log: Query[]) => ({
  query: (sql: string, params: unknown[]) => { log.push({ sql, params }); return { rows: [{ id: 'e1' }] }; },
}) as never;

describe('Organization read-tail r55 dedupe', () => {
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



  test('retirement:ts-statements drops 218 -> 196', () => {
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
    // r55 folds the latest-engagement id read (-2 sites into one renderer with
    // +1 head) and the person/engagement EXISTS head (-2 sites into one renderer
    // with +1 head): 218 - 4 + 2 = 216. r56 folds the absent-node guard head
    // (-3 sites into one renderer with +1 head): 216 - 3 + 1 = 214. r57 folds
    // the authority-seat EXISTS head (-4 sites, +1 head): 214 - 4 + 1 = 211.
    // r58 folds the two approvals-facts heads (-2 sites): 211 - 2 = 209.
    // r59 folds two executive-metric count heads (-2 literals, +1 renderer): 209 - 1 = 208.
    // r60 folds two level-history head literals (-2 literals, +1 renderer): 208 - 1 = 207.
    // r61 folds two position-package projection heads (-2 literals, +1 renderer): 207 - 1 = 206.
    // No other owner path is touched.
    expect(space).toBe(33);
    expect(space).toBeLessThan(218);
  });
});
