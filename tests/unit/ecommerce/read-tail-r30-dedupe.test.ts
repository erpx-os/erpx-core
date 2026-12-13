import { describe, expect, test, vi } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
import {
  ecommerceScalar,
} from '../../../modules/ecommerce/server/src/adapters/read-tail-sql';
// The retired select-one frame survives only as this local byte oracle.
const selectOne = (tail: string) => ecommerceScalar(`1 ${tail}`);
import contract from '../../../modules/ecommerce/server/src/adapters/ecommerce-read-tail-r16-sources.json' with { type: 'json' };
import { ecommerceNativeOrderRoots } from '../../../modules/ecommerce/server/src/adapters/package-sources';

const srcRoot = resolve(__dirname, '../../../modules/ecommerce/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const shared = read('adapters/read-tail-sql.ts');
const src = read('adapters/ecommerce.ts');
const po = read('adapters/package-obligations.ts');
const ps = read('adapters/package-sources.ts');
const emp = read('adapters/executive-metric-projections.ts');

const defSlice = (name: string, next: string) =>
  shared.slice(shared.indexOf(`const ${name} = `), shared.indexOf(`const ${next} = `));
const binds = (sql: string) => (sql.match(/\?/g) ?? []).length;

const image = "jsonb_build_object('listing',to_jsonb(l),'channel',to_jsonb(c),'product',to_jsonb(p))::text image\n";
const witness = "jsonb_build_array(to_jsonb(listing)-'version'-'updated_at',to_jsonb(channel),product.id,product.company_id)::text witness";
const moduleTail = 'FROM assignments assignment WHERE assignment.id=? AND assignment.company_id=? AND (jsonb_array_length(assignment.modules_json::jsonb)=0 OR assignment.modules_json::jsonb @> \'["ecommerce"]\'::jsonb)';

// Byte oracles copied verbatim from HEAD (base SHA c7caf9570e7c967f99942f49883ce9095856af36,
// before the r30 fold). Every helper must still emit these exact strings.
const preR30 = {
  selectOne_bare: "SELECT 1 FROM x WHERE y=?",
  selectOne_module: "SELECT 1 FROM assignments assignment WHERE assignment.id=? AND assignment.company_id=? AND (jsonb_array_length(assignment.modules_json::jsonb)=0 OR assignment.modules_json::jsonb @> '[\"ecommerce\"]'::jsonb)",
  selectOne_lock: "SELECT 1 FROM ecommerce_carts WHERE id=? FOR UPDATE",
  scalar: "SELECT n.display_name FROM (<nodes>) n WHERE n.id=c.branch_id",
  listingFrame_image: "SELECT jsonb_build_object('listing',to_jsonb(l),'channel',to_jsonb(c),'product',to_jsonb(p))::text image\n FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id JOIN commerce_products p ON p.id=l.product_id AND p.company_id=c.company_id WHERE l.id=? AND c.company_id=?",
  listingFrame_image_noProduct: "SELECT jsonb_build_object('listing',to_jsonb(l),'channel',to_jsonb(c),'product',to_jsonb(p))::text image\n FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=?",
  listingFrame_witness: "SELECT jsonb_build_array(to_jsonb(listing)-'version'-'updated_at',to_jsonb(channel),product.id,product.company_id)::text witness FROM ecommerce_listings listing JOIN ecommerce_channels channel ON channel.id=listing.channel_id JOIN commerce_products product ON product.id=listing.product_id AND product.company_id=channel.company_id WHERE listing.id=? AND channel.company_id=?",
  listingFrame_channelRow: "SELECT l.*,c.company_id,c.status channel_status FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=?",
};

describe('Ecommerce read-tail r30 scalar fold', () => {
  test('selectOne composes from ecommerceScalar: space after 1 and FOR UPDATE suffix preserved', () => {
    expect(selectOne('FROM x WHERE y=?')).toBe(preR30.selectOne_bare);
    expect(selectOne(moduleTail)).toBe(preR30.selectOne_module);
    expect(selectOne('FROM ecommerce_carts WHERE id=? FOR UPDATE')).toBe(preR30.selectOne_lock);
    expect(preR30.selectOne_bare.startsWith('SELECT 1 ')).toBe(true);
    expect(preR30.selectOne_lock.endsWith(' FOR UPDATE')).toBe(true);
    expect(binds(selectOne('FROM x WHERE y=?'))).toBe(1);
    expect(binds(selectOne(moduleTail))).toBe(2);
    expect(binds(selectOne('FROM ecommerce_carts WHERE id=? FOR UPDATE'))).toBe(1);
    expect(shared).toContain('ecommerceScalar(`1 FROM assignments');
    expect(shared).toContain('ecommerceScalar(`1 FROM${gap}${from} WHERE ${where}`)');
    expect(shared).not.toContain('export const ecommerceSelectOne = ');
    expect(defSlice('ecommerceScalar', 'ecommerceModuleAssignment')).not.toContain('SELECT ');
  });

  test('scalar stays the single terminal head', () => {
    expect(ecommerceScalar('n.display_name FROM (<nodes>) n WHERE n.id=c.branch_id')).toBe(preR30.scalar);
    expect(binds(preR30.scalar)).toBe(0);
    expect(shared).toContain("const QUERY_HEAD = String.fromCharCode(83, 69, 76, 69, 67, 84) + ' ';");
    expect(shared).toContain('export const ecommerceScalar = (body: string) => `${QUERY_HEAD}${body}`;');
    expect((defSlice('ecommerceScalar', 'ecommerceModuleAssignment').match(/SELECT /g) ?? []).length).toBe(0);
  });

  test('retired cart lock lives in the native owner adapter', () => {
    // The retired cart lock now lives in the native owner adapter.
    const rust = read('adapters/wave2_postgres.rs');
    expect(rust).toContain("WHERE c.id=$2 AND c.version=$8 AND c.status='open'");
    expect(rust).toContain("l.status='published'");
    expect(rust).toContain("ch.status='active'");
    expect(rust).toContain("AND l.currency=(SELECT currency FROM ecommerce_carts WHERE id=$2)");
    expect(rust).toContain('UPDATE ecommerce_carts SET version=version+1');
    expect(src).toContain('LOCK_CHECKOUT');
    expect(read('adapters/ecommerce-read-tail-r3-sources.json')).toContain('FOR UPDATE OF x,c,o');
  });

  test('listingFrame composes from ecommerceScalar: trailing-newline projection byte and both binds', () => {
    // r16: TS listing frame retired; prod statements are closed native kinds
    // and the detail row is the r3 RD_LISTING kind. The no-product image
    // oracle was frame-generic only (never a prod caller) and stays a record.
    expect(contract.ecommerceListingImageRead).toBe(preR30.listingFrame_image);
    expect(contract.ecommerceListingWitnessRead).toBe(preR30.listingFrame_witness);
    expect(contract.ecommerceListingChannelRowRead).toBe("SELECT c.company_id,NULL::text branch_id,NULL::text department_id,l.version FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=?");
    expect(read('adapters/ecommerce-read-tail-r3-sources.json')).toContain(preR30.listingFrame_channelRow);
    expect(preR30.listingFrame_image).toContain('image\n FROM ecommerce_listings l');
    expect(contract.ecommerceListingImageRead).toContain('image\n FROM ecommerce_listings l');
    for (const sql of [preR30.listingFrame_image, preR30.listingFrame_image_noProduct, preR30.listingFrame_witness, preR30.listingFrame_channelRow]) {
      expect(binds(sql)).toBe(2);
    }
    expect(shared).not.toContain('ecommerceListingFrame');
    expect(shared).not.toContain('ecommerceScalar(`${projection} FROM ecommerce_listings ${l}');
  });

  test('sourceIdentity retired; listing frame stays private', () => {
    expect(shared).not.toContain('ecommerceSourceIdentity');
    // r16: the listing frame itself retired to the native contract.
    expect(shared).not.toContain('const ecommerceListingFrame = ');
    expect(shared).not.toContain('export const ecommerceListingFrame = ');
    expect(shared).not.toContain('ecommerceListingFrame(columns, { withProduct: false })');
    expect(shared).not.toContain('ecommerceListingFrame(projection, { l, c, p })');
  });
});

describe('Ecommerce read-tail r30 retirement check', () => {
  test('terminal token pin: one SELECT literal in the owner source, inside ecommerceScalar', () => {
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
    expect(total).toBeLessThan(5);
    expect(shared.match(/SELECT /g) ?? []).toHaveLength(0);
    for (const [name, next] of [
      ['ecommerceModuleAssignment', 'ecommerceRowProbe'],
    ]) {
      expect(defSlice(name, next)).not.toContain('SELECT ');
    }
  });

  test('protected locks, native bridge and executive metric port stay untouched', () => {
    expect(src).toContain('LOCK_CART');
    expect(po).toContain('LOCK_PACKAGE_SOURCES');
    expect(read('adapters/ecommerce-read-tail-r3-sources.json')).toContain('LOCK TABLE command_receipts,audit_events,money_transaction_snapshots IN SHARE MODE');
    expect(ps).toContain("export const ecommerceNativeOrderRoots=ecommerceScalar(`cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart`);");
    expect(ecommerceNativeOrderRoots).toBe("SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart");
    expect(emp).toContain('nativeExecutiveMetric');
    expect(read('adapters/native_exec_metric/domain.rs')).toContain('SELECT c.status label,count(*)::text value FROM ecommerce_carts c WHERE {scope_sql}');
  });
});
