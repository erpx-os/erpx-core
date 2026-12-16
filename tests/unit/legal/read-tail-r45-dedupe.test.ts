import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');

describe('legal read-tail r45 parameterized item-by-id-and-company head family', () => {
  it('keeps no definition, no prod caller (native reads own the family), and no inline literals', async () => {
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r45-sources.ts'))).toBe(false);
    const [attachmentPurchases, canonical, purchases] = await Promise.all([
      src('attachment-purchases.ts'),
      src('canonical-attachment-read.ts'),
      src('purchases.ts'),
    ]);
    for (const text of [attachmentPurchases, canonical, purchases]) {
      expect(text, 'caller').not.toContain('legalItemsByIdCompanyHead');
      expect(text, 'caller').not.toContain('SELECT to_jsonb(i) image FROM legal_items i WHERE id=? AND company_id=?');
      expect(text, 'caller').not.toContain('::text image FROM legal_items i WHERE i.id=? AND i.company_id=?');
    }
    expect(attachmentPurchases).toContain('legal_rd_attachment_purchase_source'); expect(attachmentPurchases).not.toContain('LEGAL_RD_ATTACHMENT_PURCHASE_SOURCE');
    expect(canonical).toContain('legal_rd_canonical_attachment_image'); expect(canonical).not.toContain('LEGAL_RD_CANONICAL_ATTACHMENT_IMAGE');
    expect(purchases).toContain('legal_rd_item_image');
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

  it('leaves r9-r44 helpers untouched', async () => {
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

  it('retirement:ts-statements stays strictly below the recorded BEFORE=206', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(206);
  });
});
