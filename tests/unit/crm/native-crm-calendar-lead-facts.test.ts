import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));
const transport = vi.hoisted(() => vi.fn());
vi.mock('next/headers', () => ({ headers: async () => new Headers({ cookie: '__Host-erpx-product=fixture' }) }));
vi.mock('@erpx/platform-runtime-server/public/native-http', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@erpx/platform-runtime-server/public/native-http')>()),
  nativeRequest: transport,
}));

import { nativeCrmCalendarLeadFacts } from '../../../modules/crm/server/src/adapters/native-crm-calendar-lead-facts';

type CrmCalendarLeadFacts = Parameters<typeof nativeCrmCalendarLeadFacts>[1];
import type { WorkContext } from '../../../modules/identity-access/server/src/public/authorization';

const config = () => JSON.stringify({
  privateBaseUrl: 'http://127.0.0.1:44996',
  timeoutMs: 1000,
  holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001', companyId: 'company' }],
});
const actor = {
  userId: 'user', name: 'User', email: 'user@example.com', assignmentId: 'assignment',
  role: 'sales_manager', companyId: 'company', branchId: 'branch-1', departmentId: null,
  holdingId: 'h001', holdingSlug: 'acme', holdingName: 'Acme',
  scope: { kind: 'holding', holdingSlug: 'acme' }, assignmentScope: 'holding', inherited: false,
  modules: ['crm'], assignments: [], workspaces: [],
  authority: { revision: 7, assignmentVersion: 3 },
  iam: { permissions: ['commerce.read'] },
} as unknown as WorkContext;
const facts: CrmCalendarLeadFacts = {
  companyId: 'company', branchId: 'branch-1', departmentId: null,
  scopeIds: '["company"]', from: '2026-01-01', to: '2026-02-01', mode: 'team',
  userId: 'user', personId: null, search: 'lead', limit: 50,
};
const row = {
  id: 'lead-1', title: 'Lead', due_date: '2026-01-15', status: 'open', version: 1,
  branch_id: 'branch-1', department_id: null, owner_name: 'Owner',
};
const ok = (data: unknown) => new Response(
  JSON.stringify({ data, context: { userId: 'user', companyId: 'company', holdingId: 'h001' } }),
  { status: 200, headers: { 'content-type': 'application/json' } },
);

afterEach(() => {
  delete process.env.ERPX_NATIVE_CRM_CONFIG;
  transport.mockReset();
});

describe('native CRM calendar lead-facts transport', () => {
  it('forwards the bounded facts with cookie and context headers', async () => {
    process.env.ERPX_NATIVE_CRM_CONFIG = config();
    transport.mockResolvedValue(ok([row]));
    const result = await nativeCrmCalendarLeadFacts(actor, facts);
    expect(result).toEqual([row]);
    const [url, init] = transport.mock.calls[0]!;
    expect(url.origin).toBe('http://127.0.0.1:44996');
    expect(url.pathname).toBe('/api/v1/holdings/acme/crm/calendar-lead-facts');
    expect(url.searchParams.get('company')).toBe('company');
    expect(url.searchParams.get('branch')).toBe('branch-1');
    expect(url.searchParams.get('department')).toBeNull();
    expect(url.searchParams.get('scopes')).toBe('["company"]');
    expect(url.searchParams.get('from')).toBe('2026-01-01');
    expect(url.searchParams.get('to')).toBe('2026-02-01');
    expect(url.searchParams.get('mode')).toBe('team');
    expect(url.searchParams.get('user')).toBe('user');
    expect(url.searchParams.get('person')).toBeNull();
    expect(url.searchParams.get('search')).toBe('lead');
    expect(url.searchParams.get('limit')).toBe('50');
    expect(init.method).toBe('GET');
    expect(init.headers.host).toBe('acme.example.com');
    expect(init.headers.origin).toBe('https://acme.example.com');
    expect(init.headers.cookie).toBe('__Host-erpx-product=fixture');
    expect(init.headers['x-erpx-context-company']).toBe('company');
    expect(init.headers['x-erpx-context-holding']).toBe('h001');
    expect(init.headers['x-erpx-context-assignment']).toBe('assignment');
    expect(init.headers['x-erpx-context-revision']).toBe('7');
    expect(init.headers['x-erpx-context-assignment-version']).toBe('3');
  });

  it('rejects invalid facts with 422 before any transport call', async () => {
    process.env.ERPX_NATIVE_CRM_CONFIG = config();
    for (const bad of [
      { ...facts, mode: 'all' },
      { ...facts, companyId: 'other-company' },
      { ...facts, scopeIds: 'not-json' },
      { ...facts, scopeIds: '["ok",1]' },
      { ...facts, limit: -1 },
      { ...facts, branchId: 'bad\nbranch' },
    ] as unknown as CrmCalendarLeadFacts[]) {
      await expect(nativeCrmCalendarLeadFacts(actor, bad)).rejects.toMatchObject({
        status: 422, code: 'CRM_CALENDAR_LEAD_FACTS_REQUEST_INVALID',
      });
    }
    expect(transport).not.toHaveBeenCalled();
  });

  it('fails closed with 503 when configuration is absent', async () => {
    await expect(nativeCrmCalendarLeadFacts(actor, facts)).rejects.toMatchObject({
      status: 503, code: 'CRM_NATIVE_CALENDAR_LEAD_FACTS_UNAVAILABLE',
    });
    expect(transport).not.toHaveBeenCalled();
  });

  it('fails closed with 503 on a malformed reply or transport failure', async () => {
    process.env.ERPX_NATIVE_CRM_CONFIG = config();
    transport.mockResolvedValue(ok([{ ...row, version: -1 }]));
    await expect(nativeCrmCalendarLeadFacts(actor, facts)).rejects.toMatchObject({
      status: 503, code: 'CRM_NATIVE_CALENDAR_LEAD_FACTS_UNAVAILABLE',
    });
    transport.mockResolvedValue(ok({ not: 'an array' }));
    await expect(nativeCrmCalendarLeadFacts(actor, facts)).rejects.toMatchObject({
      status: 503, code: 'CRM_NATIVE_CALENDAR_LEAD_FACTS_UNAVAILABLE',
    });
    transport.mockRejectedValue(new Error('connection refused'));
    await expect(nativeCrmCalendarLeadFacts(actor, facts)).rejects.toMatchObject({
      status: 503, code: 'CRM_NATIVE_CALENDAR_LEAD_FACTS_UNAVAILABLE',
    });
  });

  it('passes a 4xx owner rejection through as ApiError', async () => {
    process.env.ERPX_NATIVE_CRM_CONFIG = config();
    transport.mockResolvedValue(new Response(
      JSON.stringify({ error: { code: 'CRM_CALENDAR_LEAD_FACTS_REQUEST_INVALID', message: 'Use one bounded CRM calendar lead-facts read.' } }),
      { status: 422, headers: { 'content-type': 'application/json' } },
    ));
    await expect(nativeCrmCalendarLeadFacts(actor, facts)).rejects.toMatchObject({
      status: 422, code: 'CRM_CALENDAR_LEAD_FACTS_REQUEST_INVALID',
    });
  });
});
