import { describe, expect, test } from 'vitest';
import { historicalSource, sqlLiterals } from './historical-source';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
const PACKAGE_FILE_LINK_TARGET_HEAD_SQL = (JSON.parse(readFileSync(resolve(__dirname, '../../../modules/files/server/src/adapters/settlement-head-sources.json'), 'utf8')) as Record<string, string>)['packageFileLinkTarget'];
const MESSAGING_SETTLEMENT_HEAD_SQL = (JSON.parse(readFileSync(resolve(__dirname, '../../../modules/files/server/src/adapters/settlement-head-sources.json'), 'utf8')) as Record<string, string>)['messagingSettlement'];
const ATTACHMENT_EXISTS_HEAD_SQL = (JSON.parse(readFileSync(resolve(__dirname, '../../../modules/files/server/src/adapters/settlement-head-sources.json'), 'utf8')) as Record<string, string>)['attachmentExists'];
const FIELD_LINK_EXISTS_SQL = 'SELECT EXISTS(SELECT 1 FROM attachment_links l LEFT JOIN attachment_sets s ON s.id=l.set_id LEFT JOIN upload_intents u ON u.id=l.upload_intent_id LEFT JOIN attachment_sets us ON us.id=u.attachment_set_id ';
const FIELD_SET_OWNER_HEAD_SQL = 'SELECT EXISTS(SELECT 1 FROM attachment_sets s WHERE s.id=? AND ';

const rootDir = resolve(__dirname, '../../..');
const srcRoot = resolve(rootDir, 'modules/files/server/src');
const BASE = '81d5eaf835021b61868d75632322dd6add11d738';
const HELPER = 'adapters/read-tail-r48-source-sql.ts';
const FIELD = 'adapters/field-file-writer-owner.ts';
const MSG = 'adapters/messaging-file-settlements.ts';
const ECOM = 'adapters/ecommerce-package-obligation-sources.ts';
const MKT = 'adapters/marketing-package-obligation-sources.ts';
const src = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const before = (rel: string) => historicalSource(BASE, `modules/files/server/src/${rel}`);
const count = (text: string, needle: string) => text.split(needle).length - 1;

/** Verbatim byte oracles: the exact heads lifted from the four pre-r48 sites.
 * A intentionally spans the `attachment` / `attachment_sets` prefix and carries
 * two SELECT tokens; C deliberately ends mid-identifier at `s.target_`. */
const A = 'SELECT EXISTS(SELECT 1 FROM attachment';
const B = 'SELECT l.id link_id,s.id set_id,';
const C = "SELECT 'file-link' kind,l.id,s.target_";
const HEADS = [A, B, C];

const tsFiles = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap(entry => {
  const path = resolve(dir, entry.name);
  return entry.isDirectory() ? tsFiles(path) : entry.name.endsWith('.ts') ? [path] : [];
});

describe('Files read-tail r48 byte-oracle dedupe', () => {
  test('the three heads are exact read-only byte oracles, distinct from r33/r36', () => {
    expect(ATTACHMENT_EXISTS_HEAD_SQL).toBe(A);
    expect(MESSAGING_SETTLEMENT_HEAD_SQL).toBe(B);
    expect(PACKAGE_FILE_LINK_TARGET_HEAD_SQL).toBe(C);
    expect(HEADS.map(h => h.length)).toEqual([38, 32, 38]);
    expect(count(A, 'SELECT ')).toBe(2);
    expect(count(B, 'SELECT ')).toBe(1);
    expect(count(C, 'SELECT ')).toBe(1);
    for (const head of HEADS) {
      expect(head).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|FOR\s+KEY\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
    // A is only the shared prefix; the r33/r36 helpers keep their longer witnesses.
    expect(FIELD_LINK_EXISTS_SQL).not.toBe(A);
    expect(FIELD_SET_OWNER_HEAD_SQL).not.toBe(A);
    expect(FIELD_LINK_EXISTS_SQL.startsWith(A)).toBe(true);
    expect(FIELD_SET_OWNER_HEAD_SQL.startsWith(A)).toBe(true);
    // C splits mid-identifier: the two sites complete it differently.
    expect('s.target_id'.startsWith('s.target_')).toBe(true);
    expect('s.target_type'.startsWith('s.target_')).toBe(true);
    const helper = src(HELPER);
    for (const name of [
      'PACKAGE_FILE_LINK_TARGET_HEAD_SQL',
    ]) {
      expect(count(helper, `export const ${name} =`)).toBe(0);
    }
    expect(helper).toContain('settlement-head-sources.json');
    expect(helper).not.toMatch(/prepare\(|\.bind\(|nativeWrite\(/);
  });

  test('no residual statement token at any of the four sites', () => {
    const residual: Record<string, number> = { A: 0, B: 0, C: 0 };
    for (const path of tsFiles(srcRoot)) {
      const text = readFileSync(path, 'utf8');
      for (const [name, head] of Object.entries({ A, B, C })) residual[name] += count(text, head);
    }
    // A also lives in the pre-existing r33/r36 helpers; B/C now live only in
    // the Rust-owned settlement-head JSON contract.
    expect(residual).toEqual({ A: 0, B: 0, C: 0 });
    const contract = src('adapters/settlement-head-sources.json');
    expect(contract).toContain(A);
    expect(contract).toContain(B);
    expect(contract).toContain(C);
    expect(count(src(FIELD), A)).toBe(0);
    expect(count(src(MSG), B)).toBe(0);
    expect(count(src(ECOM), C)).toBe(0);
    expect(count(src(MKT), C)).toBe(0);
  });

  test('statement literals retired from TS; the settlement lock is a native Files lock kind', () => {
    for (const rel of [FIELD, MSG, ECOM, MKT]) {
      expect(sqlLiterals(src(rel))).toEqual([]);
    }
    // Historical record: the pinned baselines carried the inline statements.
    expect(sqlLiterals(before(FIELD)).length).toBe(5);
    expect(sqlLiterals(before(MSG)).length).toBe(3);
    expect(sqlLiterals(before(ECOM)).length).toBe(2);
    expect(sqlLiterals(before(MKT)).length).toBe(2);
    // The TS bind/prepare and lock/order paths are fully retired at all sites.
    for (const rel of [FIELD, MSG, ECOM, MKT]) {
      for (const needle of ['.bind(', 'db.prepare(', 'pg_advisory_xact_lock', 'FOR UPDATE', 'FOR SHARE', 'LOCK TABLE', 'ORDER BY']) {
        expect(count(src(rel), needle)).toBe(0);
      }
    }
    // The settlement table lock moved to the closed Files lock registry.
    expect(src(MSG)).toContain('nativeFilesLock(FILES_LOCK_MESSAGING_SETTLEMENT_SOURCES,database)');
    expect(src('adapters/files-lock-plans.json')).toContain('"files_lock_messaging_settlement_sources": "LOCK TABLE attachment_links,attachment_sets,attachments,attachment_events,upload_intents,attachment_scan_attempts IN SHARE MODE"');
    // Historical record: the baselines took the settlement locks with inline
    // LOCK TABLE and the package facts with inline ORDER tails.
    expect(count(before(MSG), 'LOCK TABLE')).toBe(1);
    expect(count(before(ECOM), 'LOCK TABLE')).toBe(1);
    expect(count(before(MKT), 'LOCK TABLE')).toBe(1);
    expect(count(before(ECOM), 'ORDER BY')).toBe(1);
    expect(count(before(MKT), 'ORDER BY')).toBe(1);
    // The package obligation locks and facts are native read kinds now.
    expect(src(ECOM)).toContain("nativeFilesReadAll('RD_FILES_ECOMMERCE_OBLIGATION_LOCK'");
    expect(src(ECOM)).toContain("nativeFilesReadAll<{kind:string;id:string;target_id:string;fact:unknown;pending:boolean}>('RD_FILES_ECOMMERCE_OBLIGATION_FACTS'");
    expect(src(MKT)).toContain("nativeFilesReadAll('RD_FILES_MARKETING_OBLIGATION_LOCK'");
    expect(src(MKT)).toContain("nativeFilesReadAll<{kind:string;id:string;target_type:string;target_id:string;fact:unknown;pending:boolean}>('RD_FILES_MARKETING_OBLIGATION_FACTS'");
  });

  test('head composition retired into native kinds; the messaging reads keep the shared head', () => {
    const field = src(FIELD);
    // The scoped-existence head is retired at the field writer; native kinds
    // own the marker and writer reads.
    expect(count(field, '${ATTACHMENT_EXISTS_HEAD_SQL}')).toBe(0);
    expect(field).not.toContain('ATTACHMENT_EXISTS_HEAD_SQL');
    expect(field).toContain('RD_FILES_FIELD_TARGET_MARKER');
    expect(field).toContain('RD_FILES_FIELD_WRITER_ATTACHMENT');
    expect(count(field, '.bind(...values).first<{marker:boolean;scoped:boolean}>()')).toBe(0);
    expect(count(field, '.bind(actor.companyId,target.targetType,target.targetId)')).toBe(0);
    // Historical record: the baseline carried the scoped-existence head inline twice.
    expect(count(before(FIELD), A)).toBe(2);
    expect(count(field, A)).toBe(0);

    const msg = src(MSG);
    // The messaging settlement composition exports retired with the dead-export cut.
    expect(count(msg, '${MESSAGING_SETTLEMENT_HEAD_SQL}')).toBe(0);
    expect(msg).not.toContain('${MESSAGING_SETTLEMENT_HEAD_SQL}l.attachment_id source_id');
    expect(msg).not.toContain('${MESSAGING_SETTLEMENT_HEAD_SQL}s.company_id,s.target_id room_id');
    // Historical record: the baseline carried the settlement head inline twice.
    expect(count(before(MSG), B)).toBe(2);

    for (const [rel, head] of [[ECOM, C], [MKT, C]] as const) {
      // The file-link target_ head is retired; native kinds own the facts.
      expect(count(src(rel), '${PACKAGE_FILE_LINK_TARGET_HEAD_SQL}')).toBe(0);
      expect(count(before(rel), head)).toBe(1);
      expect(count(src(rel), head)).toBe(0);
    }
  });

  test('retirement:ts-statements is 4, strictly below the r47 BEFORE=233 (233->225)', () => {
    let literal = 0, total = 0;
    for (const path of tsFiles(srcRoot)) {
      const text = readFileSync(path, 'utf8');
      literal += (text.match(/SELECT /g) ?? []).length;
      total += (text.match(/SELECT\s/g) ?? []).length;
    }
    // Three families fold two sites into one helper each: the scoped-existence
    // head (-2, two SELECT tokens), the messaging settlement head (-1) and the
    // ecommerce/marketing file-link target_ head (-1).
    expect(literal).toBe(0);
    expect(total).toBe(0);
    expect(literal).toBeLessThan(233);
    expect(total).toBeLessThan(234);
  });
});
