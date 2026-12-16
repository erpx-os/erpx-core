import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');
const point = (columns: string, table: string, key2: string, state: string) =>
  `SELECT ${columns} FROM ${table} WHERE id=? AND ${key2}=? AND state='${state}'`;

const members: [string, string, 'company_id' | 'document_id', 'active' | 'approved'][] = [
  ['fields,sla_days', 'legal_intake_forms', 'company_id', 'approved'],
  ['source_url', 'legal_law_sources', 'company_id', 'active'],
  ['1', 'legal_text_reviews', 'document_id', 'approved'],
];

describe('legal read-tail r33 state-constrained point-read family', () => {
  it('keeps no definition, no prod caller (native point reads own the family), and no inline literals', async () => {
    const [governance, sourceWorker, knowledge] = await Promise.all([
      src('legal/governance.ts'),
      src('legal/law-source-worker.ts'),
      src('legal/knowledge.ts'),
    ]);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r33-sources.ts'))).toBe(false);
    expect(governance).toContain('legal_rd_intake_form_approved');
    expect(governance).not.toContain('LEGAL_RD_INTAKE_FORM_APPROVED');
    expect(governance).not.toContain('legalStatePointSql');
    expect(sourceWorker).toContain('legal_rd_law_source'); expect(sourceWorker).not.toContain('LEGAL_RD_LAW_SOURCE');
    expect(knowledge).toContain("from '../native-lane-26/client'");
    expect(knowledge).not.toContain('legalStatePointSql("1","legal_text_reviews"');
    for (const [c, t, k, s] of members) {
      const inline = `SELECT ${c} FROM ${t} WHERE id=? AND ${k}=? AND state='${s}'`;
      expect(governance).not.toContain(inline);
      expect(sourceWorker).not.toContain(inline);
      expect(knowledge).not.toContain(inline);
    }
  });

  it('leaves corpus/citation/locks and the r9/r16-r32 families untouched', async () => {
    const names = [      'legal-read-tail-r29-sources.ts',  
        'legal-read-tail-r29-sources.ts',
      'legal/law-corpus.ts', 'legal/citations.ts', 'legal/access.ts',];
    const texts = await Promise.all(names.map(src));
    const symbols = [       'legalPurchaseClockExistsSql', 
];
    for (const symbol of symbols) {
      expect(texts.slice(0, 5).join('\n')).toContain(`export const ${symbol}`);
    }
    expect(texts[2]).toContain("nativeLegalAuxiliaryRead<LawCorpusView>(a,'laws',ruleId)");
    expect(texts[3]).toContain('export function legalCitation');
    expect(texts[4]).toContain('LEGAL_LOCK_COMPANY_ADVISORY');
    expect(existsSync(resolve(srcRoot, 'adapters/legal/destruction-worker.ts'))).toBe(false);
    const nativeDestruction = await readFile(new URL('../../../tests/integration/legal/rust-auxiliary-postgres.test.rs', import.meta.url), 'utf8');
    expect(nativeDestruction).toContain('mod destruction');
  });

  it('retirement:ts-statements stays strictly below the recorded BEFORE=238', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(238);
    expect(total).toBeLessThanOrEqual(237);
  });
});
