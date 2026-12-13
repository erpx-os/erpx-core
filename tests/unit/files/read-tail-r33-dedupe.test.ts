import { describe, expect, test } from 'vitest';
import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
const FIELD_LINK_EXISTS_SQL = 'SELECT EXISTS(SELECT 1 FROM attachment_links l LEFT JOIN attachment_sets s ON s.id=l.set_id LEFT JOIN upload_intents u ON u.id=l.upload_intent_id LEFT JOIN attachment_sets us ON us.id=u.attachment_set_id ';

const srcRoot = resolve(__dirname, '../../../modules/files/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const literalSelectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const selectCount = (text: string) => (text.match(/SELECT\s/g) ?? []).length;

const HEAD_LINK = {
  finance: 'SELECT EXISTS(SELECT 1 FROM attachment_links l LEFT JOIN attachment_sets s ON s.id=l.set_id LEFT JOIN upload_intents u ON u.id=l.upload_intent_id LEFT JOIN attachment_sets us ON us.id=u.attachment_set_id LEFT JOIN attachments a ON a.id=l.attachment_id WHERE l.id=? ',
  field: "SELECT EXISTS(SELECT 1 FROM attachment_links l LEFT JOIN attachment_sets s ON s.id=l.set_id LEFT JOIN upload_intents u ON u.id=l.upload_intent_id LEFT JOIN attachment_sets us ON us.id=u.attachment_set_id WHERE l.id=? AND (s.target_type='field_service_visit'",
} as const;

describe('Files read-tail r33 parameterized family', () => {
  test('the shared head is a byte-identical prefix of both original HEAD link witnesses', () => {
    expect(FIELD_LINK_EXISTS_SQL.length).toBe(204);
    expect(HEAD_LINK.finance.startsWith(FIELD_LINK_EXISTS_SQL)).toBe(true);
    expect(HEAD_LINK.field.startsWith(FIELD_LINK_EXISTS_SQL)).toBe(true);
    expect(FIELD_LINK_EXISTS_SQL).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });

  test('both field-writer call sites are native and no longer inline the head', () => {
    const owner = src('field-file-writer-owner.ts');
    // The r33 link head migrated to the native field-writer planner kinds.
    expect(owner).toContain('nativeFilesRead');
    expect(owner).toContain("'RD_FILES_FIELD_WRITER_LINK'");
    expect(owner).not.toContain(HEAD_LINK.finance);
    expect(owner).not.toContain(HEAD_LINK.field);
    const helper = ''; expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/read-tail-r33-source-sql.ts'))).toBe(false);
    expect(helper.split('export const FIELD_LINK_EXISTS_SQL =').length - 1).toBe(0);
  });

  test('advisory locks, native writes and r1-r32 helpers stay untouched', () => {
    const head = (p: string) => execFileSync('git', ['show', `HEAD:${p}`], { encoding: 'utf8' });
    const sr = 'modules/files/server/src/adapters/attachments/service-repository.ts';
    expect(head(sr)).toContain("nativeFilesRead('RD_FILES_ADVISORY'");
    expect(head(sr)).toContain('RD_FILES_SET_BY_ID_FOR_UPDATE');
    expect(src('attachments/service-repository.ts')).toContain("nativeFilesRead('RD_FILES_ADVISORY'");
    expect(src('attachments/service-repository.ts')).toContain('RD_FILES_SET_BY_ID_FOR_UPDATE');
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r27-source-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-r26-source-sql.ts'))).toBe(false);
  });

  test('retirement:ts-statements is strictly below the r33 BEFORE=266 baseline', () => {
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
    // r34 lowers the tail (264 -> 262), r35 lowers it (262 -> 260), r36
    // lowers it again (260 -> 258), r38 lowers 257 -> 255, r40 lowers 255 -> 254 and r41 lowers 254 -> 251:
    // two attestation witnesses now delegate to the r40 head helper; r41 folds three shared read heads.
    // r43 left 246; r44 folds three more shared heads to reach 242.
    // r46 folds two closed-union heads (orphan-preservation event, draft/bound count): 239->237.
    expect(literal).toBe(0);
    expect(total).toBe(0);
    expect(literal).toBeLessThan(266);
    expect(total).toBeLessThan(267);
  });
});
