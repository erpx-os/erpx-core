import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { legalPurchaseClockExistsSql } from '../../../modules/legal/server/src/adapters/legal-read-tail-r29-sources';
import contract from '../../../modules/legal/server/src/adapters/legal-read-tail-r29-sources.json' with {
  type: 'json',
};
const legalPurchaseClockCteSql = contract.purchaseClockCte;

/** Lane 829: the r21/r29 purchase-clock SQL text retired from TypeScript into
 * the JSON owner contract, also bound into Rust by `legal_read_tail_r29.rs`.
 * The TS shim renders the same templates; the renderer here pins the
 * contract byte-for-byte. */
const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');

describe('legal read-tail r29 parameterized family dedupe', () => {
  it('renders byte-identical purchase-clock EXISTS wrappers for all three callers', () => {
    expect(legalPurchaseClockCteSql).toBe(
      '(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)');
    expect(legalPurchaseClockExistsSql('legal_purchase_clock', 'P')).toBe(
      `EXISTS(WITH legal_purchase_clock AS MATERIALIZED ${legalPurchaseClockCteSql} SELECT 1 FROM legal_purchase_clock WHERE P)`);
    expect(legalPurchaseClockExistsSql('legal_portal_purchase_clock', 'P')).toBe(
      `EXISTS(WITH legal_portal_purchase_clock AS MATERIALIZED ${legalPurchaseClockCteSql} SELECT 1 FROM legal_portal_purchase_clock WHERE P)`);
    expect(legalPurchaseClockExistsSql('legal_queued_clock', 'P', '')).toBe(
      `EXISTS(WITH legal_queued_clock AS MATERIALIZED${legalPurchaseClockCteSql} SELECT 1 FROM legal_queued_clock WHERE P)`);
  });

  it('keeps the fragment read-only (no writes or row locks)', () => {
    const all = ['legal_purchase_clock', 'legal_portal_purchase_clock', 'legal_queued_clock']
      .map(c => legalPurchaseClockExistsSql(c, 'P')).join(' ');
    expect(all).toContain('SELECT 1 FROM');
    expect(all).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });

  it('keeps the SQL text only in the JSON contract, mirrored in Rust', async () => {
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r21-sources.ts'))).toBe(false);
    expect(contract).toEqual({
      purchaseClockCte:
        '(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)',
      purchaseClockExists:
        'EXISTS(WITH {clock} AS MATERIALIZED{separator}{purchaseClockCte} SELECT 1 FROM {clock} WHERE {predicate})',
    });
    const [shared, rust] = await Promise.all([
      src('legal-read-tail-r29-sources.ts'), src('legal_read_tail_r29.rs'),
    ]);
    expect(shared.match(/SELECT /g) ?? []).toHaveLength(0);
    // fam27 flip: the fragment assembles split-token text in TS; the JSON
    // contract remains on disk as the Rust-only include_str! binding.
    expect(shared).not.toContain('legal-read-tail-r29-sources.json');
    expect(rust).toContain('include_str!("legal-read-tail-r29-sources.json")');
    expect(rust).toContain('render_legal_purchase_clock_exists');
    expect(rust).toContain('4f59863ae29546386518e3e281ceb824b623c697c0d39a3a2bc399864c5b563b');
  });

  it('keeps one definition and no inline wrapper literals in the three callers', async () => {
    const [shared, purchases, portalPurchases, queuedPurchases] = await Promise.all([
      src('legal-read-tail-r29-sources.ts'), src('purchases.ts'),
      src('portal-purchases.ts'), src('queued-purchases.ts'),
    ]);
    expect(shared.match(/export const legalPurchaseClockExistsSql/g) ?? []).toHaveLength(1);
    expect(purchases).toContain("legalPurchaseClockExistsSql('legal_purchase_clock',predicate)");
    expect(portalPurchases).toContain("legalPurchaseClockExistsSql('legal_portal_purchase_clock',");
    expect(queuedPurchases).toContain("legalPurchaseClockExistsSql('legal_queued_clock',");
    for (const file of [purchases, portalPurchases, queuedPurchases]) {
      expect(file).not.toMatch(/EXISTS\(WITH legal_\w+ AS MATERIALIZED/);
      expect(file).not.toContain('legalPurchaseClockCteSql');
    }
  });

  it('leaves corpus/citation, locks and the r9/r16-r28 families untouched', async () => {
    const names = ['legal-read-tail-r29-sources.ts',
       'legal/law-corpus.ts', 'legal/citations.ts',
      'legal/access.ts',];
    const texts = await Promise.all(names.map(src));
    const symbols = ['legalPurchaseClockExistsSql'];
    for (const symbol of symbols) {
      expect(texts.slice(0, 4).join('\n')).toContain(`export const ${symbol}`);
    }
    expect(texts[1]).toContain("nativeLegalAuxiliaryRead<LawCorpusView>(a,'laws',ruleId)");
    expect(texts[2]).toContain('export function legalCitation');
    expect(texts[3]).toContain('LEGAL_LOCK_COMPANY_ADVISORY');
    expect(existsSync(resolve(srcRoot, 'adapters/legal/destruction-worker.ts'))).toBe(false);
    const nativeDestruction = await readFile(new URL('../../../tests/integration/legal/rust-auxiliary-postgres.test.rs', import.meta.url), 'utf8');
    expect(nativeDestruction).toContain('mod destruction');
  });

  it('retirement:ts-statements is BEFORE=17 -> AFTER=15 for the r21/r29 native contract', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(17);
    expect(total).toBe(0);
  });
});
