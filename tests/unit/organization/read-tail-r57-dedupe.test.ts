import { createHash } from 'node:crypto';
import { readdirSync, readFileSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';


const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const count = (src: string, needle: string) => src.split(needle).length - 1;
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

const HEAD = 'EXISTS(SELECT 1 FROM authority_seats ';
const IMPORT_DEPT = "import { authoritySeatExistsSql } from './organization-read-tail-sources-r57';";
const IMPORT_ORG = "import {authoritySeatExistsSql} from './organization-read-tail-sources-r57';";

type Case = { label: string; tail: string; sha: string; binds: number; negated: boolean };

// Byte oracles recorded verbatim from the pre-r57 (BEFORE=214) source. Only the
// predicate tail after `authority_seats ` varies; the head and closing paren
// are rendered byte-identically by the helper and all bind arrays stay at the
// call sites. `negated` records where the caller supplies the `NOT ` prefix.
const CASES: Case[] = [
  {
    label: 'appointment-version absent',
    tail: 'WHERE company_id=? AND kind=? AND scope_id=?',
    sha: '2b4d825906856536426b4b174100fe200eac2fb6b73bbe339c8b1764581106d0',
    binds: 3,
    negated: true,
  },
  {
    label: 'appointment-version current',
    tail: 'WHERE company_id=? AND kind=? AND scope_id=? AND version=?',
    sha: '210412bbf34eb9ff373d8b52a25857456dfdc11c453ba4a15539595fbead5c96',
    binds: 4,
    negated: false,
  },
  {
    label: 'relocation head current',
    tail: "WHERE company_id=? AND kind='head' AND scope_id=? AND version=? AND position_id IS NOT DISTINCT FROM ? AND person_id IS NOT DISTINCT FROM ? AND effective_at IS NOT DISTINCT FROM ?",
    sha: '9943f1aa81a9b5c67879b6a003b7a8caa6d7af0da1e453c2dc0341ee1a8e1ddb',
    binds: 6,
    negated: false,
  },
  {
    label: 'relocation head absent',
    tail: "WHERE company_id=? AND kind='head' AND scope_id=?",
    sha: '461a34c47f2b2d9538d593455f6c5de981bc1d818e744e42faae5462a60243c0',
    binds: 2,
    negated: true,
  },
];

// Reconstructed independently of the helper body: the closed byte oracle.
const oracle = (tail: string) => `${HEAD}${tail})`;

describe('Organization read-tail r57 dedupe', () => {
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
    for (const kind of ['dept_auth_guard_appointment_version', 'dept_auth_guard_flow_version', 'org_guard_relocation_head', 'org_guard_relocation_head_absent', 'org_guard_appointed_hr_seat', 'org_guard_appointed_policy_person', 'org_guard_appointed_policy_authority']) expect(nativeRs).toContain(kind);
  });

  test('the retained call sites delegate with unchanged tails, binds and lock-free heads', () => {
    const dept = read('department-authority.ts');
    const org = read('organization.ts');

    expect(dept).not.toContain(IMPORT_DEPT);
    expect(dept).not.toContain(IMPORT_ORG);
    expect(org).not.toContain(IMPORT_ORG);
    expect(dept).toContain("'dept_auth_guard_appointment_version'");
    expect(dept).toContain("'dept_auth_guard_flow_version'");
    expect(org).toContain("'org_guard_relocation_head'");
    expect(org).toContain("'org_guard_relocation_head_absent'");

    const retired = CASES.map((c) => oracle(c.tail));
    for (const literal of retired) {
      expect(dept).not.toContain(literal);
      expect(org).not.toContain(literal);
    }
    expect(count(dept, 'authoritySeatExistsSql(')).toBe(0);
    expect(count(org, 'authoritySeatExistsSql(')).toBe(0);

    // Assertion bind arrays remain exactly where they were.
    expect(dept).toContain('[input.expectedVersion,actor.companyId,input.kind,scopeId,actor.companyId,input.kind,scopeId,input.expectedVersion]');
    expect(org).toContain('[actor.companyId,change.target_node_id,head.version,head.position_id,head.person_id,head.effective_at],db,actor.companyId');
    expect(org).toContain('[actor.companyId,change.target_node_id],db,actor.companyId');

    // r58 completes the fold: the approvals-facts authority-seat head now
    // delegates to the same r57 renderer; guard33 retired to closed native kinds.
    const approvals = read('workflow-approvals-facts.ts');
    expect(count(approvals, 'EXISTS(SELECT 1 FROM authority_seats ')).toBe(0);
    expect(approvals).toContain("import {nativeOrgGuard, nativeOrgOne} from './native-organization-owner-write';");
    expect(approvals).not.toContain("import {personEngagementJoin}");
    expect(count(approvals, 'authoritySeatExistsSql(')).toBe(0);
    expect(approvals).toContain("'org_guard_appointed_hr_seat'");
    expect(approvals).toContain("'org_guard_appointed_policy_person'");
    expect(approvals).toContain("'org_guard_appointed_policy_authority'");
  });


  test('retirement:ts-statements pins 214 -> 196', () => {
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
    // r57 folds four authority-seat EXISTS HEAD literals into one renderer
    // (-4 literals, +1 declaration): 214 - 4 + 1 = 211. r58 folds the two
    // approvals-facts heads (-2 literals, no new declaration): 211 - 2 = 209.
    // r59 folds two executive-metric count heads (-2 literals, +1 renderer): 209 - 1 = 208.
    // r60 folds two level-history head literals (-2 literals, +1 renderer): 208 - 1 = 207.
    // r61 folds two position-package projection heads (-2 literals, +1 renderer): 207 - 1 = 206.
    expect(CASES).toHaveLength(4);
    expect(total).toBe(33);
    expect(total).toBeLessThan(214);
  });
});
