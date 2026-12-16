import { readFileSync } from 'node:fs';
import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));

import {
  createNativeOrganizationClient,
  NativeOrganizationError,
  type NativeOrganizationPageContext,
} from '../../../modules/organization/ui/src/adapters/server/native-organization';
import { nativeOrganizationAcceptance } from '@erpx/organization-ui/lib/native-organization';

const actor: NativeOrganizationPageContext = {
  userId: 'user-1',
  holdingId: 'h001',
  holdingSlug: 'acme',
  companyId: 'company',
  branchId: null,
  departmentId: null,
  assignmentId: 'assignment-1',
  role: 'holding_owner',
  assignmentScope: 'holding',
  scope: { kind: 'holding' },
  authority: { revision: 7, assignmentVersion: 1 },
  modules: ['people'],
  iam: { permissions: ['organization.manage'], personUserIds: ['person-user'] },
};

const incoming = new Headers({ host: 'acme.example.test', cookie: 'erpx_session=current' });
const configuration = {
  privateBaseUrl: 'http://127.0.0.1:3999',
  holdings: [{ origin: 'https://acme.example.test', holdingSlug: 'acme', holdingId: 'h001' }],
  timeoutMs: 1_000,
} as const;

const complete = {
  data: {
    companyId: 'company',
    status: 'submitted',
    version: 3,
    checks: [
      { id: 'company-active', label: 'Company identity is active', ready: true, owner: 'Company administrator', detail: 'Acme' },
      { id: 'branch-ready', label: 'At least one active branch', ready: true, owner: 'Company administrator', detail: '2 active branch(es)' },
      { id: 'levels-ready', label: 'Six numbered staff levels', ready: true, owner: 'Company HR administrator', detail: 'Levels 1–6 are installed.' },
      { id: 'ceo-ready', label: 'Active CEO position', ready: true, owner: 'People administrator', detail: 'One active CEO position is configured.' },
      { id: 'staff-ready', label: 'Active staff have an organization placement', ready: true, owner: 'People manager', detail: 'All active staff have a level and position.' },
    ],
    blockers: [],
    canSubmit: false,
    canReview: true,
    canRevoke: false,
    requestedBy: 'requester-1',
    reviewedBy: null,
    reason: 'Ready for review',
    reviewReason: null,
    updatedAt: 12,
    events: [
      { id: 'event-1', action: 'submitted', actor_id: 'requester-1', version: 3, reason: 'Ready for review', created_at: 12 },
    ],
  },
};

type Call = { method: string; url: string; headers: Headers };
function client(response: unknown) {
  const calls: Call[] = [];
  const transport = async (
    method: 'GET' | 'POST',
    url: URL,
    headers: Headers,
    _body: string | undefined,
  ) => {
    calls.push({ method, url: url.toString(), headers });
    return new Response(JSON.stringify(response), {
      status: 200,
      headers: { 'content-type': 'application/json' },
    });
  };
  return { calls, api: createNativeOrganizationClient(configuration, transport) };
}

describe('native organization/acceptance read client', () => {
  it('accepts the complete owner payload field-for-field and routes by Holding', async () => {
    const { api, calls } = client(complete);
    const result = await api.acceptance(incoming, actor);
    expect(result).toEqual(complete.data);
    expect(result.checks).toHaveLength(5);
    expect(result.events[0]?.actor_id).toBe('requester-1');
    expect(calls).toHaveLength(1);
    expect(calls[0]?.method).toBe('GET');
    expect(calls[0]?.url).toBe(
      'http://127.0.0.1:3999/api/v1/holdings/acme/people/organization/acceptance',
    );
    expect(calls[0]?.headers.get('x-erpx-context-company')).toBe('company');
    expect(calls[0]?.headers.get('x-erpx-context-assignment')).toBe('assignment-1');
    expect(calls[0]?.headers.get('x-erpx-context-person-ids')).toBe('person-user');
    expect(calls[0]?.headers.get('x-erpx-context-scope')).toBe('holding');
  });

  it('fails closed on a partial or malformed reply', async () => {
    const missing = structuredClone(complete) as { data: Record<string, unknown> };
    delete missing.data.canReview;
    await expect(client(missing).api.acceptance(incoming, actor)).rejects.toMatchObject({
      code: 'NATIVE_ORGANIZATION_RESPONSE_INVALID',
    });
    const badCheck = structuredClone(complete) as {
      data: { checks: Record<string, unknown>[] };
    };
    badCheck.data.checks[0]!.ready = 'yes';
    await expect(client(badCheck).api.acceptance(incoming, actor)).rejects.toMatchObject({
      code: 'NATIVE_ORGANIZATION_RESPONSE_INVALID',
    });
    const badStatus = structuredClone(complete) as { data: { status: string } };
    badStatus.data.status = 'unknown';
    await expect(client(badStatus).api.acceptance(incoming, actor)).rejects.toMatchObject({
      code: 'NATIVE_ORGANIZATION_RESPONSE_INVALID',
    });
  });

  it('fails closed when a configured transport is unavailable', async () => {
    const transport = async () =>
      new Response(null, { status: 503, headers: { 'content-type': 'application/json' } });
    await expect(
      createNativeOrganizationClient(configuration, transport).acceptance(incoming, actor),
    ).rejects.toMatchObject({ code: 'NATIVE_ORGANIZATION_UNAVAILABLE', status: 503 });
  });
});

describe('nativeOrganizationAcceptance route contract', () => {
  const original = process.env.ERPX_NATIVE_ORGANIZATION_CONFIG;
  afterEach(() => {
    if (original === undefined) delete process.env.ERPX_NATIVE_ORGANIZATION_CONFIG;
    else process.env.ERPX_NATIVE_ORGANIZATION_CONFIG = original;
  });

  it('returns undefined without native configuration so the GET fails closed', async () => {
    delete process.env.ERPX_NATIVE_ORGANIZATION_CONFIG;
    await expect(
      nativeOrganizationAcceptance(actor as never, 'acme', incoming),
    ).resolves.toBeUndefined();
  });

  it('rejects a different Holding or a narrow scope before a native request', async () => {
    process.env.ERPX_NATIVE_ORGANIZATION_CONFIG = JSON.stringify(configuration);
    await expect(
      nativeOrganizationAcceptance(actor as never, 'other', incoming),
    ).rejects.toMatchObject({ code: 'NATIVE_ORGANIZATION_CONTEXT_CHANGED' });
    await expect(
      nativeOrganizationAcceptance(
        { ...actor, scope: { kind: 'branch', branchSlug: 'branch-1' } } as never,
        'acme',
        incoming,
      ),
    ).rejects.toBeInstanceOf(NativeOrganizationError);
  });
});

const routeSource = readFileSync(
  new URL(
    '../../../platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/people/[...path]/route.ts',
    import.meta.url,
  ),
  'utf8',
);
const lines = routeSource.split('\n');

describe('organization/acceptance catch-all cutover', () => {
  it('serves the exact GET branch from the native reader and fails closed with 503', () => {
    const branch = lines.find((line) =>
      line.includes('p[1]==="acceptance" && p.length===2'),
    );
    expect(branch).toBeDefined();
    expect(branch).toContain('nativeOrganizationAcceptance(');
    expect(branch).toContain('nativeOrganizationFailure(');
    expect(branch).toContain('503');
    expect(branch).not.toContain('companyBusinessAcceptance(');
    expect(branch).not.toMatch(/\bSELECT\b|\bINSERT\b|\bUPDATE\b|\bDELETE\b/);
    const ownerImport = lines.find((line) =>
      line.includes('@erpx/finance-server/public/company-business-acceptance'),
    );
    expect(ownerImport).toBeDefined();
    expect(ownerImport).not.toMatch(/\bcompanyBusinessAcceptance\b/);
    expect(ownerImport).toContain('submitCompanyBusinessAcceptance');
    expect(ownerImport).toContain('decideCompanyBusinessAcceptance');
    expect(ownerImport).toContain('revokeCompanyBusinessAcceptance');
  });

  it('keeps the submit, review and revoke POST branches on the retained commands', () => {
    for (const [suffix, command] of [
      ['submit', 'submitCompanyBusinessAcceptance'],
      ['review', 'decideCompanyBusinessAcceptance'],
      ['revoke', 'revokeCompanyBusinessAcceptance'],
    ] as const) {
      const branch = lines.find((line) =>
        line.includes(`p[1]==="acceptance" && p[2]==="${suffix}"`),
      );
      expect(branch).toBeDefined();
      expect(branch).toContain(command);
    }
  });

  it('retains the internal TS read only for business readiness while the HTTP GET is native', () => {
    const adapter = readFileSync(
      new URL(
        '../../../modules/organization/server/src/adapters/company-business-acceptance.ts',
        import.meta.url,
      ),
      'utf8',
    );
    const publicExport = readFileSync(
      new URL(
        '../../../modules/organization/server/src/public/company-business-acceptance.ts',
        import.meta.url,
      ),
      'utf8',
    );
    expect(adapter).toMatch(/export function companyBusinessAcceptance\(/);
    expect(publicExport).toMatch(/\bcompanyBusinessAcceptance\b/);
    expect(publicExport).toMatch(/submitCompanyBusinessAcceptance/);
    expect(publicExport).toMatch(/companyBusinessAcceptanceWork/);
  });
});

describe('Organization native lock plan bridge', () => {
  const original = process.env.ERPX_NATIVE_ORGANIZATION_CONFIG;
  afterEach(() => {
    vi.unstubAllGlobals();
    if (original === undefined) delete process.env.ERPX_NATIVE_ORGANIZATION_CONFIG;
    else process.env.ERPX_NATIVE_ORGANIZATION_CONFIG = original;
  });

  const configure = () => {
    process.env.ERPX_NATIVE_ORGANIZATION_CONFIG = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:3101',
      timeoutMs: 1000,
      holdings: [{ origin: 'https://acme.example.test', holdingSlug: 'acme', holdingId: 'holding-1' }],
    });
  };
  const handle = (seen: {sql: string; values: unknown[]}) => ({
    prepare(sql: string) {
      seen.sql = sql;
      return {bind(...values: unknown[]) { seen.values = values; return {} as never; }};
    },
  }) as never;

  it('plans a zero-bind LOCK TABLE statement in statement mode', async () => {
    configure();
    const bodies: unknown[] = [];
    vi.stubGlobal('fetch', vi.fn(async (_url: string, init: RequestInit) => {
      bodies.push(JSON.parse(String(init.body)));
      return new Response(JSON.stringify({data: {
        kind: 'org_lock_attachment_read_sources',
        rows: 0,
        sql: 'LOCK TABLE organization_nodes IN SHARE ROW EXCLUSIVE MODE',
        values: [],
      }}), {status: 200, headers: {'content-type': 'application/json'}});
    }));
    const seen = {sql: '', values: [] as unknown[]};
    const {nativeOrgLock} = await import('../../../modules/organization/server/src/adapters/native-organization-owner-write');
    await nativeOrgLock(handle(seen), 'company-1', 'org_lock_attachment_read_sources');
    expect(bodies).toEqual([{
      kind: 'org_lock_attachment_read_sources',
      values: [],
      now: expect.any(Number),
      mode: 'statement',
    }]);
    expect(seen.sql).toBe('LOCK TABLE organization_nodes IN SHARE ROW EXCLUSIVE MODE');
    expect(seen.values).toEqual([]);
  });

  it('plans a bound FOR SHARE statement with unchanged positional values', async () => {
    configure();
    vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({data: {
      kind: 'org_lock_pms_branch_active',
      rows: 0,
      sql: "SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND kind='branch' AND status='active' FOR SHARE",
      values: ['branch-1', 'company-1'],
    }}), {status: 200, headers: {'content-type': 'application/json'}})));
    const seen = {sql: '', values: [] as unknown[]};
    const {nativeOrgLock} = await import('../../../modules/organization/server/src/adapters/native-organization-owner-write');
    await nativeOrgLock(handle(seen), 'company-1', 'org_lock_pms_branch_active', ['branch-1', 'company-1']);
    expect(seen.sql).toContain('FOR SHARE');
    expect(seen.values).toEqual(['branch-1', 'company-1']);
  });

  it('rejects a non-lock kind before any transport call', async () => {
    configure();
    const fetch = vi.fn();
    vi.stubGlobal('fetch', fetch);
    const {nativeOrgLock} = await import('../../../modules/organization/server/src/adapters/native-organization-owner-write');
    await expect(nativeOrgLock(handle({sql: '', values: []}), 'company-1', 'node_archive')).rejects.toMatchObject({
      status: 422,
      code: 'ORGANIZATION_LOCK_INVALID',
    });
    expect(fetch).not.toHaveBeenCalled();
  });
});
