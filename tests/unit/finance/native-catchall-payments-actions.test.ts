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
const key = 'action-key-1';
const env = 'ERPX_NATIVE_FINANCE_SERVICE_PAYMENT_CONFIG';
const config = (port: number) => JSON.stringify({
  privateBaseUrl: `http://127.0.0.1:${port}`, timeoutMs: 1000,
  holdings: [{ origin: 'https://acme.example.test', holdingSlug: 'acme', holdingId: 'h001' }],
});
const body = { expectedVersion: 2, proof: 'Treasury review' };
const request = (action = 'approve', id = paymentId, headers: Record<string, string> = {}) => new Request(`https://acme.example.test/api/v1/holdings/acme/finance/payments/${id}/${action}`, {
  method: 'POST',
  headers: {
    host: 'acme.example.test', origin: 'https://acme.example.test', cookie: 'opaque',
    'content-type': 'application/json', 'idempotency-key': key,
    'x-erpx-context-company': 'company', 'x-erpx-context-assignment': 'grant',
    'x-erpx-context-revision': '7', 'x-erpx-context-assignment-version': '3',
    ...headers,
  },
  body: JSON.stringify(body),
});
const parts = (action = 'approve', id = paymentId) => ['payments', id, action];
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

describe('finance catch-all payments approve/release/confirm cutover (2d)', () => {
  it('fails closed with no TypeScript fallback; the TS decision arms and their imports are deleted', () => {
    expect(route()).toContain('const native=await nativeServicePaymentCommand(rawPayment,actor,holdingSlug,parts,input);if(native)return native;');
    // Fifth row (2d): approve/release/confirm TS arms were unreachable —
    // the decision source is always selected for payments/{id}/{action}
    // and the command helper always returns a Response.
    expect(route()).not.toContain('approvePayment');
    expect(route()).not.toContain('releasePayment');
    expect(route()).not.toContain('confirmPayment');
    // 2e/2f arms deleted: reverse/allocate/export fail closed (payments-reverse pin).
    expect(route()).not.toContain('reversePayment(actor');
    expect(route()).not.toContain('allocatePayment(actor');
    expect(route()).not.toContain('exportPaymentFile(actor');
  });

  it('pins the mounted Rust decision route, gated receipt router and the absent gateway template', () => {
    expect(read('platform/composition/src/finance_service_receipt_http.rs')).toContain('"/api/v1/holdings/{holding_slug}/finance/payments/{id}/{action}"');
    expect(read('platform/composition/src/finance_service_receipt_http.rs')).toContain('Some("approve") => true');
    expect(read('platform/composition/src/finance_service_receipt_http.rs')).toContain('Some("release" | "bank-import" | "confirm")');
    expect(read('platform/composition/src/private_development_api.rs')).toContain('finance_service_receipt_router(');
    expect(read('platform/composition/src/private_development_api.rs')).toContain('finance_field_service_receipt_writes');
    expect(JSON.parse(read('scripts/local/native-api-paths.json')) as { holdingPaths: { method: string; path: string }[] }).toMatchObject({ holdingPaths: expect.arrayContaining([{ method: 'GET', path: 'finance/payments' }]) });
    // The client always returns a Response for a decision and accepts only
    // the mapped settled status per action.
    expect(read('modules/finance/ui/src/adapters/server/native-service-payment-command.ts')).toContain("!['approve','release','confirm'].includes(selected.action??'')");
    expect(read('modules/finance/ui/src/adapters/server/native-service-payment-command.ts')).toContain("{approve:'approved',release:'released',confirm:'settled'}[selected.action!]");
  });

  it('always returns a Response for decisions so no TS branch can execute', async () => {
    vi.unstubAllEnvs();
    const closed = await nativeServicePaymentCommand(request(), actor, 'acme', parts(), body);
    expect(closed).toBeInstanceOf(Response);
    expect(closed?.status).toBe(503);
    expect(await closed?.json()).toMatchObject({ error: { code: 'NATIVE_FINANCE_CONFIGURATION_REQUIRED' } });

    vi.stubEnv(env, config(43117));
    const unreachable = await nativeServicePaymentCommand(request('release'), actor, 'acme', parts('release'), body);
    expect(unreachable).toBeInstanceOf(Response);
    expect(unreachable?.status).toBe(503);
    expect(await unreachable?.json()).toMatchObject({ error: { code: 'NATIVE_FINANCE_UNAVAILABLE' } });

    const stale = await nativeServicePaymentCommand(
      request('confirm', paymentId, { 'x-erpx-context-revision': '6' }), actor, 'acme', parts('confirm'), body,
    );
    expect(stale?.status).toBe(409);
    expect(await stale?.json()).toMatchObject({ error: { code: 'WORK_CONTEXT_CHANGED' } });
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
      const reply = await nativeServicePaymentCommand(request(), actor, 'acme', parts(), body);
      expect(reply?.status).toBe(503);
      expect(await reply?.json()).toMatchObject({ error: { code: 'NATIVE_FINANCE_UNAVAILABLE' } });
      expect(seen).toEqual([`GET /api/v1/holdings/acme/finance/payments/${paymentId}/runtime`]);
    } finally {
      await close(live.server);
    }
  });

  it('reads the exact Rust runtime then decision routes over loopback for approve, release and confirm', async () => {
    const statuses: Record<string, string> = { approve: 'approved', release: 'released', confirm: 'settled' };
    for (const action of Object.keys(statuses)) {
      const seen: string[] = [];
      let postedBody = '';
      let postedKey: string | string[] | undefined;
      const { server, port } = await listen((req, res) => {
        let chunk = '';
        req.setEncoding('utf8');
        req.on('data', (part: string) => { chunk += part; });
        req.on('end', () => {
          seen.push(`${req.method} ${req.url}`);
          res.writeHead(200, { 'content-type': 'application/json' });
          if (req.method === 'GET') {
            res.end(JSON.stringify({ data: { id: paymentId, runtime: 'rust' } }));
          } else {
            postedBody = chunk;
            postedKey = req.headers['idempotency-key'];
            res.end(JSON.stringify({ data: { id: paymentId, status: statuses[action], version: 3 } }));
          }
        });
      });
      try {
        vi.stubEnv(env, config(port));
        const reply = await nativeServicePaymentCommand(request(action), actor, 'acme', parts(action), body);
        expect(reply?.status).toBe(200);
        expect(await reply?.json()).toEqual({ data: { id: paymentId, status: statuses[action], version: 3 } });
        expect(seen).toEqual([
          `GET /api/v1/holdings/acme/finance/payments/${paymentId}/runtime`,
          `POST /api/v1/holdings/acme/finance/payments/${paymentId}/${action}`,
        ]);
        expect(postedBody).toBe(JSON.stringify(body));
        expect(postedKey).toBe(key);
      } finally {
        await close(server);
      }
      vi.unstubAllEnvs();
    }
  });
});
