import { describe, expect, test } from 'vitest';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { recordAttachmentVersionSteps } from '../../../modules/files/server/src/adapters/record-version-receipts';
import contract from '../../../modules/files/server/src/adapters/owner-projection-head-sources.json' with {
  type: 'json',
};
const heads = contract as {
  readonly attachments: string;
  readonly attachmentLinks: string;
  readonly attachmentSets: string;
};
const ATTACHMENTS_OWNER_PROJECTION_SQL = heads.attachments;
const ATTACHMENT_LINKS_OWNER_PROJECTION_SQL = heads.attachmentLinks;
const ATTACHMENT_SETS_OWNER_PROJECTION_SQL = heads.attachmentSets;

const rootDir = resolve(__dirname, '../../..');
const srcRoot = resolve(rootDir, 'modules/files/server/src');
const src = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const sha = (text: string) => createHash('sha256').update(text).digest('hex');

const tsFiles = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap(entry => {
  const path = resolve(dir, entry.name);
  return entry.isDirectory() ? tsFiles(path) : entry.name.endsWith('.ts') ? [path] : [];
});

/** Byte-exact oracles captured from the three retired TypeScript literals. */
const HEADS = [
  [ATTACHMENTS_OWNER_PROJECTION_SQL, 'f6866e2eeec1ac46c5b12da98afcd528cda55808f7fbabfb51c4bbb0e6fbf7d6', 415, 'attachments'],
  [ATTACHMENT_LINKS_OWNER_PROJECTION_SQL, '083488efc2f6fb5b7000edef251890fba67770fefd6e8819f3b2623b1a4171dd', 244, 'attachment_links'],
  [ATTACHMENT_SETS_OWNER_PROJECTION_SQL, '3b9871ec69b9e9746557a4b7c7b2a595e8f1af83f9a1427d12774e43f79582b4', 412, 'attachment_sets'],
] as const;

describe('Files owner projections are native-owned', () => {
  test('the three exports render byte-exactly from the Rust-owned contract', () => {
    for (const [sql, hash, len, table] of HEADS) {
      expect(sha(sql)).toBe(hash);
      expect(Buffer.byteLength(sql, 'utf8')).toBe(len);
      expect((sql.match(/SELECT /g) ?? []).length).toBe(1);
      expect(sql.startsWith('SELECT "id",')).toBe(true);
      expect(sql.endsWith(` FROM ${table}`)).toBe(true);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|LOCK\s+TABLE/i);
    }
  });

  test('the TypeScript helper barrel is absent', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/owner-projection-dedupe-sql.ts'))).toBe(false);
  });

  test('the statement bytes live in the Rust contract and native port', () => {
    const json = JSON.parse(src('adapters/owner-projection-head-sources.json'));
    expect(Object.keys(json)).toEqual(['attachments', 'attachmentLinks', 'attachmentSets']);
    const hashes = (Object.values(json) as string[]).map(sha).sort();
    expect(hashes).toEqual(HEADS.map(([, hash]) => hash).sort());
    const rust = src('adapters/owner_projection_head.rs');
    expect(rust).toContain('include_str!("owner-projection-head-sources.json")');
    for (const fn of ['attachments_projection', 'attachment_links_projection', 'attachment_sets_projection']) {
      expect(rust).toContain(`pub fn ${fn}()`);
      expect(src('public/owner_projection_head.rs')).toContain(fn);
    }
    expect(src('public/owner_projection_head.rs')).toContain('pub use crate::adapters::owner_projection_head::');
    expect(src('adapters/mod.rs')).toContain('pub mod owner_projection_head;');
    expect(src('public/mod.rs')).toContain('pub mod owner_projection_head;');
  });

  test('the retired projection consumers stay absent', () => {
    for (const rel of [
      'adapters/final-root-owner-projection-sources.ts',
      'public/final-root-owner-projection-sources.ts',
      'adapters/commerce-final-owner-projection-sources.ts',
      'adapters/last-audit-owner-projection-sources.ts',
      'adapters/finance-owned-snapshot-sources.ts',
      'public/commerce-final-owner-projection-sources.ts',
      'public/last-audit-owner-projection-sources.ts',
      'public/finance-owned-snapshot-sources.ts',
      'adapters/hospitality-owner-projection-sources.ts',
      'public/hospitality-owner-projection-sources.ts',
    ]) expect(existsSync(resolve(srcRoot, rel))).toBe(false);
  });

  test('retirement:ts-statements is 4, strictly below the owner-projection BEFORE=210 baseline', () => {
    let literal = 0, total = 0, broad = 0;
    for (const path of tsFiles(srcRoot)) {
      const text = readFileSync(path, 'utf8');
      literal += (text.match(/SELECT /g) ?? []).length;
      total += (text.match(/SELECT\s/g) ?? []).length;
      broad += (text.match(/\b(SELECT|INSERT|UPDATE|DELETE)\b/g) ?? []).length;
    }
    expect(literal).toBe(0);
    expect(total).toBe(0);
    expect(broad).toBe(0);
    expect(literal).toBeLessThan(210);
    expect(total).toBeLessThan(211);
  });
});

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
