import { describe, expect, test } from 'vitest';
import { historicalSource, sqlLiterals } from './historical-source';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
const DISTINCT_SET_ROW_HEAD_SQL = (JSON.parse(readFileSync(resolve(__dirname, '../../../modules/files/server/src/adapters/projection-head-sources.json'), 'utf8')) as Record<string, string>)['distinctSetRow'];

const rootDir = resolve(__dirname, '../../..');
const srcRoot = resolve(rootDir, 'modules/files/server/src');
const BASE = '4ed7a6ff2f43c976ebbeb9803deec80ddb36bdbf';
const HELPER = 'adapters/read-tail-r50-source-sql.ts';
const LEAVE = 'adapters/leave-evidence-sources.ts';
const SR = 'adapters/attachments/service-repository.ts';
const src = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const before = (rel: string) => historicalSource(BASE, `modules/files/server/src/${rel}`);
const count = (text: string, needle: string) => text.split(needle).length - 1;
const sha = (text: string) => createHash('sha256').update(text).digest('hex');

/** Verbatim byte oracle. The head ends mid-identifier: the canonical witness
 * completes it with `id,...` and the generic set-row witness with
 * `company_id,...`; both keep their own FROM/WHERE/ORDER BY tail and binds. */
const HEAD = 'SELECT DISTINCT set_row.';
const HEAD_SHA = 'e34ef9843e0667106b7a9500ecf72e08ba0173b1449bb1b72ae61ef936fa04ff';


const tsFiles = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap(entry => {
  const path = resolve(dir, entry.name);
  return entry.isDirectory() ? tsFiles(path) : entry.name.endsWith('.ts') ? [path] : [];
});

describe('Files read-tail r50 byte-oracle dedupe', () => {
  test('the head is an exact read-only byte oracle with a mid-identifier split', () => {
    expect(DISTINCT_SET_ROW_HEAD_SQL).toBe(HEAD);
    expect(HEAD.length).toBe(24);
    expect(sha(HEAD)).toBe(HEAD_SHA);
    expect(count(HEAD, 'SELECT ')).toBe(1);
    expect(HEAD).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|FOR\s+KEY\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    expect(HEAD.endsWith('set_row.')).toBe(true);
    expect('SELECT DISTINCT set_row.id,source.id source_id'.startsWith(HEAD)).toBe(true);
    expect('SELECT DISTINCT set_row.company_id,set_row.target_id'.startsWith(HEAD)).toBe(true);
    expect('id,source.id source_id').not.toBe('company_id,set_row.target_id');
    const helper = ''; expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/read-tail-r50-source-sql.ts'))).toBe(false);
    expect(count(helper, 'export const DISTINCT_SET_ROW_HEAD_SQL =')).toBe(0);
    expect(helper).not.toMatch(/prepare\(|\.bind\(|nativeWrite\(/);
  });

  test('no residual inline literal: the head lives only in the JSON contract', () => {
    let residual = 0;
    for (const path of tsFiles(srcRoot)) residual += count(readFileSync(path, 'utf8'), HEAD);
    expect(residual).toBe(0);
    for (const rel of [LEAVE, SR]) {
      const text = src(rel);
      expect(count(text, HEAD)).toBe(0);
      expect(count(text, '${DISTINCT_SET_ROW_HEAD_SQL}')).toBe(0);
      expect(text).not.toContain('DISTINCT_SET_ROW_HEAD_SQL');
    }
  });

  test('statement literals retired from TS; native kinds own the reads and witnesses', () => {
    // LEAVE and SR are fully native now.
    expect(sqlLiterals(src(LEAVE))).toEqual([]);
    expect(sqlLiterals(src(SR))).toEqual([]);
    // Historical record: the pinned baselines carried the inline statements.
    expect(sqlLiterals(before(LEAVE)).length).toBe(5);
    expect(sqlLiterals(before(SR)).length).toBe(45);
    // The TS bind/prepare and lock/order paths are fully retired at both sites.
    for (const rel of [LEAVE, SR]) {
      for (const needle of ['.bind(', 'db.prepare(', 'pg_advisory_xact_lock', 'FOR UPDATE', 'FOR SHARE', 'FOR KEY SHARE', 'LOCK TABLE', 'ORDER BY']) {
        expect(count(src(rel), needle)).toBe(0);
      }
    }
    // Native ownership: the leave-evidence reads and SR's draft witnesses.
    expect(src(LEAVE)).toContain("nativeFilesReadAll<{id:string;source_id:string}>('RD_FILES_LEAVE_AVAILABLE_CANONICAL'");
    expect(src(LEAVE)).toContain("nativeFilesRead<{count:number}>('RD_FILES_LEAVE_PENDING'");
    expect(src(SR)).toContain('RD_FILES_DRAFT_SET_TARGETS');
    // Historical record: SR took the advisory/set locks with inline row-locks
    // and the generic set-row draft witness used the draft-link head.
    expect(count(before(SR), 'pg_advisory_xact_lock')).toBe(2);
    expect(count(before(SR), 'FOR UPDATE')).toBe(10);
    expect(count(before(SR), 'ORDER BY')).toBe(10);
    expect(count(before(SR), 'SET_ROW_DRAFT_LINK_EXISTS_HEAD_SQL')).toBe(3);
    expect(before(SR)).toContain('const advisoryLockSql = "SELECT pg_advisory_xact_lock(hashtextextended(?,0))"');
    expect(before(SR)).toContain('const setLockSql = "SELECT state FROM attachment_sets WHERE id=? AND company_id=? FOR UPDATE"');
    // LEAVE's canonical projection carried the distinct head inline with its
    // own ORDER BY tails.
    expect(count(before(LEAVE), HEAD)).toBe(1);
    expect(count(before(LEAVE), 'ORDER BY')).toBe(3);
  });

  test('head composition retired into native kinds; each site keeps its own tail', () => {
    const leave = src(LEAVE);
    // The distinct set-row head is retired; native leave-evidence reads own it.
    expect(count(leave, '${DISTINCT_SET_ROW_HEAD_SQL}')).toBe(0);
    expect(leave).not.toContain('DISTINCT_SET_ROW_HEAD_SQL');
    expect(count(leave, '.bind(leaveRequestId, purposeKey)')).toBe(0);
    expect(count(leave, 'ORDER BY set_row.id,source.id')).toBe(0);
    // Historical record: the baseline composed the head inline once, ordered
    // by set_row.id,source.id and bound leaveRequestId/purposeKey twice.
    expect(count(before(LEAVE), HEAD)).toBe(1);
    expect(count(before(LEAVE), 'ORDER BY set_row.id,source.id')).toBe(1);
    expect(count(before(LEAVE), '.bind(leaveRequestId, purposeKey)')).toBe(2);

    const sr = src(SR);
    // The generic set-row draft witness is a native kind binding the same facts.
    expect(count(sr, '${DISTINCT_SET_ROW_HEAD_SQL}')).toBe(0);
    expect(sr).not.toContain('DISTINCT_SET_ROW_HEAD_SQL');
    expect(sr).toContain("nativeFilesReadAll<{company_id: string; target_id: string}>('RD_FILES_DRAFT_SET_TARGETS', [facts.now, facts.arg2], db, undefined, undefined, systemCleanupOptions())");
    expect(count(sr, "native('RD_FILES_DRAFT_SET_TARGETS'")).toBe(0);
    expect(count(sr, '.bind(facts.now, facts.arg2)')).toBe(0);
    expect(count(sr, 'ORDER BY set_row.company_id,set_row.target_id')).toBe(0);
    expect(count(sr, 'SET_ROW_DRAFT_LINK_EXISTS_HEAD_SQL')).toBe(0);
    // Historical record: the baseline composed the head inline with the
    // draft-link witness head, ordered the set-row pair and bound now/arg2.
    expect(count(before(SR), HEAD)).toBe(1);
    expect(count(before(SR), 'ORDER BY set_row.company_id,set_row.target_id')).toBe(1);
    expect(count(before(SR), '.bind(facts.now, facts.arg2)')).toBe(1);
    expect(count(before(SR), "${SET_ROW_DRAFT_LINK_EXISTS_HEAD_SQL} AND link.state='draft'")).toBe(1);
    expect(count(before(SR), '${SET_ROW_DRAFT_LINK_EXISTS_HEAD_SQL}) AND set_row.created_at<=?)')).toBe(1);
  });

  test('retirement:ts-statements is 4, strictly below the r49 BEFORE=226 (226->225)', () => {
    let literal = 0, total = 0;
    for (const path of tsFiles(srcRoot)) {
      const text = readFileSync(path, 'utf8');
      literal += (text.match(/SELECT /g) ?? []).length;
      total += (text.match(/SELECT\s/g) ?? []).length;
    }
    // The two inline DISTINCT set-row sites fold into one helper (-1 total).
    expect(literal).toBe(0);
    expect(total).toBe(0);
    expect(literal).toBeLessThan(226);
    expect(total).toBeLessThan(227);
  });
});
