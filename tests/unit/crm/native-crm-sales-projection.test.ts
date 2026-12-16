import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));
const transport = vi.hoisted(() => vi.fn());
vi.mock('next/headers', () => ({ headers: async () => new Headers({ cookie: '__Host-erpx-product=fixture' }) }));
vi.mock('@erpx/platform-runtime-server/public/native-http', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@erpx/platform-runtime-server/public/native-http')>()),
  nativeRequest: transport,
}));

import {
  nativeCrmSalesOpenOpportunities,
  nativeCrmSalesOpportunityCounts,
} from '../../../modules/crm/server/src/adapters/native-crm-sales-projection';

type CrmSalesOpportunityCountsFacts = Parameters<typeof nativeCrmSalesOpportunityCounts>[1];
type CrmSalesOpenOpportunitiesFacts = Parameters<typeof nativeCrmSalesOpenOpportunities>[1];
import type { WorkContext } from '../../../modules/identity-access/server/src/public/authorization';

const config = () => JSON.stringify({
  privateBaseUrl: 'http://127.0.0.1:44997',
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
const countsFacts: CrmSalesOpportunityCountsFacts = {
  companyId: 'company', branchId: 'branch-1', departmentId: null,
  customerIds: ['customer-1', 'customer-2'],
};
const openFacts: CrmSalesOpenOpportunitiesFacts = {
  companyId: 'company', branchId: 'branch-1', departmentId: null, customerId: 'customer-1',
};
const countRow = { customer_id: 'customer-1', count: 2 };
const openRow = {
  id: 'lead-1', title: 'Deal', due_date: '2026-01-15', stage: 'discovery',
  close_date: '2026-02-01', expected_minor: 12500, currency: 'THB',
};
const ok = (data: unknown) => new Response(
  JSON.stringify({ data, context: { userId: 'user', companyId: 'company', holdingId: 'h001' } }),
  { status: 200, headers: { 'content-type': 'application/json' } },
);

afterEach(() => {
  delete process.env.ERPX_NATIVE_CRM_CONFIG;
  transport.mockReset();
});

describe('native CRM sales-projection transport', () => {
  it('forwards the bounded counts facts with cookie and context headers', async () => {
    process.env.ERPX_NATIVE_CRM_CONFIG = config();
    transport.mockResolvedValue(ok([countRow]));
    const result = await nativeCrmSalesOpportunityCounts(actor, countsFacts);
    expect(result).toEqual([countRow]);
    const [url, init] = transport.mock.calls[0]!;
    expect(url.origin).toBe('http://127.0.0.1:44997');
    expect(url.pathname).toBe('/api/v1/holdings/acme/crm/sales-projection/opportunity-counts');
    expect(url.searchParams.get('company')).toBe('company');
    expect(url.searchParams.get('branch')).toBe('branch-1');
    expect(url.searchParams.get('department')).toBeNull();
    expect(url.searchParams.get('customers')).toBe('customer-1,customer-2');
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

  it('forwards the bounded open-opportunities facts', async () => {
    process.env.ERPX_NATIVE_CRM_CONFIG = config();
    transport.mockResolvedValue(ok([openRow]));
    const result = await nativeCrmSalesOpenOpportunities(actor, openFacts);
    expect(result).toEqual([openRow]);
    const [url] = transport.mock.calls[0]!;
    expect(url.pathname).toBe('/api/v1/holdings/acme/crm/sales-projection/open-opportunities');
    expect(url.searchParams.get('company')).toBe('company');
    expect(url.searchParams.get('branch')).toBe('branch-1');
    expect(url.searchParams.get('customer')).toBe('customer-1');
    expect(url.searchParams.get('customers')).toBeNull();
  });

  it('returns no counts for an empty customer list without any transport call', async () => {
    await expect(nativeCrmSalesOpportunityCounts(actor, { ...countsFacts, customerIds: [] }))
      .resolves.toEqual([]);
    expect(transport).not.toHaveBeenCalled();
  });

  it('rejects invalid facts with 422 before any transport call', async () => {
    process.env.ERPX_NATIVE_CRM_CONFIG = config();
    for (const bad of [
      { ...countsFacts, companyId: 'other-company' },
      { ...countsFacts, customerIds: ['customer,1'] },
      { ...countsFacts, customerIds: [''] },
      { ...countsFacts, customerIds: 'customer-1' },
      { ...countsFacts, branchId: 'bad\nbranch' },
    ] as unknown as CrmSalesOpportunityCountsFacts[]) {
      await expect(nativeCrmSalesOpportunityCounts(actor, bad)).rejects.toMatchObject({
        status: 422, code: 'CRM_SALES_PROJECTION_REQUEST_INVALID',
      });
    }
    for (const bad of [
      { ...openFacts, companyId: 'other-company' },
      { ...openFacts, customerId: '' },
      { ...openFacts, customerId: 'bad\ncustomer' },
    ] as unknown as CrmSalesOpenOpportunitiesFacts[]) {
      await expect(nativeCrmSalesOpenOpportunities(actor, bad)).rejects.toMatchObject({
        status: 422, code: 'CRM_SALES_PROJECTION_REQUEST_INVALID',
      });
    }
    expect(transport).not.toHaveBeenCalled();
  });

  it('fails closed with 503 when configuration is absent', async () => {
    await expect(nativeCrmSalesOpportunityCounts(actor, countsFacts)).rejects.toMatchObject({
      status: 503, code: 'CRM_NATIVE_SALES_PROJECTION_UNAVAILABLE',
    });
    await expect(nativeCrmSalesOpenOpportunities(actor, openFacts)).rejects.toMatchObject({
      status: 503, code: 'CRM_NATIVE_SALES_PROJECTION_UNAVAILABLE',
    });
    expect(transport).not.toHaveBeenCalled();
  });

  it('fails closed with 503 on a malformed reply or transport failure', async () => {
    process.env.ERPX_NATIVE_CRM_CONFIG = config();
    transport.mockResolvedValue(ok([{ ...countRow, count: -1 }]));
    await expect(nativeCrmSalesOpportunityCounts(actor, countsFacts)).rejects.toMatchObject({
      status: 503, code: 'CRM_NATIVE_SALES_PROJECTION_UNAVAILABLE',
    });
    transport.mockResolvedValue(ok([{ ...openRow, expected_minor: -1 }]));
    await expect(nativeCrmSalesOpenOpportunities(actor, openFacts)).rejects.toMatchObject({
      status: 503, code: 'CRM_NATIVE_SALES_PROJECTION_UNAVAILABLE',
    });
    transport.mockResolvedValue(ok({ not: 'an array' }));
    await expect(nativeCrmSalesOpenOpportunities(actor, openFacts)).rejects.toMatchObject({
      status: 503, code: 'CRM_NATIVE_SALES_PROJECTION_UNAVAILABLE',
    });
    transport.mockRejectedValue(new Error('connection refused'));
    await expect(nativeCrmSalesOpportunityCounts(actor, countsFacts)).rejects.toMatchObject({
      status: 503, code: 'CRM_NATIVE_SALES_PROJECTION_UNAVAILABLE',
    });
  });

  it('passes a 4xx owner rejection through as ApiError', async () => {
    process.env.ERPX_NATIVE_CRM_CONFIG = config();
    transport.mockResolvedValue(new Response(
      JSON.stringify({ error: { code: 'CRM_SALES_PROJECTION_REQUEST_INVALID', message: 'Use one bounded CRM sales-projection read.' } }),
      { status: 422, headers: { 'content-type': 'application/json' } },
    ));
    await expect(nativeCrmSalesOpenOpportunities(actor, openFacts)).rejects.toMatchObject({
      status: 422, code: 'CRM_SALES_PROJECTION_REQUEST_INVALID',
    });
  });
});
