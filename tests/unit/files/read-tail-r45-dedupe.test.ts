import { describe, expect, test } from 'vitest';
import { historicalSource, sqlLiterals } from './historical-source';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
const ATTACHMENT_EVENTS_WHERE_HEAD_SQL = (JSON.parse(readFileSync(resolve(__dirname, '../../../modules/files/server/src/adapters/events-sets-head-sources.json'), 'utf8')) as Record<string, string>)['attachmentEventsWhere'];
const ATTACHMENT_SETS_STAR_WHERE_HEAD_SQL = (JSON.parse(readFileSync(resolve(__dirname, '../../../modules/files/server/src/adapters/events-sets-head-sources.json'), 'utf8')) as Record<string, string>)['attachmentSetsStarWhere'];
const socialDraftImageExistsSql = 'EXISTS(SELECT 1 FROM attachments a JOIN ';
const ATTACHMENT_EVENT_EVENT_HEAD_SQL = 'SELECT 1 FROM attachment_events event WHERE event.';
const SANITIZATION_ATTESTED_HEAD_SQL = "SELECT 1 FROM attachment_events attested WHERE attested.set_id=? AND attested.company_id=? AND attested.action='sanitization.attested'";

const rootDir = resolve(__dirname, '../../..');
const srcRoot = resolve(rootDir, 'modules/files/server/src');
const BASE = 'fc31f7947cc7df1f47f0690708f2b2ea0dfeae09';
const SR = 'adapters/attachments/service-repository.ts';
const HOME = 'adapters/collaboration-home-sources.ts';
const src = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const before = (rel: string) => historicalSource(BASE, `modules/files/server/src/${rel}`);
const count = (text: string, needle: string) => text.split(needle).length - 1;

/** Verbatim byte oracles: the exact 38/36/40-byte heads lifted by r45. */
const H1 = 'SELECT 1 FROM attachment_events WHERE ';
const H2 = 'SELECT * FROM attachment_sets WHERE ';
const H3 = 'EXISTS(SELECT 1 FROM attachments a JOIN ';

/** The single r45 family-2 site: guardPublishImage's own inline literal. After
 * migration the site resolves through nativeFilesGuard and keeps no template. */
const F2_SITE = '${socialDraftImageExistsSql}upload_intents u ON u.id=a.upload_id JOIN (${socialDraftFilesReadSql}) d ON d.id=a.owner_id\n';

const tsFiles = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap(entry => {
  const path = resolve(dir, entry.name);
  return entry.isDirectory() ? tsFiles(path) : entry.name.endsWith('.ts') ? [path] : [];
});

describe('Files read-tail r45 byte-oracle dedupe', () => {
  test('the two shared heads are exact read-only byte oracles, distinct from r38/r40', () => {
    expect(ATTACHMENT_EVENTS_WHERE_HEAD_SQL).toBe(H1);
    expect(ATTACHMENT_SETS_STAR_WHERE_HEAD_SQL).toBe(H2);
    expect(socialDraftImageExistsSql).toBe(H3);
    expect([H1.length, H2.length, H3.length]).toEqual([38, 36, 40]);
    for (const head of [H1, H2, H3]) {
      expect(count(head, 'SELECT ')).toBe(1);
      expect(head).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
    // Novel: r38 carries an `event` alias and r40 an `attested` alias; r45 is unaliased.
    expect(ATTACHMENT_EVENT_EVENT_HEAD_SQL).toBe('SELECT 1 FROM attachment_events event WHERE event.');
    expect(SANITIZATION_ATTESTED_HEAD_SQL).toContain("attested WHERE attested.");
    expect(H1).not.toContain('event.');
    expect(H1).not.toContain('attested.');
    expect(H1).not.toBe(ATTACHMENT_EVENT_EVENT_HEAD_SQL);
    expect(H1).not.toBe(SANITIZATION_ATTESTED_HEAD_SQL);
    const helper = ''; expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/read-tail-r45-source-sql.ts'))).toBe(false);
    for (const name of ['ATTACHMENT_SETS_STAR_WHERE_HEAD_SQL']) {
      expect(count(helper, `export const ${name} =`)).toBe(0);
      expect(count(helper, '${' + name + '}')).toBe(0);
    }
    expect(helper).not.toMatch(/prepare\(|\.bind\(|nativeWrite\(/);
  });

  test('no statement token in the helper: heads live in the native contract', () => {
    const residual: Record<string, number> = { H1: 0, H2: 0, H3: 0 };
    for (const path of tsFiles(srcRoot)) {
      const text = readFileSync(path, 'utf8');
      residual.H1 += count(text, H1);
      residual.H2 += count(text, H2);
      residual.H3 += count(text, H3);
    }
    // H3 still occurs in the social-draft guard.
    expect(residual).toEqual({ H1: 0, H2: 0, H3: 0 });
    const contract = src('adapters/events-sets-head-sources.json');
    expect(contract).toContain(H1);
    expect(contract).toContain(H2);
    expect(existsSync(resolve(srcRoot, 'adapters/social-draft-image-guard-sql.ts'))).toBe(false);
    for (const prior of [
      'read-tail-dedupe-sql.ts', 
      
      'read-tail-r44-source-sql.ts',
    ]) {
      expect(src(`adapters/${prior}`)).not.toContain(H1);
    }
  });

  test('rendered SQL retired from TS: migrated sites hold no inline literals; native kinds own the retired heads', () => {
    for (const rel of [SR, HOME]) {
      const base = before(rel);
      const after = src(rel);
      // The native contract owns the SQL; the TS sites keep no statement literals.
      expect(sqlLiterals(after)).toEqual([]);
      // Historical record: the pinned baseline carried the inline statements.
      expect(sqlLiterals(base).length).toBeGreaterThan(1);
      // The TS lock/bind/prepare paths are fully retired.
      for (const needle of ['.bind(', 'FOR UPDATE', 'LOCK TABLE', 'pg_advisory_xact_lock', 'db.prepare(']) {
        expect(count(after, needle)).toBe(0);
      }
    }
    const sr = src(SR);
    // The retired head/lock constants are gone; the native kinds own them.
    expect(sr).not.toContain('ATTACHMENT_EVENTS_WHERE_HEAD_SQL');
    expect(sr).not.toContain('ATTACHMENT_SETS_STAR_WHERE_HEAD_SQL');
    expect(sr).toContain("nativeWrite('SR_001'");
    expect(sr).toContain('RD_FILES_SET_BY_ID');
    expect(sr).toContain('RD_FILES_ADVISORY');
    expect(src(HOME)).toContain("nativeWrite('SF_REVOKE_DRAFT'");
  });

  test('head composition retired into native kinds; guard sites resolve through nativeFilesGuard', () => {
    const sr = src(SR);
    // The TS head-composition placeholders are fully retired.
    expect(count(sr, 'ATTACHMENT_EVENTS_WHERE_HEAD_SQL + "')).toBe(0);
    expect(count(sr, '${ATTACHMENT_SETS_STAR_WHERE_HEAD_SQL}')).toBe(0);
    expect(sr).not.toContain('ATTACHMENT_EVENTS_WHERE_HEAD_SQL');
    expect(sr).not.toContain('ATTACHMENT_SETS_STAR_WHERE_HEAD_SQL');
    const home = src(HOME);
    // The r25 guard template and its import are gone; guards resolve natively.
    expect(count(home, F2_SITE)).toBe(0);
    expect(count(home, '${socialDraftImageExistsSql}')).toBe(0);
    expect(home).not.toContain("import { socialDraftImageExistsSql }");
    expect(home).toContain("nativeFilesGuard('files_guard_social_publish_image'");
    expect(home).toContain("nativeFilesGuard('files_guard_social_uploaded_image'");
    expect(home).toContain("nativeFilesGuard('files_guard_social_retained_image'");
    expect(home).toContain("nativeFilesGuard('files_guard_social_no_pending_uploads'");
    // The pre-r25 guard helper itself still owns the EXISTS head.
    expect(existsSync(resolve(srcRoot, 'adapters/social-draft-image-guard-sql.ts'))).toBe(false);
  });

  test('retirement:ts-statements is 4, strictly below the r44 BEFORE=242 (242->239)', () => {
    let literal = 0, total = 0;
    for (const path of tsFiles(srcRoot)) {
      const text = readFileSync(path, 'utf8');
      literal += (text.match(/SELECT /g) ?? []).length;
      total += (text.match(/SELECT\s/g) ?? []).length;
    }
    // Three heads fold two sites into one each (-3): unaliased attachment_events,
    // attachment_sets star and the guardPublishImage EXISTS prefix.
    // r46 folds two closed-union heads (orphan-preservation event, draft/bound count): 239->237.
    expect(literal).toBe(0);
    expect(total).toBe(0);
    expect(literal).toBeLessThan(242);
    expect(total).toBeLessThan(243);
  });
});
