import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
// Family-22 successor (retire.commerce.next-read-family-22): the closed
// projection texts are owned by the native `commerce_rd_dedupe_*` fragment
// kinds; this suite extracts the Rust constants verbatim for byte parity.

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

const rustText = readFileSync(resolve(adapters, 'native_commerce_read_sql.rs'), 'utf8');
const rustSql = (name: string): string => {
  const match = rustText.match(new RegExp(`const SQL_DEDUPE_${name}: &str = r#"(.*?)"#;`));
  if (!match) throw new Error(`SQL_DEDUPE_${name} missing from native registry`);
  return match[1];
};
const COMMERCE_ORDERS_SQL = rustSql('ORDERS');
const COMMERCE_PRODUCTS_SQL = rustSql('PRODUCTS');
const COMMERCE_RETURNS_SQL = rustSql('RETURNS');
const COMMERCE_FULFILLMENT_LINES_SQL = rustSql('FULFILLMENT_LINES');
const COMMERCE_SETTINGS_SQL = rustSql('SETTINGS');
const COMMERCE_WAREHOUSES_SQL = rustSql('WAREHOUSES');
const COMMERCE_FULFILLMENTS_SQL = rustSql('FULFILLMENTS');
const COMMERCE_FULFILLMENTS_WITH_COMPLETION_SQL = rustSql('FULFILLMENTS_WITH_COMPLETION');
const COMMERCE_FULFILLMENT_EVIDENCE_SQL = rustSql('FULFILLMENT_EVIDENCE');
const COMMERCE_ORDER_LINES_SQL = rustSql('ORDER_LINES');

/** r31 family (retire.commerce.next-read-family-19): the Finance owned-snapshot
 * facts and the workflow-final fulfillment projection re-declared inner
 * projections byte-identical to the canonical projection-source-dedupe-sql
 * texts. Family-22 successor: those texts are owned by the native
 * `commerce_rd_dedupe_*` kinds and planned by each consumer; every render
 * stays byte-identical to its retired literal (oracles captured pre-fold). */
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
    expect(snap).toContain('"commerce_rd_dedupe_orders"');
    expect(snap).toContain('"commerce_rd_dedupe_returns"');
    expect(snap).toContain('"commerce_rd_dedupe_fulfillments_with_completion"');
    expect(workflow).toContain('"commerce_rd_dedupe_fulfillments"');
    expect(snap).not.toContain('COMMERCE_ORDERS_SQL');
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
    // Hub completion (family-6) retired by family-22: every closed inner is
    // owned by a native `commerce_rd_dedupe_*` kind; the TS dedupe helper
    // file is a comment-only stub kept for the Rust authority include.
    const dedupe = read('projection-source-dedupe-sql.ts');
    for (const inner of [COMMERCE_FULFILLMENTS_SQL, COMMERCE_FULFILLMENTS_WITH_COMPLETION_SQL])
      expect(textCopies(inner)).toBe(0);
    expect(dedupe).not.toContain('fulfillmentsHead');
    expect(dedupe).not.toContain('closedProjectionHead');
    expect(dedupe).not.toContain('export const');
    expect(dedupe).toContain('commerce_rd_dedupe_*');
    for (const wire of [
      'commerce_rd_dedupe_orders',
      'commerce_rd_dedupe_products',
      'commerce_rd_dedupe_returns',
      'commerce_rd_dedupe_settings',
      'commerce_rd_dedupe_warehouses',
      'commerce_rd_dedupe_fulfillment_lines',
    ]) expect(rustText, wire).toContain(`"${wire}"`);
  });

  test('finance record reversal-union and supplier-batch heads live once', () => {
    const finance = read('finance-record-sources.ts');
    expect(textCopies('UNION SELECT reversal.company_id,owned_journal.id FROM ')).toBe(0);
    expect(textCopies('reversalJournalUnion("purchasing_reversed_payments")')).toBe(0);
    expect(textCopies('reversalJournalUnion("sales_reversed_payments")')).toBe(0);
    expect(textCopies('FROM purchasing_reversed_payments reversal')).toBe(0);
    expect(textCopies('FROM sales_reversed_payments reversal')).toBe(0);
    expect(textCopies('SELECT ${columns} FROM finance_supplier_batches${alias} WHERE ${where}')).toBe(0);
    expect(textCopies('SELECT company_id,id FROM finance_supplier_batches WHERE FALSE')).toBe(0);
    expect(finance).not.toContain('supplierBatchHead');
    expect(finance).toContain('commerceFinanceRecordSource');
  });

  /** Family-21 successor (retire.commerce.next-read-family-21): the ten
   * finance-record renders (sales/purchase invoice, journal, payment,
   * refund, supplier-batch) are owned by zero-bind Rust fragment kinds;
   * TypeScript only plans them. Byte parity against the pre-cutover
   * renders is pinned by sha256 in the Rust registry test
   * `finance_record_source_fragments_keep_their_exact_literals`. */
  test('finance record sources are native fragments with no TS literals (family-21 successor)', () => {
    const finance = read('finance-record-sources.ts');
    const rust = readFileSync(resolve(adapters, 'native_commerce_read_sql.rs'), 'utf8');
    expect(textCopies('const ownedInvoiceProbe=')).toBe(0);
    expect(textCopies('const allocationProbe=')).toBe(0);
    expect(textCopies('const unionSelect=')).toBe(0);
    expect(textCopies('const batchInstructionProbe=')).toBe(0);
    expect(textCopies('UNION SELECT g.company_id,g.journal_id id FROM commerce_goods_valuations')).toBe(0);
    expect(textCopies('SELECT 1 FROM finance_allocations a WHERE a.payment_id=p.id AND (a.company_id<>p.company_id')).toBe(0);
    expect(textCopies('SELECT 1 FROM finance_supplier_instructions item WHERE item.batch_id=b.id AND NOT EXISTS')).toBe(0);
    for (const side of ['sales', 'purchase'] as const) {
      for (const part of ['invoice', 'journal', 'payment', 'refund', 'supplier_batch'] as const) {
        const wire = `commerce_rd_finance_record_${side}_${part}`;
        expect(finance, wire).toContain(wire);
        expect(rust, wire).toContain(`pub const RD_FINANCE_RECORD_${side.toUpperCase()}_${part.toUpperCase()}: &str = "${wire}";`);
      }
    }
    expect(rust).toContain('fn finance_record_source_fragments_keep_their_exact_literals()');
    expect(rust).toContain('assert_eq!(SOURCE_FRAGMENTS.len(), 73);');
    expect(finance).toContain('export function commerceFinanceSourceReadLocks');
    expect((finance.match(/SELECT /g) ?? []).length).toBe(0);
    expect((read('finance-sales-sources.ts').match(/SELECT /g) ?? []).length).toBe(0);
  });

  test('quality return-origin heads are retired to the native fragment (family-27)', () => {
    const quality = read('quality-purchase-sources.ts');
    expect(textCopies('const returnOriginsHead=')).toBe(0);
    expect(quality).not.toContain('returnOriginsHead');
    expect(quality).toContain("'commerce_rd_quality_origin_rows'");
    expect(quality).toContain('commerceQualityOriginRowsAsync');
    expect(quality).not.toContain('SELECT ');
    expect(textCopies('line.ordinal::text hold_id,r.company_id')).toBe(0);
    expect(textCopies('lot_ordinal::text hold_id,r.company_id')).toBe(0);
    expect(rustText).toContain('pub const RD_QUALITY_ORIGIN_ROWS: &str = "commerce_rd_quality_origin_rows";');
    expect(rustText).toContain('pub const RD_CRM_ORDER_SOURCES: &str = "commerce_rd_crm_order_sources";');
    expect(rustText).toContain('fn fam27_crm_and_quality_origin_fragments_keep_their_exact_literals()');
  });

  test('closed-projection singles heads live once (family-5)', () => {
    const dedupe = read('projection-source-dedupe-sql.ts');
    const hospitality = read('hospitality-owner-projection-sources.ts');
    const platform = read('platform-owner-projection-sources.ts');
    expect(textCopies('`SELECT ${columns} FROM ${table}`')).toBe(0);
    expect(textCopies('SELECT "fulfillment_id","attachment_id","linked_by","linked_at" FROM commerce_fulfillment_evidence')).toBe(0);
    expect(textCopies('SELECT "id","order_id","product_id","description","quantity_milli","fulfilled_milli","price_minor","tax_bps","subtotal_minor","tax_minor","ordinal","list_price_minor","discount_bps" FROM commerce_order_lines')).toBe(0);
    expect(sha(COMMERCE_FULFILLMENT_EVIDENCE_SQL)).toBe('971d10a8e73be458f3da3c303b5e996a411359a5575472ad0d5b8c212f7aa286');
    expect(sha(COMMERCE_ORDER_LINES_SQL)).toBe('5c9dda705f1b4e5d3825561dbce6fe6c40d92a5454924070e92d52fb8ce0b4b9');
    expect(dedupe).not.toContain('closedProjectionHead');
    expect(dedupe).not.toContain('COMMERCE_FULFILLMENT_EVIDENCE_SQL =');
    expect(dedupe).not.toContain('COMMERCE_ORDER_LINES_SQL =');
    // Family-22 successor widening: the commerce hospitality adapter now
    // plans the native dedupe kind like the stamped platform projection.
    expect(hospitality).toContain('export async function hospitalityOwnerProjectionSources');
    expect(hospitality).toContain('"commerce_rd_dedupe_fulfillment_evidence"');
    expect(hospitality).not.toContain('COMMERCE_FULFILLMENT_EVIDENCE_SQL');
    expect(platform).toContain('"commerce_rd_dedupe_order_lines"');
    expect(hospitality).not.toContain('SELECT ');
    expect(platform).not.toContain('SELECT ');
  });

  test('exports and SELECT census are preserved at the deduped total', () => {
    expect(read('finance-owned-snapshot-sources.ts')).toContain('export async function financeOwnedSnapshotSources');
    expect(read('workflow-final-owner-projections.ts')).toContain('export async function workflowFinalOwnerProjections');
    expect(read('projection-source-dedupe-sql.ts')).not.toContain('export const COMMERCE_FULFILLMENTS_WITH_COMPLETION_SQL');
    // retire.commerce.next-read-family-4: landed-cost template (4 SELECT
    // tokens) retired to the native fragment kind.
    // retire.commerce.next-read-family-24: source-scope + entrypoint
    // templates (6 SELECT tokens) retired to native fragments/reads.
    // retire.commerce.next-read-family-27: crm order-source (1), owner
    // lock comments (1) and quality origin-rows (4) retired; census 6 to 0.
    expect(count(src, /SELECT /g)).toBe(0);
  });
});
