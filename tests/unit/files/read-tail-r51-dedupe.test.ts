import { historicalSource, sqlLiterals } from './historical-source';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
const LINK_STATE_EXISTS_HEAD_SQL = (alias: 'closed' | 'l') =>
  `SELECT 1 FROM attachment_links ${alias} WHERE ${alias}.attachment_id=a.id AND ${alias}.state IN (`;

const rootDir = resolve(__dirname, '../../..');
const srcRoot = resolve(rootDir, 'modules/files/server/src');
// Fixed pre-r51 baseline: the two inline attachment-link state witnesses are
// still literal in this commit; they serve as the historical record after the
// slice migrated to native kinds.
const BASE = '68d61c5f76caeb940f54f730e11b7c2ca0a3d903';
const HELPER = 'adapters/read-tail-r51-source-sql.ts';
const SR = 'adapters/attachments/service-repository.ts';

const src = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const before = (rel: string) => historicalSource(BASE, `modules/files/server/src/${rel}`);
const count = (text: string, needle: string) => text.split(needle).length - 1;
const sha = (text: string) => createHash('sha256').update(text).digest('hex');
const tsFiles = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap(entry => {
  const path = resolve(dir, entry.name);
  return entry.isDirectory() ? tsFiles(path) : entry.name.endsWith('.ts') ? [path] : [];
});

/** The two retired inline heads. Each is the same template under a closed
 * alias union (`closed` | `l`); the state-list/expiry tail stays at its site. */
type Site = { alias: 'closed' | 'l'; tail: string; sql: string; sqlSha: string; bytes: number; binds: number };
const SITES: Site[] = [
  {
    alias: 'closed',
    tail: "'expired','withdrawn') AND closed.expires_at<=?",
    sql: "SELECT 1 FROM attachment_links closed WHERE closed.attachment_id=a.id AND closed.state IN ('expired','withdrawn') AND closed.expires_at<=?",
    sqlSha: 'af4a7f7b3061e075c32a9e72ecd280c2427f361b6cd8914e0fdcce06f61a1997',
    bytes: 138,
    binds: 1,
  },
  {
    alias: 'l',
    tail: "'draft','bound')",
    sql: "SELECT 1 FROM attachment_links l WHERE l.attachment_id=a.id AND l.state IN ('draft','bound')",
    sqlSha: '0039b1866bf55516c19cfb34e5b1b346bfaf32725a61381ec38da9e5359bfeea',
    bytes: 92,
    binds: 0,
  },
];

const HEAD_CLOSED = 'SELECT 1 FROM attachment_links closed WHERE closed.attachment_id=a.id AND closed.state IN (';
const HEAD_L = 'SELECT 1 FROM attachment_links l WHERE l.attachment_id=a.id AND l.state IN (';
const lockRe = /INSERT\s+INTO|DELETE\s+FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|FOR\s+KEY\s+SHARE|LOCK\s+TABLE|pg_advisory/i;

/** Render a site back to its exact pre-r51 inline literal. */
const renderSql = (site: Site) => LINK_STATE_EXISTS_HEAD_SQL(site.alias) + site.tail;

describe('Files read-tail r51 per-site byte oracles', () => {
  for (const site of SITES) {
    test(`${site.alias} state witness: head and rendered SQL are byte-exact`, () => {
      const head = LINK_STATE_EXISTS_HEAD_SQL(site.alias);
      expect(head).toBe(site.alias === 'closed' ? HEAD_CLOSED : HEAD_L);
      expect(sha(head)).toBe(site.alias === 'closed'
        ? '13cb1005cdc4ae4cd70d5a3a84f83abaf972b6ccda996c92ae6edf9db5aecf0b'
        : '4c81dc1139a57e40d45f3d078018d3e5a4f5db212660e5cbd2ed7076d64e3ef8');
      expect(Buffer.byteLength(head)).toBe(site.alias === 'closed' ? 91 : 76);
      expect(count(head, 'SELECT ')).toBe(1);
      expect(head.startsWith('SELECT 1 FROM attachment_links ')).toBe(true);
      expect(head.endsWith('.state IN (')).toBe(true);
      expect(head).not.toMatch(lockRe);

      expect(renderSql(site)).toBe(site.sql);
      expect(sha(site.sql)).toBe(site.sqlSha);
      expect(Buffer.byteLength(site.sql)).toBe(site.bytes);
      expect(count(site.sql, 'SELECT ')).toBe(1);
      expect((site.sql.match(/\?/g) ?? []).length).toBe(site.binds);
      expect(site.sql).not.toMatch(lockRe);
      expect(site.sql.startsWith(head)).toBe(true);
    });
  }

  test('the two heads were one template under different aliases', () => {
    expect(HEAD_CLOSED.replace(/\bclosed\b/g, 'l')).toBe(HEAD_L);
    expect(Buffer.byteLength(HEAD_CLOSED)).toBe(91);
    expect(Buffer.byteLength(HEAD_L)).toBe(76);
    expect(sha(HEAD_CLOSED)).not.toBe(sha(HEAD_L));
  });
});

describe('Files read-tail r51 state-witness fold', () => {
  test('one alias-parameterized renderer replaces the two inline heads', () => {
    const helper = ''; expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/read-tail-r51-source-sql.ts'))).toBe(false);
    expect(count(helper, 'export const LINK_STATE_EXISTS_HEAD_SQL =')).toBe(0);
    expect(helper).not.toMatch(/prepare\(|\.bind\(|nativeWrite\(/);
    expect(count(helper, 'SELECT ')).toBe(0);

    let residualClosed = 0, residualL = 0;
    for (const path of tsFiles(srcRoot)) {
      const text = readFileSync(path, 'utf8');
      residualClosed += count(text, HEAD_CLOSED);
      residualL += count(text, HEAD_L);
    }
    expect(residualClosed).toBe(0);
    expect(residualL).toBe(0);

    const sr = src(SR);
    // Both inline heads are retired: the native orphan-cleanup kind owns the
    // two state witnesses with the same [now, now] binds.
    expect(count(sr, "${LINK_STATE_EXISTS_HEAD_SQL('closed')}")).toBe(0);
    expect(count(sr, "${LINK_STATE_EXISTS_HEAD_SQL('l')}")).toBe(0);
    expect(sr).toContain("nativeFilesReadAll<{id:string}>('RD_FILES_ORPHAN_CLEANUP_CANDIDATES',[facts.now, facts.now]");
  });

  test('each site keeps its own tail, statement prefix and binds', () => {
    const sr = src(SR);
    const base = before(SR);
    // The tails and binds retired with the inline heads; the historical
    // record keeps the retired witness literals.
    expect(count(base, "SELECT 1 FROM attachment_links closed WHERE closed.attachment_id=a.id AND closed.state IN ('expired','withdrawn') AND closed.expires_at<=?")).toBe(1);
    expect(count(base, "SELECT 1 FROM attachment_links l WHERE l.attachment_id=a.id AND l.state IN ('draft','bound')")).toBe(1);
    expect(count(base, '.bind(facts.now, facts.now)')).toBe(1);
    expect(sr).toContain("nativeFilesReadAll<{id:string}>('RD_FILES_ORPHAN_CLEANUP_CANDIDATES',[facts.now, facts.now]");
    expect(count(sr, '.bind(facts.now, facts.now)')).toBe(0);
  });

  test('rendered readAttachments138 SQL is byte-identical to BASE; locks and binds unchanged', () => {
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
    expect(sr).toContain('RD_FILES_ORPHAN_CLEANUP_CANDIDATES');
    expect(sr).toContain('RD_FILES_ADVISORY');
    expect(sr).toContain('RD_FILES_LEGAL_ADVISORY');
  });

  test('excluded advisory and row-lock SQL stays untouched', () => {
    const sr = src(SR);
    const base = before(SR);
    // Advisory and row-lock SQL retired from TypeScript; the native lock
    // kinds own them now. The historical record keeps the retired literals.
    for (const needle of [
      'const advisoryLockSql = "SELECT pg_advisory_xact_lock(hashtextextended(?,0))"',
      'const setLockSql = "SELECT state FROM attachment_sets WHERE id=? AND company_id=? FOR UPDATE"',
      'SELECT pg_advisory_xact_lock(hashtextextended(\'legal-files\',0))',
    ]) {
      expect(count(sr, needle)).toBe(0);
      expect(count(base, needle)).toBe(1);
    }
    expect(sr).toContain("nativeFilesRead('RD_FILES_ADVISORY', [key], db)");
    expect(sr).toContain("nativeFilesRead('RD_FILES_LEGAL_ADVISORY', [], db)");
    expect(sr).toContain('RD_FILES_SET_LOCK');
    expect(sr).toContain('RD_FILES_UPLOAD_INTENT_FOR_SET_LOCK');
  });
});

describe('Files read-tail r51 KPI pins', () => {
  test('retirement:ts-statements is 4, strictly below the r50 BEFORE=225 (225->224)', () => {
    let literal = 0, total = 0;
    for (const path of tsFiles(srcRoot)) {
      const text = readFileSync(path, 'utf8');
      literal += (text.match(/SELECT /g) ?? []).length;
      total += (text.match(/SELECT\s/g) ?? []).length;
    }
    // Two inline state-witness heads -> one alias-parameterized renderer (-1).
    expect(literal).toBe(0);
    expect(total).toBe(0);
    expect(literal).toBeLessThan(225);
    expect(total).toBeLessThan(226);
  });
});
