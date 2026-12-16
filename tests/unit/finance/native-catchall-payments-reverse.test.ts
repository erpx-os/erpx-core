import { createServer, type RequestListener } from 'node:http';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));
vi.mock('next/headers', () => ({ headers: vi.fn() }));

import { nativeServicePaymentCommand } from '../../../modules/finance/ui/src/adapters/server/native-service-payment-command';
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
const paymentId = 'payment-1';
const key = 'reverse-key-1';
const env = 'ERPX_NATIVE_FINANCE_SERVICE_PAYMENT_CONFIG';
const config = (port: number) => JSON.stringify({
  privateBaseUrl: `http://127.0.0.1:${port}`, timeoutMs: 1000,
  holdings: [{ origin: 'https://acme.example.test', holdingSlug: 'acme', holdingId: 'h001' }],
});
const reverseBody = { expectedVersion: 2, reason: 'Correction evidence' };
const allocateBody = { invoiceId: 'invoice-1', amount: '10.00', expectedVersion: 2 };
const exportBody = { paymentIds: [paymentId] };
const headers = {
  host: 'acme.example.test', origin: 'https://acme.example.test', cookie: 'opaque',
  'content-type': 'application/json', 'idempotency-key': key,
  'x-erpx-context-company': 'company', 'x-erpx-context-assignment': 'grant',
  'x-erpx-context-revision': '7', 'x-erpx-context-assignment-version': '3',
};
const decisionRequest = (action: string, body: unknown) => new Request(
  `https://acme.example.test/api/v1/holdings/acme/finance/payments/${paymentId}/${action}`,
  { method: 'POST', headers, body: JSON.stringify(body) },
);
const exportRequest = (body: unknown) => new Request(
  'https://acme.example.test/api/v1/holdings/acme/finance/payments/export',
  { method: 'POST', headers, body: JSON.stringify(body) },
);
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

describe('finance catch-all payments reverse/allocate/export cutover (2e/2f)', () => {
  it('fails closed with no TypeScript fallback; the TS reverse/allocate/export arms and their imports are deleted', () => {
    expect(route()).toContain('const native=await nativeServicePaymentCommand(rawPayment,actor,holdingSlug,parts,input);if(native)return native;');
    // Reverse/allocate/export were unreachable — the client claims every
    // payments/{id}/{action} decision and every valid payments/export, then
    // always returns a Response. The route stubs are backstops only.
    expect(route()).toContain('NATIVE_SERVICE_PAYMENT_ACTION_UNAVAILABLE');
    expect(route()).not.toContain('reversePayment(actor');
    expect(route()).not.toContain('allocatePayment(actor');
    expect(route()).not.toContain('exportPaymentFile(actor');
    expect(route()).not.toContain('reversePaymentSchema');
    // Neighbour stays TS: generic create. The shadowed payments
    // withholding arm and the reverse/allocate stub arms are deleted;
    // the bridge claims every payments/{id}/{action} decision first.
    expect(route()).toContain('createPayment(actor');
    expect(route()).not.toContain('prepareWithholdingAssessment(actor');
    expect(route()).not.toContain('parts[0] === "payments" && parts[2] === "reverse"');
    expect(route()).not.toContain('parts[0] === "payments" && parts[2] === "allocate"');
  });

  it('pins the mounted Rust receipt route (no reverse/allocate dispatch), gated router and the absent gateway template', () => {
    expect(read('platform/composition/src/finance_service_receipt_http.rs')).toContain('"/api/v1/holdings/{holding_slug}/finance/payments/{id}/{action}"');
    expect(read('platform/composition/src/finance_service_receipt_http.rs')).toContain('Some("approve") => true');
    expect(read('platform/composition/src/finance_service_receipt_http.rs')).toContain('Some("release" | "bank-import" | "confirm")');
    expect(read('platform/composition/src/finance_service_receipt_http.rs')).not.toContain('Some("reverse")');
    expect(read('platform/composition/src/finance_service_receipt_http.rs')).not.toContain('Some("allocate")');
    expect(read('platform/composition/src/private_development_api.rs')).toContain('finance_service_receipt_router(');
    expect(JSON.parse(read('scripts/local/native-api-paths.json')) as { holdingPaths: { method: string; path: string }[] }).toMatchObject({ holdingPaths: expect.arrayContaining([{ method: 'GET', path: 'finance/payments' }]) });
    // The client gate: export and any non-approve/release/confirm decision
    // fail closed before any POST is issued.
    expect(read('modules/finance/ui/src/adapters/server/native-service-payment-command.ts')).toContain("selected.kind==='export'||selected.kind==='decision'&&!['approve','release','confirm'].includes(selected.action??'')");
    expect(read('modules/finance/ui/src/adapters/server/native-service-payment-command.ts')).toContain('NATIVE_SERVICE_PAYMENT_ACTION_UNAVAILABLE');
  });

  it('always returns a Response for reverse, allocate and valid export so no TS branch can execute', async () => {
    vi.unstubAllEnvs();
    const reversed = await nativeServicePaymentCommand(decisionRequest('reverse', reverseBody), actor, 'acme', ['payments', paymentId, 'reverse'], reverseBody);
    expect(reversed).toBeInstanceOf(Response);
    expect(reversed?.status).toBe(503);
    expect(await reversed?.json()).toMatchObject({ error: { code: 'NATIVE_FINANCE_CONFIGURATION_REQUIRED' } });

    const allocated = await nativeServicePaymentCommand(decisionRequest('allocate', allocateBody), actor, 'acme', ['payments', paymentId, 'allocate'], allocateBody);
    expect(allocated).toBeInstanceOf(Response);
    expect(allocated?.status).toBe(503);
    expect(await allocated?.json()).toMatchObject({ error: { code: 'NATIVE_FINANCE_CONFIGURATION_REQUIRED' } });

    const exported = await nativeServicePaymentCommand(exportRequest(exportBody), actor, 'acme', ['payments', 'export'], exportBody);
    expect(exported).toBeInstanceOf(Response);
    expect(exported?.status).toBe(503);
    expect(await exported?.json()).toMatchObject({ error: { code: 'NATIVE_FINANCE_CONFIGURATION_REQUIRED' } });

    // Malformed export is unclaimed (undefined) so the route validation
    // guard answers 422 — it must never fall through to a TS writer.
    const malformed = await nativeServicePaymentCommand(exportRequest({ paymentIds: [] }), actor, 'acme', ['payments', 'export'], { paymentIds: [] });
    expect(malformed).toBeUndefined();
  });

  it('fails closed on a legacy runtime verdict without posting', async () => {
    const seen: string[] = [];
    const live = await listen((req, res) => {
      seen.push(`${req.method} ${req.url}`);
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ data: { id: paymentId, runtime: 'legacy' } }));
    });
    try {
      vi.stubEnv(env, config(live.port));
      const reply = await nativeServicePaymentCommand(decisionRequest('reverse', reverseBody), actor, 'acme', ['payments', paymentId, 'reverse'], reverseBody);
      expect(reply?.status).toBe(503);
      expect(await reply?.json()).toMatchObject({ error: { code: 'NATIVE_FINANCE_UNAVAILABLE' } });
      expect(seen).toEqual([`GET /api/v1/holdings/acme/finance/payments/${paymentId}/runtime`]);
    } finally {
      await close(live.server);
    }
  });

  it('reads the exact Rust runtime route then fails closed with no POST for reverse, allocate and valid export', async () => {
    const cases = [
      { name: 'reverse', run: () => nativeServicePaymentCommand(decisionRequest('reverse', reverseBody), actor, 'acme', ['payments', paymentId, 'reverse'], reverseBody) },
      { name: 'allocate', run: () => nativeServicePaymentCommand(decisionRequest('allocate', allocateBody), actor, 'acme', ['payments', paymentId, 'allocate'], allocateBody) },
      { name: 'export', run: () => nativeServicePaymentCommand(exportRequest(exportBody), actor, 'acme', ['payments', 'export'], exportBody) },
    ];
    for (const { run } of cases) {
      const seen: string[] = [];
      const { server, port } = await listen((req, res) => {
        seen.push(`${req.method} ${req.url}`);
        res.writeHead(200, { 'content-type': 'application/json' });
        res.end(JSON.stringify({ data: { id: paymentId, runtime: 'rust' } }));
      });
      try {
        vi.stubEnv(env, config(port));
        const reply = await run();
        expect(reply?.status).toBe(503);
        expect(await reply?.json()).toMatchObject({ error: { code: 'NATIVE_SERVICE_PAYMENT_ACTION_UNAVAILABLE' } });
        expect(seen).toEqual([`GET /api/v1/holdings/acme/finance/payments/${paymentId}/runtime`]);
      } finally {
        await close(server);
      }
      vi.unstubAllEnvs();
    }
  });
});
