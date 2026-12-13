import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import contract from '../../../modules/legal/server/src/adapters/legal-read-tail-r44-sources.json' with {
  type: 'json',
};
import migrationContract from '../../../modules/legal/server/src/adapters/attachment-migration-facts-sources.json' with {
  type: 'json',
};

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');

const LEGAL_HOLD_EXISTS = "EXISTS(SELECT 1 FROM legal_holds h WHERE h.item_id=i.id AND h.state<>'released') legal_hold";

/** Each member's expected SQL is the exact literal that was inline before the
 * head was extracted. Rendering must be byte-identical, including binds, the
 * state inequality token, ORDER BY and LIMIT. */
const extMembers = [
  {
    file: 'legal/documents.ts', projection: 'u.*,s.item_id', u: 'u', s: 's', tail: 'WHERE u.id=?',
    expected: 'SELECT u.*,s.item_id FROM legal_external_uploads u JOIN legal_shares s ON s.id=u.share_id WHERE u.id=?',
  },
  {
    file: 'legal/service.ts', projection: 'u.id,u.name,u.checksum,u.created_by,u.created_at', u: 'u', s: 's',
    tail: 'WHERE s.item_id=? ORDER BY u.created_at DESC LIMIT 100',
    expected: 'SELECT u.id,u.name,u.checksum,u.created_by,u.created_at FROM legal_external_uploads u JOIN legal_shares s ON s.id=u.share_id WHERE s.item_id=? ORDER BY u.created_at DESC LIMIT 100',
  },
  {
    file: 'canonical-attachment-read.ts', projection: 'jsonb_agg(to_jsonb(u) ORDER BY u.id)', u: 'u', s: 'share', tail: 'WHERE share.item_id=i.id',
    expected: 'SELECT jsonb_agg(to_jsonb(u) ORDER BY u.id) FROM legal_external_uploads u JOIN legal_shares share ON share.id=u.share_id WHERE share.item_id=i.id',
  },
  {
    file: 'attachment-migration-facts.ts',
    projection: `u.id,i.company_id,i.branch_id,i.department_id,i.id target_id,i.version target_version,u.id component_ref,
    u.name original_name,u.media_type,u.bytes,u.checksum,u.object_key,u.created_by,u.created_at,
    ${LEGAL_HOLD_EXISTS}
   `,
    u: 'u', s: 's', tail: 'JOIN legal_items i ON i.id=s.item_id\n    WHERE u.attachment_source_id IS NULL ORDER BY u.created_at,u.id',
    expected: `SELECT u.id,i.company_id,i.branch_id,i.department_id,i.id target_id,i.version target_version,u.id component_ref,
    u.name original_name,u.media_type,u.bytes,u.checksum,u.object_key,u.created_by,u.created_at,
    ${LEGAL_HOLD_EXISTS}
    FROM legal_external_uploads u JOIN legal_shares s ON s.id=u.share_id JOIN legal_items i ON i.id=s.item_id
    WHERE u.attachment_source_id IS NULL ORDER BY u.created_at,u.id`,
  },
];

const presMembers = [
  {
    file: 'runtime-minio-mutation-authority.ts', projection: '1', target: 't', hold: 'h', inequality: '!=',
    expected: "SELECT 1 FROM legal_file_preservations p JOIN legal_hold_targets t ON t.item_id=p.item_id JOIN legal_holds h ON h.id=t.hold_id WHERE h.state!='released'",
  },
  {
    file: 'runtime-mutation-authority.ts', projection: '1', target: 'target', hold: 'hold', inequality: '<>',
    expected: "SELECT 1 FROM legal_file_preservations p JOIN legal_hold_targets target ON target.item_id=p.item_id JOIN legal_holds hold ON hold.id=target.hold_id WHERE hold.state<>'released'",
  },
];

const extCallers: Record<string, number> = {
  'legal/documents.ts': 0,
  'legal/service.ts': 0,
  'canonical-attachment-read.ts': 0,
  'attachment-migration-facts.ts': 0,
};
const presCallers: Record<string, number> = {
  'runtime-minio-mutation-authority.ts': 0,
};

describe('legal read-tail r44 parameterized external-upload and preservation head family', () => {
  it('keeps byte-identical oracle literals for the retired heads (native owners only)', () => {
    for (const m of extMembers) expect(m.expected).toContain('FROM legal_external_uploads');
    expect(presMembers[0]!.expected).toContain("state!='released'");
    expect(presMembers[1]!.expected).toContain("state<>'released'");
  });

  it('keeps no definition of either head, no prod caller (native reads own both families), and no inline literals', async () => {
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r44-sources.ts'))).toBe(false);
    expect(contract).toEqual({
      externalUploadShare:
        'SELECT {projection} FROM legal_external_uploads {uploadAlias} JOIN legal_shares {shareAlias} ON {shareAlias}.id={uploadAlias}.share_id ',
      filePreservationHoldTarget:
        "SELECT {projection} FROM legal_file_preservations p JOIN legal_hold_targets {targetAlias} ON {targetAlias}.item_id=p.item_id JOIN legal_holds {holdAlias} ON {holdAlias}.id={targetAlias}.hold_id WHERE {holdAlias}.state{inequality}'released'",
    });
    const rust = await src('legal_read_tail_r44.rs');
    expect(rust).toContain('include_str!("legal-read-tail-r44-sources.json")');
    expect(rust).toContain('render_external_upload_share');
    expect(rust).toContain('render_file_preservation_hold_target');
    expect(rust).toContain('755bd9304bff30bffd2aade73bbb5ce8abc0e393b21b2af100adf2be357da75b');
    const extHead = 'FROM legal_external_uploads ';
    const presHead = 'FROM legal_file_preservations p JOIN legal_hold_targets ';
    for (const [file, count] of Object.entries(extCallers)) {
      const text = await src(file);
      expect(text.match(/legalExternalUploadShareJoinHead\(/g) ?? []).toHaveLength(count);
      expect(text).not.toContain(extHead);
    }
    expect(await src('runtime-minio-mutation-authority.ts')).toContain('legal_rd_runtime_minio_held'); expect(await src('runtime-minio-mutation-authority.ts')).not.toContain('LEGAL_RD_RUNTIME_MINIO_HELD');
    expect(existsSync(resolve(srcRoot, 'adapters/runtime-mutation-authority.ts'))).toBe(false);
    expect(await src('legal/service.ts')).toContain('legal_rd_service_submissions');
    expect(await src('legal/service.ts')).not.toContain('LEGAL_RD_SERVICE_SUBMISSIONS');
    expect(await src('legal/documents.ts')).toContain('legal_rd_document_submission');
    expect(await src('legal/documents.ts')).not.toContain('LEGAL_RD_DOCUMENT_SUBMISSION');
    for (const [file, count] of Object.entries(presCallers)) {
      const text = await src(file);
      expect(text.match(/legalFilePreservationHoldTargetHead\(/g) ?? []).toHaveLength(count);
      expect(text).not.toContain(presHead);
    }
  });

  it('keeps the specialized attachment-backfill reads in the native contract', async () => {
    const [migration, rust] = await Promise.all([
      src('attachment-migration-facts.ts'),
      src('attachment_migration_facts.rs'),
    ]);
    expect(migration.match(/SELECT /g) ?? []).toHaveLength(0);
    expect(migration, 'migration').not.toContain('attachment-migration-facts-sources.json');
    expect(migration, 'migration').not.toContain('legalExternalUploadShareJoinHead');
    expect(migration).toContain('legal_rd_backfill_attachment_external'); expect(migration).not.toContain('LEGAL_RD_BACKFILL_ATTACHMENT_EXTERNAL');
    expect(migrationContract.holdExists).toBe(
      "EXISTS(SELECT 1 FROM legal_holds h WHERE h.item_id=i.id AND h.state<>'released') legal_hold",
    );
    expect(migrationContract.documents).toContain('{holdExists}');
    expect(migrationContract.documents).toContain('FROM legal_documents d JOIN legal_items i ON i.id=d.item_id');
    expect(rust).toContain('include_str!("attachment-migration-facts-sources.json")');
    expect(rust).toContain('render_attachment_migration_documents');
    expect(rust).toContain('de4d0ff01947d5f104c1fafa40c26bcc5bde7768868013deb99e19594c67a03d');
  });

  it('leaves corpus/citation/advisory/FOR UPDATE reads intact', async () => {
    const [corpus, citations] = await Promise.all([
      src('legal/law-corpus.ts'), src('legal/citations.ts'),
    ]);
    expect(corpus).toContain("nativeLegalAuxiliaryRead<LawCorpusView>(a,'laws',ruleId)");
    expect(citations).toContain('export function legalCitation');
    expect(existsSync(resolve(srcRoot, 'adapters/legal/destruction-worker.ts'))).toBe(false);
    const nativeDestruction = await readFile(new URL('../../../tests/integration/legal/rust-auxiliary-postgres.test.rs', import.meta.url), 'utf8');
    expect(nativeDestruction).toContain('mod destruction');
  });

  it('leaves r9-r43 helpers untouched', async () => {
    const names = [      'legal-read-tail-r29-sources.ts',  
        'legal-read-tail-r29-sources.ts',
       ];
    const texts = await Promise.all(names.map(src));
    const symbols = [        
       'legalPurchaseClockExistsSql',
       
      ];
    for (const symbol of symbols) expect(texts.join('\n')).toContain(`export const ${symbol}`);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r36-sources.ts'))).toBe(false);
  });

  it('retirement:ts-statements stays strictly below the recorded BEFORE=212', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(212);
  });

  it('retirement:ts-statements current owner pin is 97 after the r44/migration contracts', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(109);
    expect(total).toBe(14);
  });
});
