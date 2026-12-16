import { createServer } from 'node:http';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));
vi.mock('next/headers', () => ({ headers: vi.fn() }));

import { nativeServiceInvoiceReadback } from '../../../modules/finance/ui/src/adapters/server/native-service-invoice';
import type { NativeJournalPageContext } from '../../../modules/finance/ui/src/adapters/server/native-journal-page';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const route = () => read('platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/finance/[...path]/route.ts');

const actor = {
  userId: 'reader', holdingId: 'h001', holdingSlug: 'acme', companyId: 'company',
  branchId: null, departmentId: null, assignmentId: 'grant', role: 'finance',
  assignmentScope: 'holding', scope: { kind: 'holding' },
  authority: { revision: 7, assignmentVersion: 3 }, modules: ['finance'],
  iam: { permissions: ['finance.read', 'module.finance.read'] },
} as NativeJournalPageContext;
const context = {
  userId: 'reader', holdingId: 'h001', companyId: 'company', branchId: null,
  departmentId: null, branchSlug: null, departmentSlug: null, assignmentId: 'grant',
  assignmentVersion: 3, revision: 7, role: 'finance', assignmentScopeKind: 'holding',
  modules: ['finance'], permissions: ['finance.read', 'module.finance.read'],
  expiresAt: 1800000000000,
};
const invoice = {
  id: 'field-invoice-key', company_id: 'company', source_type: 'field_service',
  source_id: 'order', created_by: 'author', kind: 'receivable',
  invoice_number: 'FS-order', invoice_date: '2026-10-29', status: 'draft',
  version: 1, debit_account_id: 'ar', party_name: 'Customer', currency: 'USD',
  total_minor: 200, outstanding_minor: 200,
};
const data = {
  customerReceipts: [],
  postingPreview: {
    state: 'ready', posted: false, accounts: [],
    lines: [{ id: 'ar', debit: 200, credit: 0 }, { id: 'revenue', debit: 0, credit: 200 }],
    debit: 200, credit: 200,
  },
  invoice, allocations: [], lines: [], lineHistory: [], thaiDocuments: [],
  options: {
    charts: [{ id: 'chart', company_id: 'company' }],
    accounts: [{ id: 'ar', company_id: 'company', chart_id: 'chart' }],
    periods: [],
    parties: [{ id: 'party', company_id: 'company', address_json: { city: 'Bangkok', latitude: 13.75 } }],
    invoices: [],
  },
  source: {
    releaseId: 'field-billing-key', orderId: 'order', commandKey: 'key',
    actorId: 'author', currency: 'USD', amountUnits: '200', usdUnits: '200',
    fxRateId: null, usedLatestFallback: false,
  },
};
const purchaseControls = Object.fromEntries(
  ['finance.accounting', 'finance.banking', 'finance.close', 'finance.advanced', 'finance.receivables', 'finance.tax', 'finance.service-invoice']
    .map((cap) => [cap, { newWork: false, settleExisting: cap === 'finance.service-invoice', history: cap === 'finance.service-invoice', revision: 'current-purchase' }]),
);
const nativeFlow = {
  kind: 'invoice', recordId: invoice.id, recordVersion: 1, version: 0, defaultsRevision: 0,
  state: 'draft',
  steps: [
    { key: 'draft', action: 'Review', role: 'finance_approver', allowedRoles: ['finance_approver', 'holding_owner'], teamName: 'Finance', primary: null, candidates: [], status: 'current', blocker: 'Select a primary' },
    { key: 'posted', action: 'Review', role: 'finance_approver', allowedRoles: ['finance_approver', 'holding_owner'], teamName: 'Finance', primary: null, candidates: [], status: 'upcoming', blocker: 'Select a primary' },
  ],
  current: { key: 'draft', action: 'Review', role: 'finance_approver', allowedRoles: ['finance_approver', 'holding_owner'], teamName: 'Finance', primary: null, candidates: [], status: 'current', blocker: 'Select a primary' },
  next: null, canAct: false, canManage: true, blocker: 'Select a primary', history: [],
};
const invoicePresentation = {
  noCharge: null, flow: nativeFlow, purchaseControls,
  sourcePurchase: { capability: 'finance.service-invoice', settleExisting: true, history: true, revision: 'current-purchase' },
  canPost: true,
};
const env = 'ERPX_NATIVE_FINANCE_SERVICE_INVOICE_CONFIG';
const config = (port: number) => JSON.stringify({
  privateBaseUrl: `http://127.0.0.1:${port}`, timeoutMs: 1000,
  holdings: [{ origin: 'https://acme.example.test', holdingSlug: 'acme', holdingId: 'h001' }],
});
const request = (id = invoice.id) => new Request(`https://acme.example.test/api/v1/holdings/acme/finance/invoices/${id}`, {
  headers: { host: 'acme.example.test', cookie: 'opaque' },
});

afterEach(() => vi.unstubAllEnvs());

describe('finance catch-all invoices detail cutover', () => {
  it('returns the native service-invoice readback directly with no TypeScript fallback', () => {
    const branch = route().split('\n').find((line) => line.includes('nativeServiceInvoiceReadback(request,actor,holdingSlug,parts[1])'));
    expect(branch).toBeDefined();
    expect(branch).toContain('if(parts[1])return nativeServiceInvoiceReadback(request,actor,holdingSlug,parts[1]);');
    expect(branch).not.toContain('getInvoice');
    // Second row (1a(1)): the TS getInvoice arm and its route import are gone;
    // the invoices list arm was deleted after the gateway pin (N141).
    expect(route()).not.toContain('getInvoice');
    expect(route()).not.toContain('listInvoices(actor)');
  });

  it('pins the mounted Rust route and the gateway template', () => {
    expect(read('platform/composition/src/finance_journal_detail_http.rs')).toContain('"/api/v1/holdings/{holding_slug}/finance/invoices/{id}/workspace"');
    expect(read('platform/composition/src/finance_journal_detail_http.rs')).toContain('get(invoice_workspace::<C>)');
    expect(read('platform/composition/src/private_development_api.rs')).toContain('finance_journal_read_router(');
    expect(read('scripts/local/native-api-paths.json')).toContain('finance/invoices');
    // Generic standalone invoices have no Rust detail read yet: the client
    // validator accepts only field-service receivables and fails closed.
    expect(read('modules/finance/ui/src/adapters/server/native-service-invoice.ts')).toContain("i.source_type!=='field_service'");
  });

  it('always returns a Response so no TS branch can execute', async () => {
    vi.stubEnv(env, config(43117));
    const bad = await nativeServiceInvoiceReadback(request('a/b'), actor, 'acme', 'a/b');
    expect(bad).toBeInstanceOf(Response);
    expect(bad.status).toBe(503);
    expect(await bad.json()).toMatchObject({ error: { code: 'NATIVE_FINANCE_REQUEST_INVALID' } });

    vi.unstubAllEnvs();
    const closed = await nativeServiceInvoiceReadback(request(), actor, 'acme', invoice.id);
    expect(closed).toBeInstanceOf(Response);
    expect(closed.status).toBe(503);
    expect(await closed.json()).toMatchObject({ error: { code: 'NATIVE_FINANCE_CONFIGURATION_REQUIRED' } });
  });

  it('reads the exact Rust invoice runtime and workspace routes over loopback and returns the retained detail shape', async () => {
    const server = createServer((req, res) => {
      expect(req.method).toBe('GET');
      expect(req.headers['x-erpx-context-company']).toBe('company');
      expect(req.headers['x-erpx-context-assignment-version']).toBe('3');
      res.writeHead(200, { 'content-type': 'application/json' });
      if (req.url?.endsWith('/post-runtime')) {
        res.end(JSON.stringify({ data: { id: invoice.id, runtime: 'rust' } }));
      } else {
        expect(req.url).toBe(`/api/v1/holdings/acme/finance/invoices/${invoice.id}/workspace`);
        res.end(JSON.stringify({ data, context, sourceOnly: true, ...invoicePresentation }));
      }
    });
    await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
    try {
      const address = server.address();
      if (!address || typeof address === 'string') throw new Error('missing port');
      vi.stubEnv(env, config(address.port));
      const reply = await nativeServiceInvoiceReadback(request(), actor, 'acme', invoice.id);
      expect(reply.status).toBe(200);
      expect(await reply.json()).toEqual({
        data: { invoice, allocations: [], lines: [], lineHistory: [], thaiDocuments: [] },
      });
    } finally {
      await new Promise<void>((resolve, reject) => server.close((error) => (error ? reject(error) : resolve())));
    }
  });
});
