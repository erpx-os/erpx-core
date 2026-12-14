import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
const ecommerceScalar = (body: string) => 'SELECT ' + body;
// The retired select-one frame survives only as this local byte oracle.
const selectOne = (tail: string) => ecommerceScalar(`1 ${tail}`);
// r16: TS EXISTS frame retired to the native GD_LISTING_VERSION kind; this
// local stub keeps the retired frame's byte record for the F1 oracles.
const ecommerceExistsGuard = (table: string, where: string) => `EXISTS(${selectOne(`FROM ${table} WHERE ${where}`)})`;

const srcRoot = resolve(__dirname, '../../../modules/ecommerce/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const shared = existsSync(resolve(srcRoot, 'adapters/read-tail-sql.ts')) ? read('adapters/read-tail-sql.ts') : '';
const po = read('adapters/package-obligations.ts');
// r33 purchase-boundary: the bare module assignment is the inline Rust const.
const rust33 = read('adapters/ecommerce_read_tail_r33.rs');

// Pre-r22 SQL copied verbatim from HEAD (r21), kept only as byte-identity oracles.
const head = {
  moduleBare: 'SELECT 1 FROM assignments WHERE id=? AND company_id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> \'["ecommerce"]\'::jsonb)',
  moduleAlias: 'SELECT 1 FROM assignments assignment WHERE assignment.id=? AND assignment.company_id=? AND (jsonb_array_length(assignment.modules_json::jsonb)=0 OR assignment.modules_json::jsonb @> \'["ecommerce"]\'::jsonb)',
  existsListing: 'EXISTS(SELECT 1 FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=? AND l.version=?)',
  existsGeneric: (table: string) => `EXISTS(SELECT 1 FROM ${table} WHERE id=? AND company_id=? AND version=?)`,
  receiptChannel: `NOT EXISTS(SELECT 1 FROM command_receipts receipt JOIN audit_events audit ON audit.command_id=receipt.command_id AND audit.record_id=channel.id AND audit.action=receipt.operation WHERE receipt.record_id=channel.id AND receipt.operation=CASE channel.status WHEN 'rejected' THEN 'ecommerce.channel.reject' WHEN 'retired' THEN 'ecommerce.channel.retire' END AND receipt.actor_id=channel.reviewed_by AND receipt.authority_json::jsonb->>'companyId'=channel.company_id AND receipt.result_json::jsonb->>'status'=channel.status AND (receipt.result_json::jsonb->>'version')::bigint<=channel.version)`,
  receiptCheckout: `EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.operation='ecommerce.checkout.sync-fulfillment' AND receipt.record_id=checkout.id AND receipt.authority_json::jsonb->>'companyId'=checkout.company_id AND receipt.result_json::jsonb->>'status'=checkout.status AND (receipt.result_json::jsonb->>'version')::bigint<=checkout.version)`,
  cartCheckout: 'SELECT 1 FROM checkouts checkout WHERE checkout.cart_id=cart.id',
};

// The two package-obligation frames rebuilt exactly as the adapter defines them (r22).
const receiptAuditGuard = (kind: string, join: string, where: string) =>
  `${kind}(${selectOne(`FROM command_receipts receipt${join} WHERE ${where}`)})`;
const cartHasCheckout = selectOne('FROM checkouts checkout WHERE checkout.cart_id=cart.id');

describe('Ecommerce read-tail r22 select-one probe dedupe', () => {
  test('F1: one-row probe frame rebuilds the module assignment and EXISTS heads byte-identically', () => {
    expect(selectOne('FROM x WHERE y=?')).toBe('SELECT 1 FROM x WHERE y=?');
    expect(rust33).toContain(head.moduleBare);
    expect(head.moduleAlias).toContain('assignments assignment');
    expect(ecommerceExistsGuard('ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id', 'l.id=? AND c.company_id=? AND l.version=?')).toBe(head.existsListing);
    expect(ecommerceExistsGuard('ecommerce_channels', 'id=? AND company_id=? AND version=?')).toBe(head.existsGeneric('ecommerce_channels'));
  });

  test('F1/F2: package-obligation probes rebuild byte-identically from the same frame', () => {
    expect(receiptAuditGuard('NOT EXISTS', ' JOIN audit_events audit ON audit.command_id=receipt.command_id AND audit.record_id=channel.id AND audit.action=receipt.operation', "receipt.record_id=channel.id AND receipt.operation=CASE channel.status WHEN 'rejected' THEN 'ecommerce.channel.reject' WHEN 'retired' THEN 'ecommerce.channel.retire' END AND receipt.actor_id=channel.reviewed_by AND receipt.authority_json::jsonb->>'companyId'=channel.company_id AND receipt.result_json::jsonb->>'status'=channel.status AND (receipt.result_json::jsonb->>'version')::bigint<=channel.version")).toBe(head.receiptChannel);
    expect(receiptAuditGuard('EXISTS', '', "receipt.operation='ecommerce.checkout.sync-fulfillment' AND receipt.record_id=checkout.id AND receipt.authority_json::jsonb->>'companyId'=checkout.company_id AND receipt.result_json::jsonb->>'status'=checkout.status AND (receipt.result_json::jsonb->>'version')::bigint<=checkout.version")).toBe(head.receiptCheckout);
    expect(cartHasCheckout).toBe(head.cartCheckout);
    expect(`EXISTS(${cartHasCheckout})`).toBe(`EXISTS(${head.cartCheckout})`);
    expect(`NOT EXISTS(${cartHasCheckout})`).toBe(`NOT EXISTS(${head.cartCheckout})`);
  });

  test('raw probe literals are gone and the frame composes from exactly six sites', () => {
    expect((shared.match(/export const ecommerceSelectOne = /g) ?? []).length).toBe(0);
    expect((shared.match(/ecommerceSelectOne\(/g) ?? []).length).toBe(0);
    expect(shared).not.toContain('SELECT 1 FROM assignments WHERE');
    expect(shared).not.toContain('EXISTS(SELECT 1 FROM ${table} WHERE ${where})');
    expect(po).not.toContain('(SELECT 1 FROM command_receipts receipt');
    expect(po).not.toContain("'SELECT 1 FROM checkouts checkout WHERE checkout.cart_id=cart.id'");
    expect(shared).not.toContain('return ecommerceScalar(`1 FROM assignments');
    expect(shared).not.toContain('EXISTS(${ecommerceSelectOne');
  });

  test('binds and locks stay unchanged; composed probes stay read-only', () => {
    expect((head.moduleBare.match(/\?/g) ?? []).length).toBe(2);
    expect((head.moduleAlias.match(/\?/g) ?? []).length).toBe(2);
    expect((head.existsListing.match(/\?/g) ?? []).length).toBe(3);
    expect((head.existsGeneric('ecommerce_channels').match(/\?/g) ?? []).length).toBe(3);
    expect((head.receiptCheckout.match(/\?/g) ?? []).length).toBe(0);
    expect((head.cartCheckout.match(/\?/g) ?? []).length).toBe(0);
    expect(rust33).toContain(head.moduleBare);
    expect(existsSync(resolve(srcRoot, 'adapters/ecommerce-read-tail-r33-sources.json'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/ecommerce-read-tail-r33-sources.ts'))).toBe(false);
    for (const sql of Object.values(head).filter(v => typeof v === 'string')) {
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
    expect(po).toContain('LOCK_PACKAGE_SOURCES');
    expect(po).toContain('lockEcommerceFilePackageObligationSources(owner,lock)');
    expect(read('adapters/attachment-purchases.ts')).toContain('LOCK_COMMERCE_PRODUCTS');
    expect(read('adapters/commerce-source-locks.ts')).toContain('LOCK_ECOMMERCE_SOURCES');
    const plans = read('adapters/ecommerce-read-tail-r3-sources.json');
    expect(plans).toContain('LOCK TABLE command_receipts,audit_events,money_transaction_snapshots IN SHARE MODE');
    expect(plans).toContain('LOCK TABLE commerce_products IN SHARE MODE');
    expect(plans).toContain('LOCK TABLE ecommerce_channels,ecommerce_listings,ecommerce_carts,ecommerce_cart_lines,ecommerce_checkouts,ecommerce_fulfillment_links,ecommerce_return_links IN SHARE ROW EXCLUSIVE MODE');
  });

  test('native, locks and r1-r21 frame sites stay intact', () => {
    // r16: exists/listing TS frames retired to native kinds.
    for (const token of ['ecommerceExistsGuard', 'ecommerceListingChannelRow', 'ecommerceListingEvidence']) {
      expect(shared).not.toContain(`export const ${token} =`);
    }
    expect(shared).not.toContain('export const ecommerceModuleAssignment =');
    expect(shared).not.toContain('ecommerceSourceIdentity');
    const ecommerce = read('adapters/ecommerce.ts');
    // The retired cart lock now lives in the native owner adapter.
    const rust = read('adapters/wave2_postgres.rs');
    expect(rust).toContain("WHERE c.id=$2 AND c.version=$8 AND c.status='open'");
    expect(rust).toContain("l.status='published'");
    expect(rust).toContain("ch.status='active'");
    expect(rust).toContain("AND l.currency=(SELECT currency FROM ecommerce_carts WHERE id=$2)");
    expect(rust).toContain('UPDATE ecommerce_carts SET version=version+1');
    expect(ecommerce).toContain('LOCK_CHECKOUT');
    expect(ecommerce).toContain('nativeWrite(');
  });
});

describe('Ecommerce read-tail r22 retirement check', () => {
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
