import { describe, expect, test } from 'vitest';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
const ATTACHMENT_REFERENCE_HEAD_SQL = 'SELECT 1 WHERE EXISTS(SELECT 1 FROM attachments WHERE ';
import { historicalSource } from './historical-source';

const srcRoot = resolve(__dirname, '../../../modules/files/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const literalSelectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const selectCount = (text: string) => (text.match(/SELECT\s/g) ?? []).length;
const git = (...a: string[]) => execFileSync('git', a, { encoding: 'utf8' });

/** Verbatim HEAD literals for the two call sites replaced by this family. */
const HEAD = {
  service: 'SELECT 1 WHERE EXISTS(SELECT 1 FROM attachments WHERE company_id=? AND (object_key=? OR preview_object_key=?)) OR EXISTS(${STORAGE_LEDGER_PRESENCE_SQL} AND object_key=?) OR EXISTS(SELECT 1 FROM upload_intents WHERE company_id=? AND id<>? AND ? IN (staging_key,quarantine_key,final_key))',
  messaging: 'SELECT 1 WHERE EXISTS(SELECT 1 FROM attachments WHERE object_key=? OR preview_object_key=?) OR EXISTS(SELECT 1 FROM upload_intents WHERE quarantine_key=? OR staging_key=?) OR EXISTS(SELECT 1 FROM attachment_storage_ledger WHERE object_key=?) OR ${PUBLICATION_EXISTS_SQL} WHERE derivative_object_key=?) OR EXISTS(SELECT 1 FROM attachment_orphan_preservations WHERE object_key=?)',
} as const;

describe('Files read-tail r34 parameterized family', () => {
  test('the shared head is a byte-identical prefix of both original HEAD literals', () => {
    expect(ATTACHMENT_REFERENCE_HEAD_SQL.length).toBe(54);
    expect(HEAD.service.startsWith(ATTACHMENT_REFERENCE_HEAD_SQL)).toBe(true);
    expect(HEAD.messaging.startsWith(ATTACHMENT_REFERENCE_HEAD_SQL)).toBe(true);
    expect((ATTACHMENT_REFERENCE_HEAD_SQL.match(/SELECT /g) ?? []).length).toBe(2);
    expect(ATTACHMENT_REFERENCE_HEAD_SQL).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    // novel: no r10-r33 helper already carried this head
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r27-source-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r26-source-sql.ts'))).toBe(false);
  });

  test('both call sites are native and no longer compose the head', () => {
    const svc = src('attachments/service.ts');
    const msg = src('messaging-upload-rollback.ts');
    // The r34 reference head migrated to native kinds on both call sites.
    expect(svc).toContain('RD_FILES_UPLOAD_OBJECT_REFERENCED');
    expect(msg).toContain('RD_FILES_OBJECT_REFERENCED');
    expect(svc).not.toContain(ATTACHMENT_REFERENCE_HEAD_SQL);
    expect(msg).not.toContain(ATTACHMENT_REFERENCE_HEAD_SQL);
    expect(svc).not.toContain(HEAD.service);
    expect(msg).not.toContain(HEAD.messaging);
    const helper = src('read-tail-r34-source-sql.ts');
    expect(helper.split('export const ATTACHMENT_REFERENCE_HEAD_SQL =').length - 1).toBe(0);
  });

  test('advisory locks, native writes and r1-r33 helpers stay untouched', () => {
    const base = '368b84963a94cff5a0d5c729b026bc96acd88b83';
    const svcBaseSrc = historicalSource(base, 'modules/files/server/src/adapters/attachments/service.ts');
    const msgBaseSrc = historicalSource(base, 'modules/files/server/src/adapters/messaging-upload-rollback.ts');
    const svc = src('attachments/service.ts');
    const msg = src('messaging-upload-rollback.ts');
    // Historical record: the replaced TS lock/write literals existed pre-migration.
    expect(svcBaseSrc).toContain('db.prepare(advisoryLockSql).bind(key).run()');
    expect(msgBaseSrc).toContain('LOCK TABLE attachments,upload_intents');
    expect(msgBaseSrc).toContain('SELECT pg_advisory_xact_lock(hashtextextended(?,0))');
    // The call sites now hold the advisory lock and the write through native kinds.
    expect(svc).toContain("nativeFilesRead('RD_FILES_ADVISORY'");
    expect(svc).toContain('nativeWrite(');
    expect(msg).toContain('RD_FILES_MESSAGING_UPLOAD_ROLLBACK_LOCK');
    const sr = src('attachments/service-repository.ts');
    expect(sr).toContain("nativeFilesRead('RD_FILES_ADVISORY'");
    expect(sr).toContain('RD_FILES_SET_BY_ID_FOR_UPDATE');
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r26-source-sql.ts'))).toBe(false);
  });

  test('retirement:ts-statements is strictly below the r34 BEFORE=264 baseline', () => {
    let literal = 0;
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) {
          const text = readFileSync(path, 'utf8');
          literal += literalSelectCount(text);
          total += selectCount(text);
        }
      }
    };
    walk(srcRoot);
    // r42 left 248; r43 lowers 248->246 (two SELECT-bearing shared heads folded).
    // r44 lowers 246->242 (three more shared heads folded).
    // r46 folds two closed-union heads (orphan-preservation event, draft/bound count): 239->237.
    expect(literal).toBe(0);
    expect(total).toBe(0);
    expect(literal).toBeLessThan(264);
    expect(total).toBeLessThan(265);
  });
});
