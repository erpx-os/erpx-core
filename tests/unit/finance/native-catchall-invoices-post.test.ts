import { createServer, type RequestListener } from 'node:http';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));
vi.mock('next/headers', () => ({ headers: vi.fn() }));

import { nativeServiceInvoicePost } from '../../../modules/finance/ui/src/adapters/server/native-journal-post';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const route = () => read('platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/finance/[...path]/route.ts');

const invoiceId = 'field-invoice-key';
const key = 'post-key';
const env = 'ERPX_NATIVE_FINANCE_SERVICE_INVOICE_POST_CONFIG';
const config = (port: number) => JSON.stringify({
  privateBaseUrl: `http://127.0.0.1:${port}`, timeoutMs: 1000,
  holdings: [{ origin: 'https://acme.example.test', holdingSlug: 'acme', holdingId: 'h001' }],
});
const request = (id = invoiceId) => new Request(`https://acme.example.test/api/v1/holdings/acme/finance/invoices/${id}/post`, {
  method: 'POST',
  headers: {
    host: 'acme.example.test', origin: 'https://acme.example.test', cookie: 'opaque',
    'content-type': 'application/json', 'idempotency-key': key, 'x-erpx-context-company': 'company',
  },
  body: JSON.stringify({ expectedVersion: 1 }),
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

describe('finance catch-all invoices post cutover', () => {
  it('fails closed with no TypeScript fallback; the TS invoices-post arm is deleted', () => {
    expect(route()).toContain('parts[2] === "post") throw new ApiError(404, "NOT_FOUND", "Finance resource not found.");');
    expect(route()).not.toContain('nativeServiceInvoicePost(request, holdingSlug, parts[1])');
    expect(route()).not.toContain('The native Finance service-invoice post service is unavailable.');
    // Fourth row (2b(1)): the TS postInvoice arm for invoices/{id}/post is
    // gone. Sixth row (payables writes) removed the last postInvoice use
    // (the shadowed payables post arm) and its route import. The r51w14
    // invoice slice replaced the shadowed transport arm (and the
    // confirm-no-charge arm) with retained 404 stubs; the gateway pins
    // POST finance/invoices/{id}/post and .../confirm-no-charge own the paths.
    expect(route()).not.toContain('postInvoice(actor');
    expect(route()).not.toContain('invoicePostingSchema');
  });

  it('pins the mounted Rust post and runtime routes, gated router and the absent gateway template', () => {
    expect(read('platform/composition/src/finance_service_invoice_post_http.rs')).toContain('"/api/v1/holdings/{holding_slug}/finance/invoices/{id}/post"');
    expect(read('platform/composition/src/finance_service_invoice_post_http.rs')).toContain('"/api/v1/holdings/{holding_slug}/finance/invoices/{id}/post-runtime"');
    expect(read('platform/composition/src/finance_service_invoice_post_http.rs')).toContain('execute_service_invoice_post(&target.authorizer');
    expect(read('platform/composition/src/private_development_api.rs')).toContain('finance_service_invoice_post_router(');
    expect(read('platform/composition/src/private_development_api.rs')).toContain('finance_field_service_invoice_posts');
    expect(JSON.parse(read('scripts/local/native-api-paths.json')) as { holdingPaths: { method: string; path: string }[] }).toMatchObject({ holdingPaths: expect.arrayContaining([{ method: 'POST', path: 'finance/invoices/{id}/post' }]) });
    // Field-service only: the runtime verdict is the invoice source type,
    // and a legacy verdict closes 503 in the client before any TS writer.
    expect(read('modules/finance/server/src/adapters/service_invoice_posting.rs')).toContain('pub async fn service_invoice_post_runtime(');
    expect(read('modules/finance/server/src/adapters/service_invoice_posting.rs')).toContain('s == "field_service"');
    expect(read('modules/finance/ui/src/adapters/server/native-journal-post.ts')).toContain("observed.runtime==='legacy'");
  });

  it('always returns a Response so no TS branch can execute', async () => {
    vi.stubEnv(env, config(43117));
    const bad = await nativeServiceInvoicePost(request('a/b'), 'acme', 'a/b');
    expect(bad).toBeInstanceOf(Response);
    expect(bad.status).toBe(404);
    expect(await bad.json()).toMatchObject({ error: { code: 'NOT_FOUND' } });

    vi.unstubAllEnvs();
    const closed = await nativeServiceInvoicePost(request(), 'acme', invoiceId);
    expect(closed).toBeInstanceOf(Response);
    expect(closed.status).toBe(503);
    expect(await closed.json()).toMatchObject({ error: { code: 'NATIVE_FINANCE_UNAVAILABLE' } });
  });

  it('fails closed on a legacy runtime verdict without posting', async () => {
    const seen: string[] = [];
    const live = await listen((req, res) => {
      seen.push(`${req.method} ${req.url}`);
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ data: { id: invoiceId, runtime: 'legacy' } }));
    });
    try {
      vi.stubEnv(env, config(live.port));
      const reply = await nativeServiceInvoicePost(request(), 'acme', invoiceId);
      expect(reply.status).toBe(503);
      expect(await reply.json()).toMatchObject({ error: { code: 'NATIVE_FINANCE_UNAVAILABLE' } });
      expect(seen).toEqual([`GET /api/v1/holdings/acme/finance/invoices/${invoiceId}/post-runtime`]);
    } finally {
      await close(live.server);
    }
  });

  it('reads the exact Rust post-runtime then post routes over loopback and returns the posted shape', async () => {
    const seen: string[] = [];
    let postedBody = '';
    let postedKey: string | string[] | undefined;
    const { server, port } = await listen((req, res) => {
      let body = '';
      req.setEncoding('utf8');
      req.on('data', (chunk: string) => { body += chunk; });
      req.on('end', () => {
        seen.push(`${req.method} ${req.url}`);
        res.writeHead(200, { 'content-type': 'application/json' });
        if (req.method === 'GET') {
          res.end(JSON.stringify({ data: { id: invoiceId, runtime: 'rust' } }));
        } else {
          postedBody = body;
          postedKey = req.headers['idempotency-key'];
          res.end(JSON.stringify({ data: { id: invoiceId, journalId: `journal-${key}`, status: 'posted' } }));
        }
      });
    });
    try {
      vi.stubEnv(env, config(port));
      const reply = await nativeServiceInvoicePost(request(), 'acme', invoiceId);
      expect(reply.status).toBe(200);
      expect(await reply.json()).toEqual({ data: { id: invoiceId, journalId: `journal-${key}`, status: 'posted' } });
      expect(seen).toEqual([
        `GET /api/v1/holdings/acme/finance/invoices/${invoiceId}/post-runtime`,
        `POST /api/v1/holdings/acme/finance/invoices/${invoiceId}/post`,
      ]);
      expect(postedBody).toBe(JSON.stringify({ expectedVersion: 1 }));
      expect(postedKey).toBe(key);
    } finally {
      await close(server);
    }
  });
});
