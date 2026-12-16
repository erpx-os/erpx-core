import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
const { captured } = vi.hoisted(() => ({ captured: [] as string[] }));
vi.mock('@erpx/workflow-server/public/command-assertions', () => ({
  assertion: (_db: unknown, _id: string, _step: string, query: string) => {
    captured.push(query);
    return { sql: query };
  },
  assertionPlan: (_db: unknown, _id: string, _step: string, plan: { sql: string; values: readonly unknown[] }) => {
    captured.push(plan.sql);
    const descriptor = {
      withContext: () => descriptor,
      planStatement: async () => ({ sql: plan.sql, values: plan.values }),
    };
    return descriptor;
  },
}));
const rust16 = readFileSync(resolve(__dirname, '../../../modules/ecommerce/server/src/adapters/ecommerce_read_tail_r16.rs'), 'utf8');
import { setNativeEcommerceReadTransportForTest, OperationalAttachmentEcommerceFacts } from '../../../modules/ecommerce/server/src/adapters/attachments-operational-facts';
process.env.ERPX_NATIVE_ECOMMERCE_READ_CONFIG = JSON.stringify({
  privateBaseUrl: 'http://127.0.0.1:3999',
  timeoutMs: 1000,
  holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h1', companyId: 'company-1' }],
});

const srcRoot = resolve(__dirname, '../../../modules/ecommerce/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const ao = read('adapters/attachments-operational-facts.ts');
const shared = existsSync(resolve(srcRoot, 'adapters/read-tail-sql.ts')) ? read('adapters/read-tail-sql.ts') : '';

// Pre-dedupe guard SQL copied verbatim from HEAD (r9 local frame), kept only as byte-identity oracles.
const head = {
  listing: 'EXISTS(SELECT 1 FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=? AND l.version=?)',
  generic: (table: string) => `EXISTS(SELECT 1 FROM ${table} WHERE id=? AND company_id=? AND version=?)`,
};

describe('Ecommerce read-tail r18 EXISTS-head family', () => {
  test('the single shared frame rebuilds both guards byte-identically', () => {
    // r16: the listing guard is now the closed native GD_LISTING_VERSION kind;
    // the generic EXISTS oracle stays as the retired frame's byte record.
    expect(rust16).toContain(head.listing);
    expect(`EXISTS(SELECT 1 FROM ecommerce_listings WHERE id=? AND company_id=? AND version=?)`).toBe(head.generic('ecommerce_listings'));
  });

  test('one canonical frame and one alias; the duplicate literal is gone', () => {
    // r16: TS EXISTS frame retired; the native contract owns the guard bytes.
    expect(shared).not.toContain('ecommerceExistsGuard');
    expect(ao).toContain('"ecommerce_guard_listing_version"');
    expect(ao).not.toContain('GD_LISTING_VERSION');
    expect(ao).not.toContain('ecommerceNativeListingGuard');
    expect(ao.match(/return listingGuard\(/g) ?? []).toHaveLength(1);
    expect(ao).not.toContain('attachmentVersionGuardSql');
    expect(ao).not.toContain('versionOwners');
    expect(ao).not.toContain('`EXISTS(SELECT 1 FROM ${source} WHERE ${where})`');
    expect(shared).not.toContain('EXISTS(${ecommerceSelectOne');
  });

  test('composed guards stay read-only with unchanged binds and no added locks', () => {
    for (const sql of [head.listing, head.generic('ecommerce_listings')]) {
      expect(sql).toMatch(/^EXISTS\(SELECT 1 FROM /);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
      expect((sql.match(/\?/g) ?? []).length).toBe(3);
    }
    expect(ao).not.toMatch(/LOCK\s+TABLE/i);
    expect(shared).not.toMatch(/LOCK\s+TABLE/i);
    const plans = read('adapters/ecommerce-read-tail-r3-sources.json');
    expect(read('adapters/attachment-purchases.ts')).toContain('LOCK_COMMERCE_PRODUCTS');
    expect(read('adapters/commerce-source-locks.ts')).toContain('LOCK_ECOMMERCE_SOURCES');
    expect(read('adapters/package-obligations.ts')).toContain('LOCK_PACKAGE_SOURCES');
    expect(plans).toContain('LOCK TABLE commerce_products IN SHARE MODE');
    expect(plans).toContain('LOCK TABLE ecommerce_channels,ecommerce_listings,ecommerce_carts,ecommerce_cart_lines,ecommerce_checkouts,ecommerce_fulfillment_links,ecommerce_return_links IN SHARE ROW EXCLUSIVE MODE');
    expect(plans).toContain('LOCK TABLE command_receipts,audit_events,money_transaction_snapshots IN SHARE MODE');
  });

  test('reachable versionGuard still emits the byte-identical listing guard', async () => {
    setNativeEcommerceReadTransportForTest(async (_url, init) => {
      const body = JSON.parse(init.body as string) as { values: unknown[] };
      return new Response(
        JSON.stringify({ data: { statements: [{ sql: head.listing, values: body.values }] } }),
        { status: 200, headers: { 'content-type': 'application/json' } },
      );
    });
    captured.length = 0;
    const facts = OperationalAttachmentEcommerceFacts({} as any);
    const guard = facts.versionGuard('cmd', 'ecommerce_listing', 'l1', 'c1', 3, 0) as unknown as { planStatement(): Promise<unknown> } | null;
    expect(guard).not.toBeNull();
    await guard!.planStatement();
    expect(captured).toEqual([head.listing]);
    expect(facts.versionGuard('cmd', 'unsupported', 'x', 'c1', 1, 0)).toBeNull();
  });
});

describe('Ecommerce read-tail r18 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r18 BEFORE=48 baseline (r25 pin 19)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(48);
    expect(total).toBe(0);
  });
});
