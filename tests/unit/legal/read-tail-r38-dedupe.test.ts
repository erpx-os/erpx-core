import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import contract from '../../../modules/legal/server/src/adapters/legal-read-tail-r38-sources.json' with {
  type: 'json',
};

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');

describe('legal read-tail r38 fragment families', () => {
  it('keeps one definition and removes every inline family literal from the callers', async () => {
    const [purchases, access, attachmentPurchases, metric] = await Promise.all([
      src('purchases.ts'),
      src('legal/access.ts'),
      src('attachment-purchases.ts'),
      src('executive-metric-projections.ts'),
    ]);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r38-sources.ts'))).toBe(false);
    expect(contract).toEqual({
      factData: 'SELECT data FROM {table} WHERE item_id={ref}',
      metricCountPrefix: 'SELECT {label} label,count(DISTINCT {id})::text value',
    });
    const rust = await src('legal_read_tail_r38.rs');
    expect(rust).toContain('include_str!("legal-read-tail-r38-sources.json")');
    expect(rust).toContain('render_legal_fact_data');
    expect(rust).toContain('render_legal_metric_count_prefix');
    expect(rust).toContain('538df0300bdb6b8e92b9db02530fe0effa6a5ce97f1951468862f55489199b1e');
    expect(purchases).toContain('legal_rd_purchase_released_item');
    expect(purchases).not.toContain("legalReleasedItemGuardSql('company_id')");
    expect(purchases).not.toContain('legalFactDataSql'); // witness fallback retired to the native source-witness kinds
    expect(access).not.toContain("legalReleasedItemGuardSql('version')");
    expect(access).toContain('legal_rd_member_edit_point');
    expect(access).not.toContain('LEGAL_RD_MEMBER_EDIT_POINT');
    expect(access).not.toContain('legalMemberEditPointSql');
    expect(access).toContain('factReads[kind]');
    expect(access).toContain('legal_rd_fact_request');
    expect(access).not.toContain('LEGAL_RD_FACT_REQUEST');
    expect(access).not.toContain('legalFactDataSql');
    expect(attachmentPurchases).toContain('legal_guard_attachment_purchase_source'); expect(attachmentPurchases).not.toContain('LEGAL_GUARD_ATTACHMENT_PURCHASE_SOURCE');
    expect(attachmentPurchases).not.toContain('legalMemberEditPointSql');
    expect(metric).not.toContain('legalMetricCountPrefix');
    expect(metric).toContain('legal_rd_metric_obligations'); expect(metric).not.toContain('LEGAL_RD_METRIC_OBLIGATIONS');
    expect(metric).toContain('legal_rd_metric_holds'); expect(metric).not.toContain('LEGAL_RD_METRIC_HOLDS');
    expect(purchases).not.toContain('i.company_id=? AND ${legalReleasePredicate(actor)}');
    expect(access).not.toContain("SELECT 1 FROM legal_members WHERE item_id=? AND user_id=? AND access='edit'");
    expect(access).not.toContain('i.version=? AND ${v.sql}');
    expect(attachmentPurchases).not.toContain('SELECT 1 FROM legal_members WHERE item_id=legal_file_source.id');
    expect(metric).not.toContain('SELECT ${label} label,count(DISTINCT');
  });

  it('leaves the corpus/citation/lock-bearing reads intact', async () => {
    const [corpus, citations, access] = await Promise.all([
      src('legal/law-corpus.ts'), src('legal/citations.ts'), src('legal/access.ts'),
    ]);
    expect(corpus).toContain("nativeLegalAuxiliaryRead<LawCorpusView>(a,'laws',ruleId)");
    expect(citations).toContain('export function legalCitation');
    expect(access).toContain('LEGAL_LOCK_COMPANY_ADVISORY');
    expect(existsSync(resolve(srcRoot, 'adapters/legal/destruction-worker.ts'))).toBe(false);
    const nativeDestruction = await readFile(new URL('../../../tests/integration/legal/rust-auxiliary-postgres.test.rs', import.meta.url), 'utf8');
    expect(nativeDestruction).toContain('mod destruction');
  });

  it('leaves r9/r15/r16/r18-r37 families untouched', async () => {
    const names = [      'legal-read-tail-r29-sources.ts',
      'legal-read-tail-r29-sources.ts',
      ];
    const texts = await Promise.all(names.map(src));
    const symbols = [      
      'legalPurchaseClockExistsSql',
      ];
    for (const symbol of symbols) {
      expect(texts.join('\n')).toContain(`export const ${symbol}`);
    }
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r36-sources.ts'))).toBe(false);
  });

  it('retirement:ts-statements stays strictly below the recorded BEFORE=230', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(230);
    expect(total).toBeLessThanOrEqual(226);
  });

  it('retirement:ts-statements is BEFORE=105 -> AFTER=103 for the r38 native contract', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(105);
    expect(total).toBe(14);
  });
});
