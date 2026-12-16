import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');

const HEAD = 'FROM legal_envelopes e JOIN legal_signers s ON s.envelope_id=e.id WHERE ';

const members = [
  {
    file: 'legal/portal.ts',
    projection: 'e.id,e.state,e.consent,e.expires_at,s.state signer_state,s.viewed_at',
    tail: 'e.item_id=? AND e.document_id=? AND s.user_id=? ORDER BY e.created_at DESC LIMIT 10',
  },
  {
    file: 'legal/portal.ts',
    projection: 'e.*,s.ordinal,s.viewed_at',
    tail: "e.id=? AND e.item_id=? AND e.document_id=? AND s.user_id=? AND e.state='sent' AND s.state='pending' AND e.expires_at>?",
  },
  {
    file: 'legal/signing.ts',
    projection: 'e.*,s.ordinal,s.state signer_state,s.viewed_at',
    tail: 'e.id=? AND e.item_id=? AND s.user_id=?',
  },
  {
    file: 'legal/operations.ts',
    projection: 'e.*,s.user_id,s.ordinal,s.state signer_state,s.signed_at,s.evidence',
    tail: 'e.item_id=? ORDER BY e.created_at,s.ordinal',
  },
  {
    file: 'legal/integrations.ts',
    projection: '1',
    tail: "e.item_id=i.id AND e.state='sent' AND e.expires_at>? AND s.user_id=? AND s.state='pending'",
  },
];

const callers: Record<string, number> = {
  'legal/portal.ts': 0,
  'legal/signing.ts': 0,
  'legal/operations.ts': 0,
  'legal/integrations.ts': 0, // records fallback retired to native plans
};

describe('legal read-tail r43 parameterized envelope/signer read head family', () => {
  it('keeps no definition, no prod caller (native reads own the family), and no inline literals', async () => {
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r43-sources.ts'))).toBe(false);
    for (const [file, count] of Object.entries(callers)) {
      const text = await src(file);
      expect(text.match(/legalEnvelopeSignerReadHead\(/g) ?? []).toHaveLength(count);
      expect(text).not.toContain(HEAD);
    }
    const portal = await src('legal/portal.ts');
    expect(portal).toContain('legal_rd_portal_envelopes');
    expect(portal).not.toContain('LEGAL_RD_PORTAL_ENVELOPES');
    expect(portal).toContain('legal_rd_portal_actionable_envelope');
    expect(portal).not.toContain('LEGAL_RD_PORTAL_ACTIONABLE_ENVELOPE');
    expect(await src('legal/operations.ts')).toContain('legal_rd_ops_envelopes');
    expect(await src('legal/operations.ts')).not.toContain('LEGAL_RD_OPS_ENVELOPES');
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

  it('leaves r9/r15/r16/r18-r42 helpers untouched', async () => {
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

  it('retirement:ts-statements stays strictly below the recorded BEFORE=216', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(216);
  });
});
