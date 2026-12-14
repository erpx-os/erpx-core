import { describe, expect, test } from 'vitest';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { recordAttachmentVersionSteps } from '../../../modules/files/server/src/adapters/record-version-receipts';

const rootDir = resolve(__dirname, '../../..');
const srcRoot = resolve(rootDir, 'modules/files/server/src');
const src = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const sha = (text: string) => createHash('sha256').update(text).digest('hex');

/** Byte-exact oracle captured from the retired TypeScript literal. */
const HASH = '3e19322e272641da9f3ac3cf65d1315da1a150f1dc633a4ad5e75d75fab963a1';
const LEN = 1255;

describe('Files record-version steps are native-owned', () => {
  test('the export renders byte-exactly from the Rust-owned contract', () => {
    expect(sha(recordAttachmentVersionSteps)).toBe(HASH);
    expect(Buffer.byteLength(recordAttachmentVersionSteps, 'utf8')).toBe(LEN);
    expect((recordAttachmentVersionSteps.match(/SELECT /g) ?? []).length).toBe(1);
    expect(recordAttachmentVersionSteps.startsWith('SELECT source.company_id')).toBe(true);
    expect(recordAttachmentVersionSteps.endsWith('::text))')).toBe(true);
    expect(recordAttachmentVersionSteps).not.toMatch(/INSERT INTO|DELETE FROM|FOR\s+UPDATE|LOCK\s+TABLE/);
    expect(recordAttachmentVersionSteps).not.toContain('UPDATE ');
  });

  test('no statement token remains in the TypeScript helper', () => {
    const helper = src('adapters/record-version-receipts.ts');
    for (const token of ['SELECT', 'INSERT', 'DELETE', 'UPDATE ']) expect(helper).not.toContain(token);
    expect(helper).toContain('record-version-head-sources.json');
    expect(helper).toContain('export const recordAttachmentVersionSteps');
    expect(helper).toContain('nativeFilesLockContract(FILES_LOCK_RECORD_VERSION_SOURCES,database)');
    expect(helper).not.toContain('LOCK TABLE');
    expect(helper).not.toContain('prepare(');
    expect(helper).not.toContain('.bind(');
  });

  test('the statement bytes live in the Rust contract, SQL sibling and native port', () => {
    const json = JSON.parse(src('adapters/record-version-head-sources.json'));
    expect(Object.keys(json)).toEqual(['recordAttachmentVersionSteps']);
    expect(sha(json.recordAttachmentVersionSteps)).toBe(HASH);
    expect(json.recordAttachmentVersionSteps).toBe(recordAttachmentVersionSteps);
    expect(src('adapters/record_version_receipts.sql').replace(/\n$/, '')).toBe(recordAttachmentVersionSteps);
    const rust = src('public/record_version_receipts.rs');
    expect(rust).toContain('record-version-head-sources.json');
    expect(rust).toContain('pub fn record_attachment_version_steps()');
    expect(rust).toContain('pub const RECORD_ATTACHMENT_VERSION_STEPS');
    expect(rust).toContain('pub async fn lock_record_version_sources');
    expect(src('public/record-version-receipts.ts')).toContain('recordAttachmentVersionSteps');
    expect(src('public/record-version-receipts.ts')).toContain('recordAttachmentVersionSourceReadLocks');
  });
});
