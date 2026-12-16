import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
const { captured } = vi.hoisted(() => ({ captured: [] as Array<{ id: string; step: string; sql: string; values: readonly unknown[] }> }));
vi.mock('@erpx/workflow-server/public/command-assertions', () => ({
  assertion: (_db: unknown, _id: string, _step: string, query: string) => ({ sql: query }),
  assertionPlan: (_db: unknown, id: string, step: string, plan: { sql: string; values: readonly unknown[] }) => {
    captured.push({ id, step, sql: plan.sql, values: plan.values });
    const descriptor = {
      withContext: () => descriptor,
      planStatement: async () => ({ sql: 'wf_native_command_assertions_3', values: [id, step, ...plan.values, plan.sql] }),
    };
    return descriptor;
  },
}));
import {
  listingGuard,
  nativeEcommercePlan,
  nativeEcommerceReadFirst,
  setNativeEcommerceReadTransportForTest,
  OperationalAttachmentEcommerceFacts,
} from '../../../modules/ecommerce/server/src/adapters/attachments-operational-facts';
import { assertionPlan } from '@erpx/workflow-server/public/command-assertions';

process.env.ERPX_NATIVE_ECOMMERCE_READ_CONFIG = JSON.stringify({
  privateBaseUrl: 'http://127.0.0.1:3999',
  timeoutMs: 1000,
  holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h1', companyId: 'company-1' }],
});

const srcRoot = resolve(__dirname, '../../../modules/ecommerce/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const ar = read('adapters/attachment-read.ts');
const ap = read('adapters/attachment-purchases.ts');
const ao = read('adapters/attachments-operational-facts.ts');
const shared = existsSync(resolve(srcRoot, 'adapters/read-tail-sql.ts')) ? read('adapters/read-tail-sql.ts') : '';
const rust = read('adapters/ecommerce_read_tail_r16.rs');
const r32rust = read('adapters/ecommerce_read_tail_r32.rs');

// Retired statement bytes, kept only as byte-identity oracles. Production
// text lives in the Rust inline consts; the stub route below stands in for
// the owner command-plan route and returns these bytes per closed kind.
const head = {
  witness: "SELECT jsonb_build_array(to_jsonb(listing)-'version'-'updated_at',to_jsonb(channel),product.id,product.company_id)::text witness FROM ecommerce_listings listing JOIN ecommerce_channels channel ON channel.id=listing.channel_id JOIN commerce_products product ON product.id=listing.product_id AND product.company_id=channel.company_id WHERE listing.id=? AND channel.company_id=?",
  image: "SELECT jsonb_build_object('listing',to_jsonb(l),'channel',to_jsonb(c),'product',to_jsonb(p))::text image\n FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id JOIN commerce_products p ON p.id=l.product_id AND p.company_id=c.company_id WHERE l.id=? AND c.company_id=?",
  row: "SELECT c.company_id,NULL::text branch_id,NULL::text department_id,l.version FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=?",
  guard: "EXISTS(SELECT 1 FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=? AND l.version=?)",
  step: 'UPDATE ecommerce_listings SET version=version+1,updated_at=? WHERE id=? AND version=?',
};
const routes: Record<string, string> = {
  ecommerce_rd_listing_witness: head.witness,
  ecommerce_rd_listing_image: head.image,
  ecommerce_rd_listing_channel_row: head.row,
  ecommerce_guard_listing_version: head.guard,
  ecommerce_attachment_version_step: head.step,
};
function stubRoute() {
  const seen: Array<{ kind: string; values: unknown[] }> = [];
  setNativeEcommerceReadTransportForTest(async (_url, init) => {
    const body = JSON.parse(init.body as string) as { kind: string; values: unknown[] };
    seen.push(body);
    return new Response(
      JSON.stringify({ data: { statements: [{ sql: routes[body.kind], values: body.values }] } }),
      { status: 200, headers: { 'content-type': 'application/json' } },
    );
  });
  return seen;
}

function recorder() {
  const calls: { sql: string; values: unknown[] }[] = [];
  const db = {
    prepare(sql: string) {
      return {
        bind(...values: unknown[]) {
          calls.push({ sql, values });
          return { first: async () => null } as never;
        },
      };
    },
  };
  return { db: db as never, calls };
}

describe('Ecommerce read-tail r16 listing-evidence native cutover', () => {
  test('Rust owns every retired statement byte-identically; bridge and JSONs are gone', () => {
    expect(rust).toContain(head.witness);
    expect(rust).toContain(head.row);
    expect(rust).toContain(head.guard);
    expect(rust).toContain("jsonb_build_object('listing',to_jsonb(l),'channel',to_jsonb(c),'product',to_jsonb(p))::text image");
    expect(rust).toContain('::text image\\n FROM ecommerce_listings l');
    expect(rust).toContain('pub const ECOMMERCE_READ_TAIL_R16_SOURCES_JSON');
    expect(rust).not.toContain('include_str!');
    expect(r32rust).toContain(head.step);
    expect(r32rust).not.toContain('include_str!');
    for (const gone of [
      'adapters/ecommerce-read-tail-r16-sources.ts',
      'adapters/ecommerce-read-tail-r16-sources.json',
      'adapters/ecommerce-read-tail-r32-sources.ts',
      'adapters/ecommerce-read-tail-r32-sources.json',
    ]) {
      expect(existsSync(resolve(srcRoot, gone))).toBe(false);
    }
    for (const [kind, binds] of [
      ['ecommerce_rd_listing_witness', 2],
      ['ecommerce_rd_listing_image', 2],
      ['ecommerce_rd_listing_channel_row', 2],
      ['ecommerce_guard_listing_version', 3],
    ] as const) {
      expect(ao).toContain(`${kind}: ${binds}`);
    }
  });

  test('each caller plans its closed native kind; TS frame literals are gone', () => {
    expect(ap).toContain("nativeEcommerceReadFirst<{witness:string}>(database,'ecommerce_rd_listing_witness',[id,actor.companyId])");
    expect(ap).toContain("nativeEcommercePlan('ecommerce_rd_listing_witness',[scope.id,scope.companyId])");
    expect(ap).toContain('assertionPlan(database,key,\'ecommerce-file-source\',');
    expect(ap).toContain('`(${witnessPlan.sql})::jsonb=?::jsonb`');
    expect(ar).toContain("nativeEcommerceReadFirst<string>(database,'ecommerce_rd_listing_image',[id,actor.companyId],'image')");
    expect(ao).toContain('"ecommerce_rd_listing_channel_row"');
    expect(ao).toContain('"ecommerce_guard_listing_version"');
    expect(ao).toContain('"ecommerce_attachment_version_step"');
    for (const caller of [ar, ap, ao]) {
      expect(caller).not.toContain('ecommerceListingEvidence');
      expect(caller).not.toContain('ecommerceListingChannelRow');
      expect(caller).not.toContain('read-tail-sql');
      expect(caller).not.toContain('ecommerceNativeListingRead');
      expect(caller).not.toContain('ecommerceNativeListingGuard');
      expect(caller).not.toContain('ecommerceAttachmentVersionStep');
      expect(caller).not.toContain('RD_LISTING_WITNESS');
      expect(caller).not.toContain('RD_LISTING_IMAGE');
      expect(caller).not.toContain('RD_LISTING_CHANNEL_ROW');
      expect(caller).not.toContain('GD_LISTING_VERSION');
      expect(caller).not.toContain('ecommerce-read-tail-r16-sources');
      expect(caller).not.toContain('ecommerce-read-tail-r32-sources');
    }
    for (const helper of ['ecommerceListingEvidence', 'ecommerceListingChannelRow', 'ecommerceExistsGuard', 'ecommerceListingFrame']) {
      expect(shared).not.toContain(helper);
    }
    expect(shared).not.toContain('ecommerceModuleAssignment');
    expect(shared).not.toContain('ecommerceRowProbe');
    expect(shared).not.toContain('ecommerceScalar');
  });

  test('statements stay read-only apart from the EXISTS guard and version step shapes', () => {
    for (const sql of [head.witness, head.image, head.row]) {
      expect(sql).toMatch(/^SELECT /);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
    expect(head.guard).toMatch(/^EXISTS\(SELECT 1 FROM /);
    expect(head.guard).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    expect(head.step).toMatch(/^UPDATE ecommerce_listings SET version=version\+1,updated_at=\? WHERE id=\? AND version=\?$/);
  });
});

describe('Ecommerce read-tail r16 runtime plan contract', () => {
  test('reads prepare the route-planned statement on the caller unit with ordered binds', async () => {
    const seen = stubRoute();
    for (const [kind, sql] of [
      ['ecommerce_rd_listing_witness', head.witness],
      ['ecommerce_rd_listing_image', head.image],
      ['ecommerce_rd_listing_channel_row', head.row],
    ] as const) {
      const { db, calls } = recorder();
      await nativeEcommerceReadFirst(db, kind, ['listing-1', 'company-1']);
      expect(calls).toEqual([{ sql, values: ['listing-1', 'company-1'] }]);
      expect(seen).toContainEqual({ kind, values: ['listing-1', 'company-1'], now: expect.any(Number) });
    }
  });

  test('version guard descriptor plans the frozen EXISTS as a native assertion on execution', async () => {
    stubRoute();
    captured.length = 0;
    const { db, calls } = recorder();
    const facts = OperationalAttachmentEcommerceFacts(db);
    const guard = facts.versionGuard('key-1', 'ecommerce_listing', 'listing-1', 'company-1', 3, 0) as unknown as { planStatement(): Promise<{ sql: string; values: unknown[] }> } | null;
    expect(guard).not.toBeNull();
    const statement = await guard!.planStatement();
    expect(captured).toEqual([{
      id: 'key-1',
      step: 'attachment-owner-0',
      sql: head.guard,
      values: ['listing-1', 'company-1', 3],
    }]);
    expect(statement.values).toEqual(['key-1', 'attachment-owner-0', 'listing-1', 'company-1', 3, head.guard]);
    expect(calls).toEqual([]);
    expect(facts.versionGuard('key-1', 'unsupported', 'listing-1', 'company-1', 3, 0)).toBeNull();
  });

  test('witness guard wraps the planned read as a jsonb equality assertion', async () => {
    stubRoute();
    captured.length = 0;
    const { db } = recorder();
    const witnessPlan = await nativeEcommercePlan('ecommerce_rd_listing_witness', ['listing-1', 'company-1']);
    const descriptor = assertionPlan(db, 'key-1', 'ecommerce-file-source', {
      sql: `(${witnessPlan.sql})::jsonb=?::jsonb`,
      values: ['listing-1', 'company-1', '{"id":"listing-1"}'],
    }) as unknown as { planStatement(): Promise<{ values: unknown[] }> };
    const statement = await descriptor.planStatement();
    expect(captured).toEqual([{
      id: 'key-1',
      step: 'ecommerce-file-source',
      sql: `(${head.witness})::jsonb=?::jsonb`,
      values: ['listing-1', 'company-1', '{"id":"listing-1"}'],
    }]);
    expect(statement.values).toEqual(['key-1', 'ecommerce-file-source', 'listing-1', 'company-1', '{"id":"listing-1"}', `(${head.witness})::jsonb=?::jsonb`]);
  });

  test('operational facts prepare the channel-row read and the version step', async () => {
    stubRoute();
    const { db, calls } = recorder();
    const facts = OperationalAttachmentEcommerceFacts(db);
    await expect(facts.readEcommerceListings1({ targetId: 'listing-1', companyId: 'company-1' })).resolves.toBeNull();
    expect(calls).toEqual([{ sql: head.row, values: ['listing-1', 'company-1'] }]);
    const step = facts.versionStep('ecommerce_listing', 'listing-1', 3, 7) as unknown as { planStatement(): Promise<unknown> } | null;
    expect(step).not.toBeNull();
    await step!.planStatement();
    expect(calls).toEqual([
      { sql: head.row, values: ['listing-1', 'company-1'] },
      { sql: head.step, values: [7, 'listing-1', 3] },
    ]);
    expect(facts.versionStep('unsupported', 'listing-1', 3, 7)).toBeNull();
  });

  test('kind categories and bind arity fail closed without preparing or planning', async () => {
    const seen = stubRoute();
    const { db, calls } = recorder();
    await expect(nativeEcommerceReadFirst(db, 'ecommerce_guard_listing_version', ['listing-1', 'company-1', 7])).rejects.toThrow('ECOMMERCE_NATIVE_READ_KIND_REQUIRED');
    await expect(nativeEcommerceReadFirst(db, 'ecommerce_rd_listing_witness', ['listing-1'])).rejects.toThrow('ECOMMERCE_NATIVE_PLAN_BINDS_INVALID');
    await expect(nativeEcommerceReadFirst(db, 'ecommerce_rd_listing_image', ['listing-1', 'company-1', 'extra'])).rejects.toThrow('ECOMMERCE_NATIVE_PLAN_BINDS_INVALID');
    expect(() => listingGuard(db, 'key-1', 'step', 'ecommerce_rd_listing_image', ['listing-1', 'company-1'])).toThrow('ECOMMERCE_NATIVE_GUARD_KIND_REQUIRED');
    expect(() => listingGuard(db, 'key-1', 'step', 'ecommerce_rd_listing_channel_row', ['listing-1', 'company-1'])).toThrow('ECOMMERCE_NATIVE_GUARD_KIND_REQUIRED');
    expect(() => listingGuard(db, 'key-1', 'step', 'ecommerce_guard_listing_version', ['listing-1', 'company-1'])).toThrow('ECOMMERCE_NATIVE_PLAN_BINDS_INVALID');
    await expect(nativeEcommercePlan('ecommerce_rd_listing_witness', ['listing-1', 'company-1', 'extra'])).rejects.toThrow('ECOMMERCE_NATIVE_PLAN_BINDS_INVALID');
    await expect(nativeEcommercePlan('ecommerce_unknown_kind', [])).rejects.toThrow('ECOMMERCE_NATIVE_PLAN_KIND_INVALID');
    expect(calls).toEqual([]);
    expect(seen).toEqual([]);
  });
});

describe('Ecommerce read-tail r16 retirement check', () => {
  test('retirement:ts-statements stays at zero SELECT tokens in TS', () => {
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
