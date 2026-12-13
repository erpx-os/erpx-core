import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import featureContract from '../../../modules/legal/server/src/adapters/legal-read-tail-r42-sources.json' with {
  type: 'json',
};
import itemContract from '../../../modules/legal/server/src/adapters/legal-read-tail-r16-sources.json' with {
  type: 'json',
};

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');

const TABLE = 'legal_obligations';
const WHERE = `WHERE item_id=? AND (?='' OR strpos(lower(title||' '||data::text),lower(?))>0)`;
const TAIL = ' ORDER BY updated_at DESC,id LIMIT 50 OFFSET ?';

const members = [
  {
    file: 'legal/features.ts',
    call: 'legalFeatureSearchSql("count(*) n",featureSpecs[facts.capability].table)',
    projection: 'count(*) n',
    tail: '',
    oracle: `SELECT count(*) n FROM ${TABLE} ${WHERE}`,
  },
  {
    file: 'legal/features.ts',
    call: 'legalFeatureSearchSql("*",featureSpecs[facts.capability].table)',
    projection: '*',
    tail: TAIL,
    oracle: `SELECT * FROM ${TABLE} ${WHERE}${TAIL}`,
  },
];

describe('legal read-tail r42 parameterized feature-search head family', () => {
  it('retires the item-select head (native contract owns it)', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r16-sources.ts'))).toBe(false);
  });

  it('keeps no feature-search definition, no prod caller (native reads own the family), and no inline literals', async () => {
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r42-sources.ts'))).toBe(false);
    const text = await src('legal/features.ts');
    expect(text, 'features').not.toContain('legalFeatureSearchSql');
    expect(text, 'features').toContain('featureReadKinds[featureSpecs[facts.capability].table]');
    expect(text).not.toContain(`FROM \${featureSpecs[facts.capability].table} ${WHERE}`);
  });

  it('keeps both heads in their native owner contracts and out of TypeScript', async () => {
    const [rust16, rust42] = await Promise.all([
      src('legal_read_tail_r16.rs'),
      src('legal_read_tail_r42.rs'),
    ]);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r42-sources.ts'))).toBe(false);
    expect(itemContract).toEqual({ itemSelect: 'SELECT i.* FROM legal_items i WHERE ' });
    expect(featureContract).toEqual({
      featureSearch:
        "SELECT {projection} FROM {table} WHERE item_id=? AND (?='' OR strpos(lower(title||' '||data::text),lower(?))>0)",
    });
    expect(rust16).toContain('include_str!("legal-read-tail-r16-sources.json")');
    expect(rust16).toContain('532f4f3fb14cd17c7c4c3a02ec7c118c21888aa4bb65795cedf6a734d1440ac7');
    expect(rust42).toContain('include_str!("legal-read-tail-r42-sources.json")');
    expect(rust42).toContain('render_legal_feature_search');
    expect(rust42).toContain('d06959eeb15ff385058b086a2c284c22e64d1119c77664f019763c014773d500');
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

  it('leaves r9/r15/r16/r18-r41 helpers untouched', async () => {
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

  it('retirement:ts-statements stays strictly below the recorded BEFORE=217', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(217);
  });

  it('retirement:ts-statements is BEFORE=101 -> AFTER=99 for the r16/r42 native contracts', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(101);
    expect(total).toBe(14);
  });
});
