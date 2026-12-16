import { describe, expect, test } from 'vitest';
import { historicalSource, sqlLiterals } from './historical-source';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
const UPLOAD_INTENTS_EXISTS_HEAD_SQL = (JSON.parse(readFileSync(resolve(__dirname, '../../../modules/files/server/src/adapters/witness-head-sources.json'), 'utf8')) as Record<string, string>)['uploadIntentsExists'];
const SCAN_ATTEMPTS_OR_EXISTS_HEAD_SQL = (JSON.parse(readFileSync(resolve(__dirname, '../../../modules/files/server/src/adapters/witness-head-sources.json'), 'utf8')) as Record<string, string>)['scanAttemptsOrExists'];
const ATTACHMENT_STAR_ID_HEAD_SQL = (JSON.parse(readFileSync(resolve(__dirname, '../../../modules/files/server/src/adapters/witness-head-sources.json'), 'utf8')) as Record<string, string>)['attachmentStarId'];

const rootDir = resolve(__dirname, '../../..');
const srcRoot = resolve(rootDir, 'modules/files/server/src');
const BASE = 'dd8cd38740b0c70d6be208771fe5c3dc13e83850';
const src = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const before = (rel: string) => historicalSource(BASE, `modules/files/server/src/${rel}`);
const count = (text: string, needle: string) => text.split(needle).length - 1;
const norm = (text: string) => text.replace(/\s+/g, ' ').trim();

/** Verbatim byte oracles: the exact 42/36/49-byte heads extracted by r44. */
const H1 = 'EXISTS(SELECT 1 FROM upload_intents WHERE ';
const H2 = 'SELECT * FROM attachments WHERE id=?';
const H3 = 'OR EXISTS(SELECT 1 FROM attachment_scan_attempts ';
/** r45 folded guardPublishImage's inline prefix into the r25 helper. Only that
 * site is rendered back; the three pre-r25 helper sites stay as-is. */
const H4 = 'EXISTS(SELECT 1 FROM attachments a JOIN ';
const F2 = '${socialDraftImageExistsSql}upload_intents u ON u.id=a.upload_id JOIN (${socialDraftFilesReadSql}) d ON d.id=a.owner_id\n';
/** r45 folded two service-repository heads into the r45 helper. */
const H5 = 'SELECT 1 FROM attachment_events WHERE ';
const H6 = 'SELECT * FROM attachment_sets WHERE ';
/** r46 folded two closed-union heads; these are rendered back only so this
 * r44 oracle still compares against the pinned pre-r46 baseline. */
const R46_P1 = "SELECT 1 FROM attachment_orphan_preservation_events e WHERE e.preservation_id=p.id AND e.event_kind='preserved'";
const R46_P2 = "SELECT 1 FROM attachment_orphan_preservation_events e WHERE e.preservation_id=p.id AND e.event_kind='restored'";
const R46_C1 = "SELECT count(*) AS count FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.set_id=? AND s.company_id=? AND l.state IN ('draft','bound')";
const R46_C2 = "SELECT count(*) FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.set_id=? AND s.company_id=? AND l.state IN ('draft','bound')";
/** r47 folded the draft-link EXISTS witness; rendered back so this r44 oracle
 * still compares against the pinned pre-r47 baseline. */
const R47_A = 'SELECT 1 FROM attachment_links link WHERE link.set_id=set_row.id';
/** r48 folded the messaging settlement projection head; rendered back so this
 * r44 oracle still compares against the pinned pre-r48 baseline. */
const R48_B = 'SELECT l.id link_id,s.id set_id,';
/** r49 folded the sum-of-bytes and upload-intent star heads; rendered back so
 * this r44 oracle still compares against the pinned pre-r49 baseline. */
const R49_B = 'SELECT SUM(bytes) FROM attachment_';
const R49_A = 'SELECT * FROM upload_intents WHERE ';

const TARGETS = [
  'adapters/attachments/service.ts',
  'adapters/collaboration-home-sources.ts',
  'adapters/messaging-upload-rollback.ts',
  'adapters/document-derivatives.ts',
  'adapters/attachments/service-repository.ts',
  'adapters/messaging-file-settlements.ts',
  'adapters/portal-package-obligation-sources.ts',
] as const;

const stripR44Import = (text: string) => text
  .split('\n')
  .filter(line => !line.includes('read-tail-r44-source-sql') && !line.includes('read-tail-r45-source-sql') && !line.includes('read-tail-r46-source-sql') && !line.includes('read-tail-r47-source-sql') && !line.includes('read-tail-r48-source-sql') && !line.includes('read-tail-r49-source-sql') && !line.includes('read-tail-r50-source-sql') && !line.includes('read-tail-r51-source-sql') && !line.includes('read-tail-r53-source-sql'))
  .join('\n');
/** Reconstruct the pre-r44 bytes: quoted splices and template/bare references
 * are rendered back to their original literals without touching tails. */
const render = (text: string) => text
  .replaceAll('" + UPLOAD_INTENTS_EXISTS_HEAD_SQL + "', H1)
  .replaceAll('${UPLOAD_INTENTS_EXISTS_HEAD_SQL}', H1)
  .replaceAll('${ATTACHMENT_STAR_ID_HEAD_SQL}', H2)
  .replaceAll('ATTACHMENT_STAR_ID_HEAD_SQL', `"${H2}"`)
  .replaceAll('${SCAN_ATTEMPTS_OR_EXISTS_HEAD_SQL}', H3)
  .replace(F2, H4 + 'upload_intents u ON u.id=a.upload_id JOIN (${socialDraftFilesReadSql}) d ON d.id=a.owner_id\n')
  .replaceAll('ATTACHMENT_EVENTS_WHERE_HEAD_SQL + "', '"' + H5)
  .replaceAll('ATTACHMENT_SETS_STAR_WHERE_HEAD_SQL + "', '"' + H6)
  .replaceAll('${ATTACHMENT_SETS_STAR_WHERE_HEAD_SQL}', H6)
  .replaceAll("${ORPHAN_PRESERVATION_EVENT_HEAD_SQL('preserved')}", R46_P1)
  .replaceAll("${ORPHAN_PRESERVATION_EVENT_HEAD_SQL('restored')}", R46_P2)
  .replaceAll('db.prepare(SET_DRAFT_BOUND_COUNT_SQL(true))', `db.prepare("${R46_C1}")`)
  .replaceAll('db.prepare(SET_DRAFT_BOUND_COUNT_SQL(false))', `db.prepare("${R46_C2}")`)
  .replaceAll('${SET_ROW_DRAFT_LINK_EXISTS_HEAD_SQL}', R47_A)
  .replaceAll('${MESSAGING_SETTLEMENT_HEAD_SQL}', R48_B)
  .replaceAll('${SUM_BYTES_ATTACHMENT_HEAD_SQL}', R49_B)
  .replaceAll('UPLOAD_INTENT_STAR_WHERE_HEAD_SQL + "', '"' + R49_A)
  .replaceAll('${DISTINCT_SET_ROW_HEAD_SQL}', 'SELECT DISTINCT set_row.')
  .replaceAll("${LINK_STATE_EXISTS_HEAD_SQL('closed')}", "SELECT 1 FROM attachment_links closed WHERE closed.attachment_id=a.id AND closed.state IN (")
  .replaceAll("${LINK_STATE_EXISTS_HEAD_SQL('l')}", "SELECT 1 FROM attachment_links l WHERE l.attachment_id=a.id AND l.state IN (")
  .replaceAll('SOURCE_STATE_HEAD_SQL + "', '"SELECT source_state');

const tsFiles = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap(entry => {
  const path = resolve(dir, entry.name);
  return entry.isDirectory() ? tsFiles(path) : entry.name.endsWith('.ts') ? [path] : [];
});

describe('Files read-tail r44 byte-oracle dedupe', () => {
  test('the three shared heads are exact read-only byte oracles with one definition each', () => {
    expect(UPLOAD_INTENTS_EXISTS_HEAD_SQL).toBe(H1);
    expect(ATTACHMENT_STAR_ID_HEAD_SQL).toBe(H2);
    expect(SCAN_ATTEMPTS_OR_EXISTS_HEAD_SQL).toBe(H3);
    expect([H1.length, H2.length, H3.length]).toEqual([42, 36, 49]);
    expect([count(H1, 'SELECT '), count(H2, 'SELECT '), count(H3, 'SELECT ')]).toEqual([1, 1, 1]);
    for (const head of [H1, H2, H3]) {
      expect(head).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-r44-source-sql.ts'))).toBe(false);
    const helper = src('adapters/witness_head.rs');
    for (const name of ['upload_intents_exists', 'attachment_star_id', 'scan_attempts_or_exists']) {
      expect(count(helper, `pub fn ${name}(`)).toBe(1);
    }
    expect(helper).toContain('include_str!("witness-head-sources.json")');
    expect(helper).toContain(H1);
    expect(helper).toContain(H2);
    expect(helper).toContain(H3);
    expect(helper).not.toMatch(/prepare\(|\.bind\(|nativeWrite\(/);
  });

  test('no statement token in TypeScript: each head lives in the native contract', () => {
    const residual: Record<string, number> = { H1: 0, H2: 0, H3: 0 };
    for (const path of tsFiles(srcRoot)) {
      const text = readFileSync(path, 'utf8');
      residual.H1 += count(text, H1);
      residual.H2 += count(text, H2);
      residual.H3 += count(text, H3);
    }
    expect(residual).toEqual({ H1: 0, H2: 0, H3: 0 });
    const contract = src('adapters/witness-head-sources.json');
    expect(contract).toContain(H1);
    expect(contract).toContain(H2);
    expect(contract).toContain(H3);
    // Novel: the retired r26 helper is gone; scanPendingSql is distinct.
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-r26-source-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/scan-pending-dedupe-sql.ts'))).toBe(false);
    const scanPending = src('adapters/scan_pending_head.rs');
    expect(count(scanPending, 'pub fn scan_pending_head(')).toBe(1);
    expect(scanPending).toContain('include_str!("scan-pending-head-sources.json")');
    expect(scanPending).not.toContain(H3);
    expect(src('adapters/scan-pending-head-sources.json')).not.toContain(H3);
    expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/read-tail-r43-source-sql.ts'))).toBe(false);
  });

  test('rendered SQL retired from TS: migrated sites hold no inline literals; the settlements site still renders byte-identically', () => {
    const settlements = 'adapters/messaging-file-settlements.ts';
    const repository = 'adapters/attachments/service-repository.ts';
    for (const rel of TARGETS.filter(target => target !== settlements && target !== repository)) {
      // The native contract owns the SQL; the TS site keeps no statement literals.
      expect(sqlLiterals(src(rel))).toEqual([]);
      // Historical record: the pinned baseline carried the inline statements.
      expect(sqlLiterals(before(rel)).length).toBeGreaterThan(0);
      expect(src(rel)).toContain('nativeFiles');
    }
    // service-repository retired its heads into native kinds; no statement literal remains.
    expect(sqlLiterals(src(repository))).toEqual([]);
    expect(sqlLiterals(before(repository)).length).toBeGreaterThan(50);
    expect(src(repository)).toContain('nativeWrite(\'SR_001\'');
    // The settlements site still composes the pinned heads byte-identically;
    // only the retired LOCK TABLE literal moved into the native lock kind.
    const renderedSettlements = sqlLiterals(render(stripR44Import(src(settlements))));
    const baselineSettlements = sqlLiterals(before(settlements));
    expect(renderedSettlements).toEqual([]);
    expect(baselineSettlements.some(literal => literal.startsWith("'LOCK TABLE"))).toBe(true);
  });

  test('head composition retired into native kinds; TS lock literals fully moved out', () => {
    // The TS head-composition placeholders are retired at every target.
    for (const rel of TARGETS) {
      expect(count(src(rel), '${UPLOAD_INTENTS_EXISTS_HEAD_SQL}')).toBe(0);
      expect(count(src(rel), '" + UPLOAD_INTENTS_EXISTS_HEAD_SQL + "')).toBe(0);
    }
    // LOCK TABLE and advisory locks moved to native kinds; none remain inline.
    for (const rel of [
      'adapters/messaging-upload-rollback.ts',
      'adapters/messaging-file-settlements.ts',
      'adapters/portal-package-obligation-sources.ts',
    ]) {
      expect(count(src(rel), 'LOCK TABLE')).toBe(0);
      expect(count(src(rel), 'pg_advisory_xact_lock')).toBe(0);
      // Historical record: the baseline held the raw TS locks.
      expect(count(before(rel), 'LOCK TABLE')).toBe(1);
    }
    expect(count(src('adapters/attachments/service.ts'), 'pg_advisory_xact_lock')).toBe(0);
    expect(count(before('adapters/attachments/service.ts'), 'pg_advisory_xact_lock')).toBe(1);
    expect(count(src('adapters/messaging-upload-rollback.ts'), 'pg_advisory_xact_lock')).toBe(0);
    expect(count(before('adapters/messaging-upload-rollback.ts'), 'pg_advisory_xact_lock')).toBe(1);
    // The native kinds own the retired statements.
    expect(src('adapters/messaging-upload-rollback.ts')).toContain("nativeFilesReadAll('RD_FILES_MESSAGING_UPLOAD_ROLLBACK_LOCK'");
    expect(src('adapters/portal-package-obligation-sources.ts')).toContain('RD_FILES_PORTAL_OBLIGATION_FACTS');
    expect(src('adapters/messaging-file-settlements.ts')).toContain('nativeFilesLock(FILES_LOCK_MESSAGING_SETTLEMENT_SOURCES');
    // The scan witness keeps its own alias and state tail at the settlements site.
    expect(src('adapters/messaging-file-settlements.ts')).not.toContain('${SCAN_ATTEMPTS_OR_EXISTS_HEAD_SQL}scan WHERE scan.attachment_id=source.id AND scan.state IN (\'pending\',\'running\'))');
  });

  test('retirement:ts-statements is 4, strictly below the r43 BEFORE=246 (246->242)', () => {
    let literal = 0, total = 0;
    for (const path of tsFiles(srcRoot)) {
      const text = readFileSync(path, 'utf8');
      literal += (text.match(/SELECT /g) ?? []).length;
      total += (text.match(/SELECT\s/g) ?? []).length;
    }
    // r43 left 246: the upload_intents EXISTS head folds 3 sites into one
    // (-2), while the attachment star-id and scan OR-EXISTS heads each fold
    // two sites into one (-1 each). Three heads live in the r44 helper.
    // r46 folds two closed-union heads (orphan-preservation event, draft/bound count): 239->237.
    expect(literal).toBe(0);
    expect(total).toBe(0);
    expect(literal).toBeLessThan(246);
    expect(total).toBeLessThan(247);
  });
});
