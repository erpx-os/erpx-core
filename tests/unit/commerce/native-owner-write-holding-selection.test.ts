import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { createServer, type IncomingMessage, type Server } from 'node:http';

vi.mock('server-only', () => ({}));

import { nativeCommerceOwnerWrite } from '../../../modules/commerce/server/src/adapters/native-owner-write';

type Seen = { url: string; host: string | undefined; origin: string | undefined; company: string | undefined; body: Record<string, unknown> };
let server: Server;
let requests: Seen[];
let port: number;
const ENV = 'ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG';
const original = process.env[ENV];

const holdings = [
  { holdingId: 'h001', holdingSlug: 'simulation', host: 'simulation.erpxbrowser.test', origin: 'https://simulation.erpxbrowser.test', companyId: 'acme-co' },
  { holdingId: 'h002', holdingSlug: 'riverside-lantern', host: 'riverside.erpxbrowser.test', origin: 'https://riverside.erpxbrowser.test', companyId: 'riverside-co' },
];

beforeAll(async () => {
  requests = [];
  server = createServer((req: IncomingMessage, res) => {
    const chunks: Buffer[] = [];
    req.on('data', (chunk: Buffer) => chunks.push(chunk));
    req.on('end', () => {
      const url = new URL(req.url ?? '/', 'http://127.0.0.1');
      const body = JSON.parse(Buffer.concat(chunks).toString('utf8')) as Record<string, unknown>;
      const company = req.headers['x-erpx-context-company'];
      requests.push({ url: url.pathname, host: req.headers.host, origin: req.headers.origin, company: Array.isArray(company) ? company[0] : company, body });
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ data: { id: String(body.recordId), kind: String(body.kind) } }));
    });
  });
  await new Promise<void>(resolve => server.listen(0, '127.0.0.1', resolve));
  const address = server.address();
  if (!address || typeof address === 'string') throw new Error('no server port');
  port = address.port;
});

afterAll(async () => {
  if (original === undefined) delete process.env[ENV];
  else process.env[ENV] = original;
  await new Promise<void>(resolve => server.close(() => resolve()));
});

beforeEach(() => {
  requests = [];
});

describe('nativeCommerceOwnerWrite holding selection', () => {
  it('routes a multi-holding config to the exact actor holding', async () => {
    process.env[ENV] = JSON.stringify({ privateBaseUrl: `http://127.0.0.1:${port}`, timeoutMs: 10000, holdings });
    const result = await nativeCommerceOwnerWrite(
      'product.create', ['products-test', 'riverside-co'], 'products-test', 'user-1', 'key-1', 'riverside-co',
      { holdingId: 'h002', holdingSlug: 'riverside-lantern' },
    );
    expect(result).toEqual({ id: 'products-test', kind: 'product.create' });
    expect(requests).toHaveLength(1);
    expect(requests[0]!.url).toBe('/api/v1/holdings/riverside-lantern/commerce/owner-write');
    expect(requests[0]!.host).toBe('riverside.erpxbrowser.test');
    expect(requests[0]!.origin).toBe('https://riverside.erpxbrowser.test');
    expect(requests[0]!.company).toBe('riverside-co');
    expect(requests[0]!.body.companyId).toBe('riverside-co');
    expect(requests[0]!.body).not.toHaveProperty('holdingId');
    expect(requests[0]!.body).not.toHaveProperty('holdingSlug');
  });

  it('routes a company-only selection to the unique company holding', async () => {
    process.env[ENV] = JSON.stringify({ privateBaseUrl: `http://127.0.0.1:${port}`, timeoutMs: 10000, holdings });
    const result = await nativeCommerceOwnerWrite(
      'command.receipt', ['op'], 'record-1', 'user-1', 'key-2', 'riverside-co',
    );
    expect(result).toEqual({ id: 'record-1', kind: 'command.receipt' });
    expect(requests).toHaveLength(1);
    expect(requests[0]!.url).toBe('/api/v1/holdings/riverside-lantern/commerce/owner-write');
    expect(requests[0]!.host).toBe('riverside.erpxbrowser.test');
  });

  it('fails closed without a request when the actor holding is not registered', async () => {
    process.env[ENV] = JSON.stringify({ privateBaseUrl: `http://127.0.0.1:${port}`, timeoutMs: 10000, holdings });
    await expect(
      nativeCommerceOwnerWrite(
        'product.create', ['products-x'], 'products-x', 'user-1', 'key-3', 'riverside-co',
        { holdingId: 'h003', holdingSlug: 'erpx' },
      ),
    ).rejects.toMatchObject({ status: 409, code: 'WORK_CONTEXT_CHANGED' });
    expect(requests).toHaveLength(0);
  });

  it('fails closed without a request when no holding fact selects a holding', async () => {
    process.env[ENV] = JSON.stringify({ privateBaseUrl: `http://127.0.0.1:${port}`, timeoutMs: 10000, holdings });
    await expect(
      nativeCommerceOwnerWrite('product.create', ['products-y'], 'products-y', 'user-1', 'key-4'),
    ).rejects.toMatchObject({ status: 409, code: 'WORK_CONTEXT_CHANGED' });
    expect(requests).toHaveLength(0);
  });

  it('keeps the legacy singular config working for a mismatched actor slug', async () => {
    process.env[ENV] = JSON.stringify({
      privateBaseUrl: `http://127.0.0.1:${port}`,
      host: 'acme.jesadakorn.com',
      holdingSlug: 'acme',
      origin: 'https://acme.jesadakorn.com',
      timeoutMs: 10000,
    });
    const result = await nativeCommerceOwnerWrite(
      'product.create', ['products-z', 'acme-co'], 'products-z', 'user-1', 'key-5', 'acme-co',
      { holdingId: 'h001', holdingSlug: 'test' },
    );
    expect(result).toEqual({ id: 'products-z', kind: 'product.create' });
    expect(requests).toHaveLength(1);
    expect(requests[0]!.url).toBe('/api/v1/holdings/acme/commerce/owner-write');
    expect(requests[0]!.host).toBe('acme.jesadakorn.com');
    expect(requests[0]!.company).toBe('acme-co');
  });

  it('fails closed when the config is absent', async () => {
    delete process.env[ENV];
    await expect(
      nativeCommerceOwnerWrite(
        'product.create', ['products-w'], 'products-w', 'user-1', 'key-6', 'riverside-co',
        { holdingId: 'h002', holdingSlug: 'riverside-lantern' },
      ),
    ).rejects.toMatchObject({ status: 503, code: 'COMMERCE_OWNER_WRITE_UNAVAILABLE' });
    expect(requests).toHaveLength(0);
  });
});
