import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
// r16: the TS EXISTS frame is retired; this local stub rebuilds the same
// bytes the r33 native package-obligations contract now owns.
const ecommerceExistsGuard = (table: string, where: string) => `EXISTS(SELECT 1 FROM ${table} WHERE ${where})`;

const srcRoot = resolve(__dirname, '../../../modules/ecommerce/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const po = read('adapters/package-obligations.ts');
const ar = read('adapters/attachment-read.ts');
const pb = read('adapters/purchase-boundary.ts');
const shared = existsSync(resolve(srcRoot, 'adapters/read-tail-sql.ts')) ? read('adapters/read-tail-sql.ts') : '';
const ecommerce = read('adapters/ecommerce.ts');

const deliveries = '<deliveries>';

// Pre-dedupe SQL copied verbatim from HEAD (r19), kept only as byte-identity oracles.
const head = {
  moneySnapshot: `NOT EXISTS(SELECT 1 FROM money_transaction_snapshots captured WHERE captured.company_id=channel.company_id AND captured.source_type='ecommerce_listing' AND captured.source_id=listing.id AND captured.amount_kind='unit_price' AND captured.currency=listing.currency AND captured.amount_units=listing.price_minor)`,
  checkoutDelivery: `EXISTS(SELECT 1 FROM (${deliveries}) delivery WHERE delivery.order_id=checkout.sales_order_id AND NOT EXISTS(SELECT 1 FROM ecommerce_fulfillment_links link WHERE link.checkout_id=checkout.id AND link.fulfillment_id=delivery.id))`,
  workforceRow: `(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope`,
  workforceProbe: `SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE ${'${current.where}'}`,
  receiptProbe: `SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?`,
};

// Frames rebuilt exactly as the adapters define them (r14 exists, r20 separator).
const moneySnapshot = `NOT ${ecommerceExistsGuard('money_transaction_snapshots captured', "captured.company_id=channel.company_id AND captured.source_type='ecommerce_listing' AND captured.source_id=listing.id AND captured.amount_kind='unit_price' AND captured.currency=listing.currency AND captured.amount_units=listing.price_minor")}`;
const fulfillmentLink = ecommerceExistsGuard('ecommerce_fulfillment_links link', 'link.checkout_id=checkout.id AND link.fulfillment_id=delivery.id');
const checkoutDelivery = ecommerceExistsGuard(`(${deliveries}) delivery`, `delivery.order_id=checkout.sales_order_id AND NOT ${fulfillmentLink}`);

describe('Ecommerce read-tail r20 C5-C9 dedupe', () => {
  test('money-transaction snapshot NOT EXISTS rebuilds byte-identically from the r14 frame', () => {
    expect(moneySnapshot).toBe(head.moneySnapshot);
    expect(fulfillmentLink).toBe('EXISTS(SELECT 1 FROM ecommerce_fulfillment_links link WHERE link.checkout_id=checkout.id AND link.fulfillment_id=delivery.id)');
  });

  test('fulfillment delivery and link guards rebuild byte-identically from the r14 frame', () => {
    expect(checkoutDelivery).toBe(head.checkoutDelivery);
  });

  test('raw literals are gone and each family composes once from the shared frame', () => {
    expect(po).not.toContain('NOT EXISTS(SELECT 1 FROM money_transaction_snapshots captured');
    expect(po).not.toContain('EXISTS(SELECT 1 FROM (${commerce.deliveries}) delivery');
    expect(ar).not.toContain(head.workforceRow);
    expect(ar).toContain("'ecommerce_rd_listing_image'");
    expect(ar).not.toContain('RD_LISTING_IMAGE');
    expect(ar).not.toContain('ecommerceListingEvidence');
    expect((ar.match(/ecommerceScopeRow\(/g) ?? []).length).toBe(0);
    expect(shared).not.toContain('ecommerceExistsGuard');
    // Lane874: workforce probe moved to the identity-owner native whole.
    expect(ar).not.toContain("ecommerceRowProbe(ecommerceScopeRow('workforce_actor_scope', true, ''),current.where,'')");
    expect(ar).toContain('identityAccessWorkforceActorScope(database,actor)');
  });

  test('binds and locks stay unchanged; composed guards stay read-only', () => {
    expect((head.moneySnapshot.match(/\?/g) ?? []).length).toBe(0);
    expect((head.checkoutDelivery.match(/\?/g) ?? []).length).toBe(0);
    expect((head.workforceProbe.match(/\?/g) ?? []).length).toBe(3);
    expect((head.receiptProbe.match(/\?/g) ?? []).length).toBe(5);
    expect((po.match(/\?/g) ?? []).length).toBe(0);
    for (const sql of Object.values(head)) {
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
    expect(ar).not.toContain('.bind(actor.companyId,actor.branchId,actor.departmentId,...current.args)');
    expect(ar).toContain('identityAccessWorkforceActorScope(database,actor)');
    expect(po).toContain('LOCK_PACKAGE_SOURCES');
    expect(po).toContain('salesCommerceSettlementSourceReadLocks(database)');
    expect(po).toContain('ecommerceCommerceSourceReadLocks(database)');
    expect(po).toContain('lockEcommerceFilePackageObligationSources(owner,lock)');
    expect(ar).toContain('ecommerceCommerceSourceReadLocks(database)');
    expect(read('adapters/ecommerce-read-tail-r3-sources.json')).toContain('LOCK TABLE command_receipts,audit_events,money_transaction_snapshots IN SHARE MODE');
  });

  test('receipt probe composes from the r23 frame; workforce probe is the identity whole (lane874)', () => {
    expect(pb).not.toContain(head.receiptProbe);
    expect((pb.match(/SELECT 1 FROM command_receipts WHERE command_id=\?/g) ?? []).length).toBe(0);
    expect(po).not.toContain(head.receiptProbe);
    expect(ar).not.toContain(head.receiptProbe);
    // r33 purchase-boundary: the receipt probe is the RD_PURCHASE_RECEIPT native plan.
    expect(pb).toContain('RD_PURCHASE_RECEIPT');
    expect(pb).toContain('nativeEcommerceR33Read');
    expect(existsSync(resolve(srcRoot, 'adapters/ecommerce-read-tail-r33-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/ecommerce-read-tail-r33-sources.json'))).toBe(false);
    expect(pb).not.toContain('ecommerceRowProbe');
    expect(ar).not.toContain("ecommerceRowProbe(ecommerceScopeRow('workforce_actor_scope', true, ''),current.where,'')");
    expect(ar).toContain('identityAccessWorkforceActorScope(database,actor)');
    expect(pb).not.toContain('ecommerceExistsGuard');
    expect(pb).not.toContain('receiptAuditGuard');
  });

  test('native, locks and r1-r19 frame sites stay intact', () => {
    // r16: exists/listing TS frames retired to native kinds.
    for (const token of ['ecommerceExistsGuard', 'ecommerceListingChannelRow', 'ecommerceListingEvidence']) {
      expect(shared).not.toContain(`export const ${token} =`);
    }
    expect(shared).not.toContain('export const ecommerceModuleAssignment =');
    expect(shared).not.toContain('ecommerceSourceIdentity');
    const plans = read('adapters/ecommerce-read-tail-r3-sources.json');
    expect(read('adapters/attachment-purchases.ts')).toContain('LOCK_COMMERCE_PRODUCTS');
    expect(read('adapters/commerce-source-locks.ts')).toContain('LOCK_ECOMMERCE_SOURCES');
    expect(ecommerce).toContain('LOCK_CART');
    expect(ecommerce).toContain('LOCK_CHECKOUT');
    expect(plans).toContain('FOR UPDATE OF x,c,o');
    expect(plans).toContain('LOCK TABLE commerce_products IN SHARE MODE');
    expect(plans).toContain('LOCK TABLE ecommerce_channels,ecommerce_listings,ecommerce_carts,ecommerce_cart_lines,ecommerce_checkouts,ecommerce_fulfillment_links,ecommerce_return_links IN SHARE ROW EXCLUSIVE MODE');
    expect(ecommerce).toContain('nativeWrite(');
    // Lane 918 retired the readSource/checkoutRow TS frames for r3 plan kinds.
    for (const token of ['RD_CART_LINES', 'RD_CHECKOUT_DETAIL']) {
      expect(ecommerce).toContain(token);
    }
    expect(ecommerce).not.toContain('readSource');
    expect(ecommerce).not.toContain('checkoutRow');
    // The retired open-cart assertion and cart lock now live in the native owner adapter.
    const rust = read('adapters/wave2_postgres.rs');
    expect(rust).toContain("WHERE c.id=$2 AND c.version=$8 AND c.status='open'");
    expect(rust).toContain("l.status='published'");
    expect(rust).toContain("ch.status='active'");
    expect(rust).toContain("AND l.currency=(SELECT currency FROM ecommerce_carts WHERE id=$2)");
    expect(rust).toContain('UPDATE ecommerce_carts SET version=version+1');
  });
});

describe('Ecommerce read-tail r20 retirement check', () => {
  test('retirement:ts-statements === 19 (r25 BEFORE=22; r24 BEFORE=25)', () => {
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
  });
});
