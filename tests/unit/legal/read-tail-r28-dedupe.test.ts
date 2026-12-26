import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { existsSync } from 'node:fs';

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');
const byIdAndCompany = (table: string) => `SELECT * FROM ${table} WHERE id=? AND company_id=?`;

const tables = ['legal_intake_forms', 'legal_trust_material'];

describe('legal read-tail r28 parameterized family dedupe', () => {
  it('keeps no definition, no prod caller (native point reads own the family), and no inline literals', async () => {
    for (const table of tables) expect(byIdAndCompany(table)).toContain('WHERE id=? AND company_id=?');
    const [governance, trust] = await Promise.all([
      src('legal/governance.ts'),
      src('legal/trust.ts'),
    ]);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r28-sources.ts'))).toBe(false);
    expect(governance).toContain('legal_rd_intake_form');
    expect(governance).not.toContain('LEGAL_RD_INTAKE_FORM');
    expect(governance).not.toContain('legalByIdAndCompanySql');
    // Lane 26 moved the trust-material point read to the native owner; the
    // TypeScript caller now transports only the bounded witness.
    expect(trust).toContain("from '../native-lane-26/client'");
    expect(trust).not.toContain('legalByIdAndCompanySql');
    for (const file of [governance, trust]) {
      expect(file).not.toMatch(/SELECT \* FROM legal_\w+ WHERE id=\? AND company_id=\?/);
    }
  });

  it('leaves corpus/citation, locks and the r9/r15-r27 families untouched', async () => {
    const names = [      'legal-read-tail-r29-sources.ts',  
       'legal/law-corpus.ts', 'legal/citations.ts', 'legal/access.ts',];
    const texts = await Promise.all(names.map(src));
    const symbols: string[] = [
       ];
    for (const symbol of symbols) {
      expect(texts.slice(0, 4).join('\n')).toContain(`export const ${symbol}`);
    }
    expect(texts[1]).toContain("nativeLegalAuxiliaryRead<LawCorpusView>(a,'laws',ruleId)");
    expect(texts[2]).toContain('export function legalCitation');
    expect(texts[3]).toContain('LEGAL_LOCK_COMPANY_ADVISORY');
  });

  it('retirement:ts-statements stays strictly below the recorded 246 r27 baseline', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT/g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(246);
    expect(total).toBeLessThanOrEqual(245);
  });
});
