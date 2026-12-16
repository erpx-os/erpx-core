import { readFileSync } from 'node:fs';
import { createServer, type IncomingHttpHeaders } from 'node:http';
import type { AddressInfo } from 'node:net';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { expandNativeApiPaths, loadNativeApiPaths } from '../../../scripts/local/native-api-paths';
import { nativeApiPath, proxyNativeApi } from '../../../scripts/local/native-api-proxy';

const host = 'admin.jesadakorn.com';
const path = '/api/v1/platform/billing/forecast';
const url = `${path}?holdingId=h001`;
const config = loadNativeApiPaths(fileURLToPath(new URL('../../../scripts/local/native-api-paths.json', import.meta.url)));
const {paths} = expandNativeApiPaths(config, [{hostname: host, holdingSlug: 'erpx'}]);
const environment = {
  NODE_ENV: 'test' as const,
  ERPX_DEV_NATIVE_PATHS: paths,
  // A stale local rewrite must not direct the new route to customer admission.
  ERPX_DEV_NATIVE_REWRITES: `${path}=/api/v1/holdings/erpx/billing/forecast`,
};

describe('native Admin customer Billing forecast gateway', () => {
  it('uses only the registered Admin host and exact forecast path', () => {
    for (const method of ['GET', 'HEAD', 'OPTIONS', 'POST', 'PUT', 'DELETE', 'PATCH']) {
      expect(nativeApiPath(environment, url, host, method)).toBe(true);
      expect(nativeApiPath(environment, url, 'erpx-internal.jesadakorn.com', method)).toBe(false);
      expect(nativeApiPath(environment, url, 'acme.jesadakorn.com', method)).toBe(false);
    }
    expect(nativeApiPath(environment, `${path}/other`, host, 'GET')).toBe(false);
    expect(nativeApiPath(environment, url, host, 'TRACE')).toBe(false);
  });

  it('delivers the unchanged customer selector and signed-session transport to Axum', async () => {
    const data = {
      generatedAt: 10, forecastMonth: '2026-10', sourceMonth: '2026-09',
      model: 'seat_what_if', price: null, priceEffectiveForMonth: false,
      seats: { count: 282, observedAt: 1 },
      storage: { originalBytes: 1_000_000_000, observedAt: 1, coverage: 'measured' },
    };
    const observed: {url?: string, headers: IncomingHttpHeaders}[] = [];
    const upstream = createServer((req, res) => {
      observed.push({url: req.url, headers: req.headers});
      res.writeHead(200, {'content-type': 'application/json', 'cache-control': 'private, no-store'});
      res.end(JSON.stringify({data}));
    });
    const listen = (server: ReturnType<typeof createServer>) => new Promise<URL>(resolve => {
      server.listen(0, '127.0.0.1', () => resolve(new URL(
        `http://127.0.0.1:${(server.address() as AddressInfo).port}`,
      )));
    });
    const base = await listen(upstream);
    const gateway = createServer((req, res) => {
      void proxyNativeApi({base, environment, req, res}).catch(() => res.writeHead(500).end());
    });
    try {
      const ingress = await listen(gateway);
      const result = await fetch(new URL(url, ingress), {headers: {
        cookie: '__Host-erpx-product=fixture-session',
        'x-erpx-api-transport': 'forged',
        'x-erpx-platform-role': 'forged-admin',
        'x-erpx-platform-assignment': 'rendered-platform',
        'x-erpx-context-user': 'forged-user',
        'x-erpx-context-revision': '999',
      }});
      expect(result.status).toBe(200);
      expect(result.headers.get('cache-control')).toBe('private, no-store');
      expect(await result.json()).toEqual({data});
      expect(observed).toHaveLength(1);
      expect(observed[0]?.url).toBe(url);
      expect(observed[0]?.headers).toMatchObject({
        cookie: '__Host-erpx-product=fixture-session',
        'x-erpx-api-transport': 'public',
        'x-erpx-platform-assignment': 'rendered-platform',
      });
      expect(observed[0]?.headers['x-erpx-platform-role']).toBeUndefined();
      expect(observed[0]?.headers['x-erpx-context-user']).toBeUndefined();
      expect(observed[0]?.headers['x-erpx-context-revision']).toBeUndefined();
      await new Promise<void>(resolve => upstream.close(() => resolve()));
      const unavailable = await fetch(new URL(url, ingress));
      expect(unavailable.status).toBe(503);
      expect((await unavailable.json()).error.code).toBe('NATIVE_BILLING_UNAVAILABLE');

    } finally {
      await Promise.all([gateway, upstream].filter(server => server.listening).map(server =>
        new Promise<void>(resolve => server.close(() => resolve())),
      ));
    }
  });

  it('keeps the browser caller on the exact Admin public path', () => {
    const source = readFileSync(
      new URL('../../../modules/billing/ui/src/components/next-month-forecast.tsx', import.meta.url),
      'utf8',
    );
    expect(source).toContain('/api/v1/platform/billing/forecast?holdingId=');
    expect(source).not.toContain('/api/v1/holdings/erpx/billing/forecast');
  });
});
