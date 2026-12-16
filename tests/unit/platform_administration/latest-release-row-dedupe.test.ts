import { describe, expect, test, vi } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

vi.mock('server-only', () => ({}));

import { latestReleaseRowSql } from '../../../modules/platform-administration/server/src/adapters/release-predicate';

const srcRoot = resolve(__dirname, '../../../modules/platform-administration/server/src');
const source = (relative: string) => readFileSync(resolve(srcRoot, relative), 'utf8');

// Pre-dedupe literals copied verbatim from HEAD (r13 baseline, BEFORE=35). Used
// only as byte-identity oracles; the two inline row reads are no longer present.
const preRow = (idPredicate: string) => `SELECT * FROM company_release_acceptances WHERE company_id=? ${idPredicate} ORDER BY created_at DESC,id DESC LIMIT 1`;
const preLatest = 'SELECT id FROM company_release_acceptances WHERE company_id=? AND scope_version=? ORDER BY created_at DESC,id DESC LIMIT 1';

describe('Platform Administration latest-release row parameterized-family dedupe (r13)', () => {
  test('the shared row read renders byte-identical SQL and stays read-only', () => {
    expect(latestReleaseRowSql('*', 'AND id=?')).toBe(preRow('AND id=?'));
    expect(latestReleaseRowSql('*', 'AND scope_version=?')).toBe(preRow('AND scope_version=?'));
    expect(latestReleaseRowSql('id', 'AND scope_version=?')).toBe(preLatest);
    expect(latestReleaseRowSql('*', 'AND id=?')).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('the row-read head survives once and both repository lookups compose it', () => {
    const predicate = source('adapters/release-predicate.ts');
    const acceptance = source('adapters/release-acceptance.ts');
    const heads = JSON.parse(source('adapters/platform-read-head-sources.json')) as { selectRowByPredicate: string };
    expect(predicate.match(/export function releaseAcceptanceRowSql/g)).toHaveLength(1);
    expect(predicate.match(/export function latestReleaseRowSql/g)).toHaveLength(1);
    expect(heads.selectRowByPredicate).toBe('SELECT {columns} FROM {table} WHERE {predicate}{suffix}');
    expect(predicate).toContain('fillReadHead(platformReadHeads.selectRowByPredicate, { columns, predicate, suffix, table });');
    expect(predicate).toContain("releaseAcceptanceRowSql(columns, `company_id=? ${idPredicate}`, ' ORDER BY created_at DESC,id DESC LIMIT 1')");
    expect(acceptance).toContain('nativeReleaseAcceptanceRow(companyId,releaseId,scope)');
    expect(acceptance).toContain('nativeReleaseAcceptanceLatest(companyId,scope)');
    expect(acceptance).not.toContain('latestReleaseRowSql(');
    expect(acceptance).not.toContain(preRow('AND id=?'));
    expect(acceptance).not.toContain(preRow('AND scope_version=?'));
    expect(acceptance).not.toContain(preLatest);
  });

  test('locks, the r1-r12 helpers and the latestReleaseId scalar subquery are untouched', () => {
    const predicate = source('adapters/release-predicate.ts');
    expect(source('adapters/release-acceptance.ts')).toContain('nativePlatformLock(db,"pl_lock_release_row",[actor.companyId,id])');
    expect(source('adapters/pms-rollout-guards.ts')).toContain('nativePlatformLock(db,"pl_lock_release_acceptance_share",[release.release.id])');
    expect(source('adapters/company-release-attachment-read-sources.ts')).toContain("nativePlatformLock(database,'pl_lock_release_attachment_sources')");
    for (const helper of ['releaseAcceptanceExistsSql', 'latestReleaseIdSql', 'activeBranchCountSql', 'businessAcceptanceSetupSql', 'releaseRevisionReadSql']) {
      expect(predicate).toContain(`export function ${helper}`);
    }
    expect(predicate).toContain('function thbCurrencyProbeSql');
    expect(predicate).not.toContain('export function thbCurrencyProbeSql');
    expect(predicate).not.toContain('releaseRevisionShareLockSql');
  });

  test('retirement:ts-statements stays strictly below the r13 BEFORE=35 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(35);
  });
});
