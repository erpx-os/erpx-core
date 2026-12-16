import { createServer, type RequestListener } from 'node:http';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));
vi.mock('next/headers', () => ({ headers: vi.fn() }));

import { nativeServicePaymentReadback } from '../../../modules/finance/ui/src/adapters/server/native-service-payment';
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
const payment = {
  id: 'payment-key', company_id: 'company', kind: 'receipt', status: 'released',
  version: 3, amount_minor: 10000, outstanding_minor: 10000, currency: 'THB',
  created_by: 'creator', settlement_invoice_id: 'field-invoice-key',
};
const paymentData = {
  payment, allocations: [], reversal: null, periods: [], invoices: [],
  bankTransactions: [], fxAccounts: [],
  sourcePurchase: { capability: 'finance.service-invoice', settleExisting: true, history: true, revision: 'actual-purchase' },
};
const purchaseControls = Object.fromEntries(
  ['finance.accounting', 'finance.banking', 'finance.close', 'finance.advanced', 'finance.receivables', 'finance.tax', 'finance.service-invoice']
    .map((cap) => [cap, { newWork: false, settleExisting: cap === 'finance.service-invoice', history: cap === 'finance.service-invoice', revision: 'current-purchase' }]),
);
const env = 'ERPX_NATIVE_FINANCE_SERVICE_PAYMENT_CONFIG';
const config = (port: number) => JSON.stringify({
  privateBaseUrl: `http://127.0.0.1:${port}`, timeoutMs: 1000,
  holdings: [{ origin: 'https://acme.example.test', holdingSlug: 'acme', holdingId: 'h001' }],
});
const request = (id = payment.id) => new Request(`https://acme.example.test/api/v1/holdings/acme/finance/payments/${id}`, {
  headers: { host: 'acme.example.test', cookie: 'opaque' },
});
const listen = async (handler: RequestListener) => {
  const server = createServer(handler);
  await new Promise<void>((resolveListen) => server.listen(0, '127.0.0.1', resolveListen));
  const address = server.address();
  if (!address || typeof address === 'string') throw new Error('missing port');
  return { server, port: address.port };
};
const close = (server: ReturnType<typeof createServer>) =>
  new Promise<void>((resolveClose, rejectClose) => server.close((error) => (error ? rejectClose(error) : resolveClose())));

afterEach(() => vi.unstubAllEnvs());

describe('finance catch-all payments detail cutover', () => {
  it('returns the native service-payment readback directly with no TypeScript fallback', () => {
    const branch = route().split('\n').find((line) => line.includes('nativeServicePaymentReadback(request,actor,holdingSlug,parts[1])'));
    expect(branch).toBeDefined();
    expect(branch).toContain('if(parts[1])return nativeServicePaymentReadback(request,actor,holdingSlug,parts[1]);');
    expect(branch).not.toContain('getPayment');
    // Third row (1c) + payments list: the TS getPayment and listPayments
    // arms and their route imports are gone; gateway pins own both reads.
    expect(route()).not.toContain('getPayment');
    expect(route()).not.toContain('listPayments');
  });

  it('pins the mounted Rust routes, gated receipt router and the GET-only gateway pin for finance/payments', () => {
    expect(read('platform/composition/src/finance_service_receipt_http.rs')).toContain('"/api/v1/holdings/{holding_slug}/finance/payments/{id}/workspace"');
    expect(read('platform/composition/src/finance_service_receipt_http.rs')).toContain('get(receipt_workspace::<C>)');
    expect(read('platform/composition/src/finance_service_receipt_http.rs')).toContain('"/api/v1/holdings/{holding_slug}/finance/payments/{id}/runtime"');
    expect(read('platform/composition/src/finance_service_receipt_http.rs')).toContain('get(receipt_runtime::<C>)');
    expect(read('platform/composition/src/private_development_api.rs')).toContain('finance_service_receipt_router(');
    expect(read('platform/composition/src/private_development_api.rs')).toContain('finance_field_service_receipt_writes');
    const gateway = JSON.parse(read('scripts/local/native-api-paths.json')) as { holdingPaths: { method: string; path: string }[] };
    expect(gateway.holdingPaths).toContainEqual({ method: 'GET', path: 'finance/payments' });
    expect(gateway.holdingPaths).not.toContainEqual({ method: 'POST', path: 'finance/payments' });
    // Legacy-origin and unlinked payments have no native workspace read yet:
    // the client fails closed on a legacy verdict and the workspace
    // validator requires a settlement invoice.
    expect(read('modules/finance/ui/src/adapters/server/native-service-payment.ts')).toContain("==='legacy')throw");
    expect(read('modules/finance/ui/src/adapters/server/native-service-payment.ts')).toContain('!text(p.settlement_invoice_id)');
  });

  it('always returns a Response so no TS branch can execute', async () => {
    vi.stubEnv(env, config(43117));
    const bad = await nativeServicePaymentReadback(request('a/b'), actor, 'acme', 'a/b');
    expect(bad).toBeInstanceOf(Response);
    expect(bad.status).toBe(503);
    expect(await bad.json()).toMatchObject({ error: { code: 'NATIVE_FINANCE_REQUEST_INVALID' } });

    vi.unstubAllEnvs();
    const closed = await nativeServicePaymentReadback(request(), actor, 'acme', payment.id);
    expect(closed).toBeInstanceOf(Response);
    expect(closed.status).toBe(503);
    expect(await closed.json()).toMatchObject({ error: { code: 'NATIVE_FINANCE_CONFIGURATION_REQUIRED' } });
  });

  it('fails closed on a legacy runtime verdict without requesting the workspace', async () => {
    const paths: string[] = [];
    const { server, port } = await listen((req, res) => {
      paths.push(req.url ?? '');
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ data: { id: payment.id, runtime: 'legacy' } }));
    });
    try {
      vi.stubEnv(env, config(port));
      const reply = await nativeServicePaymentReadback(request(), actor, 'acme', payment.id);
      expect(reply.status).toBe(503);
      expect(await reply.json()).toMatchObject({ error: { code: 'NATIVE_FINANCE_UNAVAILABLE' } });
      expect(paths).toEqual([`/api/v1/holdings/acme/finance/payments/${payment.id}/runtime`]);
    } finally {
      await close(server);
    }
  });

  it('reads the exact Rust payment runtime and workspace routes over loopback and returns the retained detail shape', async () => {
    const paths: string[] = [];
    const { server, port } = await listen((req, res) => {
      paths.push(req.url ?? '');
      expect(req.method).toBe('GET');
      expect(req.headers['x-erpx-context-company']).toBe('company');
      expect(req.headers['x-erpx-context-assignment-version']).toBe('3');
      res.writeHead(200, { 'content-type': 'application/json' });
      if (req.url?.endsWith('/runtime')) {
        res.end(JSON.stringify({ data: { id: payment.id, runtime: 'rust' } }));
      } else {
        expect(req.url).toBe(`/api/v1/holdings/acme/finance/payments/${payment.id}/workspace`);
        res.end(JSON.stringify({ data: paymentData, context, filesMode: 'enabled', sourceOnly: true, purchaseControls }));
      }
    });
    try {
      vi.stubEnv(env, config(port));
      const reply = await nativeServicePaymentReadback(request(), actor, 'acme', payment.id);
      expect(reply.status).toBe(200);
      expect(await reply.json()).toEqual({ data: paymentData });
      expect(paths).toEqual([
        `/api/v1/holdings/acme/finance/payments/${payment.id}/runtime`,
        `/api/v1/holdings/acme/finance/payments/${payment.id}/workspace`,
      ]);
    } finally {
      await close(server);
    }
  });
});
