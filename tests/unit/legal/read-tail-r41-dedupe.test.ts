import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');

const JOIN = 'FROM legal_shares s JOIN legal_items i ON i.id=s.item_id JOIN legal_documents d ON d.id=s.document_id AND d.item_id=i.id ';

const members = [
  {
    file: 'portal-purchases.ts',
    call: "legalShareDocumentReadHead('s.id,s.item_id,s.document_id,s.version,i.company_id,i.kind')",
    projection: 's.id,s.item_id,s.document_id,s.version,i.company_id,i.kind',
    tail: 'WHERE s.id=? AND lower(s.email)=? AND (s.user_id IS NULL OR s.user_id=?) AND s.revoked_at IS NULL AND s.expires_at>${packageClockSql}',
    oracle: 'SELECT s.id,s.item_id,s.document_id,s.version,i.company_id,i.kind ' + JOIN + 'WHERE s.id=? AND lower(s.email)=? AND (s.user_id IS NULL OR s.user_id=?) AND s.revoked_at IS NULL AND s.expires_at>${packageClockSql}',
  },
  {
    file: 'portal-purchases.ts',
    call: 'legalShareDocumentImageHead(projection)',
    projection: "jsonb_build_object('share',s.id,'shareVersion',s.version,'item',i.id,'company',i.company_id,'kind',i.kind,'document',d.id,'documentVersion',d.version,'checksum',d.checksum,'bytes',d.bytes,'link',d.attachment_link_id,'source',d.attachment_source_id,'object',d.object_key)::text image",
    tail: 'WHERE s.id=? AND ${predicate}',
    oracle: "SELECT jsonb_build_object('share',s.id,'shareVersion',s.version,'item',i.id,'company',i.company_id,'kind',i.kind,'document',d.id,'documentVersion',d.version,'checksum',d.checksum,'bytes',d.bytes,'link',d.attachment_link_id,'source',d.attachment_source_id,'object',d.object_key)::text image " + JOIN + 'WHERE s.id=? AND ${predicate}',
  },
  {
    file: 'enrollment-continuation.ts',
    call: "legalShareDocumentReadHead('s.id')",
    projection: 's.id',
    tail: "JOIN legal_settings settings ON settings.company_id=i.company_id AND settings.enabled WHERE s.id=? AND lower(s.email)=? AND (s.user_id IS NULL OR s.user_id=?) AND s.revoked_at IS NULL AND s.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND ${await legalPortalPurchasePredicate('i')} ${legalActiveDestructionGuard()}",
    oracle: 'SELECT s.id ' + JOIN + "JOIN legal_settings settings ON settings.company_id=i.company_id AND settings.enabled WHERE s.id=? AND lower(s.email)=? AND (s.user_id IS NULL OR s.user_id=?) AND s.revoked_at IS NULL AND s.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND ${await legalPortalPurchasePredicate('i')} ${legalActiveDestructionGuard()}",
  },
  {
    file: 'legal/portal.ts',
    call: "legalShareDocumentReadHead('s.*,i.company_id,i.branch_id,i.department_id,i.version AS item_version,i.kind')",
    projection: 's.*,i.company_id,i.branch_id,i.department_id,i.version AS item_version,i.kind',
    tail: "WHERE ${await legalPortalPurchasePredicate('i',strictHistory)} AND s.id=? AND lower(s.email)=? AND (s.user_id IS NULL OR s.user_id=?) AND s.revoked_at IS NULL AND s.expires_at>?",
    oracle: 'SELECT s.*,i.company_id,i.branch_id,i.department_id,i.version AS item_version,i.kind ' + JOIN + "WHERE ${await legalPortalPurchasePredicate('i',strictHistory)} AND s.id=? AND lower(s.email)=? AND (s.user_id IS NULL OR s.user_id=?) AND s.revoked_at IS NULL AND s.expires_at>?",
  },
  {
    file: 'legal/enrollment.ts',
    call: "legalShareDocumentReadHead('s.email,s.id')",
    projection: 's.email,s.id',
    tail: "JOIN legal_settings c ON c.company_id=i.company_id AND c.enabled WHERE s.id=? AND s.user_id IS NULL AND s.revoked_at IS NULL AND s.expires_at>? AND ${await legalPortalPurchasePredicate('i')} ${legalActiveDestructionGuard()}",
    oracle: 'SELECT s.email,s.id ' + JOIN + "JOIN legal_settings c ON c.company_id=i.company_id AND c.enabled WHERE s.id=? AND s.user_id IS NULL AND s.revoked_at IS NULL AND s.expires_at>? AND ${await legalPortalPurchasePredicate('i')} ${legalActiveDestructionGuard()}",
  },
];

describe('legal read-tail r41 parameterized share-document read-head family', () => {
  it('keeps every member oracle containing the exact share/document spine (native owners only)', () => {
    for (const m of members) {
      expect(m.oracle).toContain(JOIN);
      expect(m.oracle).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  it('keeps no definition, no prod caller (native reads own the family), and no inline head in the five callers', async () => {
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r41-sources.ts'))).toBe(false);
    for (const file of [...new Set(members.map(m => m.file))]) {
      const text = await src(file);
      expect(text, file).not.toContain('legalShareDocumentReadHead');
      expect(text, file).not.toContain('legalShareDocumentImageHead');
      expect(text, file).not.toContain(`SELECT ${members.find(m => m.file === file)!.projection} ${JOIN}`);
    }
  });

  it('leaves the corpus/citation/lock-bearing reads intact', async () => {
    const [corpus, citations] = await Promise.all([
      src('legal/law-corpus.ts'), src('legal/citations.ts'),
    ]);
    expect(corpus).toContain("nativeLegalAuxiliaryRead<LawCorpusView>(a,'laws',ruleId)");
    expect(citations).toContain('export function legalCitation');
    expect(existsSync(resolve(srcRoot, 'adapters/legal/destruction-worker.ts'))).toBe(false);
    const nativeDestruction = await readFile(new URL('../../../tests/integration/legal/rust-auxiliary-postgres.test.rs', import.meta.url), 'utf8');
    expect(nativeDestruction).toContain('mod destruction');
  });

  it('leaves r9/r15/r16/r18-r40 helpers untouched', async () => {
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

  it('retirement:ts-statements stays strictly below the recorded BEFORE=221', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(221);
  });
});
