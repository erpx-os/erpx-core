import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import {
  COMMERCE_FULFILLMENT_EVIDENCE_SQL,
  COMMERCE_FULFILLMENT_LINES_SQL,
  COMMERCE_FULFILLMENTS_SQL,
  COMMERCE_FULFILLMENTS_WITH_COMPLETION_SQL,
  COMMERCE_ORDER_LINES_SQL,
  COMMERCE_ORDERS_SQL,
  COMMERCE_PRODUCTS_SQL,
  COMMERCE_RETURNS_SQL,
  COMMERCE_SETTINGS_SQL,
  COMMERCE_WAREHOUSES_SQL,
} from '../../../modules/commerce/server/src/adapters/projection-source-dedupe-sql';
import { commerceFinanceRecordSources } from '../../../modules/commerce/server/src/adapters/finance-record-sources';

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
const textCopies = (needle: string): number => {
  let total = 0;
  const walk = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) walk(path);
      else if (entry.name.endsWith('.ts')) total += readFileSync(path, 'utf8').split(needle).length - 1;
    }
  };
  walk(src);
  return total;
};

/** r31 family (retire.commerce.next-read-family-19): the Finance owned-snapshot
 * facts and the workflow-final fulfillment projection re-declared inner
 * projections byte-identical to the canonical projection-source-dedupe-sql
 * texts. They now compose those helpers verbatim; every render stays
 * byte-identical to its retired literal (oracles captured pre-fold). */
const INNER_SHA = {
  orders: 'c5252f07fdcef67b1422d4353b3e028b7056f5994e268446ce595fc249ba64fa',
  products: '8f508829cb9dd4d2016ab9a0cd88735945b16209bbb954d40c63a1f43f90c819',
  returns: '872274038cdf09046c16f73660b6c5e6f6ef1d9b20e2bf2e766fe874460ef7e4',
  lines: '879557cb95bce08bc41147c0c97abe4c8c238ecf9311ef3468aff3e6d7538695',
  settings: 'e57c0e7e49dbe7f8eeb491e2fed08427394e3305053a9abeb022628072925e69',
  warehouses: '9135b6953a5925a4f5a9a188c4cd40f5b94a5a4a95b87545abddf70b896f15f9',
  fulfillments: '213bec0706570309aa8c974f265f437e6dde94921d271e15ba49207a3764a049',
  fulfillmentsCompletion: 'e06e79d6c108f51bc50a6060657c5966a93f12b179f5217167bac54219652794',
} as const;

describe('Commerce r31 snapshot/workflow projection dedupe (family-19)', () => {
  test('canonical inner projections are the closed pre-fold texts', () => {
    expect(sha(COMMERCE_ORDERS_SQL)).toBe(INNER_SHA.orders);
    expect(sha(COMMERCE_PRODUCTS_SQL)).toBe(INNER_SHA.products);
    expect(sha(COMMERCE_RETURNS_SQL)).toBe(INNER_SHA.returns);
    expect(sha(COMMERCE_FULFILLMENT_LINES_SQL)).toBe(INNER_SHA.lines);
    expect(sha(COMMERCE_SETTINGS_SQL)).toBe(INNER_SHA.settings);
    expect(sha(COMMERCE_WAREHOUSES_SQL)).toBe(INNER_SHA.warehouses);
    expect(sha(COMMERCE_FULFILLMENTS_SQL)).toBe(INNER_SHA.fulfillments);
    expect(sha(COMMERCE_FULFILLMENTS_WITH_COMPLETION_SQL)).toBe(INNER_SHA.fulfillmentsCompletion);
  });

  test('every snapshot and workflow render recomposes to its pre-fold oracle', () => {
    expect(sha(`FROM (${COMMERCE_ORDERS_SQL}) o`)).toBe('322ff308b3c17295c95623b7b4c87c9f113af4459fdc5b113e88edd14e1f7e4c');
    expect(sha(`JOIN (${COMMERCE_ORDERS_SQL}) o`)).toBe('4ab719a81717489fac1cd1205f3dc611975f5e63bb2268d31d4187ee7721bdcc');
    expect(sha(`FROM (${COMMERCE_RETURNS_SQL}) r`)).toBe('2f17d4a25e00ff519641793bac7e87fd6d63e4c017ee0915ce139b80a34d5368');
    expect(sha(`JOIN (${COMMERCE_RETURNS_SQL}) r`)).toBe('8cabb08eadd80e0dcc69aae0e79db53cf57d07f0414f2634d73ab809ed7c7953');
    expect(sha(`FROM (${COMMERCE_RETURNS_SQL}) commerce_returns`)).toBe('29ec5a2b1adb7647b6f9eb1b71890fdf268bf5dd7c46efae61a4e99211ffdeb7');
    expect(sha(`JOIN (${COMMERCE_FULFILLMENT_LINES_SQL}) fl`)).toBe('82ed253af56509e5936c6472a6647f73824fd708afbf1b0fc70b06043196ed9e');
    expect(sha(`FROM (${COMMERCE_SETTINGS_SQL}) s`)).toBe('37a33fbde68e5cfa9861fa9a1d2f898c9a16d2a6019ebbc631b58b797109a824');
    expect(sha(`JOIN (${COMMERCE_WAREHOUSES_SQL}) w`)).toBe('dec570d6a616a5690f31567b5916985ecca102a07d3b8df5aa5f15919de8ff80');
    expect(sha(`FROM (${COMMERCE_FULFILLMENTS_WITH_COMPLETION_SQL}) f`)).toBe('c0ac17e84abf3330c30dbb6b50cddb2edf58013ae7cd83dcb8bf27006f8e645e');
    expect(sha(`JOIN (${COMMERCE_FULFILLMENTS_WITH_COMPLETION_SQL}) f`)).toBe('8225eb5b1e67946b8d4df6f6696448a8cb58b8e097471c303aa7a56e9bc21ee8');
    expect(sha(`FROM (${COMMERCE_FULFILLMENTS_SQL}) f`)).toBe('2f3448906eef7cd5bfa7378baf6a1bd9312c7d931fc5e9d66c56aae1ed09c9b8');
  });

  test('consumers compose from the helper; each inner text lives in one file only', () => {
    const snap = read('finance-owned-snapshot-sources.ts');
    const workflow = read('workflow-final-owner-projections.ts');
    expect(snap).toContain('COMMERCE_ORDERS_SQL');
    expect(snap).toContain('COMMERCE_RETURNS_SQL');
    expect(snap).toContain('COMMERCE_FULFILLMENTS_WITH_COMPLETION_SQL');
    expect(workflow).toContain('COMMERCE_FULFILLMENTS_SQL');
    expect(snap).not.toContain('SELECT ');
    expect(workflow).not.toContain('SELECT ');
    for (const inner of [
      COMMERCE_ORDERS_SQL,
      COMMERCE_PRODUCTS_SQL,
      COMMERCE_RETURNS_SQL,
      COMMERCE_FULFILLMENT_LINES_SQL,
      COMMERCE_SETTINGS_SQL,
      COMMERCE_WAREHOUSES_SQL,
    ]) expect(textCopies(inner)).toBe(0);
    // Hub completion (family-6): every closed inner now composes through the
    // single closedProjectionHead literal; the fulfillmentsHead builder is gone.
    const dedupe = read('projection-source-dedupe-sql.ts');
    for (const inner of [COMMERCE_FULFILLMENTS_SQL, COMMERCE_FULFILLMENTS_WITH_COMPLETION_SQL])
      expect(textCopies(inner)).toBe(0);
    expect(dedupe).not.toContain('fulfillmentsHead');
    expect(dedupe).toContain('export const COMMERCE_FULFILLMENTS_SQL = closedProjectionHead(');
    expect(dedupe).toContain('export const COMMERCE_FULFILLMENTS_WITH_COMPLETION_SQL = closedProjectionHead(');
    for (const name of [
      'COMMERCE_ORDERS_SQL',
      'COMMERCE_PRODUCTS_SQL',
      'COMMERCE_RETURNS_SQL',
      'COMMERCE_SETTINGS_SQL',
      'COMMERCE_WAREHOUSES_SQL',
      'COMMERCE_FULFILLMENT_LINES_SQL',
    ]) expect(dedupe).toContain(`export const ${name} = closedProjectionHead(`);
  });

  test('finance record reversal-union and supplier-batch heads live once', () => {
    const finance = read('finance-record-sources.ts');
    expect(textCopies('UNION SELECT reversal.company_id,owned_journal.id FROM ')).toBe(0);
    expect(textCopies('reversalJournalUnion("purchasing_reversed_payments")')).toBe(0);
    expect(textCopies('reversalJournalUnion("sales_reversed_payments")')).toBe(0);
    expect(textCopies('FROM purchasing_reversed_payments reversal')).toBe(0);
    expect(textCopies('FROM sales_reversed_payments reversal')).toBe(0);
    expect(textCopies('SELECT ${columns} FROM finance_supplier_batches${alias} WHERE ${where}')).toBe(1);
    expect(textCopies('SELECT company_id,id FROM finance_supplier_batches WHERE FALSE')).toBe(0);
    expect(finance).toContain('supplierBatchHead("b.company_id,b.id"');
    expect(finance).toContain('supplierBatchHead("company_id,id"');
  });

  /** Family-21 (retire.commerce.next-read-family-21): the repeated
   * owned-invoice, allocation, UNION-branch and batch-instruction probe
   * literals in finance-record-sources fold into single-copy builders;
   * every sales/purchase render stays byte-identical to its pre-fold
   * oracle. The remaining unique literals stay in TypeScript until the
   * Rust registry plus Finance consumer cutover is stamped. */
  const FINANCE_RECORD_ORACLES = {
    sales: {
      invoice: '0f2ea4453e74d9ca57b586d736acaaaade5a46ec94b7d70526ae9f3c3c09775b',
      journal: '8870be6a4188dba7f206b8f5dc93dcdaddc2c1d846af265600f9be99e9c6dacb',
      payment: '786f0c7add720451ac1e6df232ee349b801c8511686fca4926f07504432e9148',
      refund: '7e85d736846f47de55a9529e43b522d1043d6fdb542ee2b83f605d9e3ab1765b',
      'supplier-batch': 'd62e21035ec88e311d63aadb21b772b297313f4f05641cc2992d4817f9902cbd',
    },
    purchase: {
      invoice: 'd3ead6294e0fc1ab1cb923a11ecb646b27a6981dc2bb24c2a44617a09d778dd5',
      journal: '5fa1ccdb1d11434530746c5dd31fd87dbfb6a6f95279455a072ec26f6cd95b38',
      payment: '213eb6c5604038b9728500444fa1cc095262102715feaea0d9ee782b14b989cc',
      refund: 'c27e8e4e5bf109fe6c1161ef46ea5e8175ead3e9f7060b911841c9a1ec7e5068',
      'supplier-batch': '3482fd86fc167a41c69de7a88f9e0c60560f4971bf8afe104f68a9c7c99e8cfc',
    },
  } as const;

  test('finance record probes live once and renders match pre-fold oracles (family-21)', () => {
    expect(textCopies('const ownedInvoiceProbe=')).toBe(1);
    expect(textCopies('const allocationProbe=')).toBe(1);
    expect(textCopies('const unionSelect=')).toBe(1);
    expect(textCopies('const batchInstructionProbe=')).toBe(1);
    expect(textCopies('UNION SELECT g.company_id,g.journal_id id FROM commerce_goods_valuations')).toBe(0);
    expect(textCopies('SELECT 1 FROM finance_allocations a WHERE a.payment_id=p.id AND (a.company_id<>p.company_id')).toBe(0);
    expect(textCopies('SELECT 1 FROM finance_supplier_instructions item WHERE item.batch_id=b.id AND NOT EXISTS')).toBe(0);
    for (const kind of ['sales', 'purchase'] as const) {
      for (const part of ['invoice', 'journal', 'payment', 'refund', 'supplier-batch'] as const) {
        expect(sha(commerceFinanceRecordSources[kind][part]), `${kind}.${part}`).toBe(FINANCE_RECORD_ORACLES[kind][part]);
      }
    }
    expect((read('finance-record-sources.ts').match(/SELECT /g) ?? []).length).toBe(12);
    expect((read('finance-sales-sources.ts').match(/SELECT /g) ?? []).length).toBe(0);
  });

  test('quality return-origin heads live once', () => {
    const quality = read('quality-purchase-sources.ts');
    expect(textCopies('const returnOriginsHead=')).toBe(1);
    expect(quality).toContain('returnOriginsHead(\'\',"NULL::text lot_id","line",');
    expect(quality).toContain('returnOriginsHead("||\'-\'||allocation.lot_ordinal::text","allocation.lot_id","allocation",');
    expect(textCopies('line.ordinal::text hold_id,r.company_id')).toBe(0);
    expect(textCopies('lot_ordinal::text hold_id,r.company_id')).toBe(0);
  });

  test('closed-projection singles heads live once (family-5)', () => {
    const dedupe = read('projection-source-dedupe-sql.ts');
    const hospitality = read('hospitality-owner-projection-sources.ts');
    const platform = read('platform-owner-projection-sources.ts');
    expect(textCopies('`SELECT ${columns} FROM ${table}`')).toBe(1);
    expect(textCopies('SELECT "fulfillment_id","attachment_id","linked_by","linked_at" FROM commerce_fulfillment_evidence')).toBe(0);
    expect(textCopies('SELECT "id","order_id","product_id","description","quantity_milli","fulfilled_milli","price_minor","tax_bps","subtotal_minor","tax_minor","ordinal","list_price_minor","discount_bps" FROM commerce_order_lines')).toBe(0);
    expect(sha(COMMERCE_FULFILLMENT_EVIDENCE_SQL)).toBe('971d10a8e73be458f3da3c303b5e996a411359a5575472ad0d5b8c212f7aa286');
    expect(sha(COMMERCE_ORDER_LINES_SQL)).toBe('5c9dda705f1b4e5d3825561dbce6fe6c40d92a5454924070e92d52fb8ce0b4b9');
    expect(dedupe).toContain('const closedProjectionHead = (columns: string, table: string) => `SELECT ${columns} FROM ${table}`;');
    expect(dedupe).toContain("COMMERCE_FULFILLMENT_EVIDENCE_SQL = closedProjectionHead(");
    expect(dedupe).toContain("COMMERCE_ORDER_LINES_SQL = closedProjectionHead(");
    expect(hospitality).toContain('COMMERCE_FULFILLMENT_EVIDENCE_SQL');
    expect(platform).toContain('COMMERCE_ORDER_LINES_SQL');
    expect(hospitality).not.toContain('SELECT ');
    expect(platform).not.toContain('SELECT ');
  });

  test('exports and SELECT census are preserved at the deduped total', () => {
    expect(read('finance-owned-snapshot-sources.ts')).toContain('export function financeOwnedSnapshotSources');
    expect(read('workflow-final-owner-projections.ts')).toContain('export function workflowFinalOwnerProjections');
    expect(read('projection-source-dedupe-sql.ts')).toContain('export const COMMERCE_FULFILLMENTS_WITH_COMPLETION_SQL');
    expect(count(src, /SELECT /g)).toBe(38);
  });
});
