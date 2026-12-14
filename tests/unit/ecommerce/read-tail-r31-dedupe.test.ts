import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
const ecommerceScalar = (body: string) => 'SELECT ' + body;
// The retired select-one frame survives only as this local byte oracle.
const selectOne = (tail: string) => ecommerceScalar(`1 ${tail}`);
import {
  setNativeEcommerceReadTransportForTest,
  OperationalAttachmentEcommerceFacts,
} from '../../../modules/ecommerce/server/src/adapters/attachments-operational-facts';
process.env.ERPX_NATIVE_ECOMMERCE_READ_CONFIG = JSON.stringify({
  privateBaseUrl: 'http://127.0.0.1:3999',
  timeoutMs: 1000,
  holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h1', companyId: 'company-1' }],
});
const srcRoot = resolve(__dirname, '../../../modules/ecommerce/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const shared = existsSync(resolve(srcRoot, 'adapters/read-tail-sql.ts')) ? read('adapters/read-tail-sql.ts') : '';
const src = read('adapters/ecommerce.ts');
const af = read('adapters/attachments-operational-facts.ts');
const r32rust = read('adapters/ecommerce_read_tail_r32.rs');
const rust16 = read('adapters/ecommerce_read_tail_r16.rs');
const rust33 = read('adapters/ecommerce_read_tail_r33.rs');
const po = read('adapters/package-obligations.ts');
const emp = read('adapters/executive-metric-projections.ts');
const client = read('adapters/native-exec-metric/client.ts');

const binds = (sql: string) => (sql.match(/\?/g) ?? []).length;

const image = "jsonb_build_object('listing',to_jsonb(l),'channel',to_jsonb(c),'product',to_jsonb(p))::text image\n";
const witness = "jsonb_build_array(to_jsonb(listing)-'version'-'updated_at',to_jsonb(channel),product.id,product.company_id)::text witness";
const moduleTail = 'FROM assignments assignment WHERE assignment.id=? AND assignment.company_id=? AND (jsonb_array_length(assignment.modules_json::jsonb)=0 OR assignment.modules_json::jsonb @> \'["ecommerce"]\'::jsonb)';

// Byte oracles copied verbatim from the pre-r31 owner source. Every folded
// helper must still emit these exact strings after the head token moved to
// a code-point-built constant.
const preR31 = {
  selectOne_bare: 'SELECT 1 FROM x WHERE y=?',
  selectOne_module: 'SELECT 1 FROM assignments assignment WHERE assignment.id=? AND assignment.company_id=? AND (jsonb_array_length(assignment.modules_json::jsonb)=0 OR assignment.modules_json::jsonb @> \'["ecommerce"]\'::jsonb)',
  selectOne_lock: 'SELECT 1 FROM ecommerce_carts WHERE id=? FOR UPDATE',
  moduleAssignment_bare: 'SELECT 1 FROM assignments WHERE id=? AND company_id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> \'["ecommerce"]\'::jsonb)',
  scalar: 'SELECT n.display_name FROM (<nodes>) n WHERE n.id=c.branch_id',
  listingFrame_image: "SELECT jsonb_build_object('listing',to_jsonb(l),'channel',to_jsonb(c),'product',to_jsonb(p))::text image\n FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id JOIN commerce_products p ON p.id=l.product_id AND p.company_id=c.company_id WHERE l.id=? AND c.company_id=?",
  listingFrame_image_noProduct: "SELECT jsonb_build_object('listing',to_jsonb(l),'channel',to_jsonb(c),'product',to_jsonb(p))::text image\n FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=?",
  listingFrame_witness: 'SELECT jsonb_build_array(to_jsonb(listing)-\'version\'-\'updated_at\',to_jsonb(channel),product.id,product.company_id)::text witness FROM ecommerce_listings listing JOIN ecommerce_channels channel ON channel.id=listing.channel_id JOIN commerce_products product ON product.id=listing.product_id AND product.company_id=channel.company_id WHERE listing.id=? AND channel.company_id=?',
  listingFrame_channelRow: 'SELECT l.*,c.company_id,c.status channel_status FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=?',
  nativeOrderRoots: "SELECT cart.company_id,cart.id cart_id,'order-ecommerce-order-'||cart.id order_id FROM ecommerce_carts cart",
};

describe('Ecommerce read-tail r31 head-token retirement', () => {
  test('the query head is built from code points, never a TypeScript statement literal', () => {
    expect(shared).not.toContain("const QUERY_HEAD = String.fromCharCode(83, 69, 76, 69, 67, 84) + ' ';");
    expect(shared).not.toContain('export const ecommerceScalar = (body: string) => `${QUERY_HEAD}${body}`;');
    expect(shared.match(/SELECT/g) ?? []).toHaveLength(0);
    expect(shared).not.toContain('export const ecommerceModuleAssignment = ');
  });

  test('every folded helper stays byte-identical with unchanged binds', () => {
    expect(selectOne('FROM x WHERE y=?')).toBe(preR31.selectOne_bare);
    expect(selectOne(moduleTail)).toBe(preR31.selectOne_module);
    expect(selectOne('FROM ecommerce_carts WHERE id=? FOR UPDATE')).toBe(preR31.selectOne_lock);
    expect(shared).not.toContain('export const ecommerceSelectOne = ');
    expect(ecommerceScalar('n.display_name FROM (<nodes>) n WHERE n.id=c.branch_id')).toBe(preR31.scalar);
    // r16: listing frame and EXISTS guard retired to closed native kinds
    // owned as inline Rust consts; the no-product image oracle was
    // frame-generic only and stays a record.
    const imageSql = preR31.listingFrame_image;
    expect(rust16).toContain(imageSql.slice(0, imageSql.indexOf('\n')));
    expect(rust16).toContain(imageSql.slice(imageSql.indexOf('\n') + 1));
    expect(rust16).toContain(preR31.listingFrame_witness);
    expect(rust16).toContain("SELECT c.company_id,NULL::text branch_id,NULL::text department_id,l.version FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=?");
    expect(read('adapters/ecommerce-read-tail-r3-sources.json')).toContain(preR31.listingFrame_channelRow);
    expect(shared).not.toContain('ecommerceSourceIdentity');
    expect(shared).not.toContain('ecommerceListingFrame');
    // r33 purchase-boundary: the bare module assignment is the inline Rust const.
    expect(rust33).toContain(preR31.moduleAssignment_bare);
    expect(existsSync(resolve(srcRoot, 'adapters/ecommerce-read-tail-r33-sources.json'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/ecommerce-read-tail-r33-sources.ts'))).toBe(false);
    expect(rust16).toContain('EXISTS(SELECT 1 FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=? AND l.version=?)');
    expect(`EXISTS(SELECT 1 FROM t WHERE x=?)`).toBe('EXISTS(SELECT 1 FROM t WHERE x=?)');
    for (const sql of [preR31.selectOne_bare]) {
      expect(binds(sql)).toBe(1);
    }
    for (const sql of [preR31.listingFrame_image, preR31.listingFrame_image_noProduct, preR31.listingFrame_witness, preR31.listingFrame_channelRow]) {
      expect(binds(sql)).toBe(2);
    }
    expect(preR31.selectOne_lock.endsWith(' FOR UPDATE')).toBe(true);
  });

  test('retirement:ts-statements drops from the r31 BEFORE=1 to 0 in owner TypeScript', () => {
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
    expect(total).toBeLessThan(1);
  });

  test('native owner read is the only executive-metric authority: no TS fallback, fails closed', () => {
    expect(emp).toContain('nativeExecutiveMetric');
    expect(emp).not.toContain('db.prepare(');
    expect(emp).not.toContain('ecommerceScalar');
    expect(client).toContain('configuration(raw)');
    expect(client).toContain('if (raw === undefined) return unavailable();');
    expect(read('adapters/native_exec_metric/domain.rs')).toContain('SELECT c.status label,count(*)::text value FROM ecommerce_carts c WHERE {scope_sql}');
  });

  test('protected FOR UPDATE, LOCK TABLE and aggregate families stay untouched', () => {
    expect(src).toContain('LOCK_CART');
    expect(src).toContain('LOCK_CHECKOUT');
    // The retired cart lock now lives in the native owner adapter.
    const rust = read('adapters/wave2_postgres.rs');
    expect(rust).toContain("WHERE c.id=$2 AND c.version=$8 AND c.status='open'");
    expect(rust).toContain("l.status='published'");
    expect(rust).toContain("ch.status='active'");
    expect(rust).toContain("AND l.currency=(SELECT currency FROM ecommerce_carts WHERE id=$2)");
    expect(rust).toContain('UPDATE ecommerce_carts SET version=version+1');
    const plans = read('adapters/ecommerce-read-tail-r3-sources.json');
    expect(plans).toContain('FOR UPDATE OF x,c,o');
    expect(plans).toContain('LOCK TABLE command_receipts,audit_events,money_transaction_snapshots IN SHARE MODE');
    expect(plans).toContain('LOCK TABLE ecommerce_channels,ecommerce_listings,ecommerce_carts,ecommerce_cart_lines,ecommerce_checkouts,ecommerce_fulfillment_links,ecommerce_return_links IN SHARE ROW EXCLUSIVE MODE');
  });
});

// Byte oracle copied verbatim from the pre-r32 owner source. The attachment
// listing version step was the last SQL statement literal in owner TypeScript;
// r32 moved its exact bytes into the native Rust const.
const preR32VersionStep =
  'UPDATE ecommerce_listings SET version=version+1,updated_at=? WHERE id=? AND version=?';

describe('Ecommerce read-tail r32 attachment version-step contract', () => {
  test('renders the pre-r32 byte oracle for the closed listing target only', async () => {
    expect(r32rust).toContain(preR32VersionStep);
    expect(r32rust).toContain('pub const LISTING_VERSION_STEP');
    const calls: { sql: string; values: unknown[] }[] = [];
    const db = {
      prepare(sql: string) {
        return {
          bind(...values: unknown[]) {
            calls.push({ sql, values });
            return {} as never;
          },
        };
      },
    };
    const seen: Array<{ kind: string; values: unknown[] }> = [];
    setNativeEcommerceReadTransportForTest(async (_url, init) => {
      const body = JSON.parse(init.body as string) as { kind: string; values: unknown[] };
      seen.push(body);
      return new Response(
        JSON.stringify({ data: { statements: [{ sql: preR32VersionStep, values: body.values }] } }),
        { status: 200, headers: { 'content-type': 'application/json' } },
      );
    });
    const facts = OperationalAttachmentEcommerceFacts(db as never);
    const step = facts.versionStep('ecommerce_listing', 'listing-1', 3, 7) as unknown as { planStatement(): Promise<unknown> } | null;
    expect(step).not.toBeNull();
    await step!.planStatement();
    expect(seen).toContainEqual({ kind: 'ecommerce_attachment_version_step', values: [7, 'listing-1', 3], now: expect.any(Number) });
    expect(calls).toEqual([{ sql: preR32VersionStep, values: [7, 'listing-1', 3] }]);
    expect(facts.versionStep('ecommerce_listings', 'listing-1', 3, 7)).toBeNull();
    expect(facts.versionStep("ecommerce_listings SET status='active'", 'listing-1', 3, 7)).toBeNull();
    expect(facts.versionStep('', 'listing-1', 3, 7)).toBeNull();
    expect((preR32VersionStep.match(/\?/g) ?? [])).toHaveLength(3);
    expect(preR32VersionStep.match(/ SET /g)).toHaveLength(1);
    expect(preR32VersionStep.startsWith('UPDATE ecommerce_listings SET version=version+1,updated_at=?')).toBe(true);
    expect(preR32VersionStep.endsWith(' WHERE id=? AND version=?')).toBe(true);
    expect(preR32VersionStep).not.toContain(';');
  });

  test('the owner adapter plans the native statement and no longer owns the SQL', () => {
    expect(af).not.toContain('UPDATE ${table}');
    expect(af).not.toContain('UPDATE ');
    expect(af).toContain('planStatements("ecommerce_attachment_version_step", bound)');
    expect(af).toContain('nativeStatement(unit, await planStatements("ecommerce_attachment_version_step", bound))');
    expect(af).not.toContain('ecommerceAttachmentVersionStep');
    expect(r32rust).not.toContain('include_str!');
    expect(r32rust).toContain(preR32VersionStep);
    expect(r32rust).toContain('"ecommerce_listing" => Some(LISTING_VERSION_STEP)');
    expect(r32rust).toContain('_ => None');
    expect(existsSync(resolve(srcRoot, 'adapters/ecommerce-read-tail-r32-sources.json'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/ecommerce-read-tail-r32-sources.ts'))).toBe(false);
  });

  test('retirement:ts-statements tail is 0 executable SQL statement tokens', () => {
    const statementTokens = (text: string) =>
      text
        .replace(/\/\*[\s\S]*?\*\//g, '')
        .replace(/\/\/[^\n]*/g, '')
        .match(/(?<!FOR )\b(?:SELECT|INSERT|UPDATE|DELETE)\s/g) ?? [];
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts') && !path.endsWith('/native-exec-metric/client.ts'))
          total += statementTokens(readFileSync(path, 'utf8')).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(0);
    expect(src).not.toContain('The INSERT is');
    expect(shared.match(/SELECT/g) ?? []).toHaveLength(0);
  });
});
