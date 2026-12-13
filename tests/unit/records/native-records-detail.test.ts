import { afterEach, describe, expect, it, vi } from 'vitest';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { getRecordTitle, searchReferences } from '@erpx/records-server/public/native-records-detail';

const actor: WorkContext = {
  userId: 'owner',
  name: 'Owner',
  email: 'owner@example.test',
  assignmentId: 'assignment',
  role: 'holding_owner',
  companyId: 'company-1',
  branchId: 'branch-1',
  departmentId: null,
  holdingId: 'holding-1',
  holdingSlug: 'acme',
  holdingName: 'Acme',
  scope: {
    kind: 'branch',
    holdingId: 'holding-1',
    holdingSlug: 'acme',
    holdingName: 'Acme',
    companyId: 'company-1',
    branchId: 'branch-1',
    branchSlug: 'hq',
    branchName: 'HQ',
  },
  assignmentScope: 'branch',
  inherited: false,
  modules: ['operations'],
  assignments: [],
  workspaces: [],
  authority: { sessionId: 'session', revision: 7, assignmentVersion: 3 },
  iam: { permissions: ['records.read'], grantablePermissions: [], principalId: 'principal', personId: null, roleRevision: 1, identityVersion: 1, freshUntil: null },
} as unknown as WorkContext;

const config = JSON.stringify({
  privateBaseUrl: 'http://127.0.0.1:40123',
  timeoutMs: 2000,
  holdings: [{ origin: 'https://acme.jesadakorn.com', holdingSlug: 'acme', holdingId: 'holding-1', companyId: 'company-1' }],
});

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });
}

const detailBody = {
  data: {
    kind: 'workspace_record',
    row: { moduleId: 'operations', id: 'rec-1', sectionId: 'exceptions', title: 'Desk order', description: '', status: 'draft', fields: [], version: 2, createdBy: 'owner', updatedAt: 1 },
    related: [],
    history: [],
    page: 1,
    hasNext: false,
  },
  context: {},
};

afterEach(() => {
  vi.unstubAllGlobals();
  delete process.env.ERPX_NATIVE_RECORDS_CONFIG;
});

describe('native Records detail client', () => {
  it('reads the title through the guarded detail route with cookie and context headers', async () => {
    process.env.ERPX_NATIVE_RECORDS_CONFIG = config;
    const fetchMock = vi.fn(async () => json(detailBody));
    vi.stubGlobal('fetch', fetchMock);
    await expect(getRecordTitle(actor, 'operations', 'rec-1', 'session=abc')).resolves.toBe('Desk order');
    const [url, init] = fetchMock.mock.calls[0] as unknown as [URL, RequestInit];
    expect(String(url)).toBe('http://127.0.0.1:40123/api/v1/holdings/acme/records/operations/rec-1/detail');
    expect(init.method).toBe('GET');
    const headers = init.headers as Record<string, string>;
    expect(headers.cookie).toBe('session=abc');
    expect(headers.host).toBe('acme.jesadakorn.com');
    expect(headers.origin).toBe('https://acme.jesadakorn.com');
    expect(headers['x-erpx-context-company']).toBe('company-1');
    expect(headers['x-erpx-context-assignment']).toBe('assignment');
    expect(headers['x-erpx-context-revision']).toBe('7');
    expect(headers['x-erpx-workspace-branch']).toBe('hq');
  });

  it('accepts the optional holding-slug overload', async () => {
    process.env.ERPX_NATIVE_RECORDS_CONFIG = config;
    vi.stubGlobal('fetch', vi.fn(async () => json(detailBody)));
    await expect(getRecordTitle(actor, 'acme', 'operations', 'rec-1', 'session=abc')).resolves.toBe('Desk order');
    await expect(getRecordTitle(actor, 'other', 'operations', 'rec-1', 'session=abc')).rejects.toMatchObject({ status: 503, code: 'NATIVE_RECORDS_DETAIL_UNAVAILABLE' });
  });

  it('passes structured owner refusals through as ApiError', async () => {
    process.env.ERPX_NATIVE_RECORDS_CONFIG = config;
    vi.stubGlobal('fetch', vi.fn(async () => json({ error: { code: 'MODULE_FORBIDDEN', message: 'Change to a role with access to this module.' } }, 403)));
    await expect(getRecordTitle(actor, 'operations', 'rec-1', 'session=abc')).rejects.toMatchObject({ status: 403, code: 'MODULE_FORBIDDEN' });
  });

  it('fails closed without a cookie or configuration', async () => {
    process.env.ERPX_NATIVE_RECORDS_CONFIG = config;
    const fetchMock = vi.fn(async () => json(detailBody));
    vi.stubGlobal('fetch', fetchMock);
    await expect(getRecordTitle(actor, 'operations', 'rec-1', null)).rejects.toMatchObject({ status: 503, code: 'NATIVE_RECORDS_DETAIL_UNAVAILABLE' });
    delete process.env.ERPX_NATIVE_RECORDS_CONFIG;
    await expect(getRecordTitle(actor, 'operations', 'rec-1', 'session=abc')).rejects.toMatchObject({ status: 503, code: 'NATIVE_RECORDS_DETAIL_UNAVAILABLE' });
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it('rejects a mismatched or malformed detail reply', async () => {
    process.env.ERPX_NATIVE_RECORDS_CONFIG = config;
    vi.stubGlobal('fetch', vi.fn(async () => json({ data: { row: { moduleId: 'operations', id: 'other', title: 'Nope' } } })));
    await expect(getRecordTitle(actor, 'operations', 'rec-1', 'session=abc')).rejects.toMatchObject({ status: 503, code: 'NATIVE_RECORDS_DETAIL_UNAVAILABLE' });
  });
});

describe('native Records search client', () => {
  it('searches through the native-search route and validates hits', async () => {
    process.env.ERPX_NATIVE_RECORDS_CONFIG = config;
    const fetchMock = vi.fn(async () => json({
      data: [
        { kind: 'record', module_id: 'operations', id: 'rec-1', title: 'Desk order', status: 'draft', version: 2 },
        { kind: 'person', target_id: 'user-2', label: 'Ann' },
      ],
    }));
    vi.stubGlobal('fetch', fetchMock);
    await expect(searchReferences(actor, '@Desk', 'session=abc')).resolves.toEqual([
      { kind: 'record', module_id: 'operations', id: 'rec-1', title: 'Desk order', status: 'draft', version: 2 },
      { kind: 'person', target_id: 'user-2', label: 'Ann' },
    ]);
    const [url] = fetchMock.mock.calls[0] as unknown as [URL];
    expect(String(url)).toContain('/api/v1/holdings/acme/records/native-search?q=%40Desk');
  });

  it('fails closed on an over-cap or malformed reply and without a cookie', async () => {
    process.env.ERPX_NATIVE_RECORDS_CONFIG = config;
    vi.stubGlobal('fetch', vi.fn(async () => json({ data: Array.from({ length: 13 }, () => ({ kind: 'person', target_id: 'u', label: 'A' })) })));
    await expect(searchReferences(actor, '@Desk', 'session=abc')).rejects.toMatchObject({ status: 503, code: 'NATIVE_RECORDS_DETAIL_UNAVAILABLE' });
    await expect(searchReferences(actor, '@Desk', null)).rejects.toMatchObject({ status: 503, code: 'NATIVE_RECORDS_DETAIL_UNAVAILABLE' });
  });

  it('returns no hits for an empty query without a request', async () => {
    const fetchMock = vi.fn(async () => json({ data: [] }));
    vi.stubGlobal('fetch', fetchMock);
    await expect(searchReferences(actor, '', null)).resolves.toEqual([]);
    expect(fetchMock).not.toHaveBeenCalled();
  });
});
