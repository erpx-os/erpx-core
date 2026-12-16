import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
const LINK_ATTACHMENT_SELECT_SQL = "SELECT l.id link_id,l.attachment_id";

const srcRoot = resolve(__dirname, '../../../modules/files/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT\s/g) ?? []).length;

const PREFIX = 'SELECT l.id link_id,l.attachment_id';
const NEEDLE = '${LINK_ATTACHMENT_SELECT_SQL}';

/** Render the first SQL template literal in `text` that composes the constant. */
function rendered(text: string, occurrence = 0): string {
  let i = -1;
  for (let n = 0; n <= occurrence; n++) i = text.indexOf(NEEDLE, i + 1);
  const start = i + NEEDLE.length;
  return PREFIX + text.slice(start, text.indexOf('`', start));
}

describe('Files read-tail r21 byte-identical prefix dedupe', () => {
  test('canonical constant is the exact shared byte-identical prefix', () => {
    expect(LINK_ATTACHMENT_SELECT_SQL).toBe(PREFIX);
    expect(Buffer.byteLength(LINK_ATTACHMENT_SELECT_SQL, 'utf8')).toBe(35);
    expect(LINK_ATTACHMENT_SELECT_SQL).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|\bcount\s*\(/i);
  });

  test('retired shared constant file is gone', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-dedupe-sql.ts'))).toBe(false);
  });

  test('retired finance-review and service-repository reads no longer inline the prefix', () => {
    const fr = src('finance-review-file-sources.ts');
    const sr = src('attachments/service-repository.ts');
    expect(fr).not.toContain(PREFIX);
    expect(sr).not.toContain(PREFIX);
    expect(fr).toContain("nativeFilesGuard('files_guard_finance_review_count'");
    expect(fr).toContain("nativeFilesGuard('files_guard_finance_review_link'");
    expect(sr).toContain('nativeFilesRead');
  });

  test('advisory locks and count(*) pairs now run through native reads and guards', () => {
    const sr = src('attachments/service-repository.ts');
    const fr = src('finance-review-file-sources.ts');
    expect(sr).toContain("nativeFilesRead('RD_FILES_ADVISORY'");
    expect(fr).toContain("nativeFilesGuard('files_guard_finance_review_count'");
  });

  test('r10-r20 retired shared helpers are absent', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-dedupe-sql.ts'))).toBe(false);
  });

  test('retirement:ts-statements stays strictly below the r21 BEFORE=316 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(316);
  });
});
