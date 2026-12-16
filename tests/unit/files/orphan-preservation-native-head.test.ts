import { describe, expect, test } from 'vitest';
import { historicalSource } from './historical-source';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const rootDir = resolve(__dirname, '../../..');
const srcRoot = resolve(rootDir, 'modules/files/server/src');
// Fixed pre-migration baseline: all three preservation consumers still
// imported the presence/pending helper; the import lines serve as the
// historical record after the consumers migrated to native orphan kinds.
const BASE = '19aed521501e0ea01be2718afdec5a252d08ecfa';
const src = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const before = (rel: string) => historicalSource(BASE, `modules/files/server/src/${rel}`);
const count = (text: string, needle: string) => text.split(needle).length - 1;
const sha = (text: string) => createHash('sha256').update(text).digest('hex');

const tsFiles = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap(entry => {
  const path = resolve(dir, entry.name);
  return entry.isDirectory() ? tsFiles(path) : entry.name.endsWith('.ts') ? [path] : [];
});

/** Byte-exact oracles captured from the two retired TypeScript literals. */
const CONTRACT = JSON.parse(readFileSync(resolve(srcRoot, 'adapters/orphan-preservation-head-sources.json'), 'utf8')) as { presence: string; pending: string };
const HEADS = [
  [CONTRACT.presence, '9022c17669f8f302c5338cff0b0ced7b493c81e7e77de316e1fced2f6f7b8a9e', 61, 1],
  [CONTRACT.pending, '6b250eb0f749824ae50868d942a53e34b8dfbcc6a1271551b9510d965ecead73', 195, 2],
] as const;

describe('Files orphan-preservation witnesses are native-owned', () => {
  test('both exports render byte-exactly from the Rust-owned contract', () => {
    for (const [sql, hash, len, selects] of HEADS) {
      expect(sha(sql)).toBe(hash);
      expect(Buffer.byteLength(sql, 'utf8')).toBe(len);
      expect((sql.match(/SELECT /g) ?? []).length).toBe(selects);
      expect(sql.startsWith('SELECT ')).toBe(true);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|LOCK\s+TABLE/i);
    }
  });

  test('the TypeScript helper is retired; the bytes live only in the Rust contract', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/preservation-presence-dedupe-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'public/preservation-presence-dedupe-sql.ts'))).toBe(false);
  });

  test('the statement bytes live in the Rust contract and native port', () => {
    const json = JSON.parse(src('adapters/orphan-preservation-head-sources.json'));
    expect(Object.keys(json)).toEqual(['presence', 'pending']);
    expect((Object.values(json) as string[]).map(sha)).toEqual(HEADS.map(([, hash]) => hash));
    const rust = src('adapters/orphan_preservation_head.rs');
    expect(rust).toContain('include_str!("orphan-preservation-head-sources.json")');
    for (const fn of ['preservation_present', 'preservation_pending']) {
      expect(rust).toContain(`pub fn ${fn}()`);
      expect(src('public/orphan_preservation_head.rs')).toContain(fn);
    }
    expect(src('public/orphan_preservation_head.rs')).toContain('pub use crate::adapters::orphan_preservation_head::');
    expect(src('adapters/mod.rs')).toContain('pub mod orphan_preservation_head;');
    expect(src('public/mod.rs')).toContain('pub mod orphan_preservation_head;');
  });

  test('the preservation consumers read the native orphan kinds instead of the helper', () => {
    // The helper imports retired; the native orphan kinds own the reads now.
    // The historical record keeps the retired import lines.
    for (const rel of [
      'adapters/runtime-minio-preservation-sources.ts',
      'adapters/attachments/migration.ts',
    ]) expect(count(src(rel), 'preservation-presence-dedupe-sql')).toBe(0);
    expect(existsSync(resolve(srcRoot, 'adapters/runtime-preservation-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'public/runtime-preservation-sources.ts'))).toBe(false);
    expect(before('adapters/runtime-preservation-sources.ts')).toContain('import { ORPHAN_PRESERVATION_PENDING_SQL, ORPHAN_PRESERVATION_PRESENT_SQL } from "./preservation-presence-dedupe-sql";');
    const minio = src('adapters/runtime-minio-preservation-sources.ts');
    expect(minio).toContain('ready:()=>nativeFilesRead<{present:unknown}>("RD_FILES_ORPHAN_PRESENT",[],db).then(row=>row?.present??null),');
    expect(minio).toContain('pendingOwner:(key:string)=>nativeFilesRead("RD_FILES_ORPHAN_PENDING",[key],db)');
    expect(before('adapters/runtime-minio-preservation-sources.ts')).toContain('import {ORPHAN_PRESERVATION_PENDING_SQL,ORPHAN_PRESERVATION_PRESENT_SQL} from "./preservation-presence-dedupe-sql";');
    const mig = src('adapters/attachments/migration.ts');
    expect(mig).toContain("readReconcileAttachmentStorageEffect6() { return native('RD_FILES_ORPHAN_PRESENT').first(\"present\"); }");
    expect(mig).toContain("return native('RD_FILES_ORPHAN_PRESERVED').all<{");
    expect(before('adapters/attachments/migration.ts')).toContain("import { ORPHAN_PRESERVATION_PRESENT_SQL } from '../preservation-presence-dedupe-sql';");
  });

  test('retirement:ts-statements is 4, strictly below the owner-projection BEFORE=207 baseline', () => {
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
    expect(literal).toBeLessThan(207);
    expect(total).toBeLessThan(208);
  });
});
