import { createServer, type RequestListener } from 'node:http';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));
vi.mock('next/headers', () => ({ headers: vi.fn() }));

import { nativeSalesInvoiceEdit, nativeSalesInvoiceVoid } from '../../../modules/finance/ui/src/adapters/server/native-sales-invoice-edit';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const route = () => read('platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/finance/[...path]/route.ts');

const invoiceId = 'invoice-1';
const key = 'invoices-edit-void-key';
const env = 'ERPX_NATIVE_FINANCE_SALES_INVOICE_EDIT_CONFIG';
const config = (port: number) => JSON.stringify({
  privateBaseUrl: `http://127.0.0.1:${port}`, timeoutMs: 1000,
  holdings: [{ origin: 'https://acme.example.test', holdingSlug: 'acme', holdingId: 'h001' }],
});
const editBody = { kind: 'receivable', partyId: 'customer-1', expectedVersion: 1 };
const voidBody = { expectedVersion: 1 };
const request = (path: string, body: unknown, headers: Record<string, string> = {}) => new Request(`https://acme.example.test/api/v1/holdings/acme/finance${path}`, {
  method: 'POST',
  headers: {
    host: 'acme.example.test', origin: 'https://acme.example.test', cookie: 'opaque',
    'content-type': 'application/json', 'idempotency-key': key,
    'x-erpx-context-company': 'company', ...headers,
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

describe('finance catch-all invoices edit/void cutover (row7)', () => {
  it('fails closed with no TypeScript fallback; the shadowed TS edit/void arms are deleted', () => {
    expect(route()).toContain('parts[0]==="invoices")throw new ApiError(404,"NOT_FOUND","Finance resource not found.");');
    expect(route()).toContain('parts[2]==="void")throw new ApiError(404,"NOT_FOUND","Finance resource not found.");');
    expect(route()).not.toContain('nativeSalesInvoiceEdit(request.clone(),holdingSlug,parts[1])');
    expect(route()).not.toContain('nativeSalesInvoiceVoid(request.clone(),holdingSlug,parts[1])');
    expect(route()).not.toContain('sales-invoice edit service is unavailable');
    expect(route()).not.toContain('sales-invoice void service is unavailable');
    // Eighth row (r51w14 slice): the shadowed transport arms are now 404 stubs; gateway pins own the paths.
    // Seventh row: the TS invoices/{id} edit arm (createInvoice with an
    // existing id) and invoices/{id}/void arm (voidDraftInvoice) after the
    // early native arms were unreachable — each early arm returns, throws
    // 503, or propagates an error, never falling through. Deleting the
    // void arm also removes the last voidDraftInvoice route import; the
    // TS fn stays exported for non-route callers.
    expect(route()).not.toContain('voidDraftInvoice');
    expect(route()).not.toContain('createInvoice(actor,parsed.data,needCommand(request),parts[1])');
    // Scope guards: standalone invoices create (2a) stays TS; reverse/
    // allocate/export (2e/2f) are deleted and fail closed (payments-reverse pin).
    expect(route()).toContain('createInvoice(actor, parsed.data, needCommand(request))');
    expect(route()).not.toContain('reversePayment(actor');
    expect(route()).not.toContain('allocatePayment(actor');
    expect(route()).not.toContain('exportPaymentFile(actor');
  });

  it('pins the mounted Rust edit/void routes, journal-read router and the absent gateway template', () => {
    const http = read('platform/composition/src/finance_journal_detail_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/finance/invoices/{id}"');
    expect(http).toContain('post(edit_sales_invoice::<C>)');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/finance/invoices/{id}/void"');
    expect(http).toContain('post(void_sales_invoice::<C>)');
    // 2a NO-GO proof: the bare invoices route is GET-only (list page);
    // there is no mounted Rust standalone-invoice create.
    expect(http).toContain('get(finance_invoices_page::<C>)');
    expect(read('platform/composition/src/private_development_api.rs')).toContain('finance_journal_read_router(');
    expect(read('scripts/local/native-api-paths.json')).toContain('finance/invoices');
    // The client always fails closed except for owner routing: payable
    // edits and Rust NATIVE_INVOICE_NOT_OWNED verdicts return undefined,
    // which the route turns into its 503 (never a TS call).
    const client = read('modules/finance/ui/src/adapters/server/native-sales-invoice-edit.ts');
    expect(client).toContain("parsed.kind !== 'receivable'");
    expect(client).toContain("error?.code === 'NATIVE_INVOICE_NOT_OWNED'");
    expect(client).toContain('ERPX_NATIVE_FINANCE_SALES_INVOICE_EDIT_CONFIG');
    // 2e NO-GO proof: the receipt router accepts only
    // approve/release/bank-import/confirm actions.
    const receipt = read('platform/composition/src/finance_service_receipt_http.rs');
    expect(receipt).not.toContain('Some("reverse")');
    expect(receipt).not.toContain('Some("allocate")');
  });

  it('always returns a Response for unconfigured and malformed calls so no TS branch can execute', async () => {
    vi.unstubAllEnvs();
    for (const reply of [
      await nativeSalesInvoiceEdit(request(`/invoices/${invoiceId}`, editBody), 'acme', invoiceId),
      await nativeSalesInvoiceVoid(request(`/invoices/${invoiceId}/void`, voidBody), 'acme', invoiceId),
    ]) {
      expect(reply).toBeInstanceOf(Response);
      expect(reply?.status).toBe(503);
      expect(await reply?.json()).toMatchObject({ error: { code: 'NATIVE_FINANCE_UNAVAILABLE' } });
    }

    vi.stubEnv(env, config(43117));
    const noKey = await nativeSalesInvoiceEdit(
      request(`/invoices/${invoiceId}`, editBody, { 'idempotency-key': '' }), 'acme', invoiceId,
    );
    expect(noKey?.status).toBe(422);
    expect(await noKey?.json()).toMatchObject({ error: { code: 'IDEMPOTENCY_KEY_REQUIRED' } });

    const noVersion = await nativeSalesInvoiceVoid(
      request(`/invoices/${invoiceId}/void`, {}), 'acme', invoiceId,
    );
    expect(noVersion?.status).toBe(422);
    expect(await noVersion?.json()).toMatchObject({ error: { code: 'INVALID_SALES_INVOICE' } });
  });

  it('returns undefined for payable edits so the route fails closed at 503, never TS', async () => {
    vi.stubEnv(env, config(43117));
    const reply = await nativeSalesInvoiceEdit(
      request(`/invoices/${invoiceId}`, { ...editBody, kind: 'payable' }), 'acme', invoiceId,
    );
    expect(reply).toBeUndefined();
  });

  it('reads the exact Rust invoices/{id} and invoices/{id}/void routes over loopback', async () => {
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
        res.writeHead(200, { 'content-type': 'application/json' });
        if (req.url?.endsWith('/void')) {
          res.end(JSON.stringify({ data: { id: invoiceId, status: 'voided', version: 2 } }));
        } else {
          res.end(JSON.stringify({ data: { id: invoiceId, status: 'draft', version: 2, total: '10.00', outstanding: '10.00' } }));
        }
      });
    });
    try {
      vi.stubEnv(env, config(port));
      const edited = await nativeSalesInvoiceEdit(request(`/invoices/${invoiceId}`, editBody), 'acme', invoiceId);
      expect(edited?.status).toBe(200);
      expect(await edited?.json()).toEqual({ data: { id: invoiceId, status: 'draft', version: 2, total: '10.00', outstanding: '10.00' } });

      const voided = await nativeSalesInvoiceVoid(request(`/invoices/${invoiceId}/void`, voidBody), 'acme', invoiceId);
      expect(voided?.status).toBe(200);
      expect(await voided?.json()).toEqual({ data: { id: invoiceId, status: 'voided', version: 2 } });

      expect(seen).toEqual([
        `POST /api/v1/holdings/acme/finance/invoices/${invoiceId}`,
        `POST /api/v1/holdings/acme/finance/invoices/${invoiceId}/void`,
      ]);
      expect(bodies).toEqual([JSON.stringify(editBody), JSON.stringify(voidBody)]);
      expect(keys).toEqual([key, key]);
    } finally {
      await close(server);
    }
  });

  it('returns undefined on a Rust not-owned verdict so the route fails closed at 503, never TS', async () => {
    const { server, port } = await listen((_req, res) => {
      res.writeHead(404, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ error: { code: 'NATIVE_INVOICE_NOT_OWNED', message: 'This invoice belongs to another Finance workflow.' } }));
    });
    try {
      vi.stubEnv(env, config(port));
      expect(await nativeSalesInvoiceEdit(request(`/invoices/${invoiceId}`, editBody), 'acme', invoiceId)).toBeUndefined();
      expect(await nativeSalesInvoiceVoid(request(`/invoices/${invoiceId}/void`, voidBody), 'acme', invoiceId)).toBeUndefined();
    } finally {
      await close(server);
    }
  });
});
