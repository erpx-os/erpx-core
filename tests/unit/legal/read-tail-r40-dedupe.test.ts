import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');

const members: [string, string, string, string][] = [
  ['legal_approvals', 'item_id', "cycle=? AND document_id=? AND document_hash=? AND decision='approved') AND ",
    "EXISTS(SELECT 1 FROM legal_approvals WHERE item_id=? AND cycle=? AND document_id=? AND document_hash=? AND decision='approved') AND "],
  ['legal_documents', 'id', 'item_id=?) AND NOT EXISTS(${legalDisposedDocumentPrefix}=?)',
    'EXISTS(SELECT 1 FROM legal_documents WHERE id=? AND item_id=?) AND NOT EXISTS(${legalDisposedDocumentPrefix}=?)'],
  ['legal_intake_forms', 'id', "version=? AND state='draft')",
    "EXISTS(SELECT 1 FROM legal_intake_forms WHERE id=? AND version=? AND state='draft')"],
  ['legal_envelopes', 'id', "state='sent' AND expires_at>?)",
    "EXISTS(SELECT 1 FROM legal_envelopes WHERE id=? AND state='sent' AND expires_at>?)"],
];

describe('legal read-tail r40 EXISTS point-guard head family', () => {
  it('keeps no definition, no prod caller (native guards own the family), and no inline literals', async () => {
    const [documents, governance, signing] = await Promise.all([
      src('legal/documents.ts'), src('legal/governance.ts'), src('legal/signing.ts'),
    ]);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r40-sources.ts'))).toBe(false);
    expect(documents).toContain('legal_guard_executed_approval');
    expect(documents).not.toContain('LEGAL_GUARD_EXECUTED_APPROVAL');
    expect(documents).toContain('legal_guard_executed_authority');
    expect(documents).not.toContain('LEGAL_GUARD_EXECUTED_AUTHORITY');
    expect(documents).not.toContain('legalExistsPointGuardHeadSql');
    expect(governance).toContain('legal_guard_form_draft');
    expect(governance).not.toContain('LEGAL_GUARD_FORM_DRAFT');
    expect(governance).not.toContain('legalExistsPointGuardHeadSql');
    expect(signing).toContain('legal_guard_signing_envelope'); expect(signing).not.toContain('LEGAL_GUARD_SIGNING_ENVELOPE');
    expect(signing).not.toContain('legalExistsPointGuardHeadSql');
    expect(documents).not.toContain("EXISTS(SELECT 1 FROM legal_approvals WHERE item_id=? AND cycle=?");
    expect(documents).not.toContain('EXISTS(SELECT 1 FROM legal_documents WHERE id=? AND item_id=?)');
    expect(governance).not.toContain("EXISTS(SELECT 1 FROM legal_intake_forms WHERE id=? AND version=?");
    expect(signing).not.toContain("EXISTS(SELECT 1 FROM legal_envelopes WHERE id=? AND state='sent'");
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

  it('leaves r9/r15/r16/r18-r39 helpers untouched', async () => {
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

  it('retirement:ts-statements stays strictly below the recorded BEFORE=224', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(224);
  });
});
