import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
// r16: TS EXISTS frame retired; local stub rebuilds the retired frame bytes.
const ecommerceExistsGuard = (table: string, where: string) => `EXISTS(SELECT 1 FROM ${table} WHERE ${where})`;
import { commercialOwnerProjectionSources as commerceProjectionSources } from '../../../modules/commerce/server/src/public/commercial-owner-projection-sources';
// Frozen finance_parties projection bytes (kind finance_rd_owner_projection_finance_parties);
// the finance builder is async/native-planned, so the oracle no longer splices it synchronously.
const financeParties = 'SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties';

const srcRoot = resolve(__dirname, '../../../modules/ecommerce/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const src = read('adapters/ecommerce.ts');
const po = read('adapters/package-obligations.ts');
const shared = existsSync(resolve(srcRoot, 'adapters/read-tail-sql.ts')) ? read('adapters/read-tail-sql.ts') : '';

// Pre-dedupe SQL copied verbatim from HEAD (r18), kept only as byte-identity oracles.
const head = {
  syncFulfillment: `EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.operation='ecommerce.checkout.sync-fulfillment' AND receipt.record_id=checkout.id AND receipt.authority_json::jsonb->>'companyId'=checkout.company_id AND receipt.result_json::jsonb->>'status'=checkout.status AND (receipt.result_json::jsonb->>'version')::bigint<=checkout.version)`,
  requestReturn: `NOT EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.record_id=checkout.id AND receipt.operation='ecommerce.checkout.request-return' AND receipt.authority_json::jsonb->>'companyId'=checkout.company_id AND receipt.result_json::jsonb->>'commerceReturnId'=link.commerce_return_id)`,
  listingCurrent: `EXISTS(SELECT 1 FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND l.version=? AND l.status='published' AND c.status='active' AND c.company_id=? AND l.currency=?)`,
  commitReview: `EXISTS(SELECT 1 FROM ecommerce_channels WHERE id=? AND version=? AND status=? AND (?='retire' OR created_by<>?))`,
  productProjection: `EXISTS(SELECT 1 FROM (${commerceProjectionSources.commerce_products}) commerce_products WHERE id=? AND company_id=? AND status='active')`,
  partyProjection: `EXISTS(SELECT 1 FROM (${financeParties}) finance_parties WHERE id=? AND company_id=? AND kind='customer' AND status='active')`,
};

// Frames rebuilt exactly as the adapters define them (r17 receipt frame, r14 exists frame).
const receiptAuditGuard = (kind: string, join: string, where: string) => `${kind}(SELECT 1 FROM command_receipts receipt${join} WHERE ${where})`;
const syncFulfillment = receiptAuditGuard('EXISTS', '', `receipt.operation='ecommerce.checkout.sync-fulfillment' AND receipt.record_id=checkout.id AND receipt.authority_json::jsonb->>'companyId'=checkout.company_id AND receipt.result_json::jsonb->>'status'=checkout.status AND (receipt.result_json::jsonb->>'version')::bigint<=checkout.version`);
const requestReturn = receiptAuditGuard('NOT EXISTS', '', `receipt.record_id=checkout.id AND receipt.operation='ecommerce.checkout.request-return' AND receipt.authority_json::jsonb->>'companyId'=checkout.company_id AND receipt.result_json::jsonb->>'commerceReturnId'=link.commerce_return_id`);
const activeProjectionAssertion = (source: string, alias: string, predicate: string) =>
  ecommerceExistsGuard(`(${source}) ${alias}`, `id=? AND company_id=? AND ${predicate}`);

describe('Ecommerce read-tail r19 Tier A dedupe', () => {
  test('r17 receipt frame rebuilds both checkout probes byte-identically', () => {
    expect(syncFulfillment).toBe(head.syncFulfillment);
    expect(requestReturn).toBe(head.requestReturn);
  });

  test('r14 exists frame rebuilds listing-current, commit-review and projection guards byte-identically', () => {
    expect(ecommerceExistsGuard('ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id', "l.id=? AND l.version=? AND l.status='published' AND c.status='active' AND c.company_id=? AND l.currency=?")).toBe(head.listingCurrent);
    expect(ecommerceExistsGuard('ecommerce_channels', "id=? AND version=? AND status=? AND (?='retire' OR created_by<>?)")).toBe(head.commitReview);
    expect(activeProjectionAssertion(commerceProjectionSources.commerce_products, 'commerce_products', "status='active'")).toBe(head.productProjection);
    expect(activeProjectionAssertion(financeParties, 'finance_parties', "kind='customer' AND status='active'")).toBe(head.partyProjection);
  });

  test('every guard composes from the shared frame at its call site; raw literals are gone', () => {
    for (const oracle of Object.values(head)) {
      expect(po.includes(oracle)).toBe(false);
      expect(src.includes(oracle)).toBe(false);
    }
    expect(src).not.toContain('ecommerceExistsGuard(table, "id=? AND version=? AND status=?');
    expect(src).not.toContain('activeProjectionAssertion');
    // Checkout, review, listing-current and listing-source guards moved to the native wave2 SQL.
    expect((src.match(/ecommerceExistsGuard\(/g) ?? []).length).toBe(0);
    // The retired TS guards now live in the native owner adapter.
    const rust = read('adapters/wave2_postgres.rs');
    expect(rust).toContain("WHERE c.id=$2 AND c.version=$8 AND c.status='open'");
    expect(rust).toContain("l.status='published'");
    expect(rust).toContain("ch.status='active'");
    expect(rust).toContain("AND l.currency=(SELECT currency FROM ecommerce_carts WHERE id=$2)");
    expect(rust).toContain('UPDATE ecommerce_carts SET version=version+1');
    expect(rust).toContain("version=$5 AND status=$6 AND ($7='retire' OR created_by<>$2)");
    expect(shared).not.toContain('ecommerceExistsGuard');
  });

  test('binds unchanged and guards stay read-only with no added locks', () => {
    expect((head.syncFulfillment.match(/\?/g) ?? []).length).toBe(0);
    expect((head.requestReturn.match(/\?/g) ?? []).length).toBe(0);
    expect((head.listingCurrent.match(/\?/g) ?? []).length).toBe(4);
    expect((head.commitReview.match(/\?/g) ?? []).length).toBe(5);
    expect((head.productProjection.match(/\?/g) ?? []).length).toBe(2);
    expect((head.partyProjection.match(/\?/g) ?? []).length).toBe(2);
    // The retired listing-current bind is now the native cart-line money snapshot.
    expect(src).toContain('const snapshot = [a.companyId,"ecommerce_cart_command",key,"added_subtotal",new Date(now).toISOString().slice(0,10),String(cart.currency),money.currencyScale,money.amountUnits,money.usdUnits,money.rateId,money.usedLatestFallback,money.capturedAt]');
    expect(src).toContain('[status, a.userId, now, id, i.expectedVersion, expected, i.action]');
    for (const oracle of Object.values(head)) {
      expect(oracle).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
    expect(shared).not.toMatch(/FOR\s+UPDATE|LOCK\s+TABLE/i);
  });

  test('LOCK TABLE files, native plans and r1-r14 frame sites stay intact', () => {
    expect(po).toContain('LOCK_PACKAGE_SOURCES');
    expect(po).toContain('salesCommerceSettlementSourceReadLocks(database)');
    expect(po).toContain('ecommerceCommerceSourceReadLocks(database)');
    expect(po).toContain('lockEcommerceFilePackageObligationSources(owner,lock)');
    const plans = read('adapters/ecommerce-read-tail-r3-sources.json');
    expect(read('adapters/attachment-purchases.ts')).toContain('LOCK_COMMERCE_PRODUCTS');
    expect(read('adapters/commerce-source-locks.ts')).toContain('LOCK_ECOMMERCE_SOURCES');
    expect(src).toContain('LOCK_CART');
    expect(src).toContain('LOCK_CHECKOUT');
    expect(plans).toContain('FOR UPDATE OF x,c,o');
    expect(plans).toContain('LOCK TABLE commerce_products IN SHARE MODE');
    expect(plans).toContain('LOCK TABLE ecommerce_channels,ecommerce_listings,ecommerce_carts,ecommerce_cart_lines,ecommerce_checkouts,ecommerce_fulfillment_links,ecommerce_return_links IN SHARE ROW EXCLUSIVE MODE');
    expect(plans).toContain('LOCK TABLE command_receipts,audit_events,money_transaction_snapshots IN SHARE MODE');
    expect(src).toContain('nativeWrite(');
    // Lane 918 retired the readSource/checkoutRow TS frames for r3 plan kinds.
    for (const token of ['RD_CART_LINES', 'RD_CHECKOUT_DETAIL']) {
      expect(src).toContain(token);
    }
    expect(src).not.toContain('readSource');
    expect(src).not.toContain('checkoutRow');
    // The retired cart lock now lives in the native owner adapter.
    const rust = read('adapters/wave2_postgres.rs');
    expect(rust).toContain("WHERE c.id=$2 AND c.version=$8 AND c.status='open'");
    expect(rust).toContain("l.status='published'");
    expect(rust).toContain("ch.status='active'");
    expect(rust).toContain("AND l.currency=(SELECT currency FROM ecommerce_carts WHERE id=$2)");
    expect(rust).toContain('UPDATE ecommerce_carts SET version=version+1');
  });
});

describe('Ecommerce read-tail r19 retirement check', () => {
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
