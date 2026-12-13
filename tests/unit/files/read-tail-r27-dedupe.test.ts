import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/files/server/src');
const adapterDir = resolve(srcRoot, 'adapters');
const src = (name: string) => readFileSync(resolve(adapterDir, name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT\s/g) ?? []).length;

describe('Files read-tail r27 attachment-id retirement', () => {
  test('the shared TypeScript projection is gone', () => {
    expect(existsSync(resolve(adapterDir, 'read-tail-r27-source-sql.ts'))).toBe(false);
    expect(() => src('read-tail-r27-source-sql.ts')).toThrow(/ENOENT/);
  });

  test('no production reader imports the retired constant', () => {
    expect(src('attachments/service-repository.ts')).not.toContain('SELECT_ATTACHMENT_ID_SQL');
    expect(src('collaboration-home-sources.ts')).not.toContain('SELECT_ATTACHMENT_ID_SQL');
    expect(src('collaboration-agent-sources.ts')).not.toContain('SELECT_ATTACHMENT_ID_SQL');
  });

  test('the source families are native owner reads', () => {
    for (const kind of ['RD_FILES_SOCIAL_IMAGES', 'RD_FILES_SOCIAL_PUBLISH_IMAGES', 'RD_FILES_SOCIAL_RETAINED_IMAGES'])
      expect(src('collaboration-home-sources.ts')).toContain(kind);
    for (const kind of ['RD_FILES_AGENT_IMAGE_SOURCE', 'RD_FILES_AGENT_LEGACY_POST_IMAGES'])
      expect(src('collaboration-agent-sources.ts')).toContain(kind);
    expect(src('attachments/service-repository.ts')).toContain("nativeFilesRead('RD_FILES_ADVISORY'");
  });

  test('locks, advisory statements and shared r10-r26 helpers remain', () => {
    expect(existsSync(resolve(adapterDir, 'read-tail-dedupe-sql.ts'))).toBe(false);
    expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/commerce-delivery-dedupe-sql.ts'))).toBe(false);
    expect(existsSync(resolve(__dirname, '../../../modules/files/server/src/adapters/social-draft-image-guard-sql.ts'))).toBe(false);
    expect(existsSync(resolve(adapterDir, 'read-tail-r26-source-sql.ts'))).toBe(false);
  });

  test('retirement:ts-statements is strictly below the r27 BEFORE=285 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(285);
  });
});
