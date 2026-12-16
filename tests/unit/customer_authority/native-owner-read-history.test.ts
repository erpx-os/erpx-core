import { describe, it, expect, vi } from 'vitest';
import { readFile } from 'node:fs/promises';
vi.mock('server-only', () => ({}));
import {
  nativeCompanyReadAll,
  nativeOwnerExecute,
  nativeOwnerReadAll,
  nativeOwnerReadStatement,
  nativePortalGuard,
  nativePortalReadFirst,
} from '../../../modules/customer-authority/server/src/adapters/native-owner-read';
import { readExecutiveMetricProjection } from '../../../modules/customer-authority/server/src/adapters/executive-metric-projections';
import {
  CA_LOCK_COMMAND_LEDGER,
  CA_LOCK_COMPANY_PACKAGE_GRANTS,
  CA_LOCK_PORTAL_SOURCES,
  CA_LOCK_PORTAL_SUPPORT_SOURCES,
  nativeCustomerAuthorityLock,
} from '../../../modules/customer-authority/server/src/adapters/native-lock-plan';

const key = 'ERPX_NATIVE_CUSTOMER_AUTHORITY_READ_CONFIG';
const config = () => JSON.stringify({
  privateBaseUrl: 'http://127.0.0.1:44992',
  timeoutMs: 1000,
  holdings: [{ origin: 'https://acme.example.test', holdingSlug: 'acme', companyId: 'company' }],
});
const fetchPlan = (sql: string, values: unknown[]) => vi.fn(async () => new Response(
  JSON.stringify({ data: { statements: [{ sql, values }] } }),
  { status: 200, headers: { 'content-type': 'application/json' } },
));

describe('native Customer Authority change-history owner reads', () => {
  it('plans the owner statement and executes it on the caller unit', async () => {
    process.env[key] = config();
    const sql = 'SELECT * FROM customer_identity_change_events WHERE change_id=? ORDER BY version';
    vi.stubGlobal('fetch', fetchPlan(sql, ['change']));
    const seen: { sql: string; values: unknown[] }[] = [];
    const db = {
      prepare: (statement: string) => ({
        bind: (...values: unknown[]) => {
          seen.push({ sql: statement, values });
          return { all: async () => ({ results: [{ version: 1 }] }) };
        },
      }),
    };
    const result = await nativeOwnerReadAll('customer_authority_rd_identity_change_history', ['change'], db as never, 'acme');
    expect(result.results).toEqual([{ version: 1 }]);
    expect(seen).toEqual([{ sql, values: ['change'] }]);
    vi.unstubAllGlobals();
    delete process.env[key];
  });

  it('fails closed when the native owner read service is unconfigured', async () => {
    delete process.env[key];
    vi.stubGlobal('fetch', vi.fn(async () => { throw new Error('must not fetch'); }));
    await expect(nativeOwnerReadAll(
      'customer_authority_rd_duplicate_review_history',
      ['review'],
      { prepare: () => { throw new Error('must not prepare'); } } as never,
      'acme',
    )).rejects.toMatchObject({ code: 'CUSTOMER_AUTHORITY_NATIVE_READ_UNAVAILABLE', status: 503 });
    vi.unstubAllGlobals();
  });

  it('carries the exact owner discriminator for both history kinds', async () => {
    const bridge = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/native-owner-read.ts', import.meta.url), 'utf8');
    for (const retired of ['CA_RD_IDENTITY_CHANGE_HISTORY', 'CA_RD_DUPLICATE_REVIEW_HISTORY', 'CA_RD_IDENTITY_CHANGE_ROWS', 'CA_RD_DUPLICATE_REVIEW_ROWS', 'CA_RD_PACKAGE_OBLIGATION_FACTS', 'CA_RD_PORTAL_RELEASE_ALLOWED', 'CA_RD_PORTAL_ATTACHMENT_WITNESS', 'CA_RD_PORTAL_PURCHASE_SOURCE', 'CA_RD_PORTAL_BINDING_SCOPE', 'CA_RD_PORTAL_IDENTITY_CURRENT', 'CA_RD_PORTAL_WITHDRAW_LINK']) {
      expect(bridge, retired).not.toContain(retired);
    }
    const identity = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/identity.ts', import.meta.url), 'utf8');
    expect(identity).toContain("'customer_authority_rd_identity_change_history'");
    expect(identity).toContain("'customer_authority_rd_identity_change_rows'");
    const duplicates = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/duplicates.ts', import.meta.url), 'utf8');
    expect(duplicates).toContain("'customer_authority_rd_duplicate_review_history'");
    expect(duplicates).toContain("'customer_authority_rd_duplicate_review_rows'");
  });

  it('plans customer-access history reads on the caller unit', async () => {
    process.env[key] = config();
    for (const [kind, table] of [
      ['customer_authority_rd_access_events', 'customer_access_events'],
      ['customer_authority_rd_access_reads', 'customer_access_reads'],
    ] as const) {
      const sql = `SELECT * FROM ${table} WHERE binding_id=?`;
      vi.stubGlobal('fetch', fetchPlan(sql, ['binding']));
      const seen: { sql: string; values: unknown[] }[] = [];
      const db = {
        prepare: (statement: string) => ({
          bind: (...values: unknown[]) => {
            seen.push({ sql: statement, values });
            return { all: async () => ({ results: [{ version: 1 }] }) };
          },
        }),
      };
      const result = await nativeOwnerReadAll(kind, ['binding'], db as never, 'acme');
      expect(result.results).toEqual([{ version: 1 }]);
      expect(seen).toEqual([{ sql, values: ['binding'] }]);
    }
    vi.unstubAllGlobals();
    delete process.env[key];
  });

  it('carries the exact customer-access history discriminators in the native owner registry', async () => {
    const owner = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/owner_read_sql.rs', import.meta.url), 'utf8');
    expect(owner).toContain('pub const RD_ACCESS_EVENTS: &str = "customer_authority_rd_access_events";');
    expect(owner).toContain('pub const RD_ACCESS_READS: &str = "customer_authority_rd_access_reads";');
    const bridge = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/native-owner-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain('CA_RD_ACCESS_EVENTS');
    expect(bridge).not.toContain('CA_RD_ACCESS_READS');
    expect(bridge).not.toContain('CA_RD_SALES_REVIEW_COUNTS');
  });

  it('plans the bound-identity existence read on the caller unit', async () => {
    process.env[key] = config();
    const sql = 'SELECT 1 FROM customer_access_identities WHERE binding_id=?';
    vi.stubGlobal('fetch', fetchPlan(sql, ['binding']));
    const seen: { sql: string; values: unknown[] }[] = [];
    const db = {
      prepare: (statement: string) => ({
        bind: (...values: unknown[]) => {
          seen.push({ sql: statement, values });
          return { all: async () => ({ results: [{ '1': 1 }] }) };
        },
      }),
    };
    const result = await nativeOwnerReadAll('customer_authority_rd_access_identities', ['binding'], db as never, 'acme');
    expect(result.results).toEqual([{ '1': 1 }]);
    expect(seen).toEqual([{ sql, values: ['binding'] }]);
    vi.unstubAllGlobals();
    delete process.env[key];
  });

  it('carries the exact bound-identity discriminator', async () => {
    const bridge = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/native-owner-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain('export const CA_RD_ACCESS_IDENTITIES');
    const access = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/access.ts', import.meta.url), 'utf8');
    expect(access).toContain("'customer_authority_rd_access_identities'");
  });

  it('plans the pending duplicate-review metric count without executing it', async () => {
    process.env[key] = config();
    const sql = "SELECT 'Pending reviews' label,count(*)::text value FROM customer_duplicate_reviews WHERE company_id=? AND status='pending'";
    const fetchMock = vi.fn(async () => new Response(
      JSON.stringify({ data: { statements: [{ sql, values: ['company'] }] } }),
      { status: 200, headers: { 'content-type': 'application/json' } },
    ));
    vi.stubGlobal('fetch', fetchMock);
    const statement = await nativeOwnerReadStatement(
      'customer_authority_rd_duplicate_reviews_pending', ['company'], 'acme',
    );
    expect(statement).toEqual({ sql, values: ['company'] });
    expect(fetchMock).toHaveBeenCalledTimes(1);
    const body = JSON.parse(((fetchMock.mock.calls[0] as unknown as [URL, RequestInit])[1] as RequestInit).body as string);
    expect(body.kind).toBe('customer_authority_rd_duplicate_reviews_pending');
    expect(body.values).toEqual(['company']);
    vi.unstubAllGlobals();
    delete process.env[key];
  });

  it('carries the exact pending duplicate-review metric discriminator', async () => {
    const bridge = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/native-owner-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain('CA_RD_DUPLICATE_REVIEWS_PENDING');
    const projections = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/executive-metric-projections.ts', import.meta.url), 'utf8');
    expect(projections).toContain("'customer_authority_rd_duplicate_reviews_pending'");
  });
});

describe('native Customer Authority company-scoped transport', () => {
  it('resolves the holding from the caller Company and executes on its unit', async () => {
    process.env[key] = config();
    const sql = 'WITH scope AS(SELECT ?::text company_id) SELECT 1';
    const fetchMock = vi.fn(async () => new Response(
      JSON.stringify({ data: { statements: [{ sql, values: ['company'] }] } }),
      { status: 200, headers: { 'content-type': 'application/json' } },
    ));
    vi.stubGlobal('fetch', fetchMock);
    const seen: { sql: string; values: unknown[] }[] = [];
    const db = {
      prepare: (statement: string) => ({
        bind: (...values: unknown[]) => {
          seen.push({ sql: statement, values });
          return { all: async () => ({ results: [{ kind: 'binding' }] }) };
        },
      }),
    };
    const result = await nativeCompanyReadAll(
      'customer_authority_rd_package_obligation_facts', ['company'], db as never, 'company',
    );
    expect(result.results).toEqual([{ kind: 'binding' }]);
    expect(seen).toEqual([{ sql, values: ['company'] }]);
    const url = (fetchMock.mock.calls[0] as unknown as [URL])[0];
    expect(url.pathname).toBe('/api/v1/holdings/acme/customer-access/command-plan');
    vi.unstubAllGlobals();
    delete process.env[key];
  });

  it('fails closed when the Company maps to more than one holding', async () => {
    const raw = JSON.parse(config()) as { holdings: unknown[] };
    raw.holdings.push({ origin: 'https://other.example.test', holdingSlug: 'other', companyId: 'company' });
    process.env[key] = JSON.stringify(raw);
    vi.stubGlobal('fetch', vi.fn(async () => { throw new Error('must not fetch'); }));
    await expect(nativeCompanyReadAll(
      'customer_authority_rd_package_obligation_facts', ['company'], { prepare: () => { throw new Error('must not prepare'); } } as never, 'company',
    )).rejects.toMatchObject({ code: 'CUSTOMER_AUTHORITY_NATIVE_READ_UNAVAILABLE', status: 503 });
    vi.unstubAllGlobals();
    delete process.env[key];
  });

  it('executes one planned owner statement through the single shared transport', () => {
    const seen: { sql: string; values: unknown[] }[] = [];
    const db = {
      prepare: (statement: string) => ({
        bind: (...values: unknown[]) => {
          seen.push({ sql: statement, values });
          return { all: async () => ({ results: [] }) };
        },
      }),
    };
    void nativeOwnerExecute({ sql: 'SELECT 1', values: ['x'] }, db as never);
    expect(seen).toEqual([{ sql: 'SELECT 1', values: ['x'] }]);
  });
});

describe('executive duplicate-review pending metric owner read', () => {
  const nativeSql = "SELECT 'Pending reviews' label,count(*)::text value FROM customer_duplicate_reviews WHERE company_id=? AND status='pending'";
  const actor = { companyId: 'company', holdingSlug: 'acme' };
  const filters = { from: '2026-01-01', to: '2026-01-31', currency: 'USD' };

  it('plans the count on the native owner registry and executes its exact statement', async () => {
    process.env[key] = config();
    const fetchMock = vi.fn(async () => new Response(
      JSON.stringify({ data: { statements: [{ sql: nativeSql, values: ['company'] }] } }),
      { status: 200, headers: { 'content-type': 'application/json' } },
    ));
    vi.stubGlobal('fetch', fetchMock);
    const seen: { sql: string; values: unknown[] }[] = [];
    const db = {
      prepare: (statement: string) => ({
        bind: (...values: unknown[]) => {
          seen.push({ sql: statement, values });
          return { all: async () => ({ results: [{ label: 'Pending reviews', value: '3' }] }) };
        },
      }),
    };
    const result = await readExecutiveMetricProjection(
      db as never, actor as never, 'duplicate-reviews-pending', filters as never, 'default',
    );
    expect(result.raw).toEqual([{ label: 'Pending reviews', value: '3' }]);
    expect(seen).toEqual([{ sql: nativeSql, values: ['company'] }]);
    const body = JSON.parse(((fetchMock.mock.calls[0] as unknown as [URL, RequestInit])[1] as RequestInit).body as string);
    expect(body.kind).toBe('customer_authority_rd_duplicate_reviews_pending');
    expect(body.values).toEqual(['company']);
    vi.unstubAllGlobals();
    delete process.env[key];
  });

  it('fails closed when the native owner read service is unconfigured', async () => {
    delete process.env[key];
    vi.stubGlobal('fetch', vi.fn(async () => { throw new Error('must not fetch'); }));
    await expect(readExecutiveMetricProjection(
      { prepare: () => { throw new Error('must not prepare'); } } as never,
      actor as never, 'duplicate-reviews-pending', filters as never, 'default',
    )).rejects.toMatchObject({ code: 'CUSTOMER_AUTHORITY_NATIVE_READ_UNAVAILABLE', status: 503 });
    vi.unstubAllGlobals();
  });
});

describe('executive identity-change-events metric owner read', () => {
  const actor = { companyId: 'company', holdingSlug: 'acme' };
  const filters = { from: '2026-01-01', to: '2026-01-31', currency: 'USD' };
  const from = Date.parse(filters.from), to = Date.parse(filters.to) + 86400000;
  const monthSql = "SELECT to_char(to_timestamp(e.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,count(*)::text value FROM customer_identity_change_events e JOIN customer_identity_changes c ON c.id=e.change_id WHERE c.company_id=? AND e.created_at>=? AND e.created_at<? GROUP BY 1 ORDER BY 1";
  const actionSql = "SELECT e.action label,count(*)::text value FROM customer_identity_change_events e JOIN customer_identity_changes c ON c.id=e.change_id WHERE c.company_id=? AND e.created_at>=? AND e.created_at<? GROUP BY 1 ORDER BY 1";

  it('carries the exact identity-change-events breakdown discriminators', async () => {
    const bridge = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/native-owner-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain('CA_RD_IDENTITY_CHANGE_EVENTS_MONTH');
    expect(bridge).not.toContain('CA_RD_IDENTITY_CHANGE_EVENTS_ACTION');
    const projections = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/executive-metric-projections.ts', import.meta.url), 'utf8');
    expect(projections).toContain("'customer_authority_rd_identity_change_events_month'");
    expect(projections).toContain("'customer_authority_rd_identity_change_events_action'");
  });

  it.each([
    ['default', 'customer_authority_rd_identity_change_events_month', monthSql],
    ['month', 'customer_authority_rd_identity_change_events_month', monthSql],
    ['status', 'customer_authority_rd_identity_change_events_action', actionSql],
  ] as const)('plans the native %s breakdown and executes its exact statement', async (breakdown, kind, nativeSql) => {
    process.env[key] = config();
    const fetchMock = vi.fn(async () => new Response(
      JSON.stringify({ data: { statements: [{ sql: nativeSql, values: [actor.companyId, from, to] }] } }),
      { status: 200, headers: { 'content-type': 'application/json' } },
    ));
    vi.stubGlobal('fetch', fetchMock);
    const seen: { sql: string; values: unknown[] }[] = [];
    const db = {
      prepare: (statement: string) => ({
        bind: (...values: unknown[]) => {
          seen.push({ sql: statement, values });
          return { all: async () => ({ results: [{ label: 'x', value: '3' }] }) };
        },
      }),
    };
    const result = await readExecutiveMetricProjection(
      db as never, actor as never, 'identity-change-events', filters as never, breakdown,
    );
    expect(result.raw).toEqual([{ label: 'x', value: '3' }]);
    expect(seen).toEqual([{ sql: nativeSql, values: [actor.companyId, from, to] }]);
    const body = JSON.parse(((fetchMock.mock.calls[0] as unknown as [URL, RequestInit])[1] as RequestInit).body as string);
    expect(body.kind).toBe(kind);
    expect(body.values).toEqual([actor.companyId, from, to]);
    vi.unstubAllGlobals();
    delete process.env[key];
  });

  it('fails closed when the native owner read service is unconfigured', async () => {
    delete process.env[key];
    vi.stubGlobal('fetch', vi.fn(async () => { throw new Error('must not fetch'); }));
    await expect(readExecutiveMetricProjection(
      { prepare: () => { throw new Error('must not prepare'); } } as never,
      actor as never, 'identity-change-events', filters as never, 'default',
    )).rejects.toMatchObject({ code: 'CUSTOMER_AUTHORITY_NATIVE_READ_UNAVAILABLE', status: 503 });
    vi.unstubAllGlobals();
    delete process.env[key];
  });
});

describe('customer authority portal native read port cutover', () => {
  it('advertises the exact registered portal support/binding read discriminators in the native owner registry', async () => {
    const rust = await readFile(new URL('../../../modules/customer-authority/server/src/public/portal_read.rs', import.meta.url), 'utf8');
    for (const [symbol, kind] of [
      ['RD_SUPPORT_INSTALLED', 'portal-support.installed'],
      ['RD_SUPPORT_LATEST_RESPONSE', 'portal-support.latest-response'],
      ['RD_SUPPORT_REQUEST_SOURCE', 'portal-support.request-source'],
      ['RD_SUPPORT_THREADS', 'portal-support.threads'],
      ['RD_SUPPORT_REQUEST_ID', 'portal-support.request-id'],
      ['RD_SUPPORT_STAFF_BINDING', 'portal-support.staff-binding'],
      ['RD_BINDING_LOCK', 'portal-binding.lock'],
      ['RD_BINDING_IDENTITY_EXISTS', 'portal-binding.identity-exists'],
    ] as const) {
      expect(rust).toContain(`pub const ${symbol}: &str = "${kind}";`);
    }
    const owner = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/owner_read_sql.rs', import.meta.url), 'utf8');
    expect(owner).toContain('pub const RD_PORTAL_PROJECTION_CORE: &str = "customer_authority_rd_portal_projection_core";');
    expect(owner).toContain('pub const RD_PORTAL_PROJECTION_CURRENT: &str = "customer_authority_rd_portal_projection_current";');
    const bridge = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/native-owner-read.ts', import.meta.url), 'utf8');
    for (const retired of ['CA_RD_PORTAL_INSTALLED', 'CA_RD_PORTAL_LATEST_RESPONSE', 'CA_RD_PORTAL_REQUEST_SOURCE', 'CA_RD_PORTAL_THREADS', 'CA_RD_PORTAL_REQUEST_ID', 'CA_RD_PORTAL_STAFF_BINDING', 'CA_RD_PORTAL_BINDING_LOCK', 'CA_RD_PORTAL_IDENTITY_EXISTS', 'CA_RD_PORTAL_PROJECTION_CORE', 'CA_RD_PORTAL_PROJECTION_CURRENT', 'export async function nativePortalReadStatement', 'export async function nativeCompanyReadStatement']) {
      expect(bridge, retired).not.toContain(retired);
    }
  });

  it('plans the staff-binding read on the native owner port without a TS literal', async () => {
    process.env[key] = config();
    const values = ['binding', 'company', 'branch', 'branch', null, null];
    const sql = 'SELECT binding.id,binding.created_by,binding.status,binding.expires_at FROM customer_access_bindings binding JOIN commerce_orders original ON original.id=binding.order_id AND original.company_id=binding.company_id AND original.party_id=binding.customer_id AND original.kind IN (\'quote\',\'sales\') WHERE binding.id=? AND binding.company_id=? AND (?::text IS NULL OR original.branch_id=?) AND (?::text IS NULL OR original.department_id=?)';
    const fetchMock = vi.fn(async () => new Response(
      JSON.stringify({ data: { statements: [{ sql, values }] } }),
      { status: 200, headers: { 'content-type': 'application/json' } },
    ));
    vi.stubGlobal('fetch', fetchMock);
    const statement = await nativeOwnerReadStatement('portal-support.staff-binding', values, 'acme');
    expect(statement).toEqual({ sql, values });
    const body = JSON.parse(((fetchMock.mock.calls[0] as unknown as [URL, RequestInit])[1] as RequestInit).body as string);
    expect(body.kind).toBe('portal-support.staff-binding');
    expect(body.values).toEqual(values);
    vi.unstubAllGlobals();
    delete process.env[key];
  });

  it('fails closed for the portal read when the native service is unconfigured', async () => {
    delete process.env[key];
    vi.stubGlobal('fetch', vi.fn(async () => { throw new Error('must not fetch'); }));
    await expect(nativeOwnerReadStatement('portal-support.staff-binding', ['binding'], 'acme')).rejects.toMatchObject({
      code: 'CUSTOMER_AUTHORITY_NATIVE_READ_UNAVAILABLE', status: 503,
    });
    vi.unstubAllGlobals();
  });

  it('resolves the portal holding from a single configured holding', async () => {
    process.env[key] = config();
    const sql = 'SELECT to_regclass(\x27customer_portal_support_responses\x27) IS NOT NULL installed';
    const fetchMock = vi.fn(async () => new Response(
      JSON.stringify({ data: { statements: [{ sql, values: [] }] } }),
      { status: 200, headers: { 'content-type': 'application/json' } },
    ));
    vi.stubGlobal('fetch', fetchMock);
    const seen: { sql: string; values: unknown[] }[] = [];
    const db = { prepare: (plannedSql: string) => ({ bind: (...bindValues: unknown[]) => { seen.push({ sql: plannedSql, values: bindValues }); return { first: async () => ({ installed: true }), all: async () => ({ results: [] }) }; } }) };
    const row = await nativePortalReadFirst('portal-support.installed', [], db as never);
    expect(row).toEqual({ installed: true });
    expect(seen).toEqual([{ sql, values: [] }]);
    const url = (fetchMock.mock.calls[0] as unknown as [URL])[0];
    expect(url.pathname).toBe('/api/v1/holdings/acme/customer-access/command-plan');
    vi.unstubAllGlobals();
    delete process.env[key];
  });

  it('uses the designated portal holding when several holdings are configured', async () => {
    const raw = JSON.parse(config()) as object;
    (raw as { holdings: unknown[] }).holdings = [
      ...(raw as { holdings: unknown[] }).holdings,
      { origin: 'https://other.example.test', holdingSlug: 'other', companyId: 'other-company' },
    ];
    (raw as { portalHoldingSlug: string }).portalHoldingSlug = 'other';
    process.env[key] = JSON.stringify(raw);
    const fetchMock = vi.fn(async () => new Response(
      JSON.stringify({ data: { statements: [{ sql: 'SELECT 1', values: [] }] } }),
      { status: 200, headers: { 'content-type': 'application/json' } },
    ));
    vi.stubGlobal('fetch', fetchMock);
    const stubDb = { prepare: () => ({ bind: () => ({ first: async () => ({ installed: true }), all: async () => ({ results: [] }) }) }) };
    await nativePortalReadFirst('portal-support.installed', [], stubDb as never);
    const url = (fetchMock.mock.calls[0] as unknown as [URL])[0];
    expect(url.pathname).toBe('/api/v1/holdings/other/customer-access/command-plan');
    expect(((fetchMock.mock.calls[0] as unknown as [URL, RequestInit])[1] as RequestInit).headers)
      .toMatchObject({ 'x-erpx-context-company': 'other-company' });
    vi.unstubAllGlobals();
    delete process.env[key];
  });

  it('fails closed when the portal holding is ambiguous or misconfigured', async () => {
    const raw = JSON.parse(config()) as object;
    (raw as { holdings: unknown[] }).holdings = [
      ...(raw as { holdings: unknown[] }).holdings,
      { origin: 'https://other.example.test', holdingSlug: 'other', companyId: 'other-company' },
    ];
    process.env[key] = JSON.stringify(raw);
    vi.stubGlobal('fetch', vi.fn(async () => { throw new Error('must not fetch'); }));
    await expect(nativePortalReadFirst('portal-support.installed', [], { prepare: () => { throw new Error('must not prepare'); } } as never)).rejects.toMatchObject({
      code: 'CUSTOMER_AUTHORITY_NATIVE_READ_UNAVAILABLE', status: 503,
    });
    (raw as { portalHoldingSlug: string }).portalHoldingSlug = 'missing';
    process.env[key] = JSON.stringify(raw);
    await expect(nativePortalReadFirst('portal-support.installed', [], { prepare: () => { throw new Error('must not prepare'); } } as never)).rejects.toMatchObject({
      code: 'CUSTOMER_AUTHORITY_NATIVE_READ_UNAVAILABLE', status: 503,
    });
    vi.unstubAllGlobals();
    delete process.env[key];
  });

  it('keeps no TypeScript SQL mirror in the installed-probe and binding-lock consumers', async () => {
    const sources = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/portal-support-sources.ts', import.meta.url), 'utf8');
    const access = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/portal-access.ts', import.meta.url), 'utf8');
    expect(sources).not.toContain('to_regclass(');
    expect(sources).not.toContain('CA_RD_PORTAL_INSTALLED');
    expect(sources).not.toContain('nativePortalReadFirst');
    expect(sources).not.toContain('portalSupportInstalled');
    expect(sources).toContain('CA_LOCK_PORTAL_SUPPORT_SOURCES');
    expect(access).not.toContain('FOR UPDATE');
    expect(access).toContain("'customer_authority_rd_portal_binding_scope'");
    expect(access).not.toContain('CA_RD_PORTAL_BINDING_SCOPE');
    expect(access).not.toContain('CA_RD_PORTAL_BINDING_LOCK');
    expect(access).toContain('nativePortalReadFirst');
    expect(access).not.toContain('.prepare(');
  });

  it('executes the sole JSON leases on the caller unit with the Rust-bound contract', async () => {
    const leases = {
      [CA_LOCK_COMPANY_PACKAGE_GRANTS]: 'LOCK TABLE company_package_grants IN SHARE ROW EXCLUSIVE MODE',
      [CA_LOCK_PORTAL_SOURCES]: 'LOCK TABLE customer_access_bindings,customer_access_events,customer_access_identities,customer_access_reads IN SHARE ROW EXCLUSIVE MODE',
      [CA_LOCK_PORTAL_SUPPORT_SOURCES]: 'LOCK TABLE customer_portal_support_responses,customer_portal_support_acknowledgements,customer_portal_support_closures IN SHARE ROW EXCLUSIVE MODE',
      [CA_LOCK_COMMAND_LEDGER]: 'LOCK TABLE command_receipts,audit_events,outbox_events IN SHARE MODE',
    };
    const seen: string[] = [];
    const db = {
      prepare: (sql: string) => ({
        bind: (...values: unknown[]) => {
          expect(values).toEqual([]);
          seen.push(sql);
          return {};
        },
      }),
    };
    for (const kind of Object.keys(leases)) nativeCustomerAuthorityLock(db as never, kind);
    expect(seen).toEqual(Object.values(leases));
    expect(() => nativeCustomerAuthorityLock(db as never, 'customer_authority_lock_unknown')).toThrow('CUSTOMER_AUTHORITY_LOCK_PLAN_INVALID');
    const contract = JSON.parse(await readFile(new URL('../../../modules/customer-authority/server/src/adapters/customer-authority-lock-plan-sources.json', import.meta.url), 'utf8')) as Record<string, string>;
    expect(contract).toEqual(leases);
    const rust = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/native_lock_plan.rs', import.meta.url), 'utf8');
    expect(rust).toContain('include_str!("customer-authority-lock-plan-sources.json")');
    expect(rust).toContain('ca_lock_plan_sql');
    expect(rust).toContain('ca_lock_plan_bind_count');
    const bridge = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/native-lock-plan.ts', import.meta.url), 'utf8');
    expect(bridge).toContain('also bound into Rust');
  });
});

describe('customer authority access-sources native read cutover', () => {
  const owner = (file: string) => new URL(`../../../modules/customer-authority/server/src/${file}`, import.meta.url);

  it('retains the workspace source reader and mounts the public root in Axum', async () => {
    const adapter = await readFile(owner('adapters/access.ts'), 'utf8');
    expect(adapter).toContain("'customer_authority_rd_access_sources'");
    const ingress = await readFile(owner('adapters/access_http.rs'), 'utf8');
    expect(ingress).toContain('/api/v1/holdings/{holding_slug}/customer-access/browser-ingress/root');
  });

  it('removes all three Next Customer Access route files', async () => {
    const prefix = 'api/v1/holdings/[holdingSlug]/customer-access/route.ts';
    for (const directory of ['apps/sales/src/app', 'apps/compat/src/app', 'modules/sales/ui/src/routes']) {
      const route = new URL(`../../../${directory}/${prefix}`, import.meta.url);
      await expect(readFile(route, 'utf8')).rejects.toMatchObject({ code: 'ENOENT' });
    }
  });
});

describe('customer authority portal attachment binding-current read family', () => {
  const adapter = (name: string) => new URL(`../../../modules/customer-authority/server/src/adapters/${name}`, import.meta.url);

  it('keeps one fixed owner read shared by the read and withdraw fences', async () => {
    const proof = await readFile(adapter('attachment-withdraw-proof.ts'), 'utf8');
    const read = await readFile(adapter('attachment-read.ts'), 'utf8');
    // One canonical owner read kind; both surfaces plan it through the native
    // transport so the private read and the Files withdraw proof cannot drift.
    for (const source of [proof, read]) {
      expect(source).toContain("'customer_authority_rd_portal_identity_current'");
      expect(source).not.toContain('CA_RD_PORTAL_IDENTITY_CURRENT');
      expect(source).not.toContain('FROM customer_access_bindings binding JOIN');
    }
    expect(proof).toContain("'customer_authority_rd_portal_withdraw_link'");
    expect(proof).not.toContain('CA_RD_PORTAL_WITHDRAW_LINK');
    expect(proof).toContain('nativePortalReadFirst');
    expect(read).toContain('nativeOwnerReadFirst');
  });
});

describe('customer authority assignment-projection existence core retired', () => {
  it('retired TS eligibility helpers are absent and the native owner plan carries the manager predicate', async () => {
    const { existsSync } = await import('node:fs');
    const base = '../../../modules/customer-authority/server/src/adapters/';
    expect(existsSync(new URL(base + 'assignment-eligibility-source.ts', import.meta.url))).toBe(false);
    expect(existsSync(new URL(base + 'manager-eligibility.ts', import.meta.url))).toBe(false);
    const owner = await readFile(new URL(base + 'owner_read_sql.rs', import.meta.url), 'utf8');
    expect(owner).toContain("iam_role_allows(a.role,a.company_id,'commerce.approve')");
    expect(owner).toContain("a.scope_kind='holding'");
    expect(owner).toContain('actor_eligible');
    const accessSrc = await readFile(new URL(base + 'access.ts', import.meta.url), 'utf8');
    expect(accessSrc).toContain("'customer_authority_rd_access_binding'");
    expect(accessSrc).not.toContain('assignmentSource(');
  });
});

describe('customer authority portal binding version guard', () => {
  it('carries the exact owner discriminator', async () => {
    const bridge = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/native-owner-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain('CA_GD_PORTAL_BINDING_VERSION');
    const facts = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/attachments-portal-facts.ts', import.meta.url), 'utf8');
    expect(facts).toContain("'customer_authority_gd_portal_binding_version'");
  });

  it('keeps the fixed binding predicate in the native owner guard registry', async () => {
    const owner = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/owner_read_sql.rs', import.meta.url), 'utf8');
    expect(owner).toContain('GD_PORTAL_BINDING_VERSION');
    expect(owner).toContain(
      "EXISTS(SELECT 1 FROM customer_access_bindings WHERE id=$1 AND company_id=$2 AND version=$3 ",
    );
    expect(owner).toContain("AND status='approved' AND expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)");
  });

  it('defers planning and the Workflow assertion to the caller unit', () => {
    const guard = nativePortalGuard('customer_authority_gd_portal_binding_version', 'key', 'attachment-owner-0', ['target', 'company', 1], {} as never);
    expect(guard).toMatchObject({ __nativeWrite: true, __nativeGuard: true });
    expect(typeof guard.run).toBe('function');
  });
});

describe('customer authority portal release gate dedupe', () => {
  const gate = () => new URL('../../../modules/customer-authority/server/src/adapters/portal-release-gate.ts', import.meta.url);
  const shared = () => new URL('../../../modules/customer-authority/server/src/adapters/customer-authority-read-tail-r28-sources.ts', import.meta.url);

  it('keeps one aliased gate source and one shared read builder for both forms', async () => {
    const src = await readFile(gate(), 'utf8');
    // Attachment purchases, portal purchases/access and support commands all
    // reach the gate through these two helpers; one source literal prevents the
    // Company alias from drifting. r28 further shares the outer SELECT template
    // across the aliased read and the wrapped command assertion.
    expect(src.match(/\bSELECT\b/g) ?? []).toHaveLength(0);
    expect(src).toContain("'customer_authority_rd_portal_release_allowed'");
    expect(src).not.toContain('CA_RD_PORTAL_RELEASE_ALLOWED');
    expect(src).toContain('nativePortalReadFirst');
    expect(src).toContain('nativeOwnerReadFirst');
    expect(src).not.toContain('releaseGateRead');
    expect(src).not.toContain('gateSource');
    const { existsSync } = await import('node:fs');
    expect(existsSync(shared())).toBe(false);
    const owner = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/owner_read_sql.rs', import.meta.url), 'utf8');
    expect(owner).toContain('SQL_RD_PORTAL_RELEASE_ALLOWED');
  });
});

describe('customer authority portal support responses source dedupe', () => {
  const sources = () => new URL('../../../modules/customer-authority/server/src/adapters/portal-support-sources.ts', import.meta.url);
  const portalRead = () => new URL('../../../modules/customer-authority/server/src/public/portal_read.rs', import.meta.url);
  it('keeps the same support-table SQL in the native portal fragments for every settlement and lateral caller', async () => {
    const support = await readFile(sources(), 'utf8');
    expect(support).not.toContain('portalSupportResponsesSource');
    expect(support).not.toContain('portalSupportSettlementSources');
    expect(support).not.toContain('supportSource');
    const rust = await readFile(portalRead(), 'utf8');
    expect(rust).toContain('pub const RESPONSE_SOURCE_SQL: &str = "SELECT * FROM customer_portal_support_responses";');
    expect(rust).toContain('const FRAG_SUPPORT_ACK_SOURCE: &str = "SELECT * FROM customer_portal_support_acknowledgements";');
    expect(rust).toContain('const FRAG_SUPPORT_CLOSURE_SOURCE: &str = "SELECT * FROM customer_portal_support_closures";');
    for (const name of ['portal-support.response-source', 'portal-support.acknowledgement-source', 'portal-support.closure-source']) {
      expect(rust).toContain(`name: "${name}"`);
    }
  });
});

describe('customer authority portal/access binding source dedupe', () => {
  const binding = () => new URL('../../../modules/customer-authority/server/src/adapters/portal-binding-source.ts', import.meta.url);
  const access = () => new URL('../../../modules/customer-authority/server/src/adapters/portal-access.ts', import.meta.url);
  const facts = () => new URL('../../../modules/customer-authority/server/src/adapters/attachments-portal-facts.ts', import.meta.url);

  it('keeps one byte-identical binding core shared by access scope and attachment facts', async () => {
    await expect(readFile(binding(), 'utf8')).rejects.toMatchObject({ code: 'ENOENT' });
    const owner = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/owner_read_sql.rs', import.meta.url), 'utf8');
    // Both readers previously carried the same projection/FROM/JOIN core;
    // the native scope and facts plans keep that exact fragment head (with
    // and without the leading b.id column) while the purchase predicate is
    // proved by separate fixed reads.
    expect(owner).toContain('pub const RD_PORTAL_BINDING_SCOPE: &str = "customer_authority_rd_portal_binding_scope";');
    expect(owner).toContain('"SELECT b.id,b.company_id,o.branch_id,o.department_id,b.version\\n"');
    expect(owner).toContain('"SELECT b.company_id,o.branch_id,o.department_id,b.version\\n"');
    expect(owner).toContain('"    FROM customer_access_bindings b\\n"');
    expect(owner).toContain('") o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id\\n"');
    const accessSrc = await readFile(access(), 'utf8');
    const factsSrc = await readFile(facts(), 'utf8');
    expect(accessSrc).toContain("'customer_authority_rd_portal_binding_scope'");
    expect(accessSrc).not.toContain('CA_RD_PORTAL_BINDING_SCOPE');
    expect(accessSrc).not.toContain('portalBindingSource');
    expect(accessSrc).not.toContain('SELECT b.id,b.company_id,o.branch_id,o.department_id,b.version');
    expect(factsSrc).toContain("'customer_authority_rd_portal_binding_facts_external'");
    expect(factsSrc).toContain("'customer_authority_rd_portal_binding_facts_staff'");
    const bridge = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/native-owner-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain('CA_RD_PORTAL_BINDING_FACTS_EXTERNAL');
    expect(bridge).not.toContain('CA_RD_PORTAL_BINDING_FACTS_STAFF');
    expect(factsSrc).not.toContain('portalBindingSource');
    expect(factsSrc).not.toContain('SELECT b.company_id,o.branch_id,o.department_id,b.version');
  });
});

describe('customer authority portal purchase binding read core dedupe', () => {
  const helper = () => new URL('../../../modules/customer-authority/server/src/adapters/portal-purchase-binding-source.ts', import.meta.url);
  const portal = () => new URL('../../../modules/customer-authority/server/src/adapters/portal-purchases.ts', import.meta.url);
  const attach = () => new URL('../../../modules/customer-authority/server/src/adapters/attachment-purchases.ts', import.meta.url);
  const read = () => new URL('../../../modules/customer-authority/server/src/adapters/attachment-read.ts', import.meta.url);

  it('keeps the purchase instances in the native owner after the TypeScript fragment retired', async () => {
    await expect(readFile(helper(), 'utf8')).rejects.toMatchObject({ code: 'ENOENT' });
    const owner = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/owner_read_sql.rs', import.meta.url), 'utf8');
    expect(owner).toContain('pub const RD_PORTAL_PURCHASE_SOURCE: &str = "customer_authority_rd_portal_purchase_source";');
    expect(owner).toContain('pub const RD_PORTAL_PURCHASE_WITNESS_STAFF: &str = "customer_authority_rd_portal_purchase_witness_staff";');
    expect(owner).toContain('pub const RD_PORTAL_PURCHASE_WITNESS_EXTERNAL: &str = "customer_authority_rd_portal_purchase_witness_external";');
    expect(owner).toContain('pub const RD_PORTAL_ATTACHMENT_WITNESS: &str = "customer_authority_rd_portal_attachment_witness";');
    expect(owner).toContain('const SQL_RD_PORTAL_PURCHASE_SOURCE: &str = concat!(');
    expect(owner).toContain('const SQL_RD_PORTAL_PURCHASE_WITNESS_STAFF: &str = concat!(');
    expect(owner).toContain('const SQL_RD_PORTAL_PURCHASE_WITNESS_EXTERNAL: &str = concat!(');
    expect(owner).toContain('const SQL_RD_PORTAL_ATTACHMENT_WITNESS: &str = concat!(');
    expect(owner).toContain('" FROM customer_access_bindings b JOIN ("');
  });

  it('pins the exact native portal purchase source SQL', async () => {
    const owner = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/owner_read_sql.rs', import.meta.url), 'utf8');
    // Rust whitespace is authority: two-space jsonb continuation lines,
    // newline before FROM, quote-before-sales kind order and $n binds.
    expect(owner).toContain('"SELECT b.id,b.company_id,o.branch_id,o.department_id,b.created_by,b.version,o.state source_state,\\n"');
    expect(owner).toContain('"  jsonb_build_array(b.id,b.company_id,b.order_id,b.customer_id,b.email,o.id,o.company_id,o.branch_id,o.department_id,o.kind,o.party_id,o.state)::text identity,\\n"');
    expect(owner).toContain('"  jsonb_build_array(to_jsonb(b),o.id,o.company_id,o.branch_id,o.department_id,o.kind,o.party_id,o.state)::text image\\n"');
    expect(owner).toContain('" FROM customer_access_bindings b JOIN ("');
    expect(owner).toContain(`") o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id AND o.kind IN ('quote','sales') WHERE b.id=$1 AND b.company_id=$2 AND ($3::text IS NULL OR o.branch_id=$4) AND ($5::text IS NULL OR o.department_id=$6)"`);
  });

  it('pins the exact native attachment purchase witness SQL for both scopes', async () => {
    const owner = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/owner_read_sql.rs', import.meta.url), 'utf8');
    // Rust adds the witness alias and single-line FROM/JOIN spacing; the
    // external scope keeps the state, identity-join and approval clauses.
    expect(owner).toContain(`"SELECT jsonb_build_array(to_jsonb(b)-'version'-'updated_at',o.id,o.company_id,o.branch_id,o.department_id,o.kind,o.party_id,o.version,o.state)::text witness "`);
    expect(owner).toContain(`"SELECT jsonb_build_array(to_jsonb(b)-'version'-'updated_at',o.id,o.company_id,o.branch_id,o.department_id,o.kind,o.party_id,o.version,o.state,i.binding_id,i.user_id,i.email,i.bound_at)::text witness "`);
    expect(owner).toContain(`") o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id AND o.kind IN ('sales','quote') "`);
    expect(owner).toContain(`") o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id AND o.kind IN ('sales','quote') AND o.state IN ('confirmed','converted','partially_fulfilled','fulfilled') "`);
    expect(owner).toContain('" JOIN customer_access_identities i ON i.binding_id=b.id AND i.user_id=$1 AND i.email=$2 "');
    expect(owner).toContain('" WHERE b.id=$1 AND b.company_id=$2 AND ($3::text IS NULL OR o.branch_id=$4) AND ($5::text IS NULL OR o.department_id=$6)"');
    expect(owner).toContain(`" WHERE b.id=$3 AND b.company_id=$4 AND b.status='approved' AND b.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND b.email=$5"`);
  });

  it('pins the exact native attachment read witness SQL', async () => {
    const owner = await readFile(new URL('../../../modules/customer-authority/server/src/adapters/owner_read_sql.rs', import.meta.url), 'utf8');
    expect(owner).toContain(`"SELECT jsonb_build_object('binding',to_jsonb(b),'order',to_jsonb(o),\\n"`);
    expect(owner).toContain(`" 'identities',(SELECT jsonb_agg(to_jsonb(i) ORDER BY i.user_id) FROM customer_access_identities i WHERE i.binding_id=b.id))::text image\\n"`);
    expect(owner).toContain(`") o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id AND o.kind IN ('sales','quote')\\n"`);
    expect(owner).toContain('" WHERE b.id=$1 AND b.company_id=$2"');
  });

  it('routes the point reads through fixed owner kinds and keeps the assertion core', async () => {
    const portalSrc = await readFile(portal(), 'utf8');
    const attachSrc = await readFile(attach(), 'utf8');
    const readSrc = await readFile(read(), 'utf8');
    expect(portalSrc).toContain("'customer_authority_rd_portal_purchase_source'");
    expect(portalSrc).not.toContain('CA_RD_PORTAL_PURCHASE_SOURCE');
    expect(attachSrc).toContain("'customer_authority_rd_portal_purchase_witness_staff'");
    expect(attachSrc).toContain("'customer_authority_rd_portal_purchase_witness_external'");
    expect(attachSrc).toContain("'customer_authority_gd_portal_file_source_staff'");
    expect(attachSrc).toContain("'customer_authority_gd_portal_file_source_external'");
    expect(attachSrc).toContain('nativeOwnerGuard');
    expect(attachSrc).not.toContain('portalPurchaseBindingSource');
    expect(readSrc).toContain("'customer_authority_rd_portal_attachment_witness'");
    expect(readSrc).not.toContain('CA_RD_PORTAL_ATTACHMENT_WITNESS');
    expect(portalSrc).not.toContain('o.party_id=b.customer_id AND o.kind IN (');
    expect(attachSrc).not.toContain('o.party_id=b.customer_id AND o.kind IN (');
    expect(readSrc).not.toContain('o.party_id=b.customer_id AND o.kind IN (');
  });
});
