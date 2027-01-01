import { createServer, type IncomingMessage, type Server } from 'node:http';
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));

import { nativeCommerceReadAll, nativeCommerceReadFirst } from '../../../modules/commerce/server/src/adapters/native-commerce-read';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';

type Seen = { url: string; host: string | undefined; origin: string | undefined; company: string | undefined; body: Record<string, unknown> };
let server: Server;
let requests: Seen[];
let port: number;
const ENV = 'ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG';
const original = process.env[ENV];
const db = { prepare() { throw new Error('caller unit must not run'); } } as unknown as SqlDatabase;

const holdings = [
  { holdingId: 'h001', holdingSlug: 'simulation', host: 'simulation.erpxbrowser.test', origin: 'https://simulation.erpxbrowser.test', companyId: 'acme-co' },
  { holdingId: 'h002', holdingSlug: 'riverside-lantern', host: 'riverside.erpxbrowser.test', origin: 'https://riverside.erpxbrowser.test', companyId: 'riverside-co' },
];

beforeAll(async () => {
  requests = [];
  server = createServer((req: IncomingMessage, res) => {
    const chunks: Buffer[] = [];
    req.on('data', chunk => chunks.push(chunk));
    req.on('end', () => {
      const url = new URL(req.url ?? '/', 'http://127.0.0.1');
      const body = JSON.parse(Buffer.concat(chunks).toString('utf8')) as Record<string, unknown>;
      const companyHeader = req.headers['x-erpx-context-company'];
      requests.push({ url: url.pathname, host: req.headers.host, origin: req.headers.origin, company: Array.isArray(companyHeader) ? companyHeader[0] : companyHeader, body });
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ data: { results: [{ one: 1 }] } }));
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

describe('nativeCommerceRead holding selection', () => {
  it('routes a company-scoped read to the holding owning that company', async () => {
    process.env[ENV] = JSON.stringify({ privateBaseUrl: `http://127.0.0.1:${port}`, timeoutMs: 10000, holdings });
    const values = ['warehouse-1', 'product-1', 'riverside-co', 'riverside-co-branch'];
    await expect(nativeCommerceReadFirst('commerce_rd_pms_product_warehouse_scope', values, db)).resolves.toEqual({ one: 1 });
    expect(requests).toHaveLength(1);
    expect(requests[0]!.url).toBe('/api/v1/holdings/riverside-lantern/commerce/read-execute');
    expect(requests[0]!.host).toBe('riverside.erpxbrowser.test');
    expect(requests[0]!.origin).toBe('https://riverside.erpxbrowser.test');
    expect(requests[0]!.company).toBe('riverside-co');
    expect(requests[0]!.body).toEqual({ kind: 'commerce_rd_pms_product_warehouse_scope', values });
  });

  it('routes the first holding company to the first holding', async () => {
    process.env[ENV] = JSON.stringify({ privateBaseUrl: `http://127.0.0.1:${port}`, timeoutMs: 10000, holdings });
    await expect(nativeCommerceReadAll('commerce_rd_pms_product_options', ['acme-co'], db)).resolves.toEqual([{ one: 1 }]);
    expect(requests).toHaveLength(1);
    expect(requests[0]!.url).toBe('/api/v1/holdings/simulation/commerce/read-execute');
    expect(requests[0]!.company).toBe('acme-co');
  });

  it('falls back to the first holding when no configured company is bound', async () => {
    process.env[ENV] = JSON.stringify({ privateBaseUrl: `http://127.0.0.1:${port}`, timeoutMs: 10000, holdings });
    await expect(nativeCommerceReadFirst('commerce_rd_pms_warehouse_active', ['unconfigured-co'], db)).resolves.toEqual({ one: 1 });
    expect(requests).toHaveLength(1);
    expect(requests[0]!.url).toBe('/api/v1/holdings/simulation/commerce/read-execute');
    expect(requests[0]!.company).toBe('acme-co');
  });

  it('keeps the legacy singular config on its sole holding without a company header', async () => {
    process.env[ENV] = JSON.stringify({ privateBaseUrl: `http://127.0.0.1:${port}`, timeoutMs: 10000, host: 'simulation.erpxbrowser.test', holdingSlug: 'simulation', origin: 'https://simulation.erpxbrowser.test' });
    await expect(nativeCommerceReadFirst('commerce_rd_pms_product_options', ['riverside-co'], db)).resolves.toEqual({ one: 1 });
    expect(requests).toHaveLength(1);
    expect(requests[0]!.url).toBe('/api/v1/holdings/simulation/commerce/read-execute');
    expect(requests[0]!.company).toBeUndefined();
  });

  it('fails closed without a request on duplicate holding targets', async () => {
    process.env[ENV] = JSON.stringify({ privateBaseUrl: `http://127.0.0.1:${port}`, timeoutMs: 10000, holdings: [holdings[0], holdings[0]] });
    await expect(nativeCommerceReadFirst('commerce_rd_pms_product_options', ['acme-co'], db)).rejects.toMatchObject({ code: 'COMMERCE_READ_CONFIG_INVALID', status: 503 });
    expect(requests).toHaveLength(0);
  });
});
