import { describe, expect, test, vi } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { resolve } from 'node:path';

vi.mock('server-only', () => ({}));

import {
  releaseTableExistsSql,
  derivedSourceExistsSql,
  latestReleaseIdSql,
  releaseAcceptanceExistsSql,
  activeBranchCountSql,
} from '../../../modules/platform-administration/server/src/adapters/release-predicate';
import { platformReadHeads } from '../../../modules/platform-administration/server/src/adapters/platform-read-heads';
import { selectOneSql } from '../../../modules/platform-administration/server/src/adapters/native-owner-write';

const srcRoot = resolve(__dirname, '../../../modules/platform-administration/server/src');
const source = (relative: string) => readFileSync(resolve(srcRoot, relative), 'utf8');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');

// Byte oracles rendered from the current owner heads. The r17 slot carries
// no foldable TypeScript statement literal: every head is single-sourced in
// the Rust-owned JSON contracts (r22/r23) and the engineering `prior` read
// is native-owned. These pins prove that state byte-for-byte.
const pre = {
  exists: 'EXISTS(SELECT 1 FROM t WHERE x=1)',
  derived: 'SELECT 1 FROM (SRC) a WHERE a.id=?',
  latestId: '(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=? AND latest.scope_version=? ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)',
  acceptedExists: 'EXISTS(SELECT 1 FROM company_release_acceptances WHERE id=? AND company_id=? AND version=?)',
  selectOne: 'SELECT 1',
  branchCount: 'SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) organization_nodes WHERE company_id=? AND kind=\'branch\' AND status=\'active\'',
};

const preSha: Record<keyof typeof pre, string> = {
  exists: 'de646a5e8c2d1147695b8f506b610c4c1a820f59beb79e0cdbf68120e5860de2',
  derived: 'd82841ffa17c494321a6b6bf77aa3962ea49e5360f3f3318dd7b07967fa3d950',
  latestId: '099f18d97a6dd957438d0b19f9eb58bb8b092de9d7cafe500023c251dcfdeaee',
  acceptedExists: 'fde374f27683a8bad1f37e77e79da57ef3a05b31f52ce4f0f443b15531bff1d6',
  selectOne: 'e004ebd5b5532a4b85984a62f8ad48a81aa3460c1ca07701f386135d72cdecf5',
  branchCount: 'e46c250bef3d514a9259d1ac230a6226f214e030c16d183c91a850cb402db25e',
};

describe('Platform Administration read-tail r17 native-prior proof', () => {
  test('the engineering prior read is native-owned with no TypeScript SQL', () => {
    const verification = source('adapters/engineering-verification.ts');
    expect(verification).toContain('nativeEngineeringPriorRead(companyId, run)');
    expect(verification).toContain('nativeEngineeringActiveRead(companyId');
    // No SELECT literals remain in this file: the two fence probes live in
    // the Rust-owned JSON contract the generator fills.
    expect(verification.split('SELECT ').length - 1).toBe(0);
    expect(verification).toContain('engineering-verification-sources.json');
    const fence = source('adapters/engineering-verification-sources.json');
    expect(fence.split('erpx-native-engineering-fence').length - 1).toBe(1);
    expect(fence).toContain('SELECT 1 FROM pg_database d JOIN pg_roles role');
    expect(fence).toContain('SELECT 1 FROM aclexplode(');

    const http = source('adapters/native_engineering_verification_read_http.rs');
    expect(http).toContain('/api/v1/holdings/{holding_slug}/platform/engineering-verification/read/prior');
    expect(http).toContain('/api/v1/holdings/{holding_slug}/platform/engineering-verification/read/active');
  });

  test('no foldable statement literal remains in the TypeScript heads', () => {
    for (const relative of ['adapters/release-predicate.ts', 'adapters/native-owner-write.ts', 'adapters/platform-read-heads.ts']) {
      expect(source(relative).split('SELECT ').length - 1).toBe(0);
    }
    expect(platformReadHeads.selectOne).toBe('SELECT 1');
    expect(platformReadHeads.selectOneFromWhere).toBe('SELECT 1 FROM {from}{gap}WHERE {where}');
    expect(platformReadHeads.selectProjectionFrom).toBe('SELECT {columns} FROM ({projection}) {alias} WHERE {predicate}');
    expect(platformReadHeads.selectRowByPredicate).toBe('SELECT {columns} FROM {table} WHERE {predicate}{suffix}');

    const after = {
      exists: releaseTableExistsSql('t', 'x=1'),
      derived: derivedSourceExistsSql('SRC', 'a', 'a.id=?'),
      latestId: latestReleaseIdSql('?', '?'),
      acceptedExists: releaseAcceptanceExistsSql('id=? AND company_id=? AND version=?'),
      selectOne: selectOneSql(),
      branchCount: activeBranchCountSql('?'),
    };
    for (const key of Object.keys(pre) as Array<keyof typeof pre>) {
      expect(after[key]).toBe(pre[key]);
      expect(sha(after[key])).toBe(preSha[key]);
      expect(after[key]).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
    expect(after.derived.match(/\?/g)).toHaveLength(1);
    expect(after.latestId.match(/\?/g)).toHaveLength(2);
    expect(after.acceptedExists.match(/\?/g)).toHaveLength(3);
    expect(selectOneSql(' WHERE x=1')).toBe('SELECT 1 WHERE x=1');
  });

  test('the Rust-owned contracts stay pinned and no r17 adapter file exists', () => {
    expect(sha(source('adapters/platform-read-head-sources.json'))).toBe('56d4a223460335e9e612137e3cb0dca8950904c5dd259bc455b867f5cc1923ee');
    expect(sha(source('adapters/release-predicate-sources.json'))).toBe('543299dcaba06988e4c13c09e51fe93dd5fe432a526939b701589fd6047b2195');
    const adapters = resolve(srcRoot, 'adapters');
    expect(readdirSync(adapters).filter(name => name.includes('read-tail-r17'))).toHaveLength(0);
  });
});
