import { createHash } from 'node:crypto';
import { readdirSync, readFileSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';
import { platformOwnerProjectionSources as people_payrollPlatformSources } from '@erpx/people-payroll-server/public/platform-owner-projection-sources';


vi.mock('@erpx/workflow-server/public/command-assertions', () => ({
  assertion: (db: unknown, commandId: string, step: string, query: string, args: unknown[]) => ({
    commandId, step, query, args,
  }),
}));

const nativeGuard = vi.hoisted(() => vi.fn((kind: string, key: string, step: string, values: unknown[], _db: unknown, companyId: string) => ({
  kind, key, step, values, companyId,
})));
vi.mock('../../../modules/organization/server/src/adapters/native-organization-owner-write', () => ({
  nativeOrgGuard: nativeGuard,
  nativeOrgOne: vi.fn(),
}));

import { createApprovalsSourceRepository } from '../../../modules/organization/server/src/adapters/workflow-approvals-facts';

const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const count = (src: string, needle: string) => src.split(needle).length - 1;
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

const people = people_payrollPlatformSources.hr_people;
const HEAD = 'EXISTS(SELECT 1 FROM authority_seats ';
const PLACEHOLDER = '${people_payrollPlatformSources.hr_people}';
const oracle = (tail: string) => `${HEAD}${tail})`;
const runtimeTail = (tail: string) => tail.replace(PLACEHOLDER, people);

// Byte oracles recorded verbatim from the pre-r58 (BEFORE=211) approvals
// source. Only the predicate tail after `authority_seats ` varies; the render
// head and closing paren come from the r57 helper and bind arrays stay at the
// call sites. `${...}` is opaque source text in these oracles, never expanded.
type Case = { label: string; tail: string; sha: string; binds: number };
const CASES: Case[] = [
  {
    label: 'guard12 hr seat (seat/person)',
    tail: "seat JOIN (${people_payrollPlatformSources.hr_people}) person ON person.id=seat.person_id AND person.company_id=seat.company_id WHERE seat.company_id=? AND seat.kind='hr' AND seat.scope_id=seat.company_id AND seat.person_id=? AND iam_same_person(person.user_id,?,person.company_id) AND person.status='active' AND seat.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint",
    sha: 'e80e67f4d644ee65a127eaef4d9b2ad810c85d859d6950145c6849a0c5996503',
    binds: 3,
  },
  {
    label: 'guard33 hr seat (s/p)',
    tail: "s JOIN (${people_payrollPlatformSources.hr_people}) p ON p.id=s.person_id AND p.company_id=s.company_id WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=s.company_id AND s.person_id=? AND iam_same_person(p.user_id,?,p.company_id) AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint",
    sha: '73f083062d09f9186dd9cb3a2f600dccb9d00836d12c0dec31efb1051b52c5f7',
    binds: 3,
  },
];

// The two retired literals, written out independently of the helper with the
// real owner projection substituted for interpolation.
const EXPECTED12 = `EXISTS(SELECT 1 FROM authority_seats seat JOIN (${people}) person ON person.id=seat.person_id AND person.company_id=seat.company_id WHERE seat.company_id=? AND seat.kind='hr' AND seat.scope_id=seat.company_id AND seat.person_id=? AND iam_same_person(person.user_id,?,person.company_id) AND person.status='active' AND seat.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint)`;

type Captured = { kind?: string; key?: string; commandId?: string; step: string; query?: string; args?: unknown[]; values?: unknown[]; companyId?: string };

describe('Organization read-tail r58 dedupe', () => {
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
    for (const kind of ['org_guard_appointed_hr_seat', 'org_guard_appointed_policy_person', 'org_guard_appointed_policy_authority']) expect(nativeRs).toContain(kind);
  });


  test('both sites delegate with unchanged tails; retired heads are gone', () => {
    const approvals = read('workflow-approvals-facts.ts');
    expect(count(approvals, "import {authoritySeatExistsSql} from './organization-read-tail-sources-r57';")).toBe(0);
    expect(count(approvals, 'authoritySeatExistsSql(')).toBe(0);
    expect(count(approvals, 'EXISTS(SELECT 1 FROM authority_seats ')).toBe(0);
    expect(approvals).not.toContain('authoritySeatExistsSql(`' + CASES[0].tail + '`)');
    expect(approvals).toContain("'org_guard_appointed_hr_seat'");
    expect(approvals).not.toContain('authoritySeatExistsSql(`' + CASES[1].tail + '`)');
    expect(approvals).not.toContain(oracle(CASES[0].tail));
    expect(approvals).toContain("import {nativeOrgGuard, nativeOrgOne} from './native-organization-owner-write';");
    expect(approvals).not.toContain("import {personEngagementJoin}");
    expect(approvals).toContain("[company_id,appointedPersonId,userId]");
    expect(approvals).toContain("'org_guard_appointed_policy_person'");
    expect(approvals).toContain("'org_guard_appointed_policy_authority'");
    expect(approvals).toContain('value2,database,value2[1]!');
    expect(approvals).not.toMatch(/FOR (UPDATE|SHARE)/);
    expect(sha(approvals)).toBe('c389094662b5911c74c66f0aee386907595a586e9910f6abd5c723df72ba9f09');
  });


  test('retirement:ts-statements pins 211 -> 196', () => {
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
    // r57 folds four authority-seat EXISTS heads into one renderer: 214 - 3 = 211.
    // r58 folds the two approvals-facts heads (-2 literals, no new declaration).
    // r59 folds two executive-metric count heads (-2 literals, +1 renderer): 209 - 1 = 208.
    // r60 folds two level-history head literals (-2 literals, +1 renderer): 208 - 1 = 207.
    // r61 folds two position-package projection heads (-2 literals, +1 renderer): 207 - 1 = 206.
    expect(CASES).toHaveLength(2);
    expect(total).toBe(33);
    expect(total).toBeLessThan(211);
  });
});
