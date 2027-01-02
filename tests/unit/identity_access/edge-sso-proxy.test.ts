import { createServer, request } from 'node:http';
import { expect, it } from 'vitest';
import { edgeSsoBase, edgeSsoDelegated, proxyEdgeSso } from '../../../scripts/local/edge-sso-proxy';

const holdingHosts = ['acme.jesadakorn.com', 'northstar.jesadakorn.com', 'admin.jesadakorn.com', 'ezze-dev.jesadakorn.com'];
const accountHost = 'account-dev-erpx.jesadakorn.com';
const enabled = { ERPX_DEV_EDGE_SSO: 'enabled' };

async function listen(server: ReturnType<typeof createServer>) {
  await new Promise<void>((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', resolve);
  });
  const address = server.address();
  if (!address || typeof address === 'string') throw Error('Expected a test TCP listener');
  return new URL(`http://127.0.0.1:${address.port}`);
}

async function closedPortBase() {
  const probe = createServer();
  const url = await listen(probe);
  await new Promise<void>((resolve, reject) => probe.close(error => error ? reject(error) : resolve()));
  return url;
}

function gatewayWith(base: URL | undefined) {
  return createServer((req, res) => void proxyEdgeSso({ base, req, res }).catch(() => {
    if (res.headersSent) res.destroy();
    else res.writeHead(503, { 'Content-Type': 'text/plain; charset=utf-8', 'Cache-Control': 'no-store' }).end('Development application unavailable. See the owned application log.');
  }));
}

function send(ingress: URL, path: string, headers: Record<string, string> = {}) {
  return new Promise<{ status?: number; headers: import('node:http').IncomingHttpHeaders; body: string }>((resolve, reject) => {
    const req = request(ingress, { path, method: 'GET', headers }, res => {
      let body = '';
      res.setEncoding('utf8').on('data', chunk => { body += chunk; });
      res.once('end', () => resolve({ status: res.statusCode, headers: res.headers, body }));
    });
    req.once('error', reject);
    req.end();
  });
}

async function closeServer(server: ReturnType<typeof createServer>) {
  server.closeAllConnections();
  await new Promise<void>((resolve, reject) => server.close(error => error ? reject(error) : resolve()));
}

it('delegates only enabled GET holding login/start/callback and account authorize rows', () => {
  for (const host of holdingHosts) {
    for (const path of ['/login', '/sso/start', '/sso/callback']) {
      expect(edgeSsoDelegated(enabled, host, 'GET', path)).toBe(true);
      expect(edgeSsoDelegated(enabled, host, 'GET', path + '?next=/dom/')).toBe(true);
      expect(edgeSsoDelegated(enabled, host + ':443', 'GET', path)).toBe(true);
      expect(edgeSsoDelegated(enabled, host.toUpperCase(), 'GET', path)).toBe(true);
    }
  }
  expect(edgeSsoDelegated(enabled, accountHost, 'GET', '/sso/authorize')).toBe(true);
  expect(edgeSsoDelegated(enabled, accountHost, 'GET', '/sso/authorize?transaction=t&state=s')).toBe(true);
  expect(edgeSsoDelegated(enabled, accountHost + ':443', 'GET', '/sso/authorize')).toBe(true);
});

it('rejects gate-off, non-GET, inexact paths and loopback or contributor hosts', () => {
  for (const environment of [{}, { ERPX_DEV_EDGE_SSO: '' }, { ERPX_DEV_EDGE_SSO: 'Enabled' },
    { ERPX_DEV_EDGE_SSO: 'enabled ' }, { ERPX_DEV_EDGE_SSO: '1' }, { ERPX_DEV_EDGE_SSO: 'disabled' }]) {
    expect(edgeSsoDelegated(environment, holdingHosts[0], 'GET', '/login')).toBe(false);
    expect(edgeSsoDelegated(environment, accountHost, 'GET', '/sso/authorize')).toBe(false);
  }
  for (const method of ['POST', 'HEAD', 'OPTIONS', 'PUT', 'DELETE', undefined]) {
    expect(edgeSsoDelegated(enabled, holdingHosts[0], method, '/sso/start')).toBe(false);
    expect(edgeSsoDelegated(enabled, accountHost, method, '/sso/authorize')).toBe(false);
  }
  for (const path of ['/sso/authorize', '/login/', '/sso/start/', '/sso/callback/extra', '/__erpx/apps/sso/start', '/']) {
    expect(edgeSsoDelegated(enabled, holdingHosts[0], 'GET', path)).toBe(false);
  }
  for (const path of ['/login', '/sso/start', '/sso/callback', '/sso/authorize/']) {
    expect(edgeSsoDelegated(enabled, accountHost, 'GET', path)).toBe(false);
  }
  for (const host of ['127.0.0.1:3100', 'localhost:3100', 'acme.erpx.localhost:3443',
    'account.erpx.localhost:3443', 'evil.jesadakorn.com', holdingHosts[0] + ':3100',
    holdingHosts[0] + ':443:443', '', undefined]) {
    expect(edgeSsoDelegated(enabled, host, 'GET', '/login')).toBe(false);
    expect(edgeSsoDelegated(enabled, host, 'GET', '/sso/authorize')).toBe(false);
  }
});

it('validates only loopback http roots and rejects malformed upstreams', () => {
  expect(edgeSsoBase({})).toBeUndefined();
  expect(edgeSsoBase({ ERPX_DEV_EDGE_SSO_UPSTREAM: '' })).toBeUndefined();
  for (const [raw, hostname, port] of [
    ['http://127.0.0.1:3310/', '127.0.0.1', '3310'],
    ['http://127.0.0.1:3310', '127.0.0.1', '3310'],
    ['http://localhost:3310/', 'localhost', '3310'],
  ] as const) {
    const base = edgeSsoBase({ ERPX_DEV_EDGE_SSO_UPSTREAM: raw });
    expect(base?.hostname).toBe(hostname);
    expect(base?.port).toBe(port);
    expect(base?.pathname).toBe('/');
  }
  for (const raw of ['https://127.0.0.1:3310/', 'http://192.168.1.10:3310/', 'http://example.com:3310/',
    'http://user:pass@127.0.0.1:3310/', 'http://127.0.0.1:3310/?x=1', 'http://127.0.0.1:3310/#frag',
    'http://127.0.0.1:3310/edge', 'http://127.0.0.1:3310/login?next=/', 'not-a-url']) {
    expect(() => edgeSsoBase({ ERPX_DEV_EDGE_SSO_UPSTREAM: raw })).toThrow('INVALID_DEV_EDGE_SSO_UPSTREAM');
  }
});

it('preserves Host, Location and Set-Cookie verbatim while streaming the body', async () => {
  const cookies = [
    '__Host-erpx-product=opaque; Path=/; Secure; HttpOnly; SameSite=Lax',
    '__Host-erpx-sso=; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0',
  ];
  const seen: Array<{ host?: string; url?: string; cookie?: string; preview?: string | string[] }> = [];
  const owner = createServer((req, res) => {
    seen.push({ host: req.headers.host, url: req.url, cookie: req.headers.cookie, preview: req.headers['x-erpx-workspace-preview'] });
    if (req.url?.startsWith('/sso/callback')) {
      res.writeHead(303, {
        location: 'https://acme.jesadakorn.com/dom/',
        'set-cookie': cookies,
        'cache-control': 'private, no-store',
      }).end();
    } else {
      res.writeHead(200, { 'content-type': 'text/plain', 'set-cookie': cookies }).end('edge-body');
    }
  });
  const base = await listen(owner);
  const gateway = gatewayWith(base);
  try {
    const ingress = await listen(gateway);
    const callback = await send(ingress, '/sso/callback?code=a%2Bb&state=c', {
      host: holdingHosts[0], cookie: '__Host-erpx-sso=opaque', 'x-erpx-workspace-preview': 'preview-value',
    });
    expect(callback.status).toBe(303);
    expect(callback.headers.location).toBe('https://acme.jesadakorn.com/dom/');
    expect(callback.headers['set-cookie']).toEqual(cookies);
    expect(callback.headers['cache-control']).toBe('private, no-store');
    const login = await send(ingress, '/login?next=/dom/', { host: holdingHosts[1] });
    expect(login.status).toBe(200);
    expect(login.body).toBe('edge-body');
    expect(login.headers['set-cookie']).toEqual(cookies);
    const authorize = await send(ingress, '/sso/authorize?transaction=t', { host: accountHost });
    expect(authorize.status).toBe(200);
    expect(seen).toEqual([
      { host: holdingHosts[0], url: '/sso/callback?code=a%2Bb&state=c', cookie: '__Host-erpx-sso=opaque', preview: undefined },
      { host: holdingHosts[1], url: '/login?next=/dom/' },
      { host: accountHost, url: '/sso/authorize?transaction=t' },
    ]);
  } finally {
    await closeServer(gateway);
    await closeServer(owner);
  }
});

it('strips forwarded trust headers and preserves Host and response verbatim', async () => {
  const cookies = [
    '__Host-erpx-product=opaque; Path=/; Secure; HttpOnly; SameSite=Lax',
    '__Host-erpx-sso=; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0',
  ];
  let seen: import('node:http').IncomingHttpHeaders = {};
  const owner = createServer((req, res) => {
    seen = { ...req.headers };
    res.writeHead(303, {
      location: 'https://acme.jesadakorn.com/dom/',
      'set-cookie': cookies,
      'cache-control': 'private, no-store',
    }).end();
  });
  const base = await listen(owner);
  const gateway = gatewayWith(base);
  try {
    const ingress = await listen(gateway);
    const client = await send(ingress, '/sso/start?next=/dom/', {
      host: holdingHosts[0],
      'X-Forwarded-Host': 'evil.example',
      'X-Forwarded-Proto': 'https',
      'X-Forwarded-For': '203.0.113.9',
      'X-Forwarded-Port': '443',
      'X-Real-IP': '203.0.113.9',
      forwarded: 'for=203.0.113.9;host=evil.example',
      'X-Original-Host': 'evil.example',
      'X-Custom': 'keep-me',
      cookie: '__Host-erpx-sso=opaque',
    });
    expect(client.status).toBe(303);
    expect(client.headers.location).toBe('https://acme.jesadakorn.com/dom/');
    expect(client.headers['set-cookie']).toEqual(cookies);
    expect(client.headers['cache-control']).toBe('private, no-store');
    expect(seen.host).toBe(holdingHosts[0]);
    for (const name of ['forwarded', 'x-forwarded-host', 'x-forwarded-proto', 'x-forwarded-for', 'x-forwarded-port', 'x-real-ip', 'x-original-host']) {
      expect(seen[name]).toBeUndefined();
    }
    expect(seen['x-custom']).toBe('keep-me');
    expect(seen.cookie).toBe('__Host-erpx-sso=opaque');
  } finally {
    await closeServer(gateway);
    await closeServer(owner);
  }
});

it('fails closed with 503 on upstream connection error and missing base', async () => {
  const deadGateway = gatewayWith(await closedPortBase());
  try {
    const ingress = await listen(deadGateway);
    expect((await send(ingress, '/login?next=/dom/', { host: holdingHosts[0] })).status).toBe(503);
  } finally {
    await closeServer(deadGateway);
  }
  const noBaseGateway = gatewayWith(undefined);
  try {
    const ingress = await listen(noBaseGateway);
    expect((await send(ingress, '/sso/start?next=/dom/', { host: holdingHosts[0] })).status).toBe(503);
  } finally {
    await closeServer(noBaseGateway);
  }
});
