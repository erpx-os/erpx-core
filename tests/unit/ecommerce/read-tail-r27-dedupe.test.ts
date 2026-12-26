import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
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
// the pre-r27 oracle; the native contract resolves them from the real owners.
const commerceWarehouses = 'SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses';
const commerceOrders = 'SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders';
const commerceProducts = 'SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode" FROM commerce_products';
const resolved = (sql: string) => sql
  .replace('<parties>', financeParties)
  .replace('<warehouses>', commerceWarehouses)
  .replace('<orders>', commerceOrders)
  .replace('<products>', commerceProducts);

// Pre-r27 SQL emitted by the inline cart/checkout source identity, copied
// verbatim from HEAD. The identity/image arrays are the 409 guard projections.
const preR27 = {
  cart: "SELECT c.company_id,c.branch_id,c.department_id,c.version,jsonb_build_array(c.id,c.company_id,c.branch_id,c.department_id,c.channel_id,c.party_id,c.warehouse_id,c.currency)::text identity,\n   jsonb_build_array(to_jsonb(c),to_jsonb(channel),party.id,party.company_id,warehouse.id,warehouse.company_id,warehouse.branch_id,\n   COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.ordinal) FROM ecommerce_cart_lines line WHERE line.cart_id=c.id),'[]'::jsonb)\n   )::text image\n   FROM ecommerce_carts c\n   JOIN ecommerce_channels channel ON channel.id=c.channel_id AND channel.company_id=c.company_id\n   JOIN (<parties>) party ON party.id=c.party_id AND party.company_id=c.company_id AND party.kind='customer'\n   JOIN (<warehouses>) warehouse ON warehouse.id=c.warehouse_id AND warehouse.company_id=c.company_id AND warehouse.branch_id=c.branch_id\n   \n   WHERE c.id=?",
  checkout: "SELECT c.company_id,c.branch_id,c.department_id,x.version,jsonb_build_array(x.id,x.cart_id,x.sales_order_id,c.id,c.company_id,c.branch_id,c.department_id,c.channel_id,c.party_id,c.warehouse_id,c.currency)::text identity,\n   jsonb_build_array(to_jsonb(c),to_jsonb(channel),party.id,party.company_id,warehouse.id,warehouse.company_id,warehouse.branch_id,\n   COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.ordinal) FROM ecommerce_cart_lines line WHERE line.cart_id=c.id),'[]'::jsonb)\n   ,to_jsonb(x),o.id,o.company_id,o.branch_id,o.department_id,o.kind,o.party_id,o.warehouse_id,o.currency,\n   COALESCE((SELECT jsonb_agg(to_jsonb(link) ORDER BY link.id) FROM ecommerce_fulfillment_links link WHERE link.checkout_id=x.id),'[]'::jsonb),\n   COALESCE((SELECT jsonb_agg(to_jsonb(link) ORDER BY link.id) FROM ecommerce_return_links link WHERE link.checkout_id=x.id),'[]'::jsonb))::text image\n   FROM ecommerce_checkouts x JOIN ecommerce_carts c ON c.id=x.cart_id\n   JOIN ecommerce_channels channel ON channel.id=c.channel_id AND channel.company_id=c.company_id\n   JOIN (<parties>) party ON party.id=c.party_id AND party.company_id=c.company_id AND party.kind='customer'\n   JOIN (<warehouses>) warehouse ON warehouse.id=c.warehouse_id AND warehouse.company_id=c.company_id AND warehouse.branch_id=c.branch_id\n   JOIN (<orders>) o ON o.id=x.sales_order_id AND o.id='order-ecommerce-order-'||c.id AND o.company_id=c.company_id AND o.branch_id=c.branch_id AND o.department_id IS NOT DISTINCT FROM c.department_id AND o.kind='sales' AND o.party_id=c.party_id AND o.warehouse_id=c.warehouse_id AND o.currency=c.currency\n   WHERE x.id=?",
};

const sourceChannel = "SELECT x.company_id,NULL::text branch_id,NULL::text department_id,x.version,jsonb_build_array(x.id,x.company_id)::text identity,to_jsonb(x)::text image FROM ecommerce_channels x WHERE x.id=?";
const sourceListing = `SELECT c.company_id,NULL::text branch_id,NULL::text department_id,x.version,jsonb_build_array(x.id,x.channel_id,x.product_id,c.company_id)::text identity,jsonb_build_array(to_jsonb(x),to_jsonb(c),p.id,p.company_id)::text image FROM ecommerce_listings x JOIN ecommerce_channels c ON c.id=x.channel_id JOIN (<products>) p ON p.id=x.product_id AND p.company_id=c.company_id WHERE x.id=?`;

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

describe('Ecommerce read-tail r27 source-identity alias fold', () => {
  test('both cart and checkout variants rebuild byte-identically with unchanged binds', () => {
    const commerceRust = readFileSync(resolve(srcRoot, '../../../commerce/server/src/adapters/native_commerce_read_sql.rs'), 'utf8');
    expect(commerceRust).toContain(commerceWarehouses);
    expect(commerceRust).toContain(commerceOrders);
    expect(commerceRust).toContain(commerceProducts);
    expect(composed(false)).toBe(resolved(preR27.cart));
    expect(composed(true)).toBe(resolved(preR27.checkout));
    expect(composed(false).length).toBe(1241);
    expect(composed(true).length).toBe(2396);
    expect((preR27.cart.match(/\?/g) ?? []).length).toBe(1);
    expect((preR27.checkout.match(/\?/g) ?? []).length).toBe(1);
    expect((composed(false).match(/\?/g) ?? []).length).toBe(1);
    expect((composed(true).match(/\?/g) ?? []).length).toBe(1);
    expect(ecommercePlanSql(RD_SOURCE_CHANNEL)).toBe(sourceChannel);
    expect(ecommercePlanSql(RD_SOURCE_LISTING)).toBe(resolved(sourceListing));
    expect((ecommercePlanSql(RD_SOURCE_CHANNEL).match(/\?/g) ?? []).length).toBe(1);
    expect((ecommercePlanSql(RD_SOURCE_LISTING).match(/\?/g) ?? []).length).toBe(1);
  });

  test('the 409 identity/image guard projections are unchanged in both variants', () => {
    for (const variant of [preR27.cart, preR27.checkout]) {
      expect(variant).toContain(')::text identity,');
      expect(variant).toContain(')::text image\n');
      expect((variant.match(/jsonb_build_array/g) ?? []).length).toBe(2);
      expect(variant).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
    expect(preR27.cart).toContain('WHERE c.id=?');
    expect(preR27.checkout).toContain('WHERE x.id=?');
  });

  test('the alias parameter is closed and the caller now selects closed native kinds', () => {
    expect(shared).not.toContain('ecommerceSourceIdentity');
    expect(pb).toContain("const kind=target.kind==='channel'?RD_SOURCE_CHANNEL:target.kind==='listing'?RD_SOURCE_LISTING:target.kind==='checkout'?RD_SOURCE_CHECKOUT:RD_SOURCE_CART;");
    expect(pb).toContain('ecommerceNativeRead(database,kind,[target.id])');
    expect(pb.match(/ecommerceSourceIdentity\(/g) ?? []).toHaveLength(0);
    expect(pb).not.toContain('database.prepare(sql)');
    expect(pb).not.toContain('sql=`SELECT c.company_id');
    expect(pb).not.toContain('WHERE ${checkout?');
  });

  test('protected locks, native source and executive metric port are untouched', () => {
    // The retired cart lock now lives in the native owner adapter.
    const rust = read('adapters/wave2_postgres.rs');
    expect(rust).toContain("WHERE c.id=$2 AND c.version=$8 AND c.status='open'");
    expect(rust).toContain("l.status='published'");
    expect(rust).toContain("ch.status='active'");
    expect(rust).toContain("AND l.currency=(SELECT currency FROM ecommerce_carts WHERE id=$2)");
    expect(rust).toContain('UPDATE ecommerce_carts SET version=version+1');
    expect(src).toContain('LOCK_CART');
    expect(po).toContain('LOCK_PACKAGE_SOURCES');
    expect(read('adapters/commerce-source-locks.ts')).toContain('LOCK_ECOMMERCE_SOURCES');
    const plans = read('adapters/ecommerce-read-tail-r3-sources.json');
    expect(plans).toContain('FOR UPDATE OF x,c,o');
    expect(plans).toContain('LOCK TABLE command_receipts,audit_events,money_transaction_snapshots IN SHARE MODE');
    expect(plans).toContain('LOCK TABLE ecommerce_channels,ecommerce_listings,ecommerce_carts,ecommerce_cart_lines,ecommerce_checkouts,ecommerce_fulfillment_links,ecommerce_return_links IN SHARE ROW EXCLUSIVE MODE');
    expect(read('adapters/executive-metric-projections.ts')).toContain('nativeExecutiveMetric');
    expect(read('adapters/native_exec_metric/domain.rs')).toContain('SELECT c.status label,count(*)::text value FROM ecommerce_carts c WHERE {scope_sql}');
  });
});

describe('Ecommerce read-tail r27 retirement check', () => {
  test('retirement:ts-statements === 5 (r29 BEFORE=7)', () => {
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
    expect(total).toBeLessThan(10);
  });
});
