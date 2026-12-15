import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
import { nativeCommercialOwnerRead } from '../../../modules/commercial/server/src/adapters/native-owner-read';
import { primePurchaseBoundary } from '../../../modules/commercial/server/src/adapters/purchase-command-boundary';

const src = (name: string) => readFileSync(
  resolve(__dirname, '../../../modules/commercial/server/src', name), 'utf8',
);
const factsSql = 'SELECT grants,history FROM company_purchase_facts';

describe('native purchase-command facts read', () => {
  const envKeys = [
    'ERPX_NATIVE_COMMERCIAL_OWNER_READ_CONFIG',
    'ERPX_NATIVE_COMMERCIAL_CONFIG',
    'ERPX_NATIVE_BILLING_CONFIG',
    'ERPX_NATIVE_COMMERCIAL_OWNER_WRITE_CONFIG',
  ] as const;
  const originals = new Map(envKeys.map((key) => [key, process.env[key]]));
  const envKey = envKeys[0];
  beforeEach(() => {
    process.env[envKey] = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:44993',
      host: 'acme.example.test',
      holdingSlug: 'acme',
      origin: 'https://acme.example.test',
      timeoutMs: 1000,
    });
  });
  afterEach(() => {
    for (const [key, value] of originals) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
    vi.unstubAllGlobals();
  });

  it('requests the owner-planned purchase.facts SELECT with no SQL from the caller', async () => {
    const kinds: string[] = [];
    vi.stubGlobal('fetch', vi.fn(async (_url: URL, init: RequestInit) => {
      kinds.push((JSON.parse(String(init.body)) as { kind: string }).kind);
      return new Response(JSON.stringify({ data: { sql: factsSql } }), {
        status: 200,
        headers: { 'content-type': 'application/json' },
      });
    }));
    expect(await nativeCommercialOwnerRead('purchase.facts')).toBe(factsSql);
    expect(kinds).toEqual(['purchase.facts']);
  });

  it('fails closed without native configuration and never falls back to TS SQL', async () => {
    for (const key of envKeys) delete process.env[key];
    vi.stubGlobal('fetch', vi.fn(async () => { throw new Error('must not fetch'); }));
    await expect(nativeCommercialOwnerRead('purchase.facts'))
      .rejects.toMatchObject({ code: 'COMMERCIAL_OWNER_READ_UNAVAILABLE', status: 503 });
    vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({ data: { sql: 'DELETE FROM company_package_grants' } }), {
      status: 200,
      headers: { 'content-type': 'application/json' },
    })));
    await expect(nativeCommercialOwnerRead('purchase.facts'))
      .rejects.toMatchObject({ code: 'COMMERCIAL_OWNER_READ_UNAVAILABLE', status: 503 });
  });

  it('moves the purchase-facts SQL authority out of the TS adapter', () => {
    const adapter = src('adapters/package-grants.ts');
    expect(adapter).toContain("nativeCommercialOwnerRead('purchase.facts')");
    expect(adapter).not.toContain('purchaseFactAgg');
    expect(adapter).not.toContain('jsonb_agg(to_jsonb(g)');
    expect(adapter).not.toContain('company_package_history_rights h');
    // The native domain registry owns the exact statement and its two binds.
    const domain = src('domain/owner_read.rs');
    expect(domain).toContain('pub const PURCHASE_FACTS: &str = "purchase.facts"');
    expect(domain).toContain('pub const SQL_PURCHASE_FACTS');
    expect(domain).toContain('PURCHASE_FACTS => Some(SQL_PURCHASE_FACTS)');
  });

  it('keeps the purchase-command boundary on the native-planned assertion boundary', () => {
    const boundary = src('adapters/purchase-command-boundary.ts');
    expect(boundary).toContain('readCompanyPurchaseFacts');
    expect(boundary).not.toContain('COALESCE((SELECT jsonb_agg(to_jsonb(g)');
    // The guard eval and the assertion write are both native-planned: the
    // boundary renders no predicate SQL of its own.
    expect(boundary).toContain("nativeCommercialOwnerDynamic('purchase.assertion-eval'");
    expect(boundary).toContain("nativeCommercialOwnerDynamic('purchase.observation-eval'");
    expect(boundary).toContain("nativeOwnerStatement('purchase.assertion'");
  });

  it('keeps the retired company-package-lifecycle oracle out of the tree', () => {
    // The ledger blocker for this task was that the integration oracle and
    // the two read-tail oracles still imported company-package-lifecycle.ts.
    // The file is deleted at HEAD (adapters and public), the read-tail
    // oracles now assert its absence, and the integration oracle reads
    // purchase facts through the surviving package-grants port instead.
    expect(existsSync(resolve(__dirname, '../../../modules/commercial/server/src/adapters/company-package-lifecycle.ts'))).toBe(false);
    expect(existsSync(resolve(__dirname, '../../../modules/commercial/server/src/public/company-package-lifecycle.ts'))).toBe(false);
    const oracle = readFileSync(
      resolve(__dirname, '../../integration/commercial/provider-legacy-grants.test.ts'), 'utf8',
    );
    expect(oracle).not.toContain('company-package-lifecycle');
    expect(oracle).not.toContain('companyPackageLifecycle');
  });

  it('keeps purchase-facts SQL out of both TS purchase-command adapters', () => {
    for (const name of ['adapters/package-grants.ts', 'adapters/purchase-command-boundary.ts']) {
      const source = src(name);
      expect(source, name).not.toContain('FROM company_package_grants');
      expect(source, name).not.toContain('FROM company_package_history_rights');
      expect(source, name).not.toContain('jsonb_agg');
    }
  });
});

describe('primePurchaseBoundary (deferred native purchase-boundary client)', () => {
  const config = JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44993',
    host: 'acme.example.test',
    holdingSlug: 'acme',
    origin: 'https://acme.example.test',
    timeoutMs: 1000,
  });
  const scope = { companyId: 'company-1', capability: 'talent.hire', purpose: 'new-work' as const };

  const fakeDb = (firstRow: unknown) => {
    const prepared: { sql: string; values: unknown[] }[] = [];
    const prepare = (sql: string) => {
      const rec = { sql, values: [] as unknown[] };
      const stmt = {
        bind(...values: unknown[]) { rec.values = values; return stmt; },
        async first() { return firstRow; },
        async all() { return { results: [], success: true, meta: { changes: 0, duration: 0 } }; },
        async run() { return { results: [], success: true, meta: { changes: 1, duration: 0 } }; },
        async raw() { return []; },
      };
      prepared.push(rec);
      return stmt;
    };
    return { database: { prepare } as never, prepared };
  };

  const stubFetch = (calls: { url: string; kind: string; values?: unknown[]; idempotencyKey?: string | null }[]) =>
    vi.stubGlobal('fetch', vi.fn(async (url: URL, init: RequestInit) => {
      const body = JSON.parse(String(init.body)) as { kind: string; values?: unknown[] };
      calls.push({ url: String(url), kind: body.kind, values: body.values,
        idempotencyKey: new Headers(init.headers).get('idempotency-key') });
      if (body.kind === 'purchase.assertion-eval')
        return new Response(JSON.stringify({ data: { sql: 'WITH stub AS (SELECT 1) SELECT 1 ok', values: ['company-1'] } }),
          { status: 200, headers: { 'content-type': 'application/json' } });
      if (body.kind === 'purchase.observation-eval')
        return new Response(JSON.stringify({ data: { sql: 'WITH stub AS (SELECT 1) SELECT 1 obs', values: ['company-1', 'talent.hire', 'new-work'] } }),
          { status: 200, headers: { 'content-type': 'application/json' } });
      if (body.kind === 'purchase.assertion')
        return new Response(JSON.stringify({ data: { result: { id: 'r1', kind: 'purchase.assertion' },
          statements: [{ sql: 'WRITE_SQL', values: body.values }] } }),
          { status: 200, headers: { 'content-type': 'application/json' } });
      return new Response(JSON.stringify({ error: { code: 'STUB_UNEXPECTED', message: 'unexpected kind' } }),
        { status: 500, headers: { 'content-type': 'application/json' } });
    }));

  beforeEach(() => {
    process.env.ERPX_NATIVE_COMMERCIAL_OWNER_READ_CONFIG = config;
    process.env.ERPX_NATIVE_COMMERCIAL_OWNER_WRITE_CONFIG = config;
  });
  afterEach(() => {
    delete process.env.ERPX_NATIVE_COMMERCIAL_OWNER_READ_CONFIG;
    delete process.env.ERPX_NATIVE_COMMERCIAL_OWNER_WRITE_CONFIG;
    vi.unstubAllGlobals();
  });

  it('returns undefined and plans nothing in disabled mode', async () => {
    const calls: Parameters<typeof stubFetch>[0] = [];
    stubFetch(calls);
    const { database, prepared } = fakeDb({ ok: 1 });
    expect(await primePurchaseBoundary(database, 'disabled', 'key-1', scope)).toBeUndefined();
    expect(calls).toEqual([]);
    expect(prepared).toEqual([]);
  });

  it('plans the eval once up front, then executes eval and assertion writes on the caller database', async () => {
    const calls: Parameters<typeof stubFetch>[0] = [];
    stubFetch(calls);
    const { database, prepared } = fakeDb({ ok: 1 });
    const primed = await primePurchaseBoundary(database, 'enforced', 'key-1', scope);
    expect(primed).toBeDefined();
    expect(primed!.before).toHaveLength(4);
    expect(primed!.after).toHaveLength(1);
    expect(primed!.observe).toBeUndefined();
    expect(calls.filter(c => c.kind === 'purchase.assertion-eval')).toHaveLength(1);
    await (primed!.before[3] as { run(): Promise<unknown> }).run();
    await (primed!.after[0] as { run(): Promise<unknown> }).run();
    expect(prepared.filter(p => p.sql === 'WITH stub AS (SELECT 1) SELECT 1 ok').map(p => p.values)).toEqual([['company-1'], ['company-1']]);
    const writes = calls.filter(c => c.kind === 'purchase.assertion');
    expect(writes.map(c => c.values)).toEqual([
      ['key-1', 'commercial-purchase-before', 1],
      ['key-1', 'commercial-purchase-after', 1],
    ]);
    expect(writes.map(c => c.idempotencyKey)).toEqual(['key-1:before', 'key-1:after']);
    expect(prepared.filter(p => p.sql === 'WRITE_SQL').map(p => p.values)).toEqual([
      ['key-1', 'commercial-purchase-before', 1],
      ['key-1', 'commercial-purchase-after', 1],
    ]);
  });

  it('serves repeated shadow observations from one up-front plan', async () => {
    const calls: Parameters<typeof stubFetch>[0] = [];
    stubFetch(calls);
    const { database } = fakeDb({ commercial_purchase_observation: true });
    const primed = await primePurchaseBoundary(database, 'shadow', 'key-1', scope);
    expect(primed!.observe).toBeDefined();
    await (primed!.after[0] as { first(): Promise<unknown> }).first();
    await (primed!.after[0] as { first(): Promise<unknown> }).first();
    expect(calls.filter(c => c.kind === 'purchase.observation-eval')).toHaveLength(1);
    expect(calls.filter(c => c.kind === 'purchase.assertion-eval')).toHaveLength(0);
    expect(calls.filter(c => c.kind === 'purchase.assertion')).toHaveLength(0);
  });

  it('fails closed at prime time before minting any caller statement', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => { throw new Error('down'); }));
    const { database, prepared } = fakeDb({ ok: 1 });
    await expect(primePurchaseBoundary(database, 'enforced', 'key-1', scope))
      .rejects.toMatchObject({ code: 'COMMERCIAL_OWNER_READ_UNAVAILABLE', status: 503 });
    expect(prepared).toEqual([]);
  });

  it('pins the commercial-owned client surface with no statement text', () => {
    const client = src('public/purchase-boundary-client.ts');
    expect(client).toContain('primePurchaseBoundary');
    expect(client).toContain('purchaseCommandBoundary');
    for (const name of ['adapters/purchase-command-boundary.ts', 'public/purchase-boundary-client.ts']) {
      const source = src(name);
      expect(source, name).not.toMatch(/\b(SELECT|INSERT INTO|UPDATE\s+\w+\s+SET|DELETE FROM)\b/);
    }
  });
});
