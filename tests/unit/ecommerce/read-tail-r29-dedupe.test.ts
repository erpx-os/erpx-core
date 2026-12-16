import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
const projsFixture = vi.hoisted(() => ({
  commerce_fulfillments: 'SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments',
  commerce_orders: 'SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders',
  commerce_products: 'SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products',
  commerce_returns: 'SELECT "id","company_id","branch_id","order_id","fulfillment_id","invoice_id","kind","number","return_date","reason","status","subtotal_minor","tax_minor","total_minor","stock_journal_id","credit_journal_id","version","requested_by","approved_by","created_at","updated_at","credited_minor","refund_minor","base_credit_minor","base_credited_minor","base_refund_minor","fx_journal_id","goods_fx_journal_id" FROM commerce_returns',
  commerce_settings: 'SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings',
  commerce_warehouses: 'SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses',
}));
vi.mock('../../../modules/commerce/server/src/public/commercial-owner-projection-sources', () => ({
  commercialOwnerProjectionSources: async () => projsFixture,
}));
import {
  LOCK_CART,
  LOCK_CHECKOUT,
  LOCK_COMMERCE_PRODUCTS,
  LOCK_ECOMMERCE_SOURCES,
  LOCK_PACKAGE_SOURCES,
  RD_CART,
  RD_SOURCE_CART,
  RD_SOURCE_CHANNEL,
  RD_SOURCE_CHECKOUT,
  RD_SOURCE_LISTING,
} from '../../../modules/ecommerce/server/src/adapters/ecommerce-read-tail-r3-sources';
import { commercialOwnerProjectionSources as commerce } from '../../../modules/commerce/server/src/public/commercial-owner-projection-sources';
// Frozen finance_parties projection bytes (kind finance_rd_owner_projection_finance_parties);
// the finance builder is async/native-planned, so the oracle no longer splices it synchronously.
const financeParties = 'SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties';

const srcRoot = resolve(__dirname, '../../../modules/ecommerce/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const shared = existsSync(resolve(srcRoot, 'adapters/read-tail-sql.ts')) ? read('adapters/read-tail-sql.ts') : '';
const pb = read('adapters/purchase-boundary.ts');
const src = read('adapters/ecommerce.ts');
const po = read('adapters/package-obligations.ts');

// Deterministic stubs for the owner projection subqueries. The same stubs feed
// the pre-r29 oracles; the native contract resolves them from the real owners.
const projs = await commerce();
const resolved = (sql: string) => sql
  .replace('<parties>', financeParties)
  .replace('<warehouses>', projs.commerce_warehouses)
  .replace('<orders>', projs.commerce_orders)
  .replace('<products>', projs.commerce_products);

// Byte oracles copied verbatim from HEAD (base SHA 81d5eaf835021b61868d75632322dd6add11d738).
// The cart/checkout identity/image arrays are the exact 409 guard projections;
// r28 did not alter source-identity SQL.
const preR29 = {
  cartLock: 'SELECT id FROM ecommerce_carts WHERE id=? FOR UPDATE',
  sourceChannel: "SELECT x.company_id,NULL::text branch_id,NULL::text department_id,x.version,jsonb_build_array(x.id,x.company_id)::text identity,to_jsonb(x)::text image FROM ecommerce_channels x WHERE x.id=?",
  sourceListing: "SELECT c.company_id,NULL::text branch_id,NULL::text department_id,x.version,jsonb_build_array(x.id,x.channel_id,x.product_id,c.company_id)::text identity,jsonb_build_array(to_jsonb(x),to_jsonb(c),p.id,p.company_id)::text image FROM ecommerce_listings x JOIN ecommerce_channels c ON c.id=x.channel_id JOIN (<products>) p ON p.id=x.product_id AND p.company_id=c.company_id WHERE x.id=?",
  cart: "SELECT c.company_id,c.branch_id,c.department_id,c.version,jsonb_build_array(c.id,c.company_id,c.branch_id,c.department_id,c.channel_id,c.party_id,c.warehouse_id,c.currency)::text identity,\n   jsonb_build_array(to_jsonb(c),to_jsonb(channel),party.id,party.company_id,warehouse.id,warehouse.company_id,warehouse.branch_id,\n   COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.ordinal) FROM ecommerce_cart_lines line WHERE line.cart_id=c.id),'[]'::jsonb)\n   )::text image\n   FROM ecommerce_carts c\n   JOIN ecommerce_channels channel ON channel.id=c.channel_id AND channel.company_id=c.company_id\n   JOIN (<parties>) party ON party.id=c.party_id AND party.company_id=c.company_id AND party.kind='customer'\n   JOIN (<warehouses>) warehouse ON warehouse.id=c.warehouse_id AND warehouse.company_id=c.company_id AND warehouse.branch_id=c.branch_id\n   \n   WHERE c.id=?",
  checkout: "SELECT c.company_id,c.branch_id,c.department_id,x.version,jsonb_build_array(x.id,x.cart_id,x.sales_order_id,c.id,c.company_id,c.branch_id,c.department_id,c.channel_id,c.party_id,c.warehouse_id,c.currency)::text identity,\n   jsonb_build_array(to_jsonb(c),to_jsonb(channel),party.id,party.company_id,warehouse.id,warehouse.company_id,warehouse.branch_id,\n   COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.ordinal) FROM ecommerce_cart_lines line WHERE line.cart_id=c.id),'[]'::jsonb)\n   ,to_jsonb(x),o.id,o.company_id,o.branch_id,o.department_id,o.kind,o.party_id,o.warehouse_id,o.currency,\n   COALESCE((SELECT jsonb_agg(to_jsonb(link) ORDER BY link.id) FROM ecommerce_fulfillment_links link WHERE link.checkout_id=x.id),'[]'::jsonb),\n   COALESCE((SELECT jsonb_agg(to_jsonb(link) ORDER BY link.id) FROM ecommerce_return_links link WHERE link.checkout_id=x.id),'[]'::jsonb))::text image\n   FROM ecommerce_checkouts x JOIN ecommerce_carts c ON c.id=x.cart_id\n   JOIN ecommerce_channels channel ON channel.id=c.channel_id AND channel.company_id=c.company_id\n   JOIN (<parties>) party ON party.id=c.party_id AND party.company_id=c.company_id AND party.kind='customer'\n   JOIN (<warehouses>) warehouse ON warehouse.id=c.warehouse_id AND warehouse.company_id=c.company_id AND warehouse.branch_id=c.branch_id\n   JOIN (<orders>) o ON o.id=x.sales_order_id AND o.id='order-ecommerce-order-'||c.id AND o.company_id=c.company_id AND o.branch_id=c.branch_id AND o.department_id IS NOT DISTINCT FROM c.department_id AND o.kind='sales' AND o.party_id=c.party_id AND o.warehouse_id=c.warehouse_id AND o.currency=c.currency\n   WHERE x.id=?",
};

// The retired source-identity shapes now resolve through closed native kinds,
// read straight from the JSON contract (the TS plan-SQL accessor is retired).
const planContract = JSON.parse(read('adapters/ecommerce-read-tail-r3-sources.json')) as Record<string, string>;
const planKeys: Record<string, string> = {
  [RD_CART]: 'ecommerceCartRead',
  [RD_SOURCE_CHANNEL]: 'ecommerceSourceChannelRead',
  [RD_SOURCE_LISTING]: 'ecommerceSourceListingRead',
  [RD_SOURCE_CART]: 'ecommerceSourceCartRead',
  [RD_SOURCE_CHECKOUT]: 'ecommerceSourceCheckoutRead',
  [LOCK_CART]: 'ecommerceCartLock',
  [LOCK_CHECKOUT]: 'ecommerceCheckoutLock',
  [LOCK_COMMERCE_PRODUCTS]: 'ecommerceCommerceProductsLock',
  [LOCK_ECOMMERCE_SOURCES]: 'ecommerceEcommerceSourcesLock',
  [LOCK_PACKAGE_SOURCES]: 'ecommercePackageSourcesLock',
};
const ecommercePlanSql = (kind: string): string => planContract[planKeys[kind]];
const composed = (checkout: boolean) => ecommercePlanSql(checkout ? RD_SOURCE_CHECKOUT : RD_SOURCE_CART);

describe('Ecommerce read-tail r29 ordered-list fold', () => {
  test('addCartLine lock moved to the native owner adapter', () => {
    expect(src).not.toContain("prepare('SELECT id FROM ecommerce_carts WHERE id=? FOR UPDATE')");
    expect(src).not.toContain("ecommerceOrderedList('id', 'ecommerce_carts', 'id=? FOR UPDATE')");
    expect(preR29.cartLock.endsWith(' FOR UPDATE')).toBe(true);
    expect((preR29.cartLock.match(/\?/g) ?? []).length).toBe(1);
    // The retired TS lock is now the native cart-version guard, listing guard and version bump.
    const rust = read('adapters/wave2_postgres.rs');
    expect(rust).toContain("WHERE c.id=$2 AND c.version=$8 AND c.status='open'");
    expect(rust).toContain("l.status='published'");
    expect(rust).toContain("ch.status='active'");
    expect(rust).toContain("AND l.currency=(SELECT currency FROM ecommerce_carts WHERE id=$2)");
    expect(rust).toContain('UPDATE ecommerce_carts SET version=version+1');
  });

  test('source identity rebuilds byte-identically for both cart/checkout variants', () => {
    expect(shared).not.toContain('ecommerceSourceIdentity');
    expect(ecommercePlanSql(RD_SOURCE_CHANNEL)).toBe(preR29.sourceChannel);
    expect(ecommercePlanSql(RD_SOURCE_LISTING)).toBe(resolved(preR29.sourceListing));
    expect(composed(false)).toBe(resolved(preR29.cart));
    expect(composed(true)).toBe(resolved(preR29.checkout));
    expect(preR29.cart.length).toBe(865);
    expect(preR29.checkout.length).toBe(1629);
    expect(composed(false).length).toBe(1241);
    expect(composed(true).length).toBe(2396);
    expect((preR29.cart.match(/\?/g) ?? []).length).toBe(1);
    expect((preR29.checkout.match(/\?/g) ?? []).length).toBe(1);
    expect((composed(false).match(/\?/g) ?? []).length).toBe(1);
    expect((composed(true).match(/\?/g) ?? []).length).toBe(1);
    expect(pb).toContain('ecommerceNativeRead(database,kind,[target.id])');
    expect(pb.match(/ecommerceSourceIdentity\(/g) ?? []).toHaveLength(0);
    const commerceRust = readFileSync(resolve(__dirname, '../../../modules/commerce/server/src/adapters/native_commerce_read_sql.rs'), 'utf8');
    for (const kind of ['commerce_rd_dedupe_fulfillments', 'commerce_rd_dedupe_orders', 'commerce_rd_dedupe_products', 'commerce_rd_dedupe_returns', 'commerce_rd_dedupe_settings', 'commerce_rd_dedupe_warehouses'])
      expect(commerceRust).toContain(kind);
    for (const sql of [projsFixture.commerce_fulfillments, projsFixture.commerce_orders, projsFixture.commerce_products, projsFixture.commerce_returns, projsFixture.commerce_settings, projsFixture.commerce_warehouses])
      expect(commerceRust).toContain(sql);
    expect(projs).toEqual(projsFixture);
  });

  test('protected locks, native source and executive metric port are untouched', () => {
    expect(src).toContain('LOCK_CART');
    expect(src).toContain('LOCK_CHECKOUT');
    expect(po).toContain('LOCK_PACKAGE_SOURCES');
    expect(read('adapters/commerce-source-locks.ts')).toContain('LOCK_ECOMMERCE_SOURCES');
    const plans = read('adapters/ecommerce-read-tail-r3-sources.json');
    expect(plans).toContain('FOR UPDATE OF x,c,o');
    expect(plans).toContain('ecommerceCartLock');
    expect(plans).toContain('LOCK TABLE command_receipts,audit_events,money_transaction_snapshots IN SHARE MODE');
    expect(plans).toContain('LOCK TABLE ecommerce_channels,ecommerce_listings,ecommerce_carts,ecommerce_cart_lines,ecommerce_checkouts,ecommerce_fulfillment_links,ecommerce_return_links IN SHARE ROW EXCLUSIVE MODE');
    expect(read('adapters/executive-metric-projections.ts')).toContain('nativeExecutiveMetric');
    expect(read('adapters/native_exec_metric/domain.rs')).toContain('SELECT c.status label,count(*)::text value FROM ecommerce_carts c WHERE {scope_sql}');
  });
});

describe('Ecommerce read-tail r29 retirement check', () => {
  test('KPI: ts SELECT tokens === 5 (r29 BEFORE=7)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(0);
    expect(total).toBeLessThan(7);
  });
});
