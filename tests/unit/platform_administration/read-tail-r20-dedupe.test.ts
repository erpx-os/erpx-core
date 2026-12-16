import { describe, expect, test, vi } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { resolve } from 'node:path';

vi.mock('server-only', () => ({}));

import { derivedSourceExistsSql } from '../../../modules/platform-administration/server/src/adapters/release-predicate';
import { platformOwnerProjectionSources as identityAccessSources } from '@erpx/identity-access-server/public/platform-owner-projection-sources';
import { productionScope, criteriaForScope } from '@erpx/platform-catalogue/production-scope';
import { setIdentityControlReadForTest } from '../../../modules/identity-access/server/src/adapters/native-control-read-plan';

const srcRoot = resolve(__dirname, '../../../modules/platform-administration/server/src');
const source = (relative: string) => readFileSync(resolve(srcRoot, relative), 'utf8');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');

const oracle: Record<string, string> = {};
const planRust = readFileSync(resolve(__dirname, '../../../modules/identity-access/server/src/adapters/control_read_plan.rs'), 'utf8');
for (const match of planRust.matchAll(/pub const SQL_SRC_([A-Z_]+): &str =\s*\n\s*"((?:[^"\\]|\\.)*)";/g)) {
  const name = match[1];
  const sql = match[2];
  if (name !== undefined && sql !== undefined)
    oracle[`pc_src_${name.toLowerCase()}`] = sql.replace(/\\"/g, '"');
}
setIdentityControlReadForTest(async kind => ({ sql: oracle[kind] ?? '', values: [] }));

const assignments = (await identityAccessSources()).assignments;
const criteria = criteriaForScope(productionScope.version)
  .map(row => `('${row.id.replaceAll("'", "''")}','${row.permission.replaceAll("'", "''")}')`).join(',');

// Byte oracles captured from the BEFORE=26 source. Each rendered head is
// byte-identical to the former inline copy; neither remains inline after r20.
const pre = {
  reviews: `SELECT 1 FROM (${assignments}) a WHERE a.id=g.assignment_id
    AND a.company_id=g.company_id AND a.user_id=g.reviewer_id AND a.scope_kind='holding'
    AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(a.role,a.company_id,g.permission)
    AND NOT iam_same_person(g.reviewer_id,?,g.company_id)`,
  required: `SELECT 1 FROM (VALUES ${criteria}) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (${assignments}) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id))`,
};

const preSha: Record<keyof typeof pre, string> = {
  reviews: '9cf3c9e88b473a626d2dc0e810653435e335a1a8da41218709b1cf80accd44d1',
  required: '2bbc2864a5929308069892b4ad887c60f5fac0ba9708d65267bd0da79e2986c4',
};

describe('Platform Administration r20 derived-source EXISTS head fold', () => {
  test('both derived-source heads render byte-identically through one parameterized head', () => {
    const after = {
      reviews: derivedSourceExistsSql(assignments, 'a', `a.id=g.assignment_id
    AND a.company_id=g.company_id AND a.user_id=g.reviewer_id AND a.scope_kind='holding'
    AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(a.role,a.company_id,g.permission)
    AND NOT iam_same_person(g.reviewer_id,?,g.company_id)`),
      required: derivedSourceExistsSql(`VALUES ${criteria}`, 'AS required(id,permission)', `NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (${assignments}) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id))`),
    };
    const headSelects: Record<keyof typeof pre, number> = { reviews: 2, required: 3 };
    for (const key of Object.keys(pre) as Array<keyof typeof pre>) {
      expect(after[key]).toBe(pre[key]);
      expect(sha(after[key])).toBe(preSha[key]);
      expect(after[key].split('SELECT ').length - 1).toBe(headSelects[key]);
      expect(after[key]).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
    expect(after.reviews.match(/\?/g)).toHaveLength(1);
    expect(after.required.match(/\?/g) ?? []).toHaveLength(0);
  });

  test('the two former heads are one owner-local head with two composed callers', () => {
    const predicate = source('adapters/release-predicate.ts');
    const acceptance = source('adapters/release-acceptance.ts');
    expect(predicate.match(/export function derivedSourceExistsSql/g)).toHaveLength(1);
    expect(predicate).toContain('platformReadHeads.selectOneFromWhere');
    expect(predicate.split('`SELECT 1 FROM ${from}${gap}WHERE ${where}`').length - 1).toBe(0);
    expect(predicate).toContain('return selectOneFromWhereSql(`(${source}) ${alias}`, predicate);');
    expect(predicate).toContain('derivedSourceExistsSql(`VALUES ${criteria}`,\'AS required(id,permission)\', requiredGate)');
    expect(predicate).toContain('fillReadHead(predicateTemplates.requiredGate');
    expect(acceptance).toContain('nativeReleaseAcceptanceReviews(companyId,row.id,row.requested_by)');
    expect(acceptance).not.toContain('derivedSourceExistsSql(identity_accessPlatformSources');
    expect(predicate).not.toContain('NOT EXISTS(SELECT 1 FROM (VALUES ${criteria})');
    expect(acceptance).not.toContain('EXISTS(SELECT 1 FROM (${identity_accessPlatformSources.assignments}) a WHERE');
  });

  test('locks, native writes, the engineering fence and prior families are untouched', () => {
    expect(source('adapters/release-acceptance.ts')).toContain('nativePlatformLock(db,"pl_lock_release_row",[actor.companyId,id])');
    expect(source('adapters/pms-rollout-guards.ts')).toContain('nativePlatformLock(db,"pl_lock_release_acceptance_share",[release.release.id])');
    expect(source('adapters/collaboration-reply-rollout.ts')).toContain("nativePlatformLock(db,'pl_lock_engineering_reply',[company])");
    expect(source('adapters/company-release-attachment-read-sources.ts')).toContain("nativePlatformLock(database,'pl_lock_release_attachment_sources')");
    expect(source('adapters/engineering-verification.ts')).toContain('engineering-verification-sources.json');expect(source('adapters/engineering-verification-sources.json')).toContain('/*erpx-native-engineering-fence*/');
    expect(source('adapters/engineering-verification-sources.json')).toContain('pg_catalog.pg_database');
    expect(source('adapters/native-owner-write.ts')).toContain('const NATIVE_OWNER_WRITE_NOOP_SQL = selectOneSql();');
    expect(source('adapters/native-owner-write.ts')).not.toContain('export const NATIVE_OWNER_WRITE_NOOP_SQL');
    expect(source('adapters/native-owner-write.ts')).toContain('export function selectOneSql');
    // r23: the required-gate bytes moved to the Rust-owned template contract.
    expect(source('adapters/release-predicate-sources.json')).toContain('iam_assignment_active(reviewer.id');
    expect(source('adapters/release-predicate.ts')).toContain('organizationPlatformSources.company_business_acceptance');
    expect(source('adapters/release-predicate.ts')).toContain('export function releaseTableExistsSql');
    expect(source('adapters/release-predicate.ts')).toContain('function projectionSourceHeadSql');
    expect(source('adapters/release-predicate.ts')).not.toContain('export function projectionSourceHeadSql');
    expect(source('adapters/release-predicate.ts')).toContain('export function releaseAcceptanceRowSql');
    expect(source('adapters/company-release-attachment-read-sources.ts')).toContain('readNativeReleaseChildImage(actor,id)');
  });
});

describe('Platform Administration r20 retirement check', () => {
  test('retirement:ts-statements is pinned at the post-r20 25 baseline (BEFORE=26)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(0);
    expect(total).toBeLessThan(26);
  });
});
