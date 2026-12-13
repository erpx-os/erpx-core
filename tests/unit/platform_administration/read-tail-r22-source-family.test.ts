import { describe, expect, test, vi } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { resolve } from 'node:path';

vi.mock('server-only', () => ({}));

import { platformReadHeads } from '../../../modules/platform-administration/server/src/adapters/platform-read-heads';
import { selectOneSql } from '../../../modules/platform-administration/server/src/adapters/native-owner-write';
import {
  derivedSourceExistsSql,
  releaseAcceptanceRowSql,
  releaseTableExistsSql,
} from '../../../modules/platform-administration/server/src/adapters/release-predicate';

const srcRoot = resolve(__dirname, '../../../modules/platform-administration/server/src');
const source = (relative: string) => readFileSync(resolve(srcRoot, relative), 'utf8');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');

describe('Platform Administration native read-head contract family (r22)', () => {
  test('the Rust-owned JSON contract keeps the retired literal bytes', () => {
    const contract = source('adapters/platform-read-head-sources.json');
    expect(sha(contract)).toBe('56d4a223460335e9e612137e3cb0dca8950904c5dd259bc455b867f5cc1923ee');
    expect(contract).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|FOR UPDATE|FOR SHARE|LOCK TABLE|pg_advisory/);
    expect(platformReadHeads.selectOne).toBe('SELECT 1');
    expect(platformReadHeads.selectOneFromWhere).toBe('SELECT 1 FROM {from}{gap}WHERE {where}');
    expect(platformReadHeads.selectProjectionFrom).toBe('SELECT {columns} FROM ({projection}) {alias} WHERE {predicate}');
    expect(platformReadHeads.selectRowByPredicate).toBe('SELECT {columns} FROM {table} WHERE {predicate}{suffix}');
    expect(platformReadHeads.workforceScopeProbe).toBe('SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE ');
    expect(platformReadHeads.databaseIdentityRead).toBe('SELECT current_database() name,current_user owner,');
  });

  test('every renderer keeps the pre-fold statement bytes and bind shape', () => {
    expect(selectOneSql()).toBe('SELECT 1');
    expect(selectOneSql(' WHERE probe')).toBe('SELECT 1 WHERE probe');
    expect(selectOneSql(' WHERE a=? AND b=?').match(/\?/g)).toHaveLength(2);

    expect(releaseTableExistsSql('t', 'x=1')).toBe('EXISTS(SELECT 1 FROM t WHERE x=1)');
    expect(releaseTableExistsSql('t', 'x=1', '\n  ')).toBe('EXISTS(SELECT 1 FROM t\n  WHERE x=1)');
    expect(releaseTableExistsSql('t', 'x=1', ' ')).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    expect(derivedSourceExistsSql('SRC', 'c', 'c.x=1')).toBe('SELECT 1 FROM (SRC) c WHERE c.x=1');

    const predicate = source('adapters/release-predicate.ts');
    expect(predicate).toContain('function projectionSourceHeadSql');
    expect(predicate).not.toContain('export function projectionSourceHeadSql');
    expect(predicate).toContain('function selectOneFromWhereSql');
    expect(predicate).not.toContain('export function selectOneFromWhereSql');

    expect(releaseAcceptanceRowSql('version,revoked_at', 'company_id=? AND id=?')).toBe('SELECT version,revoked_at FROM company_release_acceptances WHERE company_id=? AND id=?');
    expect(releaseAcceptanceRowSql('revision', 'company_id=?', ' FOR SHARE', 'company_release_revisions')).toBe('SELECT revision FROM company_release_revisions WHERE company_id=? FOR SHARE');

    const usage = source('adapters/native_platform_usage/postgres.rs');
    expect(usage).toContain('pub const EXECUTIVE_USAGE_SQL');
    expect(usage).toContain('SELECT company_id,to_char(to_timestamp(created_at/1000.0) AT TIME ZONE');
  });

  test('owner-controlled fragments are inserted literally, never as replacement patterns', () => {
    expect(releaseTableExistsSql('t.$&', 'x.$1', ' $2')).toBe('EXISTS(SELECT 1 FROM t.$& $2WHERE x.$1)');
    expect(derivedSourceExistsSql('S.$1', 'a.$2', 'p.$3')).toBe('SELECT 1 FROM (S.$1) a.$2 WHERE p.$3');
    expect(releaseAcceptanceRowSql('c.$&', 'p.$1', ' s.$2', 't.$3')).toBe('SELECT c.$& FROM t.$3 WHERE p.$1 s.$2');
    for (const sql of [
      derivedSourceExistsSql('t.$&', 'a', 'x.$1'),
      releaseAcceptanceRowSql('c.$&', 'p.$1', '', 't.$3'),
    ]) {
      expect(sql).not.toContain('{from}');
      expect(sql).not.toContain('{where}');
      expect(sql).not.toContain('{columns}');
      expect(sql).not.toContain('{projection}');
      expect(sql).not.toContain('{alias}');
      expect(sql).not.toContain('{predicate}');
      expect(sql).not.toContain('{suffix}');
      expect(sql).not.toContain('{table}');
    }
  });

  test('the replaced TypeScript literals are deleted and bound to the native contract', () => {
    const helper = source('adapters/platform-read-heads.ts');
    expect(helper).toContain('platform-read-head-sources.json');
    expect(helper).not.toContain('SELECT ');
    expect(helper).not.toContain('INSERT ');
    expect(helper).not.toContain('recordsUsageProjection');
    expect(source('adapters/platform_read_head.rs')).not.toContain('records_usage_projection');

    const ownerWrite = source('adapters/native-owner-write.ts');
    expect(ownerWrite).toContain('platformReadHeads.selectOne');
    expect(ownerWrite).not.toContain('SELECT 1');

    expect(source('adapters/native_platform_usage/postgres.rs')).toContain('FROM (SELECT company_id,created_at FROM executive_generation_jobs) executive_generation_jobs');

    const attachment = source('adapters/company-release-attachment-read.ts');
    // Lane874: byte-identical identity-owner whole statement, planned natively.
    expect(attachment).toContain('identityAccessWorkforceActorScope(database,actor)');
    expect(attachment).not.toContain('platformReadHeads.workforceScopeProbe');
    expect(attachment).not.toContain('currentAssignmentReadScope(');
    expect(attachment).not.toContain('SELECT 1 FROM(SELECT ?::text');

    const engineering = source('adapters/engineering-verification.ts');
    expect(engineering).toContain('platformReadHeads.databaseIdentityRead');
    expect(engineering).not.toContain('SELECT current_database() name');

    const predicate = source('adapters/release-predicate.ts');
    expect(predicate).toContain('platformReadHeads.selectOneFromWhere');
    expect(predicate).toContain('platformReadHeads.selectProjectionFrom');
    expect(predicate).toContain('platformReadHeads.selectRowByPredicate');
    expect(predicate).not.toContain('`SELECT 1 FROM ${from}${gap}WHERE ${where}`');
    expect(predicate).not.toContain('`SELECT ${columns} FROM (${projection}) ${alias} WHERE ${predicate}`');
    expect(predicate).not.toContain('`SELECT ${columns} FROM ${table} WHERE ${predicate}${suffix}`');
  });

  test('locks, the pg_catalog fence, native-write placeholders and native routes are untouched', () => {
    expect(source('adapters/release-acceptance.ts')).toContain('nativePlatformLock(db,"pl_lock_release_row",[actor.companyId,id])');
    expect(source('adapters/pms-rollout-guards.ts')).toContain('nativePlatformLock(db,"pl_lock_release_acceptance_share",[release.release.id])');
    expect(source('adapters/collaboration-reply-rollout.ts')).toContain("nativePlatformLock(db,'pl_lock_engineering_reply',[company])");
    expect(source('adapters/engineering-verification.ts')).toContain('engineering-verification-sources.json');expect(source('adapters/engineering-verification-sources.json')).toContain('/*erpx-native-engineering-fence*/');
    expect(source('adapters/engineering-verification-sources.json')).toContain('pg_catalog.pg_database');
    expect(source('adapters/native-owner-write.ts')).toContain('const NATIVE_OWNER_WRITE_NOOP_SQL = selectOneSql();');
    expect(source('adapters/native-owner-write.ts')).not.toContain('export const NATIVE_OWNER_WRITE_NOOP_SQL');
    expect(source('adapters/native-owner-write.ts')).toContain('export function selectOneSql');
    expect(source('public/release-predicate.ts')).not.toContain('releaseRevisionShareLockSql');
    expect(source('adapters/native-platform-lock.ts')).toContain('function lockPlanSql');
    expect(source('adapters/native-platform-lock.ts')).not.toContain('export function lockPlanSql');
    expect(source('public/release-acceptance.ts')).not.toContain('releaseSubmitSchema');
  });

  test('retirement:ts-statements drops from the 18-token owner tail to 2 (r23)', () => {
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
    expect(total).toBeLessThan(18);
  });
});
