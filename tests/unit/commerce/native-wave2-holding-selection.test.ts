import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { createServer, type IncomingMessage, type Server } from 'node:http';

vi.mock('server-only', () => ({}));

import { nativeWarehouseSave } from '../../../modules/commerce/server/src/adapters/native-wave2';

type Seen = { url: string; host: string | undefined; origin: string | undefined; body: Record<string, unknown> };
let server: Server;
let requests: Seen[];
let port: number;
const ENV = 'ERPX_NATIVE_COMMERCE_WAVE2_CONFIG';
const original = process.env[ENV];

const fields = (over: Record<string, unknown> = {}) => ({
  id: null,
  record: 'warehouses-test',
  companyId: 'riverside-co',
  branchId: 'riverside-co-branch',
  code: 'RLH-KITCHEN',
  name: 'Kitchen',
  status: 'active',
  now: 1000,
  actorId: 'user-1',
  ...over,
});

beforeAll(async () => {
  requests = [];
  server = createServer((req: IncomingMessage, res) => {
    const chunks: Buffer[] = [];
    req.on('data', (chunk: Buffer) => chunks.push(chunk));
    req.on('end', () => {
      const url = new URL(req.url ?? '/', 'http://127.0.0.1');
      const body = JSON.parse(Buffer.concat(chunks).toString('utf8')) as Record<string, unknown>;
      requests.push({ url: url.pathname, host: req.headers.host, origin: req.headers.origin, body });
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ id: String(body.record), companyId: String(body.companyId) }));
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

describe('nativeWarehouseSave holding selection', () => {
  it('routes a multi-holding config to the exact actor holding', async () => {
    process.env[ENV] = JSON.stringify({
      privateBaseUrl: `http://127.0.0.1:${port}`,
      timeoutMs: 10000,
      holdings: [
        { holdingId: 'h001', holdingSlug: 'simulation', host: 'simulation.erpxbrowser.test', origin: 'https://simulation.erpxbrowser.test' },
        { holdingId: 'h002', holdingSlug: 'riverside-lantern', host: 'riverside.erpxbrowser.test', origin: 'https://riverside.erpxbrowser.test' },
      ],
    });
    const result = await nativeWarehouseSave(
      fields({ holdingId: 'h002', holdingSlug: 'riverside-lantern' }) as never,
      'key-1',
    );
    expect(result).toEqual({ id: 'warehouses-test', companyId: 'riverside-co' });
    expect(requests).toHaveLength(1);
    expect(requests[0]!.url).toBe('/api/v1/holdings/riverside-lantern/commerce/warehouse-save');
    expect(requests[0]!.host).toBe('riverside.erpxbrowser.test');
    expect(requests[0]!.origin).toBe('https://riverside.erpxbrowser.test');
    expect(requests[0]!.body).not.toHaveProperty('holdingId');
    expect(requests[0]!.body).not.toHaveProperty('holdingSlug');
  });

  it('fails closed without a request when the actor holding is not registered', async () => {
    process.env[ENV] = JSON.stringify({
      privateBaseUrl: `http://127.0.0.1:${port}`,
      timeoutMs: 10000,
      holdings: [
        { holdingId: 'h001', holdingSlug: 'simulation', host: 'simulation.erpxbrowser.test', origin: 'https://simulation.erpxbrowser.test' },
        { holdingId: 'h002', holdingSlug: 'riverside-lantern', host: 'riverside.erpxbrowser.test', origin: 'https://riverside.erpxbrowser.test' },
      ],
    });
    await expect(
      nativeWarehouseSave(fields({ holdingId: 'h003', holdingSlug: 'erpx' }) as never, 'key-2'),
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
    const result = await nativeWarehouseSave(
      fields({ holdingId: 'h001', holdingSlug: 'test', companyId: 'acme-co' }) as never,
      'key-3',
    );
    expect(result).toEqual({ id: 'warehouses-test', companyId: 'acme-co' });
    expect(requests).toHaveLength(1);
    expect(requests[0]!.url).toBe('/api/v1/holdings/acme/commerce/warehouse-save');
    expect(requests[0]!.host).toBe('acme.jesadakorn.com');
  });

  it('fails closed when the config is absent', async () => {
    delete process.env[ENV];
    await expect(
      nativeWarehouseSave(fields({ holdingId: 'h002', holdingSlug: 'riverside-lantern' }) as never, 'key-4'),
    ).rejects.toMatchObject({ status: 503, code: 'COMMERCE_WAVE2_UNAVAILABLE' });
    expect(requests).toHaveLength(0);
  });
});
