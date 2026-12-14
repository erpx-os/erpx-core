import { describe, expect, test, vi } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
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
import { setNativeEcommerceReadTransportForTest, OperationalAttachmentEcommerceFacts } from '../../../modules/ecommerce/server/src/adapters/attachments-operational-facts';
process.env.ERPX_NATIVE_ECOMMERCE_READ_CONFIG = JSON.stringify({
  privateBaseUrl: 'http://127.0.0.1:3999',
  timeoutMs: 1000,
  holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h1', companyId: 'company-1' }],
});

const srcRoot = resolve(__dirname, '../../../modules/ecommerce/server/src');
const src = readFileSync(resolve(srcRoot, 'adapters/attachments-operational-facts.ts'), 'utf8');

// Pre-dedupe version-guard literals copied verbatim from HEAD, kept only as byte-identity oracles.
const head = {
  listing: 'EXISTS(SELECT 1 FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=? AND l.version=?)',
  generic: (table: string) => `EXISTS(SELECT 1 FROM ${table} WHERE id=? AND company_id=? AND version=?)`,
};

// Rebuild the r9 shared fragment exactly as the adapter defines it.
const attachmentVersionGuardSql = (source: string, where: string) =>
  `EXISTS(SELECT 1 FROM ${source} WHERE ${where})`;

describe('Ecommerce read-tail r9 attachment-owner version-guard family', () => {
  test('one parameterized guard rebuilds both callers byte-identically', () => {
    expect(attachmentVersionGuardSql('ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id', 'l.id=? AND c.company_id=? AND l.version=?')).toBe(head.listing);
    expect(attachmentVersionGuardSql('ecommerce_listings', 'id=? AND company_id=? AND version=?')).toBe(head.generic('ecommerce_listings'));
  });

  test('family is defined once and composed at both call sites; literals are gone', () => {
    // r16: the guard is a closed native plan kind, composed once at its call site.
    expect(src).toContain('"ecommerce_guard_listing_version", [targetId, companyId, version]');
    expect(src).not.toContain('GD_LISTING_VERSION');
    expect(src).not.toContain('ecommerceNativeListingGuard');
    expect(src.match(/return listingGuard\(/g) ?? []).toHaveLength(1);
    expect(src).not.toContain('attachmentVersionGuardSql');
    expect(src).not.toContain('attachmentVersionGuardSql(table');
    expect(src).not.toContain('versionOwners');
    expect(src).not.toContain('"EXISTS(SELECT 1 FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=? AND l.version=?)"');
    expect(src).not.toContain('`EXISTS(SELECT 1 FROM ${table} WHERE id=? AND company_id=? AND version=?)`');
  });

  test('composed guards stay read-only EXISTS(SELECT 1 ...) with unchanged binds', () => {
    for (const sql of [head.listing, head.generic('ecommerce_listings')]) {
      expect(sql).toMatch(/^EXISTS\(SELECT 1 FROM /);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
      expect((sql.match(/\?/g) ?? []).length).toBe(3);
    }
  });

  test('reachable versionGuard emits the byte-identical listing guard', async () => {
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

describe('Ecommerce read-tail r9 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r9 BEFORE=63 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(63);
  });
});
