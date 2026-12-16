import { createServer, type Server } from 'node:http';
import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));

import { nativeSalesReadRows } from '../../../modules/sales/server/src/adapters/native-sales-read';

const host = 'acme.example.com';
const origin = `https://${host}`;
const company = 'company';

const config = (privateBaseUrl: string) =>
  JSON.stringify({
    privateBaseUrl,
    timeoutMs: 1000,
    holdings: [{ origin, holdingSlug: 'acme', holdingId: 'holding' }],
  });

let server: Server | undefined;
afterEach(() => {
  server?.close();
  server = undefined;
  delete process.env.ERPX_NATIVE_SALES_DOCUMENTS_CONFIG;
});

async function listen(
  handler: (req: { headers: Record<string, unknown>; url?: string; body: string }) => {
    status: number;
    value: unknown;
  },
): Promise<string> {
  server = createServer((req, res) => {
    const chunks: Buffer[] = [];
    req.on('data', chunk => chunks.push(Buffer.from(chunk)));
    req.on('end', () => {
      const result = handler({
        headers: req.headers,
        url: req.url,
        body: Buffer.concat(chunks).toString('utf8'),
      });
      res.writeHead(result.status, { 'content-type': 'application/json' });
      res.end(JSON.stringify(result.value));
    });
  });
  await new Promise<void>(resolve => server!.listen(0, '127.0.0.1', resolve));
  const address = server.address();
  if (!address || typeof address === 'string') throw new Error('no listener');
  return `http://127.0.0.1:${address.port}`;
}

describe('native Sales read-execute transport', () => {
  it('fails closed when the native owner transport is not configured', async () => {
    delete process.env.ERPX_NATIVE_SALES_DOCUMENTS_CONFIG;
    await expect(
      nativeSalesReadRows('sales_rd_notification_settings', [company]),
    ).rejects.toMatchObject({ code: 'SALES_NATIVE_READ_UNAVAILABLE', status: 503 });
  });

  it('sends only kind and values to read-execute and returns the owner rows', async () => {
    let request: { headers: Record<string, unknown>; url?: string; body: string } | undefined;
    const base = await listen(req => {
      request = req;
      return {
        status: 200,
        value: {
          data: {
            rows: [
              { company_id: company, adapter: 'sandbox', version: 2, updated_by: 'user', updated_at: 7 },
            ],
          },
        },
      };
    });
    process.env.ERPX_NATIVE_SALES_DOCUMENTS_CONFIG = config(base);
    await expect(
      nativeSalesReadRows('sales_rd_notification_settings', [company]),
    ).resolves.toEqual([
      { company_id: company, adapter: 'sandbox', version: 2, updated_by: 'user', updated_at: 7 },
    ]);
    expect(request!.url).toContain('/sales/read-execute');
    expect(JSON.parse(request!.body)).toEqual({
      kind: 'sales_rd_notification_settings',
      values: [company],
      now: expect.any(Number),
    });
    expect(request!.headers).toMatchObject({ host, origin });
  });

  it('fails closed on a malformed rows payload', async () => {
    const base = await listen(() => ({ status: 200, value: { data: { rows: 'nope' } } }));
    process.env.ERPX_NATIVE_SALES_DOCUMENTS_CONFIG = config(base);
    await expect(
      nativeSalesReadRows('sales_rd_notification_settings', [company]),
    ).rejects.toMatchObject({ code: 'SALES_NATIVE_READ_UNAVAILABLE', status: 503 });
  });

  it('passes a 4xx owner rejection through with its code', async () => {
    const base = await listen(() => ({
      status: 422,
      value: { error: { code: 'SALES_READ_REQUEST_INVALID', message: 'Use one allow-listed native Sales read.' } },
    }));
    process.env.ERPX_NATIVE_SALES_DOCUMENTS_CONFIG = config(base);
    await expect(
      nativeSalesReadRows('sales_rd_not_a_kind', []),
    ).rejects.toMatchObject({ code: 'SALES_READ_REQUEST_INVALID', status: 422 });
  });
});
