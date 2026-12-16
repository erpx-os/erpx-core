import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/files/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const rust = () => readFileSync(resolve(srcRoot, 'domain', 'files_wave1b.rs'), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT\s/g) ?? []).length;

describe('Files read-tail r26 source/snapshot families', () => {
  test('the preserved-object predicate is retired: no helper, no minio property', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-r26-source-sql.ts'))).toBe(false);
    const minio = src('runtime-minio-preservation-sources.ts');
    expect(minio).not.toContain('preservedObjectExistsSql');
    expect(minio).not.toContain('preservedDerivativeObject');
  });

  test('the image snapshot, orphan reconciliation and attachment projection families are native', () => {
    expect(src('publication-content-read.ts')).toContain("nativeFilesRead<string>('RD_FILES_PUBLICATION_IMAGE'");
    expect(rust()).not.toContain('pub const RD_FILES_SUPPORT_ACCESS_IMAGE: &str = "RD_FILES_SUPPORT_ACCESS_IMAGE";');
    expect(src('collaboration-message-sources.ts')).toContain("'RD_FILES_COLLABORATION_MESSAGE_SOURCE'");
    expect(src('attachments/migration.ts')).toContain("native('RD_FILES_RECONCILE_SOURCES').all");
    expect(src('attachments/service-repository.ts')).toContain("native('RD_FILES_ATTACHMENT_STAR'");
  });

  test('only the native ready/pendingOwner reads remain on the minio sources', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-r26-source-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/runtime-preservation-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'public/runtime-preservation-sources.ts'))).toBe(false);
    const minio = src('runtime-minio-preservation-sources.ts');
    expect(minio.match(/preservedObjectExistsSql\(/g) ?? []).toHaveLength(0);
    expect(minio).toContain('RD_FILES_ORPHAN_PRESENT');
    expect(minio).toContain('RD_FILES_ORPHAN_PENDING');
  });

  test('the fixed legal preservation and quality evidence reads are planned in Rust', () => {
    expect(rust()).toContain('pub const RD_FILES_LEGAL_PRESERVATION_SOURCE: &str =');
    expect(rust()).toContain('pub const RD_FILES_QUALITY_EVIDENCE_DESCRIPTORS: &str =');
    const legal = src('legal-preservation-source-facts.ts');
    expect(legal).toContain("nativeFilesRead<{");
    expect(legal).toContain("'RD_FILES_LEGAL_PRESERVATION_SOURCE',[attachmentId, companyId], db, companyId");
    expect(legal).not.toContain('.prepare(');
    expect(legal).not.toContain('SELECT ');
    expect(existsSync(resolve(srcRoot, 'adapters/quality-evidence-descriptors.ts'))).toBe(false);
    expect(rust()).toContain('pub const RD_FILES_QUALITY_EVIDENCE_DESCRIPTORS: &str = "RD_FILES_QUALITY_EVIDENCE_DESCRIPTORS";');
    expect(rust()).toContain('const SQL_RD_FILES_QUALITY_EVIDENCE_DESCRIPTORS: &str = "SELECT ia.inspection_id,ia.ordinal,a.id,a.original_name,a.media_type,a.bytes,a.checksum_sha256 FROM');
    expect(rust()).toContain('WHERE i.hold_id=$1 ORDER BY i.created_at,ia.ordinal"; // binds=1');
  });

  test('locks, advisory statements, native writes and r10-r25 retired helpers are absent', () => {
    expect(src('publication-content-read.ts'))
      .toContain("await nativeFilesReadAll('RD_FILES_PUBLICATION_CONTENT_LOCK',[],database)");
    const sr = src('attachments/service-repository.ts');
    expect(sr).toContain("nativeFilesRead('RD_FILES_ADVISORY'");
    expect(sr).toContain("nativeFilesRead<{ state: string }>('RD_FILES_SET_LOCK'");
    expect(sr).toContain("nativeFilesRead<SetRow>('RD_FILES_SET_BY_ID_FOR_UPDATE'");
    expect(rust()).toContain('SELECT count(DISTINCT candidate.id)');
    const mig = src('attachments/migration.ts');
    for (const kind of ['MIG_001', 'MIG_012', 'MIG_023']) expect(mig).toContain(`nativeWrite('${kind}'`);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-tail-dedupe-sql.ts'))).toBe(false);
  });

  test('retirement:ts-statements stays strictly below the r26 BEFORE=290 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(290);
  });
});

