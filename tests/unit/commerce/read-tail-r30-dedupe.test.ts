import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { COMMERCE_SALES_FULFILLMENT_FROM_SQL } from '../../../modules/commerce/server/src/adapters/projection-source-dedupe-sql';

const root = resolve(import.meta.dirname ?? process.cwd(), '../../..');
const adapters = resolve(root, 'modules/commerce/server/src/adapters');
const src = resolve(root, 'modules/commerce/server/src');
const read = (file: string) => readFileSync(resolve(adapters, file), 'utf8');
const sha = (s: string) => createHash('sha256').update(s, 'utf8').digest('hex');

const count = (dir: string, pattern: RegExp): number => {
  let total = 0;
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = resolve(dir, entry.name);
    if (entry.isDirectory()) total += count(path, pattern);
    else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(pattern) ?? []).length;
  }
  return total;
};

/** r30 family (retire.commerce.next-read-family-12): the byte-identical sales
 * fulfillment FROM/WHERE tail shared by the Finance invoice scope and the
 * sales-goods posting fulfillment source folds into the canonical
 * projection-source-dedupe-sql helper. Renders stay byte-identical. */
const TAIL = "FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE o.kind='sales'";
const INVOICE_SCOPE_SHA = 'f142b4aa97df48699003c68847d448f537134063f38e1e244e35c91faeecdf96';
const GOODS_SHA = '8258a0271d13a641e452149fd3f596c5847f353e6716f2509471b55e76956f4e';
const TAIL_SHA = 'c700cfe2aad01d3feea47df3d5beaaa6338e8f25280ff668852f9f7140b4efa3';

describe('Commerce r30 sales-fulfillment tail dedupe (family-12)', () => {
  test('canonical tail is the closed byte-identical segment', () => {
    expect(COMMERCE_SALES_FULFILLMENT_FROM_SQL).toBe(TAIL);
    expect(sha(COMMERCE_SALES_FULFILLMENT_FROM_SQL)).toBe(TAIL_SHA);
    expect(COMMERCE_SALES_FULFILLMENT_FROM_SQL).not.toContain('SELECT');
  });

  test('both renders recompose to the pre-fold byte oracles', () => {
    expect(sha(`SELECT f.invoice_id,o.company_id,o.branch_id,o.department_id ${COMMERCE_SALES_FULFILLMENT_FROM_SQL}`)).toBe(INVOICE_SCOPE_SHA);
    expect(sha(`SELECT f.id,f.invoice_id,o.company_id ${COMMERCE_SALES_FULFILLMENT_FROM_SQL}`)).toBe(GOODS_SHA);
  });

  test('consumers compose from the helper; tail text lives in one file only', () => {
    const finance = read('finance-sales-sources.ts');
    const goods = read('sales-goods-posting-sources.ts');
    // Family-21: commerceFinanceSalesSources.invoiceScope retired from
    // TypeScript (Finance Rust embeds the same bytes); only the hub and
    // the sales-goods posting source still compose the tail.
    expect(finance).not.toContain('COMMERCE_SALES_FULFILLMENT_FROM_SQL');
    expect(finance).not.toContain('commerceFinanceSalesSources');
    expect(goods).toContain('COMMERCE_SALES_FULFILLMENT_FROM_SQL');
    expect(finance).not.toContain(TAIL);
    expect(goods).not.toContain(TAIL);
    expect(count(src, /FROM commerce_fulfillments f JOIN commerce_orders o ON o\.id=f\.order_id WHERE o\.kind='sales'/g)).toBe(1);
    expect(read('projection-source-dedupe-sql.ts')).toContain(TAIL);
  });

  test('exports and SELECT census are preserved', () => {
    expect(read('finance-sales-sources.ts')).not.toContain('commerceFinanceSalesSources');
    expect(read('finance-sales-sources.ts')).toContain('export async function commerceInvoiceSalesLines');
    expect(read('sales-goods-posting-sources.ts')).toContain('export const salesGoodsPostingFulfillmentSources');
    expect(count(src, /SELECT /g)).toBe(38);
  });
});
