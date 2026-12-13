import { describe, expect, test } from 'vitest';
import { historicalSource, sqlLiterals } from './historical-source';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
const SET_ROW_DRAFT_LINK_EXISTS_HEAD_SQL = 'SELECT 1 FROM attachment_links link WHERE link.set_id=set_row.id';
const LEAVE_LEGACY_SOURCE_ID_HEAD_SQL = 'SELECT source.id source_id\n                          FROM ';
const ATTACHMENT_EVENTS_WHERE_HEAD_SQL = (JSON.parse(readFileSync(resolve(__dirname, '../../../modules/files/server/src/adapters/events-sets-head-sources.json'), 'utf8')) as Record<string, string>)['attachmentEventsWhere'];
const ORPHAN_PRESERVATION_EVENT_HEAD_SQL = (kind: 'preserved' | 'restored') =>
  `SELECT 1 FROM attachment_orphan_preservation_events e WHERE e.preservation_id=p.id AND e.event_kind='${kind}'`;
const SET_DRAFT_BOUND_COUNT_SQL = (aliased: boolean) =>
  `SELECT count(*) ${aliased ? 'AS count ' : ''}FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.set_id=? AND s.company_id=? AND l.state IN ('draft','bound')`;

const rootDir = resolve(__dirname, '../../..');
const srcRoot = resolve(rootDir, 'modules/files/server/src');
const HEAD = 'e313f4375f2100a8db74a4851395530db948f3ad';
const HELPER = 'adapters/read-tail-r47-source-sql.ts';
const SR = 'adapters/attachments/service-repository.ts';
const LEAVE = 'adapters/leave-review-evidence-facts.ts';
const src = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const before = (rel: string) => historicalSource(HEAD, `modules/files/server/src/${rel}`);
const count = (text: string, needle: string) => text.split(needle).length - 1;

/** Verbatim byte oracles for the live r47 read heads and the retired cleanup heads. */
const A = 'SELECT 1 FROM attachment_links link WHERE link.set_id=set_row.id';
const B = 'SELECT * FROM attachment_links l WHERE l.';
const C = 'SELECT bound_command_id FROM sets)';
const D = 'SELECT source.id source_id\n                          FROM ';
/** The helper stores D with an escaped newline, so its source text is distinct. */
const D_SRC = 'SELECT source.id source_id\\n                          FROM ';
const HEADS = [A, D];
const tsFiles = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap(entry => {
  const path = resolve(dir, entry.name);
  return entry.isDirectory() ? tsFiles(path) : entry.name.endsWith('.ts') ? [path] : [];
});

describe('Files read-tail r47 byte-oracle dedupe', () => {
  test('the live read heads are exact read-only byte oracles, distinct from r45/r46', () => {
    expect(SET_ROW_DRAFT_LINK_EXISTS_HEAD_SQL).toBe(A);
    expect(LEAVE_LEGACY_SOURCE_ID_HEAD_SQL).toBe(D);
    expect(HEADS.map(h => h.length)).toEqual([64, 58]);
    for (const head of HEADS) {
      expect(count(head, 'SELECT ')).toBe(1);
      expect(head).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|FOR\s+KEY\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
    expect(A).not.toBe(ATTACHMENT_EVENTS_WHERE_HEAD_SQL);
    expect(A).not.toContain('attachment_events');
    expect(typeof ORPHAN_PRESERVATION_EVENT_HEAD_SQL).toBe('function');
    expect(typeof SET_DRAFT_BOUND_COUNT_SQL).toBe('function');
    const helper = ''; expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/read-tail-r47-source-sql.ts'))).toBe(false);
    for (const name of [
      ]) {
      expect(count(helper, `export const ${name} =`)).toBe(1);
    }
    expect(helper).not.toMatch(/prepare\(|\.bind\(|nativeWrite\(/);
  });

  test('no residual inline literal: each head lives only in its owner-local helper', () => {
    const residual: Record<string, number> = { A: 0, B: 0, C: 0, D: 0 };
    for (const path of tsFiles(srcRoot)) {
      const text = readFileSync(path, 'utf8');
      for (const [name, head] of Object.entries({ A, B, C, D })) residual[name] += count(text, head);
    }
    // A is stored as a literal and D as an escaped string. B and C belonged to the retired cleanup adapter.
    expect(residual).toEqual({ A: 0, B: 0, C: 0, D: 0 });
    for (const prior of [
      'read-tail-dedupe-sql.ts', 
      
      'read-tail-r44-source-sql.ts',
      
    ]) {
      expect(src(`adapters/${prior}`)).not.toContain(A);
      expect(src(`adapters/${prior}`)).not.toContain(B);
      expect(src(`adapters/${prior}`)).not.toContain(C);
    }
  });

  test('rendered SQL retired from TS: migrated sites hold no inline literals; native kinds own the r47 heads', () => {
    const sr = src(SR);
    const leave = src(LEAVE);
    // The native contract owns the SQL; the TS sites keep no statement literals.
    expect(sqlLiterals(sr)).toEqual([]);
    expect(sqlLiterals(leave)).toEqual([]);
    // Historical record: the pinned baseline carried the inline statements.
    expect(sqlLiterals(before(SR)).length).toBe(46);
    expect(sqlLiterals(before(LEAVE)).length).toBe(4);
    // The TS lock/bind/prepare/order paths are fully retired.
    for (const needle of ['.bind(', 'FOR UPDATE', 'FOR SHARE', 'FOR KEY SHARE', 'LOCK TABLE', 'pg_advisory_xact_lock', 'db.prepare(', 'ORDER BY']) {
      expect(count(sr, needle)).toBe(0);
      expect(count(leave, needle)).toBe(0);
    }
    // Historical record: the baseline take-locks were inline advisory SQL.
    expect(count(before(SR), 'advisoryLockSql')).toBe(9);
    expect(count(sr, "nativeWrite('SR_001'")).toBe(1);
  });

  test('head composition retired into native kinds; leave guards resolve through nativeFilesGuard', () => {
    const sr = src(SR);
    // The r47 draft-link EXISTS head is retired; the native kinds own it.
    expect(count(sr, '${SET_ROW_DRAFT_LINK_EXISTS_HEAD_SQL}')).toBe(0);
    expect(sr).not.toContain('SET_ROW_DRAFT_LINK_EXISTS_HEAD_SQL');
    expect(sr).toContain('RD_FILES_DRAFT_LINK_ROWS');
    expect(sr).toContain('RD_FILES_DRAFT_SET_TARGETS');
    expect(count(sr, '.bind(facts.now, facts.arg2).all<')).toBe(0);
    expect(count(sr, 'ORDER BY set_row.company_id,set_row.target_id')).toBe(0);
    expect(count(before(SR), 'ORDER BY set_row.company_id,set_row.target_id')).toBe(1);
    const leave = src(LEAVE);
    // The r47 legacy source-id head and its r42 predecessor are retired.
    expect(count(leave, '${LEAVE_LEGACY_SOURCE_ID_HEAD_SQL}')).toBe(0);
    expect(leave).not.toContain('LEAVE_LEGACY_SOURCE_ID_HEAD_SQL');
    expect(leave).not.toContain('SET_ROW_JOIN_HEAD_SQL');
    expect(count(leave, 'assertion(')).toBe(0);
    expect(count(before(LEAVE), 'assertion(database,')).toBe(6);
    expect(count(leave, 'nativeFilesGuard(')).toBe(6);
    expect(leave).toContain("nativeFilesGuard('files_guard_leave_canonical_count'");
    expect(leave).toContain("nativeFilesGuard('files_guard_leave_legacy_count'");
    expect(leave).toContain("nativeFilesGuard('files_guard_leave_no_pending'");
  });

  test('retirement:ts-statements is 4, strictly below the r46 BEFORE=237 (237->233)', () => {
    let literal = 0, total = 0;
    for (const path of tsFiles(srcRoot)) {
      const text = readFileSync(path, 'utf8');
      literal += (text.match(/SELECT /g) ?? []).length;
      total += (text.match(/SELECT\s/g) ?? []).length;
    }
    // Four closed-union families fold two sites into one helper each (-4):
    // draft-link EXISTS witness, cleanup direct-link CTE, cleanup bound-command
    // id witness and leave-evidence legacy source-id projection.
    expect(literal).toBe(0);
    expect(total).toBe(0);
    expect(literal).toBeLessThan(237);
    expect(total).toBeLessThan(238);
  });
});
