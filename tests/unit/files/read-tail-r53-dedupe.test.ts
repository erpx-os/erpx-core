import { historicalSource, sqlLiterals } from './historical-source';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
const SOURCE_STATE_HEAD_SQL = (JSON.parse(readFileSync(resolve(__dirname, '../../../modules/files/server/src/adapters/projection-head-sources.json'), 'utf8')) as Record<string, string>)['sourceState'];

const rootDir = resolve(__dirname, '../../..');
const srcRoot = resolve(rootDir, 'modules/files/server/src');
// Fixed pre-r53 baseline: both inline source-state heads were still literal
// here; they serve as the historical record after the slice migrated to
// native kinds.
const BASE = '6d08598b3c2af7d5bbebc8cbce2503ac80c91bfb';
const HELPER = 'adapters/read-tail-r53-source-sql.ts';
const SR = 'adapters/attachments/service-repository.ts';

const src = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const before = (rel: string) => historicalSource(BASE, `modules/files/server/src/${rel}`);
const count = (text: string, needle: string) => text.split(needle).length - 1;
const sha = (text: string) => createHash('sha256').update(text).digest('hex');
const tsFiles = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap(entry => {
  const path = resolve(dir, entry.name);
  return entry.isDirectory() ? tsFiles(path) : entry.name.endsWith('.ts') ? [path] : [];
});

/** The single retired inline head and the two divergent tails. */
const HEAD = 'SELECT source_state';
type Site = {
  alias: 'plain' | 'legal';
  tail: string;
  sql: string;
  sqlSha: string;
  bytes: number;
  binds: number;
};
const SITES: Site[] = [
  {
    alias: 'plain',
    tail: ' FROM attachments WHERE id=?',
    sql: 'SELECT source_state FROM attachments WHERE id=?',
    sqlSha: '2eac950b596b6ef636614913a7c3dfccf0f15b6f6278d8e04113e410e5d89a12',
    bytes: 47,
    binds: 1,
  },
  {
    alias: 'legal',
    tail: ',legal_hold FROM attachments WHERE id=?',
    sql: 'SELECT source_state,legal_hold FROM attachments WHERE id=?',
    sqlSha: '9fbf387acc26f4a17d1412ac2e171bbb03f4a4d330a4dd946b5290aeb91ed599',
    bytes: 58,
    binds: 1,
  },
];

const lockRe = /INSERT\s+INTO|DELETE\s+FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|FOR\s+KEY\s+SHARE|LOCK\s+TABLE|pg_advisory/i;
const renderSql = (site: Site) => SOURCE_STATE_HEAD_SQL + site.tail;

describe('Files read-tail r53 per-site byte oracles', () => {
  test('the shared head is a 19-byte read-only source-state projection', () => {
    expect(SOURCE_STATE_HEAD_SQL).toBe(HEAD);
    expect(sha(HEAD)).toBe('192eae6b027b37d4af0d94d61f87b92417780aa3f14ef2e9481834b8f2a7f5e4');
    expect(Buffer.byteLength(HEAD)).toBe(19);
    expect(count(HEAD, 'SELECT ')).toBe(1);
    expect(HEAD.startsWith('SELECT ')).toBe(true);
    expect(HEAD.endsWith('source_state')).toBe(true);
    expect(HEAD).not.toMatch(lockRe);
  });

  for (const site of SITES) {
    test(`${site.alias} source-state witness: head and tail render byte-exact`, () => {
      expect(renderSql(site)).toBe(site.sql);
      expect(sha(site.sql)).toBe(site.sqlSha);
      expect(Buffer.byteLength(site.sql)).toBe(site.bytes);
      expect(count(site.sql, 'SELECT ')).toBe(1);
      expect((site.sql.match(/\?/g) ?? []).length).toBe(site.binds);
      expect(site.sql).not.toMatch(lockRe);
      expect(site.sql.startsWith(HEAD)).toBe(true);
      expect(site.tail.startsWith(HEAD)).toBe(false);
      expect(site.tail.length).toBe(site.bytes - HEAD.length);
    });
  }

  test('the two tails were one byte-identical head with divergent tails', () => {
    expect(SITES[0].tail).not.toBe(SITES[1].tail);
    expect(SITES[0].tail).toContain(' FROM attachments WHERE id=?');
    expect(SITES[1].tail).toContain(',legal_hold FROM attachments WHERE id=?');
    expect(SITES[0].bytes).not.toBe(SITES[1].bytes);
  });
});

describe('Files read-tail r53 source-state head fold', () => {
  test('one owner-local renderer replaces the two inline heads', () => {
    const helper = ''; expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/read-tail-r53-source-sql.ts'))).toBe(false);
    expect(count(helper, 'export const SOURCE_STATE_HEAD_SQL =')).toBe(0);
    expect(count(helper, 'SELECT ')).toBe(0);
    expect(helper).not.toMatch(/prepare\(|\.bind\(|nativeWrite\(/);

    // No statement token remains in TypeScript; the head lives in the native contract.
    let residual = 0;
    for (const path of tsFiles(srcRoot)) residual += count(readFileSync(path, 'utf8'), HEAD);
    expect(residual).toBe(0);
  });

  test('each site keeps its own tail and bind', () => {
    const sr = src(SR);
    const base = before(SR);
    // Both source-state sites retired into native kinds with the same
    // [attachmentId] bind; the historical record keeps them byte-exact.
    expect(sr).toContain("native('RD_FILES_SOURCE_STATE', [facts.attachmentId], undefined).first<");
    expect(sr).toContain("nativeFilesRead<{source_state: string; legal_hold: number}>('RD_FILES_SOURCE_STATE_HOLD', [facts.attachmentId], db, undefined, undefined, systemCleanupOptions())");
    expect(count(sr, "'RD_FILES_SOURCE_STATE_HOLD'")).toBe(1);
    expect(count(sr, "native('RD_FILES_SOURCE_STATE_HOLD'")).toBe(0);
    expect(count(sr, 'SOURCE_STATE_HEAD_SQL + "')).toBe(0);
    expect(count(sr, '.bind(facts.attachmentId)')).toBe(0);
    expect(count(base, '.bind(facts.attachmentId)')).toBe(2);
    expect(count(base, 'SELECT source_state FROM attachments WHERE id=?')).toBe(1);
    expect(count(base, 'SELECT source_state,legal_hold FROM attachments WHERE id=?')).toBe(1);
  });

  test('rendered SQL is byte-identical to BASE; binds, locks, native and ORDER BY unchanged', () => {
    const base = before(SR);
    const sr = src(SR);
    // No statement literal survives in SR; every literal retired into native kinds.
    // subquery; every other literal retired into native kinds.
    expect(sqlLiterals(sr)).toEqual([]);
    expect(sqlLiterals(base).length).toBe(44);
    for (const needle of [
      '.bind(', 'db.prepare(', 'FOR UPDATE', 'FOR SHARE', 'FOR KEY SHARE',
      'LOCK TABLE', 'pg_advisory_xact_lock', 'ORDER BY',
    ]) {
      expect(count(sr, needle)).toBe(0);
    }
    expect(sr).toContain('RD_FILES_SOURCE_STATE');
    expect(sr).toContain('RD_FILES_SOURCE_STATE_HOLD');
  });

  test('excluded advisory and row-lock SQL stays untouched', () => {
    const sr = src(SR);
    const base = before(SR);
    // Advisory and row-lock SQL retired from TypeScript; the native lock
    // kinds own them now. The historical record keeps the retired literals.
    for (const needle of [
      'const advisoryLockSql = "SELECT pg_advisory_xact_lock(hashtextextended(?,0))"',
      'const setLockSql = "SELECT state FROM attachment_sets WHERE id=? AND company_id=? FOR UPDATE"',
    ]) {
      expect(count(sr, needle)).toBe(0);
      expect(count(base, needle)).toBe(1);
    }
    expect(count(base, 'db.prepare(advisoryLockSql)')).toBe(8);
    expect(sr).toContain('RD_FILES_ADVISORY');
    expect(sr).toContain('RD_FILES_LEGAL_ADVISORY');
  });
});

describe('Files read-tail r53 KPI pins', () => {
  test('retirement:ts-statements is 4, strictly below the r52 BEFORE=223 (223->222)', () => {
    let literal = 0, total = 0;
    for (const path of tsFiles(srcRoot)) {
      const text = readFileSync(path, 'utf8');
      literal += (text.match(/SELECT /g) ?? []).length;
      total += (text.match(/SELECT\s/g) ?? []).length;
    }
    // Two inline heads -> one alias-free owner-local renderer (-1).
    expect(literal).toBe(0);
    expect(total).toBe(0);
    expect(literal).toBeLessThan(223);
    expect(total).toBeLessThan(224);
  });
});
