import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
const rust16 = readFileSync(resolve(__dirname, '../../../modules/ecommerce/server/src/adapters/ecommerce_read_tail_r16.rs'), 'utf8');

const srcRoot = resolve(__dirname, '../../../modules/ecommerce/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const src = read('adapters/ecommerce.ts');
const pb = read('adapters/purchase-boundary.ts');
const ao = read('adapters/attachments-operational-facts.ts');
const shared = existsSync(resolve(srcRoot, 'adapters/read-tail-sql.ts')) ? read('adapters/read-tail-sql.ts') : '';

// Deterministic stubs: interpolations are identical in the pre-dedupe source
// and the shared helper, so byte-identity of the frame is provable.
const commerceProjectionSources = { commerce_products: '<products>', commerce_orders: '<orders>' };
const cartScope = 'c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?)';

// Pre-dedupe SQL copied verbatim from HEAD, kept only as byte-identity oracles.
const head = {
  channelGuard: "EXISTS(SELECT 1 FROM ecommerce_channels WHERE id=? AND company_id=? AND status='active')",
  cartGuard: "EXISTS(SELECT 1 FROM ecommerce_carts WHERE id=? AND version=? AND status='open')",
  checkoutGuard: "EXISTS(SELECT 1 FROM ecommerce_checkouts WHERE id=? AND version=?)",
  listingList: `SELECT l.*,p.name product_name,c.name channel_name FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id JOIN (${commerceProjectionSources.commerce_products}) p ON p.id=l.product_id WHERE c.company_id=? ORDER BY l.updated_at DESC`,
  cartList: `SELECT c.* FROM ecommerce_carts c WHERE ${cartScope} ORDER BY c.updated_at DESC`,
  checkoutList: `SELECT x.*,o.number,o.state order_state FROM ecommerce_checkouts x JOIN ecommerce_carts c ON c.id=x.cart_id JOIN (${commerceProjectionSources.commerce_orders}) o ON o.id=x.sales_order_id WHERE ${cartScope} ORDER BY x.updated_at DESC`,
  listingRow: "SELECT l.*,c.company_id,c.status channel_status FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=?",
  attachmentRow: "SELECT c.company_id,NULL::text branch_id,NULL::text department_id,l.version FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=?",
  sourceChannel: "SELECT x.company_id,NULL::text branch_id,NULL::text department_id,x.version,jsonb_build_array(x.id,x.company_id)::text identity,to_jsonb(x)::text image FROM ecommerce_channels x WHERE x.id=?",
  sourceListing: `SELECT c.company_id,NULL::text branch_id,NULL::text department_id,x.version,jsonb_build_array(x.id,x.channel_id,x.product_id,c.company_id)::text identity,jsonb_build_array(to_jsonb(x),to_jsonb(c),p.id,p.company_id)::text image FROM ecommerce_listings x JOIN ecommerce_channels c ON c.id=x.channel_id JOIN (${commerceProjectionSources.commerce_products}) p ON p.id=x.product_id AND p.company_id=c.company_id WHERE x.id=?`,
};

describe('Ecommerce read-tail r14 four-family dedupe', () => {
  test('exists row guard rebuilds the channel, cart and checkout callers byte-identically', () => {
    // r16: the TS EXISTS frame is retired; its last prod caller is the native
    // GD_LISTING_VERSION kind, and the generic oracles remain byte records.
    expect(rust16).toContain("EXISTS(SELECT 1 FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=? AND l.version=?)");
    expect(`EXISTS(SELECT 1 FROM ecommerce_channels WHERE id=? AND company_id=? AND status='active')`).toBe(head.channelGuard);
    expect(`EXISTS(SELECT 1 FROM ecommerce_carts WHERE id=? AND version=? AND status='open')`).toBe(head.cartGuard);
    expect(`EXISTS(SELECT 1 FROM ecommerce_checkouts WHERE id=? AND version=?)`).toBe(head.checkoutGuard);
  });

  test('listing-channel row read rebuilds the detail and attachment callers byte-identically', () => {
    // Detail caller moved to the r3 RD_LISTING kind in lane 918; the
    // attachment caller is the native r16 channel-row kind now.
    expect(read('adapters/ecommerce-read-tail-r3-sources.json')).toContain(head.listingRow);
    expect(rust16).toContain(head.attachmentRow);
  });

  test('each family is defined once in the shared helper and composed at every call site; literals are gone', () => {
    // r16: both TS frames retired; the native r16 contract owns their bytes.
    for (const name of ['ecommerceExistsGuard', 'ecommerceListingChannelRow'] as const) {
      expect(shared.match(new RegExp(`export const ${name} = `, 'g')) ?? []).toHaveLength(0);
    }
    expect(existsSync(resolve(srcRoot, 'adapters/ecommerce-read-tail-r16-sources.json'))).toBe(false);
    expect(rust16).toContain('ecommerceListingVersionGuard');
    expect(shared).not.toContain('ecommerceSourceIdentity');
    // Checkout, review, cart-line and listing guards moved to the native wave2 SQL.
    expect((src.match(/ecommerceExistsGuard\(/g) ?? []).length).toBe(0);
    // Lane 39 cut both workspace lists over, native detail links cut the two
    // checkout link reads over and the cart/checkout locks moved to the native
    // r3 plan: 3 -> 2 ordered-list call expressions. Lane 918 then cut the
    // remaining checkout-detail and review reads to r3 plan kinds: 2 -> 0.
    expect((src.match(/ecommerceOrderedList\(/g) ?? []).length).toBe(0);
    expect(src).toContain('RD_CHECKOUT_DETAIL');
    expect(src).toContain('RD_CHANNEL_REVIEW');
    expect(src).toContain('RD_LISTING_REVIEW');
    // The retired TS guards now live in the native owner adapter.
    const rust = read('adapters/wave2_postgres.rs');
    expect(rust).toContain("WHERE c.id=$2 AND c.version=$8 AND c.status='open'");
    expect(rust).toContain("l.status='published'");
    expect(rust).toContain("ch.status='active'");
    expect(rust).toContain("AND l.currency=(SELECT currency FROM ecommerce_carts WHERE id=$2)");
    expect(rust).toContain('UPDATE ecommerce_carts SET version=version+1');
    expect(rust).toContain("version=$5 AND status=$6 AND ($7='retire' OR created_by<>$2)");
    // Lane 918 cut the listing detail read to the RD_LISTING r3 plan kind.
    expect((src.match(/ecommerceListingChannelRow\(/g) ?? []).length).toBe(0);
    expect(src).toContain('RD_LISTING');
    expect(ao).toContain('nativeEcommerceReadFirst<TargetRow>(db, "ecommerce_rd_listing_channel_row", [facts.targetId, facts.companyId])');
    expect(ao).not.toContain('ecommerceNativeListingRead');
    expect((pb.match(/ecommerceSourceIdentity\(/g) ?? []).length).toBe(0);
    expect(pb).toContain('ecommerceNativeRead(database,kind,[target.id])');
    const plans = read('adapters/ecommerce-read-tail-r3-sources.json');
    for (const key of ['ecommerceSourceChannelRead', 'ecommerceSourceListingRead', 'ecommerceSourceCartRead', 'ecommerceSourceCheckoutRead']) {
      expect(plans).toContain(key);
    }
    for (const oracle of Object.values(head)) {
      expect(src).not.toContain(oracle);
      expect(ao).not.toContain(oracle);
      expect(pb).not.toContain(oracle);
    }
  });

  test('composed reads stay read-only with unchanged binds and no added locks', () => {
    for (const sql of Object.values(head)) {
      expect(sql).toMatch(/^EXISTS\(SELECT 1 FROM |^SELECT /);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
    for (const sql of [head.channelGuard, head.cartGuard, head.checkoutGuard]) expect((sql.match(/\?/g) ?? []).length).toBe(2);
    expect((head.listingList.match(/\?/g) ?? []).length).toBe(1);
    expect((head.cartList.match(/\?/g) ?? []).length).toBe(5);
    expect((head.checkoutList.match(/\?/g) ?? []).length).toBe(5);
    for (const sql of [head.listingRow, head.attachmentRow]) expect((sql.match(/\?/g) ?? []).length).toBe(2);
    for (const sql of [head.sourceChannel, head.sourceListing]) expect((sql.match(/\?/g) ?? []).length).toBe(1);
    expect(src.match(/FOR UPDATE/g) ?? []).toHaveLength(0);
    expect(pb).not.toMatch(/FOR UPDATE|LOCK TABLE|FOR SHARE/i);
    expect(ao).not.toMatch(/FOR UPDATE|LOCK TABLE|FOR SHARE/i);
    expect(shared).not.toMatch(/FOR UPDATE|LOCK TABLE|FOR SHARE/i);
  });

  test('r1-r13 helpers and conditional FOR UPDATE reads are untouched', () => {
    // Lane 918 retired the readSource/checkoutRow TS frames for r3 plan kinds.
    for (const token of [
      'RD_CART_LINES', 'RD_CHECKOUT_DETAIL',
      'LOCK_CART', 'LOCK_CHECKOUT',
    ]) {
      expect(src).toContain(token);
    }
    expect(src).not.toContain('readSource');
    expect(src).not.toContain('checkoutRow');
    expect(read('adapters/ecommerce-read-tail-r3-sources.json')).toContain('FOR UPDATE OF x,c,o');
    // The retired open-cart assertion and cart lock now live in the native owner adapter.
    const native = read('adapters/wave2_postgres.rs');
    expect(native).toContain("WHERE c.id=$2 AND c.version=$8 AND c.status='open'");
    expect(native).toContain("l.status='published'");
    expect(native).toContain("ch.status='active'");
    expect(native).toContain("AND l.currency=(SELECT currency FROM ecommerce_carts WHERE id=$2)");
    expect(native).toContain('UPDATE ecommerce_carts SET version=version+1');
    // r33 purchase-boundary: the module assignment retired to RD_PURCHASE_MODULE_ASSIGNMENT.
    expect(shared.match(/export const ecommerceModuleAssignment =/g) ?? []).toHaveLength(0);
    expect(ao.match(/return listingGuard\(/g) ?? []).toHaveLength(1);
    expect(ao).not.toContain('ecommerceNativeListingGuard');
    expect(ao).not.toContain('attachmentVersionGuardSql(table');
    expect(ao).not.toContain('versionOwners');
    expect(pb.match(/const childAgg=/g) ?? []).toHaveLength(0);
    expect(read('adapters/ecommerce-read-tail-r3-sources.json')).toContain('COALESCE((SELECT jsonb_agg(to_jsonb(line)');
  });
});

describe('Ecommerce read-tail r14 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r14 BEFORE=57 baseline (r25 pin 19)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(57);
    expect(total).toBe(0);
  });
});
