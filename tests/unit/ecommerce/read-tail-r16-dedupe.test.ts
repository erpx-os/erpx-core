import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
import contract from '../../../modules/ecommerce/server/src/adapters/ecommerce-read-tail-r16-sources.json' with { type: 'json' };
import {
  GD_LISTING_VERSION,
  RD_LISTING_CHANNEL_ROW,
  RD_LISTING_IMAGE,
  RD_LISTING_WITNESS,
  ecommerceNativeListingGuard,
  ecommerceNativeListingRead,
} from '../../../modules/ecommerce/server/src/adapters/ecommerce-read-tail-r16-sources';
import { OperationalAttachmentEcommerceFacts } from '../../../modules/ecommerce/server/src/adapters/attachments-operational-facts';

const srcRoot = resolve(__dirname, '../../../modules/ecommerce/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const ar = read('adapters/attachment-read.ts');
const ap = read('adapters/attachment-purchases.ts');
const ao = read('adapters/attachments-operational-facts.ts');
const shared = existsSync(resolve(srcRoot, 'adapters/read-tail-sql.ts')) ? read('adapters/read-tail-sql.ts') : '';
const rust = read('adapters/ecommerce_read_tail_r16.rs');
const bridge = read('adapters/ecommerce-read-tail-r16-sources.ts');

// Pre-r16 emitted SQL verbatim from the retired TypeScript listing frame,
// kept only as byte-identity oracles.
const head = {
  witness: "SELECT jsonb_build_array(to_jsonb(listing)-'version'-'updated_at',to_jsonb(channel),product.id,product.company_id)::text witness FROM ecommerce_listings listing JOIN ecommerce_channels channel ON channel.id=listing.channel_id JOIN commerce_products product ON product.id=listing.product_id AND product.company_id=channel.company_id WHERE listing.id=? AND channel.company_id=?",
  image: "SELECT jsonb_build_object('listing',to_jsonb(l),'channel',to_jsonb(c),'product',to_jsonb(p))::text image\n FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id JOIN commerce_products p ON p.id=l.product_id AND p.company_id=c.company_id WHERE l.id=? AND c.company_id=?",
  row: "SELECT c.company_id,NULL::text branch_id,NULL::text department_id,l.version FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=?",
  guard: "EXISTS(SELECT 1 FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=? AND l.version=?)",
};

describe('Ecommerce read-tail r16 listing-evidence native cutover', () => {
  test('native contract rebuilds every retired statement byte-identically', () => {
    expect(contract.ecommerceListingWitnessRead).toBe(head.witness);
    expect(contract.ecommerceListingImageRead).toBe(head.image);
    expect(contract.ecommerceListingChannelRowRead).toBe(head.row);
    expect(contract.ecommerceListingVersionGuard).toBe(head.guard);
    for (const sql of [contract.ecommerceListingWitnessRead, contract.ecommerceListingImageRead, contract.ecommerceListingChannelRowRead]) {
      expect((sql.match(/\?/g) ?? []).length).toBe(2);
    }
    expect((contract.ecommerceListingVersionGuard.match(/\?/g) ?? []).length).toBe(3);
  });

  test('each caller prepares its closed native kind; TS frame literals are gone', () => {
    expect(ap).toContain('RD_LISTING_WITNESS');
    expect(ap).toContain('ecommerceNativeListingRead(database,RD_LISTING_WITNESS,[id,actor.companyId])');
    expect(ap).toContain("ecommerceNativeListingGuard(database,key,'ecommerce-file-source',RD_LISTING_WITNESS,[scope.id,scope.companyId,scope.witness])");
    expect(ar).toContain('RD_LISTING_IMAGE');
    expect(ar).toContain('ecommerceNativeListingRead(database,RD_LISTING_IMAGE,[id,actor.companyId])');
    expect(ao).toContain('RD_LISTING_CHANNEL_ROW');
    expect(ao).toContain('GD_LISTING_VERSION');
    expect(ao).toContain('ecommerceNativeListingGuard');
    for (const caller of [ar, ap, ao]) {
      expect(caller).not.toContain('ecommerceListingEvidence');
      expect(caller).not.toContain('ecommerceListingChannelRow');
      expect(caller).not.toContain('read-tail-sql');
    }
    expect(ap).not.toContain('sourceQuery');
    for (const helper of ['ecommerceListingEvidence', 'ecommerceListingChannelRow', 'ecommerceExistsGuard', 'ecommerceListingFrame']) {
      expect(shared).not.toContain(helper);
    }
    // r33 purchase-boundary: both fragments retired to native r33 kinds.
    expect(shared).not.toContain('ecommerceModuleAssignment');
    expect(shared).not.toContain('ecommerceRowProbe');
    expect(shared).not.toContain('ecommerceScalar');
  });

  test('bridge and Rust registry agree on closed kinds and binds', () => {
    for (const token of ['RD_LISTING_WITNESS', 'RD_LISTING_IMAGE', 'RD_LISTING_CHANNEL_ROW', 'GD_LISTING_VERSION']) {
      expect(bridge).toContain(token);
      expect(rust).toContain(token);
    }
    expect(rust).toContain('ecommerceListingWitnessRead');
    expect(rust).toContain('bind_count: 2');
    expect(rust).toContain('bind_count: 3');
    for (const oracle of Object.values(head)) {
      expect(bridge).not.toContain(oracle);
      expect(ar).not.toContain(oracle);
      expect(ap).not.toContain(oracle);
      expect(ao).not.toContain(oracle);
      expect(shared).not.toContain(oracle);
    }
  });

  test('statements stay read-only apart from the EXISTS guard shape', () => {
    for (const sql of [head.witness, head.image, head.row]) {
      expect(sql).toMatch(/^SELECT /);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
    expect(head.guard).toMatch(/^EXISTS\(SELECT 1 FROM /);
    expect(head.guard).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });
});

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

describe('Ecommerce read-tail r16 runtime bridge contract', () => {
  test('reads prepare the frozen contract SQL on the caller unit with ordered binds', () => {
    for (const [kind, sql] of [
      [RD_LISTING_WITNESS, head.witness],
      [RD_LISTING_IMAGE, head.image],
      [RD_LISTING_CHANNEL_ROW, head.row],
    ] as const) {
      const { db, calls } = recorder();
      ecommerceNativeListingRead(db, kind, ['listing-1', 'company-1']);
      expect(calls).toEqual([{ sql, values: ['listing-1', 'company-1'] }]);
    }
  });

  test('version guard packages the frozen EXISTS as a native assertion descriptor', () => {
    const { db, calls } = recorder();
    const guard = ecommerceNativeListingGuard(db, 'key-1', 'attachment-owner-0', GD_LISTING_VERSION, ['listing-1', 'company-1', 7]);
    expect(guard.kind).toBe('wf_native_command_assertions_3');
    expect(guard.values).toEqual(['key-1', 'attachment-owner-0', 'listing-1', 'company-1', 7, head.guard]);
    expect(calls).toEqual([]);
  });

  test('witness guard wraps the frozen read as a jsonb equality assertion', () => {
    const { db } = recorder();
    const guard = ecommerceNativeListingGuard(db, 'key-1', 'ecommerce-file-source', RD_LISTING_WITNESS, ['listing-1', 'company-1', '{"id":"listing-1"}']);
    expect(guard.kind).toBe('wf_native_command_assertions_3');
    expect(guard.values).toEqual(['key-1', 'ecommerce-file-source', 'listing-1', 'company-1', '{"id":"listing-1"}', `(${head.witness})::jsonb=?::jsonb`]);
  });

  test('operational facts prepare the channel-row read and the version guard', async () => {
    const { db, calls } = recorder();
    const facts = OperationalAttachmentEcommerceFacts(db);
    await expect(facts.readEcommerceListings1({ targetId: 'listing-1', companyId: 'company-1' })).resolves.toBeNull();
    expect(calls).toEqual([{ sql: head.row, values: ['listing-1', 'company-1'] }]);
    const guard = facts.versionGuard('key-1', 'ecommerce_listing', 'listing-1', 'company-1', 3, 0) as unknown as { kind: string; values: readonly unknown[] } | null;
    expect(guard?.kind).toBe('wf_native_command_assertions_3');
    expect(guard?.values).toEqual(['key-1', 'attachment-owner-0', 'listing-1', 'company-1', 3, head.guard]);
  });

  test('kind categories and bind arity fail closed without preparing', () => {
    const { db, calls } = recorder();
    expect(() => ecommerceNativeListingRead(db, GD_LISTING_VERSION, ['listing-1', 'company-1', 7])).toThrow('ECOMMERCE_NATIVE_READ_KIND_REQUIRED');
    expect(() => ecommerceNativeListingRead(db, RD_LISTING_WITNESS, ['listing-1'])).toThrow('ECOMMERCE_NATIVE_PLAN_BINDS_INVALID');
    expect(() => ecommerceNativeListingRead(db, RD_LISTING_IMAGE, ['listing-1', 'company-1', 'extra'])).toThrow('ECOMMERCE_NATIVE_PLAN_BINDS_INVALID');
    expect(() => ecommerceNativeListingGuard(db, 'key-1', 'step', RD_LISTING_IMAGE, ['listing-1', 'company-1'])).toThrow('ECOMMERCE_NATIVE_GUARD_KIND_REQUIRED');
    expect(() => ecommerceNativeListingGuard(db, 'key-1', 'step', RD_LISTING_CHANNEL_ROW, ['listing-1', 'company-1'])).toThrow('ECOMMERCE_NATIVE_GUARD_KIND_REQUIRED');
    expect(() => ecommerceNativeListingGuard(db, 'key-1', 'step', RD_LISTING_WITNESS, ['listing-1', 'company-1'])).toThrow('ECOMMERCE_NATIVE_PLAN_BINDS_INVALID');
    expect(() => ecommerceNativeListingGuard(db, 'key-1', 'step', GD_LISTING_VERSION, ['listing-1', 'company-1'])).toThrow('ECOMMERCE_NATIVE_PLAN_BINDS_INVALID');
    expect(calls).toEqual([]);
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
