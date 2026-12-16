import { createServer, type RequestListener } from 'node:http';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));

import { nativeSupplierBillCreate, nativeSupplierBillEdit, nativeSupplierBillPost } from '../../../modules/finance/ui/src/adapters/server/native-supplier-bill';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const route = () => read('platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/finance/[...path]/route.ts');

const billId = 'bill-1';
const key = 'payables-write-key';
const env = 'ERPX_NATIVE_FINANCE_SUPPLIER_BILL_CONFIG';
const config = (port: number) => JSON.stringify({
  privateBaseUrl: `http://127.0.0.1:${port}`, timeoutMs: 1000,
  holdings: [{ origin: 'https://acme.example.test', holdingSlug: 'acme', holdingId: 'h001' }],
});
const body = { kind: 'payable', partnerId: 'supplier-1', expectedVersion: 1 };
const request = (path: string) => new Request(`https://acme.example.test/api/v1/holdings/acme/finance${path}`, {
  method: 'POST',
  headers: {
    host: 'acme.example.test', origin: 'https://acme.example.test', cookie: 'opaque',
    'content-type': 'application/json', 'idempotency-key': key,
    'x-erpx-context-company': 'company',
  },
  body: JSON.stringify(body),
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

describe('finance catch-all payables writes cutover (row6)', () => {
  it('fails closed with no TypeScript fallback; the shadowed TS payables arms are deleted', () => {
    // N184 (P1-P4): the native supplier-bill create/edit/post/void arms are
    // deleted from the catch-all route; the gateway pins own those routes.
    expect(route()).not.toContain('const response=await nativeSupplierBillCreate(request.clone(),holdingSlug);');
    expect(route()).not.toContain('const response=await nativeSupplierBillEdit(request.clone(),holdingSlug,parts[1]);');
    expect(route()).not.toContain('const response=await nativeSupplierBillPost(request.clone(),holdingSlug,parts[1]);');
    expect(route()).not.toContain('const response=await nativeSupplierBillVoid(request.clone(),holdingSlug,parts[1]);');
    expect(route()).not.toContain('The native Finance supplier-bill create service is unavailable.');
    expect(route()).not.toContain('The native Finance supplier-bill edit service is unavailable.');
    expect(route()).not.toContain('The native Finance supplier-bill post service is unavailable.');
    expect(route()).not.toContain('The native Finance supplier-bill void service is unavailable.');
    // Sixth row: the TS payables create/edit/post arms after the native
    // arms were unreachable — each early native arm returns or throws 503,
    // and the supplier-bill clients always return a Response. Deleting
    // them also removes the last postInvoice/invoicePostingSchema uses.
    expect(route()).not.toContain('kind:"payable"');
    expect(route()).not.toContain('postInvoice(actor');
    expect(route()).not.toContain('invoicePostingSchema');
    // Scope guard: standalone invoices create (2a) stays TS for now.
    expect(route()).toContain('createInvoice(actor, parsed.data, needCommand(request))');
    // 2e/2f deleted: reverse/allocate/export fail closed (payments-reverse pin).
    expect(route()).not.toContain('reversePayment(actor');
    expect(route()).not.toContain('allocatePayment(actor');
    expect(route()).not.toContain('exportPaymentFile(actor');
  });

  it('pins the mounted Rust payables write routes, journal-read router and the present gateway template', () => {
    expect(read('platform/composition/src/finance_journal_detail_http.rs')).toContain('"/api/v1/holdings/{holding_slug}/finance/payables"');
    expect(read('platform/composition/src/finance_journal_detail_http.rs')).toContain('post(create_supplier_bill::<C>)');
    expect(read('platform/composition/src/finance_journal_detail_http.rs')).toContain('"/api/v1/holdings/{holding_slug}/finance/payables/{id}"');
    expect(read('platform/composition/src/finance_journal_detail_http.rs')).toContain('post(edit_supplier_bill::<C>)');
    expect(read('platform/composition/src/finance_journal_detail_http.rs')).toContain('"/api/v1/holdings/{holding_slug}/finance/payables/{id}/post"');
    expect(read('platform/composition/src/finance_journal_detail_http.rs')).toContain('post(post_supplier_bill::<C>)');
    expect(read('platform/composition/src/finance_journal_detail_http.rs')).toContain('"/api/v1/holdings/{holding_slug}/finance/payables/{id}/void"');
    expect(read('platform/composition/src/private_development_api.rs')).toContain('finance_journal_read_router(');
    expect(read('scripts/local/native-api-paths.json')).toContain('finance/payables');
    // The write clients are declared Promise<Response> (never undefined),
    // unlike the sales-invoice edit/void clients.
    const client = read('modules/finance/ui/src/adapters/server/native-supplier-bill.ts');
    expect(client).toMatch(/nativeSupplierBillCreate\([\s\S]{0,200}?Promise<Response>/);
    expect(client).toMatch(/nativeSupplierBillEdit\([\s\S]{0,200}?Promise<Response>/);
    expect(client).toMatch(/nativeSupplierBillPost\([\s\S]{0,200}?Promise<Response>/);
    // 2e NO-GO proof: the receipt router accepts only approve/release/
    // bank-import/confirm actions; reverse/allocate remain unmounted.
    const receipt = read('platform/composition/src/finance_service_receipt_http.rs');
    expect(receipt).not.toContain('Some("reverse")');
    expect(receipt).not.toContain('Some("allocate")');
  });

  it('always returns a Response for create/edit/post so no TS branch can execute', async () => {
    vi.unstubAllEnvs();
    delete process.env[env];
    for (const reply of [
      await nativeSupplierBillCreate(request('/payables'), 'acme'),
      await nativeSupplierBillEdit(request(`/payables/${billId}`), 'acme', billId),
      await nativeSupplierBillPost(request(`/payables/${billId}/post`), 'acme', billId),
    ]) {
      expect(reply).toBeInstanceOf(Response);
      expect(reply.status).toBe(503);
      expect(await reply.json()).toMatchObject({ error: { code: 'NATIVE_FINANCE_UNAVAILABLE' } });
    }

    const badEdit = await nativeSupplierBillEdit(request('/payables/a/b'), 'acme', 'a/b');
    expect(badEdit.status).toBe(404);
    expect(await badEdit.json()).toMatchObject({ error: { code: 'NOT_FOUND' } });
    const badPost = await nativeSupplierBillPost(request('/payables/a/b/post'), 'acme', 'a/b');
    expect(badPost.status).toBe(404);
    expect(await badPost.json()).toMatchObject({ error: { code: 'NOT_FOUND' } });

    vi.stubEnv(env, config(43117));
    const unreachable = await nativeSupplierBillCreate(request('/payables'), 'acme');
    expect(unreachable).toBeInstanceOf(Response);
    expect(unreachable.status).toBe(503);
    expect(await unreachable.json()).toMatchObject({ error: { code: 'NATIVE_FINANCE_UNAVAILABLE' } });
  });

  it('reads the exact Rust payables, payables/{id} and payables/{id}/post routes over loopback', async () => {
    const seen: string[] = [];
    const bodies: string[] = [];
    const keys: Array<string | string[] | undefined> = [];
    const { server, port } = await listen((req, res) => {
      let chunk = '';
      req.setEncoding('utf8');
      req.on('data', (part: string) => { chunk += part; });
      req.on('end', () => {
        seen.push(`${req.method} ${req.url}`);
        bodies.push(chunk);
        keys.push(req.headers['idempotency-key']);
        if (req.url === '/api/v1/holdings/acme/finance/payables') {
          res.writeHead(201, { 'content-type': 'application/json' });
          res.end(JSON.stringify({ data: { id: `invoice-${key}-bill`, number: 'BILL-1', total: '10.00', outstanding: '10.00', status: 'draft', version: 1 } }));
        } else if (req.url?.endsWith('/post')) {
          res.writeHead(200, { 'content-type': 'application/json' });
          res.end(JSON.stringify({ data: { id: billId, status: 'posted', journalId: `journal-${key}` } }));
        } else {
          res.writeHead(200, { 'content-type': 'application/json' });
          res.end(JSON.stringify({ data: { id: billId, total: '12.00', outstanding: '12.00', status: 'draft', version: 2 } }));
        }
      });
    });
    try {
      vi.stubEnv(env, config(port));
      const created = await nativeSupplierBillCreate(request('/payables'), 'acme');
      expect(created.status).toBe(201);
      expect(await created.json()).toEqual({ data: { id: `invoice-${key}-bill`, number: 'BILL-1', total: '10.00', outstanding: '10.00', status: 'draft', version: 1 } });

      const edited = await nativeSupplierBillEdit(request(`/payables/${billId}`), 'acme', billId);
      expect(edited.status).toBe(200);
      expect(await edited.json()).toEqual({ data: { id: billId, total: '12.00', outstanding: '12.00', status: 'draft', version: 2 } });

      const posted = await nativeSupplierBillPost(request(`/payables/${billId}/post`), 'acme', billId);
      expect(posted.status).toBe(200);
      expect(await posted.json()).toEqual({ data: { id: billId, status: 'posted', journalId: `journal-${key}` } });

      expect(seen).toEqual([
        'POST /api/v1/holdings/acme/finance/payables',
        `POST /api/v1/holdings/acme/finance/payables/${billId}`,
        `POST /api/v1/holdings/acme/finance/payables/${billId}/post`,
      ]);
      expect(bodies).toEqual([JSON.stringify(body), JSON.stringify(body), JSON.stringify(body)]);
      expect(keys).toEqual([key, key, key]);
    } finally {
      await close(server);
    }
  });
});
