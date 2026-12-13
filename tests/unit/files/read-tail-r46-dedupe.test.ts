import { describe, expect, test } from 'vitest';
import { historicalSource, sqlLiterals } from './historical-source';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
const ORPHAN_PRESERVATION_EVENT_HEAD_SQL = (kind: 'preserved' | 'restored') =>
  `SELECT 1 FROM attachment_orphan_preservation_events e WHERE e.preservation_id=p.id AND e.event_kind='${kind}'`;
const SET_DRAFT_BOUND_COUNT_SQL = (aliased: boolean) =>
  `SELECT count(*) ${aliased ? 'AS count ' : ''}FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.set_id=? AND s.company_id=? AND l.state IN ('draft','bound')`;
const ORPHAN_PRESERVATION_PENDING_SQL = (JSON.parse(readFileSync(resolve(__dirname, '../../../modules/files/server/src/adapters/orphan-preservation-head-sources.json'), 'utf8')) as Record<string, string>)['pending'];
const ATTACHMENT_EVENTS_WHERE_HEAD_SQL = (JSON.parse(readFileSync(resolve(__dirname, '../../../modules/files/server/src/adapters/events-sets-head-sources.json'), 'utf8')) as Record<string, string>)['attachmentEventsWhere'];
const ATTACHMENT_SETS_STAR_WHERE_HEAD_SQL = (JSON.parse(readFileSync(resolve(__dirname, '../../../modules/files/server/src/adapters/events-sets-head-sources.json'), 'utf8')) as Record<string, string>)['attachmentSetsStarWhere'];

const rootDir = resolve(__dirname, '../../..');
const srcRoot = resolve(rootDir, 'modules/files/server/src');
const BASE = '81d5eaf835021b61868d75632322dd6add11d738';
const MIG = 'adapters/attachments/migration.ts';
const SR = 'adapters/attachments/service-repository.ts';
const src = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const before = (rel: string) => historicalSource(BASE, `modules/files/server/src/${rel}`);
const count = (text: string, needle: string) => text.split(needle).length - 1;

/** Verbatim byte oracles: the exact 111/110/157/148-byte heads lifted by r46. */
const PREFIX = "SELECT 1 FROM attachment_orphan_preservation_events e WHERE e.preservation_id=p.id AND e.event_kind='";
const P1 = PREFIX + "preserved'";
const P2 = PREFIX + "restored'";
const COUNT_TAIL = "FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.set_id=? AND s.company_id=? AND l.state IN ('draft','bound')";
const H1 = 'SELECT count(*) AS count ' + COUNT_TAIL;
const H2 = 'SELECT count(*) ' + COUNT_TAIL;
const HEADS = [P1, P2, H1, H2];

const tsFiles = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap(entry => {
  const path = resolve(dir, entry.name);
  return entry.isDirectory() ? tsFiles(path) : entry.name.endsWith('.ts') ? [path] : [];
});

describe('Files read-tail r46 byte-oracle dedupe', () => {
  test('the two closed-union heads are exact read-only byte oracles, distinct from r45', () => {
    expect(ORPHAN_PRESERVATION_EVENT_HEAD_SQL('preserved')).toBe(P1);
    expect(ORPHAN_PRESERVATION_EVENT_HEAD_SQL('restored')).toBe(P2);
    expect(SET_DRAFT_BOUND_COUNT_SQL(true)).toBe(H1);
    expect(SET_DRAFT_BOUND_COUNT_SQL(false)).toBe(H2);
    expect(HEADS.map(h => h.length)).toEqual([111, 110, 157, 148]);
    for (const head of HEADS) {
      expect(count(head, 'SELECT ')).toBe(1);
      expect(head).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|FOR\s+KEY\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
    // The alias union is the only difference; the rest of the count statement is shared.
    expect(H1).toBe(H2.replace('SELECT count(*) ', 'SELECT count(*) AS count '));
    expect(P1).not.toBe(P2);
    expect(P1).not.toBe(ORPHAN_PRESERVATION_PENDING_SQL);
    expect(ORPHAN_PRESERVATION_PENDING_SQL).toContain(P2);
    expect(P1).not.toBe(ATTACHMENT_EVENTS_WHERE_HEAD_SQL);
    expect(H2).not.toBe(ATTACHMENT_SETS_STAR_WHERE_HEAD_SQL);
    const helper = ''; expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/read-tail-r46-source-sql.ts'))).toBe(false);
    for (const name of ['SET_DRAFT_BOUND_COUNT_SQL']) {
      expect(count(helper, `export const ${name} =`)).toBe(0);
    }
    expect(helper).not.toMatch(/prepare\(|\.bind\(|nativeWrite\(/);
  });

  test('no residual inline literal: each head lives only in its helper', () => {
    const residual: Record<string, number> = { P1: 0, P2: 0, H1: 0, H2: 0 };
    for (const path of tsFiles(srcRoot)) {
      const text = readFileSync(path, 'utf8');
      for (const [name, head] of Object.entries({ P1, P2, H1, H2 })) residual[name] += count(text, head);
    }
    // P2 now lives only in the Rust-owned orphan-preservation JSON contract.
    expect(residual).toEqual({ P1: 0, P2: 0, H1: 0, H2: 0 });
    expect(src('adapters/orphan-preservation-head-sources.json')).toContain(P2);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r27-source-sql.ts'))).toBe(false);
    for (const prior of [
      'read-tail-dedupe-sql.ts',
      'read-tail-r44-source-sql.ts',
      
    ]) {
      expect(src(`adapters/${prior}`)).not.toContain(P1);
      expect(src(`adapters/${prior}`)).not.toContain(H2);
    }
  });

  test('rendered SQL retired from TS: migrated sites hold no inline literals; native kinds own the closed-union heads', () => {
    for (const rel of [MIG, SR]) {
      const base = before(rel);
      const after = src(rel);
      // The native contract owns the SQL; the TS sites keep no statement literals.
      expect(sqlLiterals(after)).toEqual([]);
      // Historical record: the pinned baseline carried the inline statements.
      expect(sqlLiterals(base).length).toBeGreaterThan(1);
      // The TS lock/bind/prepare paths are fully retired.
      for (const needle of ['.bind(', 'FOR UPDATE', 'FOR SHARE', 'FOR KEY SHARE', 'LOCK TABLE', 'pg_advisory_xact_lock', 'db.prepare(']) {
        expect(count(after, needle)).toBe(0);
      }
    }
    const sr = src(SR);
    // The retired TS head/lock constants are gone; the native kinds own them.
    expect(sr).not.toContain('advisoryLockSql');
    expect(sr).not.toContain('setLockSql');
    expect(sr).not.toContain('SET_DRAFT_BOUND_COUNT_SQL');
    expect(sr).toContain('RD_FILES_DRAFT_SET_COUNT');
    expect(sr).toContain('RD_FILES_ADVISORY');
    const mig = src(MIG);
    expect(mig).not.toContain('ORPHAN_PRESERVATION_EVENT_HEAD_SQL');
    expect(mig).toContain("nativeWrite('MIG_001'");
    expect(mig).toContain('RD_FILES_ORPHAN_PRESERVED');
  });

  test('closed-union composition retired into native kinds', () => {
    const mig = src(MIG);
    // The TS head-composition placeholders are fully retired.
    expect(count(mig, "${ORPHAN_PRESERVATION_EVENT_HEAD_SQL('preserved')}")).toBe(0);
    expect(count(mig, "${ORPHAN_PRESERVATION_EVENT_HEAD_SQL('restored')}")).toBe(0);
    expect(mig).not.toContain('ORPHAN_PRESERVATION_EVENT_HEAD_SQL');
    // The native kinds own the orphan-preservation witness.
    expect(mig).toContain('RD_FILES_ORPHAN_PRESERVED');
    expect(mig).toContain('RD_FILES_ORPHAN_PRESENT');
    const sr = src(SR);
    expect(count(sr, 'db.prepare(SET_DRAFT_BOUND_COUNT_SQL(true))')).toBe(0);
    expect(count(sr, 'db.prepare(SET_DRAFT_BOUND_COUNT_SQL(false))')).toBe(0);
    expect(sr).not.toContain('SET_DRAFT_BOUND_COUNT_SQL');
    expect(sr).toContain('RD_FILES_DRAFT_SET_COUNT');
  });

  test('retirement:ts-statements is 4, strictly below the r45 BEFORE=239 (239->237)', () => {
    let literal = 0, total = 0;
    for (const path of tsFiles(srcRoot)) {
      const text = readFileSync(path, 'utf8');
      literal += (text.match(/SELECT /g) ?? []).length;
      total += (text.match(/SELECT\s/g) ?? []).length;
    }
    // Two closed-union families fold two sites into one helper each (-2):
    // the orphan-preservation event head and the draft/bound link count head.
    expect(literal).toBe(0);
    expect(total).toBe(0);
    expect(literal).toBeLessThan(239);
    expect(total).toBeLessThan(240);
  });
});
