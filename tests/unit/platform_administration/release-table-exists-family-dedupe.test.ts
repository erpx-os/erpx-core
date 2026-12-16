import { describe, expect, test, vi } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

vi.mock('server-only', () => ({}));

import { productionScope } from '@erpx/platform-catalogue/production-scope';
import { releaseRevisionTable, releaseTableExistsSql } from '../../../modules/platform-administration/server/src/adapters/release-predicate';

const srcRoot = resolve(__dirname, '../../../modules/platform-administration/server/src');
const source = (relative: string) => readFileSync(resolve(srcRoot, relative), 'utf8');

// Pre-dedupe renderings copied verbatim from the BEFORE=32 source. They are
// byte-identity oracles only: neither statement remains inline after r10.
const preFeatureRelease = (rev: string) => `EXISTS(SELECT 1 FROM company_release_acceptances r JOIN ${rev} c ON c.company_id=r.company_id
          WHERE r.id=? AND r.company_id=? AND r.version=? AND r.revoked_at IS NULL AND r.configuration_revision=c.revision
          AND r.scope_version=? AND r.software_version=?)`;
const preConfiguration = (rev: string) => `EXISTS(SELECT 1 FROM ${rev} WHERE company_id=? AND revision=?)`;

describe('Platform Administration release-table EXISTS SELECT-head family dedupe (r10)', () => {
  test('the one parameterized SELECT head renders byte-identically for both family callers', () => {
    const rev = releaseRevisionTable(productionScope.version);
    expect(releaseTableExistsSql(rev, 'company_id=? AND revision=?')).toBe(preConfiguration(rev));
    expect(releaseTableExistsSql(
      `company_release_acceptances r JOIN ${rev} c ON c.company_id=r.company_id`,
      `r.id=? AND r.company_id=? AND r.version=? AND r.revoked_at IS NULL AND r.configuration_revision=c.revision
          AND r.scope_version=? AND r.software_version=?`,
      `
          `,
    )).toBe(preFeatureRelease(rev));
    expect(releaseTableExistsSql('t', 'x=1')).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('the head survives once and both guards are composed through it', () => {
    const predicate = source('adapters/release-predicate.ts');
    const acceptance = source('adapters/release-acceptance.ts');
    const pms = source('adapters/pms-rollout-guards.ts');
    const all = `${predicate}\n${acceptance}\n${pms}`;
    expect(predicate.match(/export function releaseTableExistsSql/g)).toHaveLength(1);
    expect(predicate).toContain('platformReadHeads.selectOneFromWhere');
    expect(predicate.split('`SELECT 1 FROM ${from}${gap}WHERE ${where}`').length - 1).toBe(0);
    expect(predicate).toContain('return `EXISTS(${selectOneFromWhereSql(from, where, gap)})`;');
    // Both guards now select Rust-owned kinds via nativeReleaseGuard; the
    // SELECT-head bytes live once in release-guard-plan-sources.json.
    expect(acceptance).toContain("nativeReleaseGuard(db, key, 'release-configuration', scope===legalProductionScope.version?'pl_guard_legal_release_configuration':'pl_guard_release_configuration', [actor.companyId, revision])");
    expect(pms).toContain("nativeReleaseGuard(db, key, 'feature-release', scope===legalProductionScope.version?'pl_guard_pms_legal_feature_release':'pl_guard_pms_feature_release', [release.release.id, actor.companyId, release.release.version, scope, artifact.softwareVersion])");
    expect(acceptance).not.toContain('releaseTableExistsSql(');
    expect(pms).not.toContain('releaseTableExistsSql(');
    expect(all).not.toContain(preConfiguration('${releaseRevisionTable(scope)}'));
  });

  test('locks, native reads and prior helpers are untouched', () => {
    const predicate = source('adapters/release-predicate.ts');
    expect(source('adapters/release-acceptance.ts')).toContain('nativePlatformLock(db,"pl_lock_release_row",[actor.companyId,id])');
    expect(source('adapters/pms-rollout-guards.ts')).toContain('nativePlatformLock(db,"pl_lock_release_acceptance_share",[release.release.id])');
    expect(source('adapters/collaboration-reply-rollout.ts')).toContain("nativePlatformLock(db,'pl_lock_engineering_reply',[company])");
    expect(source('adapters/engineering-verification.ts')).not.toContain('SELECT source_fingerprint,software_version,release_manifest_sha256 FROM engineering_verification_contexts WHERE company_id=? AND run_id=?');
    expect(source('adapters/engineering-verification.ts')).toContain('nativeEngineeringPriorRead(companyId, run)');
    for (const helper of ['releaseAcceptanceExistsSql', 'latestReleaseIdSql', 'activeBranchCountSql', 'businessAcceptanceSetupSql', 'releaseRevisionReadSql', 'releaseAcceptanceRowSql', 'latestReleaseRowSql']) {
      expect(predicate).toContain(`export function ${helper}`);
    }
    expect(predicate).toContain('export async function releaseCurrencyPredicate');
    expect(predicate).toContain('function thbCurrencyProbeSql');
    expect(predicate).not.toContain('export function thbCurrencyProbeSql');
    expect(predicate).not.toContain('releaseRevisionShareLockSql');
    expect(source('public/release-predicate.ts')).not.toContain('releaseRevisionShareLockSql');
    expect(source('adapters/company-release-attachment-read-sources.ts')).toContain('readNativeReleaseChildImage(actor,id)');
    expect(source('adapters/native-owner-write.ts')).toContain('export function selectOneSql');
  });

  test('retirement:ts-statements stays strictly below the r10 BEFORE=32 baseline', () => {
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
  });
});
