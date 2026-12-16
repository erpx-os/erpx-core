import { describe, it, expect, vi } from 'vitest';
import { readFileSync } from 'node:fs';
vi.mock('server-only', () => ({}));
import { selectOneSql } from '../../../modules/platform-administration/server/src/adapters/native-owner-write';
import { businessAcceptanceSetupSql, releaseRevisionReadSql, releaseRevisionTable } from '../../../modules/platform-administration/server/src/adapters/release-predicate';
import { productionScope } from '@erpx/platform-catalogue/production-scope';
import { platformOwnerProjectionSources as organizationPlatformSources } from '../../../modules/organization/server/src/public/platform-owner-projection-sources';

const source = (relative: string) =>
  readFileSync(new URL(`../../../modules/platform-administration/server/src/${relative}`, import.meta.url), 'utf8');
const lockContract = JSON.parse(
  source('adapters/lock-plan-sources.json'),
) as Record<string, string>;

describe('platform administration native owner-write no-op dedupe', () => {
  it('keeps exactly one canonical inert no-op SELECT', () => {
    const base = source('adapters/native-owner-write.ts');
    expect(base).toContain('const NATIVE_OWNER_WRITE_NOOP_SQL = selectOneSql();');
    expect(base).not.toContain('export const NATIVE_OWNER_WRITE_NOOP_SQL');
    expect(selectOneSql()).toBe('SELECT 1');
  });

  it('shares one owner-local one-row probe base with byte-identical suffixes', () => {
    expect(selectOneSql()).toBe('SELECT 1');
    expect(selectOneSql(' WHERE probe')).toBe('SELECT 1 WHERE probe');
    const base = source('adapters/native-owner-write.ts');
    expect(base).toContain('platformReadHeads.selectOne');
    expect(base.split('`SELECT 1${suffix}`').length - 1).toBe(0);
    const engineering = source('adapters/engineering-verification.ts');
    expect(engineering).toContain('selectOneSql(` WHERE ${predicate}`)');
    expect(engineering).not.toContain('`SELECT 1 WHERE ${predicate}`');
  });

  it('delegates the inert no-op to the native owner-write helper in every caller', () => {
    for (const file of ['adapters/release-acceptance.ts', 'adapters/attachments-finance-facts.ts']) {
      const text = source(file);
      expect(text).toContain('nativeOwnerWrite(db,');
      expect(text).not.toContain('NATIVE_OWNER_WRITE_NOOP_SQL');
      expect(text).not.toContain('db.prepare("SELECT 1")');
    }
  });

  it('pins every retired lock in the native lock-plan contract', () => {
    expect(lockContract).toEqual({
      pl_lock_scheduled_release_sources: 'LOCK TABLE company_release_acceptances,company_release_gate_reviews,company_release_revisions,company_legal_release_revisions,engineering_verification_contexts IN SHARE MODE',
      pl_lock_release_attachment_sources: 'LOCK TABLE company_release_acceptances,company_release_gate_reviews,company_release_events,company_release_revisions IN SHARE ROW EXCLUSIVE MODE',
      pl_lock_release_row: 'SELECT id FROM company_release_acceptances WHERE company_id=? AND id=? FOR UPDATE',
      pl_lock_release_revision_share: 'SELECT revision FROM company_release_revisions WHERE company_id=? FOR SHARE',
      pl_lock_legal_release_revision_share: 'SELECT revision FROM company_legal_release_revisions WHERE company_id=? FOR SHARE',
      pl_lock_release_acceptance_share: 'SELECT id FROM company_release_acceptances WHERE id=? FOR SHARE',
      pl_lock_engineering_reply: 'SELECT company_id FROM engineering_verification_contexts WHERE company_id=? FOR SHARE',
    });
  });

  it('keeps one canonical release-version guard and selects the row lock from the native contract', () => {
    const text = source('adapters/release-acceptance.ts');
    const versionGuardWhere = "company_id=? AND id=? AND version=? AND revoked_at IS NULL";
    // The guard bytes now live once in the Rust-owned JSON contract; the
    // caller selects the single pl_guard_release_version kind.
    expect(source('adapters/release-guard-plan-sources.json').split(versionGuardWhere).length - 1).toBe(1);
    expect(text).not.toContain(versionGuardWhere);
    expect(text).toContain("nativeReleaseGuard(db,key,'release-version','pl_guard_release_version',[actor.companyId,id,input.expectedVersion])");
    expect(text).not.toContain('RELEASE_VERSION_GUARD_SQL');
    expect(text.match(/'pl_guard_release_version'/g)).toHaveLength(3); // review, revoke, evidence guards
    expect(text.match(/nativePlatformLock\(db,"pl_lock_release_row"/g)).toHaveLength(2); // review and revoke
    expect(text).not.toContain('FOR UPDATE');
  });

  it('keeps one canonical revision read and reuses it in the share-lock, PMS and release acceptance', () => {
    const revisionRead = 'SELECT revision FROM ${releaseRevisionTable(scope)} WHERE company_id=?';
    const all = [
      'adapters/release-predicate.ts',
      'adapters/pms-rollout-guards.ts',
      'adapters/release-acceptance.ts',
    ].map(source).join('\n');
    expect(all.split(revisionRead).length - 1).toBe(0);
    expect(source('adapters/release-predicate.ts')).toContain("return releaseAcceptanceRowSql('revision', 'company_id=?', suffix, releaseRevisionTable(scope));");
    expect(source('adapters/release-predicate.ts')).not.toContain('lockPlanSql(');
    expect(source('adapters/release-predicate.ts')).not.toContain('releaseRevisionShareLockSql');
    expect(source('adapters/release-acceptance.ts')).toContain('nativeReleaseAcceptanceInputFacts(companyId,scope)');
    for (const file of ['adapters/pms-rollout-guards.ts', 'adapters/release-acceptance.ts']) {
      const text = source(file);
      expect(text).toContain('"pl_lock_release_revision_share"');
      expect(text).not.toContain('PL_LOCK_RELEASE_REVISION_SHARE');
      expect(text).not.toContain('PL_LOCK_LEGAL_RELEASE_REVISION_SHARE');
      expect(text).not.toContain('WHERE company_id=? FOR SHARE');
      expect(text).not.toContain('FOR SHARE');
    }
    expect(source('public/release-predicate.ts')).not.toContain('releaseRevisionShareLockSql');
  });

  it('keeps one canonical latest-release-id subquery and reuses it in release guards and predicate', () => {
    const latestBody = 'SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=';
    const predicate = source('adapters/release-predicate.ts');
    const acceptance = source('adapters/release-acceptance.ts');
    expect(`${predicate}\n${acceptance}`.split(latestBody).length - 1).toBe(0);
    expect(predicate).toContain("releaseAcceptanceRowSql('latest.id', `latest.company_id=${companyExpression} AND latest.scope_version=${scopeExpression}`");
    expect(predicate).toContain("latestReleaseIdSql('release.company_id', 'release.scope_version')");
    expect(acceptance).toContain("nativeReleaseGuard(db,key,'release-latest','pl_guard_release_latest',[actor.companyId,id,actor.companyId,scope])");
    expect(acceptance).not.toContain("latestReleaseIdSql('?','?')");
    expect(acceptance).not.toContain('WHERE latest.company_id=?');
  });

  it('keeps one canonical active-branch count subquery and reuses it in guards, inputs and predicate', () => {
    const branchBody = "organization_nodes) organization_nodes WHERE company_id=? AND kind='branch' AND status='active'";
    const predicate = source('adapters/release-predicate.ts');
    const acceptance = source('adapters/release-acceptance.ts');
    // The branch head is now composed through the shared projection-source head.
    expect(predicate).toContain('projectionSourceHeadSql(count, organizationPlatformSources.organization_nodes,');
    expect(`${predicate}\n${acceptance}`.split("organization_nodes}) ${options.qualifier ?? 'organization_nodes'} WHERE").length - 1).toBe(0);
    expect(predicate).toContain("activeBranchCountSql('release.company_id', { qualifier: 'branch' })");
    // The branch count now lives inside the Rust-owned establishment and
    // currency guard kinds; the caller selects those kinds.
    expect(acceptance).toContain("nativeReleaseGuard(db, key, 'release-establishment', 'pl_guard_release_establishment', [actor.companyId])");
    expect(acceptance).toContain("nativeReleaseGuard(db, key, 'release-currency', 'pl_guard_release_currency', [actor.companyId])");
    expect(acceptance).not.toContain("activeBranchCountSql('?')");
    expect(acceptance).not.toContain("activeBranchCountSql('?', { countAlias: 'count' })");
    expect(acceptance).not.toContain(branchBody);
    expect(predicate).not.toContain("branch WHERE branch.company_id=release.company_id");
  });

  it('keeps one canonical business-acceptance setup projection read and reuses it in release guards and inputs', () => {
    const setupBody = "FROM (${organizationPlatformSources.company_business_acceptance}) company_business_acceptance WHERE company_id=";
    const predicate = source('adapters/release-predicate.ts');
    const acceptance = source('adapters/release-acceptance.ts');
    // The setup projection head is now composed through the shared projection-source head.
    expect(predicate).toContain("projectionSourceHeadSql(columns, organizationPlatformSources.company_business_acceptance, 'company_business_acceptance'");
    expect(`${predicate}\n${acceptance}`.split(setupBody).length - 1).toBe(0);
    expect(predicate).toContain("businessAcceptanceSetupSql");
    expect(acceptance).toContain("nativeReleaseGuard(db, key, 'release-setup', 'pl_guard_release_setup', [actor.companyId, setupVersion])");
    expect(acceptance).not.toContain("businessAcceptanceSetupSql('?', { acceptedVersion: '?' })");
    expect(acceptance).not.toContain("businessAcceptanceSetupSql('?', { columns: 'version,status' })");
    expect(acceptance).not.toContain("SELECT 1 FROM (${organizationPlatformSources.company_business_acceptance})");
    expect(acceptance).not.toContain("SELECT version,status FROM (${organizationPlatformSources.company_business_acceptance})");
  });

  it('generates byte-identical setup SQL for the guard and the inputs read', () => {
    const projection = organizationPlatformSources.company_business_acceptance;
    expect(businessAcceptanceSetupSql('?', { acceptedVersion: '?' })).toBe(
      `SELECT 1 FROM (${projection}) company_business_acceptance WHERE company_id=? AND status='accepted' AND version=?`,
    );
    expect(businessAcceptanceSetupSql('?', { columns: 'version,status' })).toBe(
      `SELECT version,status FROM (${projection}) company_business_acceptance WHERE company_id=?`,
    );
  });

  it('generates byte-identical revision read SQL with the caller suffix appended', () => {
    const scope = productionScope.version;
    const base = releaseRevisionReadSql(scope);
    expect(base).toBe(`SELECT revision FROM ${releaseRevisionTable(scope)} WHERE company_id=?`);
    expect(releaseRevisionReadSql(scope, ' FOR SHARE')).toBe(`${base} FOR SHARE`);
  });
});
