import { createServer, request } from 'node:http';
import { expect, it } from 'vitest';
import { accountGatewayRoute, accountNativeRoute, proxyNativeAccount } from '../../../scripts/local/native-account-cutover';

const accountOrigin = 'https://account-dev-erpx.jesadakorn.com';
const accountHost = new URL(accountOrigin).host;
const holdingOrigin = 'https://acme.jesadakorn.com';
const devices = '/api/v1/account/device-accounts';
const invitations = '/api/v1/account-invitations';
const security = '/api/v1/account/security';

async function listen(server: ReturnType<typeof createServer>) {
  await new Promise<void>((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', resolve);
  });
  const address = server.address();
  if (!address || typeof address === 'string') throw Error('Expected a test TCP listener');
  return new URL(`http://127.0.0.1:${address.port}`);
}

it('selects only the exact public Device Accounts, Invitation, Security, Launch and Device Return paths', () => {
  expect(accountNativeRoute(invitations + '?token=opaque%2Bproof')).toBe('invitation');
  expect(accountNativeRoute(devices)).toBe('device-read');
  expect(accountNativeRoute(security)).toBe('security');
  expect(accountNativeRoute('/account/launch?next=%2Fsecurity')).toBe('account-launch');
  expect(accountNativeRoute('/account/device-return?app=finance&next=%2F')).toBe('device-return');
  for (const action of ['initialize', 'active', 'sign-in']) {
    expect(accountNativeRoute(`${devices}/${action}`)).toBe('device-write');
  }
  for (const path of [devices + '/unknown', devices + '/initialize/extra', invitations + '/',
    security + '/', security + '/other', '/__erpx/account' + invitations, '/__erpx/account' + security,
    '/account/launch/', '/account/launch/extra', '/account/device-return/', '/account/device-returnx',
    '/%61ccount/launch', '/account/launchx']) {
    expect(accountNativeRoute(path)).toBeUndefined();
  }
});

it('gates only exact browser returns behind ERPX_NATIVE_ACCOUNT_BROWSER_RETURNS=1 in the gateway selector', () => {
  const enabled: NodeJS.ProcessEnv = { ERPX_NATIVE_ACCOUNT_BROWSER_RETURNS: '1', NODE_ENV: 'test' };
  const disabled: NodeJS.ProcessEnv[] = [{ NODE_ENV: 'test' }, { ERPX_NATIVE_ACCOUNT_BROWSER_RETURNS: '0', NODE_ENV: 'test' }, { ERPX_NATIVE_ACCOUNT_BROWSER_RETURNS: 'true', NODE_ENV: 'test' },
    { ERPX_NATIVE_ACCOUNT_BROWSER_RETURNS: 'TRUE', NODE_ENV: 'test' }, { ERPX_NATIVE_ACCOUNT_BROWSER_RETURNS: 'yes', NODE_ENV: 'test' },
    { ERPX_NATIVE_ACCOUNT_BROWSER_RETURNS: '', NODE_ENV: 'test' }, { ERPX_NATIVE_ACCOUNT_BROWSER_RETURNS: ' 1', NODE_ENV: 'test' },
    { ERPX_NATIVE_ACCOUNT_BROWSER_RETURNS: '1 ', NODE_ENV: 'test' }, { ERPX_NATIVE_ACCOUNT_BROWSER_RETURNS: '01', NODE_ENV: 'test' }];
  for (const [path, route] of [['/account/device-return?app=finance&next=%2F', 'device-return'],
    ['/account/device-return', 'device-return'], ['/account/launch?next=%2Fsecurity', 'account-launch'],
    ['/account/launch', 'account-launch']] as const) {
    expect(accountGatewayRoute(path, enabled)).toBe(route);
    for (const environment of disabled) expect(accountGatewayRoute(path, environment)).toBeUndefined();
  }
  const other = [[invitations + '?token=opaque%2Bproof', 'invitation'], [devices, 'device-read'],
    [`${devices}/initialize`, 'device-write'], [`${devices}/active`, 'device-write'],
    [`${devices}/sign-in`, 'device-write'], [security, 'security'], ['/api/auth/sign-in/email', 'auth-write'],
    ['/api/auth/sign-out', 'auth-write'], ['/api/auth/get-session', 'auth-read'],
    ['/sso/authorize?transaction=t', 'sso-authorize'], ['/sso/start?next=%2F', 'sso-client'],
    ['/sso/callback?code=x&state=y', 'sso-client']] as const;
  const environments: NodeJS.ProcessEnv[] = [enabled, { NODE_ENV: 'test' }, { ERPX_NATIVE_ACCOUNT_BROWSER_RETURNS: '0', NODE_ENV: 'test' }];
  for (const environment of environments) {
    for (const [path, route] of other) expect(accountGatewayRoute(path, environment)).toBe(route);
  }
  for (const path of ['/account/launch/', '/account/launch/extra?next=%2F', '/account/device-return/',
    '/account/device-return/extra?app=finance', '/account/launchx', '/account/launchx?next=%2F',
    '/account/device-returnx', '/%61ccount/launch', '/ACCOUNT/LAUNCH', '/account/Launch', 'account/launch',
    '//account/launch', '/__erpx/account/account/launch', '/__erpx/account/account/device-return',
    '/account/launch#frag', '/account/device-return#frag', devices + '/unknown', invitations + '/',
    security + '/', '/sso/authorize/', '/sso/callback/extra', '', '/']) {
    expect(accountGatewayRoute(path, enabled)).toBeUndefined();
    expect(accountGatewayRoute(path, { NODE_ENV: 'test' })).toBeUndefined();
  }
});

it('keeps Account authority, invitation queries, Security keys, Device cookies and owner CORS intact', async () => {
  const calls: Array<{ path?: string; method?: string; cookie?: string; origin?: string; body: string; key?: string }> = [];
  const owner = createServer((req, res) => {
    let body = '';
    req.setEncoding('utf8').on('data', chunk => { body += chunk; });
    req.on('end', () => {
      expect(req.headers.host).toBe(accountHost);
      expect(req.headers['x-erpx-context-user']).toBeUndefined();
      const key = req.headers['idempotency-key'] as string | undefined;
      calls.push({ path: req.url, method: req.method, cookie: req.headers.cookie, origin: req.headers.origin, body, key });
      if (req.method === 'OPTIONS') {
        expect(req.headers['access-control-request-method']).toBe('POST');
        expect(req.headers['access-control-request-headers']).toBe('content-type');
        res.writeHead(204, { 'access-control-allow-origin': holdingOrigin }).end();
      } else {
        if (req.url === devices) res.setHeader('set-cookie', ['device=signed; HttpOnly', 'saved=proof; HttpOnly']);
        if (req.url === security && req.method === 'POST') res.writeHead(409);
        res.end('{}');
      }
    });
  });
  const base = await listen(owner);
  const gateway = createServer((req, res) => void proxyNativeAccount({
    base, req, res, accountOrigin, allowedOrigins: [holdingOrigin],
  }));
  try {
    const ingress = await listen(gateway);
    function send(path: string, method: string, headers: Record<string, string> = {}, body?: string) {
      return new Promise<{ status?: number; headers: import('node:http').IncomingHttpHeaders }>((resolve, reject) => {
        const bodyHeaders = body === undefined ? {} : { 'content-length': String(Buffer.byteLength(body)) };
        const req = request(ingress, { path, method, headers: { host: accountHost, ...bodyHeaders, ...headers } }, res => {
          res.resume();
          res.once('end', () => resolve({ status: res.statusCode, headers: res.headers }));
        });
        req.once('error', reject);
        req.end(body);
      });
    }

    expect((await send(invitations, 'GET', { host: new URL(holdingOrigin).host })).status).toBe(404);
    expect((await send(invitations, 'DELETE', { origin: accountOrigin })).status).toBe(405);
    expect((await send(invitations, 'OPTIONS')).status).toBe(204);
    expect((await send(invitations, 'POST')).status).toBe(403);
    expect((await send(invitations, 'GET', { origin: 'https://foreign.example.test' })).status).toBe(403);
    expect((await send(devices + '/initialize', 'GET')).status).toBe(405);
    expect((await send(devices + '/unknown', 'POST', { origin: accountOrigin })).status).toBe(404);
    expect((await send(devices, 'DELETE', { origin: accountOrigin }, 'x'.repeat(8193))).status).toBe(413);
    expect((await send(security, 'GET', { host: new URL(holdingOrigin).host })).status).toBe(404);
    expect((await send(security, 'DELETE', { origin: accountOrigin })).status).toBe(405);
    const securityOptions = await send(security, 'OPTIONS');
    expect(securityOptions.status).toBe(204);
    expect(securityOptions.headers.allow).toBe('GET, HEAD, OPTIONS, POST');
    expect((await send(security, 'HEAD')).status).toBe(403);
    expect((await send(security, 'HEAD', { origin: 'https://foreign.example.test' })).status).toBe(403);
    const securityHead = await send(security, 'HEAD', { origin: accountOrigin });
    expect(securityHead.status).toBe(405);
    expect(securityHead.headers.allow).toBe('GET, POST, DELETE, OPTIONS');
    expect((await send(security, 'POST')).status).toBe(403);
    expect((await send(security, 'POST', { origin: 'https://foreign.example.test' })).status).toBe(403);
    expect((await send(security, 'POST', { origin: accountOrigin, 'idempotency-key': 'short' })).status).toBe(400);
    expect((await send(security, 'POST', { origin: accountOrigin }, 'x'.repeat(8193))).status).toBe(413);
    expect(calls).toEqual([]);

    expect((await send(invitations + '?token=opaque%2Bproof', 'GET')).status).toBe(200);
    expect((await send(invitations, 'POST', { origin: accountOrigin, 'content-type': 'application/json' }, '{"token":"synthetic"}')).status).toBe(200);
    const preflight = await send(devices + '/active', 'OPTIONS', {
      origin: holdingOrigin,
      'access-control-request-method': 'POST',
      'access-control-request-headers': 'content-type',
    });
    expect(preflight.status).toBe(204);
    expect(preflight.headers['access-control-allow-origin']).toBe(holdingOrigin);
    const list = await send(devices, 'GET', { cookie: 'device=signed; saved=proof', 'x-erpx-context-user': 'caller' });
    expect(list.headers['set-cookie']).toEqual(['device=signed; HttpOnly', 'saved=proof; HttpOnly']);
    expect(list.headers['cache-control']).toBe('private, no-store');
    const session = 'account=signed';
    const key = 'account-security-key';
    const command = '{"scope":"all"}';
    expect((await send(security, 'GET', { cookie: session })).status).toBe(200);
    expect((await send(security, 'POST', {
      cookie: session, origin: accountOrigin, 'idempotency-key': key, 'content-type': 'application/json',
    }, command)).status).toBe(409);
    expect(calls).toEqual([
      { path: invitations + '?token=opaque%2Bproof', method: 'GET', body: '' },
      { path: invitations, method: 'POST', origin: accountOrigin, body: '{"token":"synthetic"}' },
      { path: devices + '/active', method: 'OPTIONS', origin: holdingOrigin, body: '' },
      { path: devices, method: 'GET', cookie: 'device=signed; saved=proof', body: '' },
      { path: security, method: 'GET', cookie: session, body: '' },
      { path: security, method: 'POST', cookie: session, origin: accountOrigin, key, body: command },
    ]);
  } finally {
    for (const server of [gateway, owner]) {
      server.closeAllConnections();
      await new Promise<void>((resolve, reject) => server.close(error => error ? reject(error) : resolve()));
    }
  }
});

it('delegates exact SSO GETs by authority and preserves opaque redirects and cookie fields', async () => {
  const contributorAccount = 'https://account.erpx.localhost:3443';
  const contributorHolding = 'https://acme.erpx.localhost:3443';
  const login = contributorAccount + '/login?sso=opaque%2Bcontinuation';
  const responseCookies = [
    '__Host-erpx-product=opaque; Path=/; Secure; HttpOnly; SameSite=Lax; Expires=Fri, 04 Dec 2026 18:00:00 GMT',
    '__Host-erpx-sso=; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0',
  ];
  const calls: Array<{ host?: string; url?: string; cookie?: string }> = [];
  const owner = createServer((req, res) => {
    calls.push({ host: req.headers.host, url: req.url, cookie: req.headers.cookie });
    res.writeHead(303, {
      location: login,
      'set-cookie': responseCookies,
      'cache-control': 'private, no-store',
      'referrer-policy': 'no-referrer',
      'x-content-type-options': 'nosniff',
    }).end();
  });
  const base = await listen(owner);
  const gateway = createServer((req, res) => void proxyNativeAccount({
    base, req, res, accountOrigin: contributorAccount,
    allowedOrigins: [contributorHolding], ssoClientOrigins: [contributorHolding],
  }));
  try {
    const ingress = await listen(gateway);
    const authorize = '/sso/authorize?transaction=t&state=a%2Bb&challenge=c';
    const callback = '/sso/callback?code=a%2Bb&state=c';
    const accountHost = new URL(contributorAccount).host;
    const holdingHost = new URL(contributorHolding).host;
    function send(path: string, host: string, method = 'GET', cookie?: string) {
      return new Promise<{ status?: number; headers: import('node:http').IncomingHttpHeaders }>((resolve, reject) => {
        const req = request(ingress, { path, method, headers: { host, ...(cookie ? { cookie } : {}) } }, res => {
          res.resume();
          res.once('end', () => resolve({ status: res.statusCode, headers: res.headers }));
        });
        req.once('error', reject);
        req.end();
      });
    }
    expect((await send(authorize, holdingHost)).status).toBe(404);
    expect((await send(callback, accountHost)).status).toBe(404);
    expect((await send(callback, 'acme.jesadakorn.com')).status).toBe(404);
    expect((await send(callback, holdingHost, 'POST')).status).toBe(405);
    expect((await send('/sso/callback/extra', holdingHost)).status).toBe(404);
    expect(calls).toEqual([]);

    expect((await send(authorize, accountHost)).status).toBe(303);
    const response = await send(callback, holdingHost, 'GET', '__Host-erpx-sso=opaque');
    expect(response.status).toBe(303);
    expect(response.headers.location).toBe(login);
    expect(response.headers['set-cookie']).toEqual(responseCookies);
    expect(response.headers['cache-control']).toBe('private, no-store');
    expect(response.headers['referrer-policy']).toBe('no-referrer');
    expect(response.headers['x-content-type-options']).toBe('nosniff');
    expect(calls).toEqual([
      { host: accountHost, url: authorize },
      { host: holdingHost, url: callback, cookie: '__Host-erpx-sso=opaque' },
    ]);
  } finally {
    for (const server of [gateway, owner]) {
      server.closeAllConnections();
      await new Promise<void>((resolve, reject) => server.close(error => error ? reject(error) : resolve()));
    }
  }
});

it('maps only the leased synthetic browser authority and keeps replay responses intact', async () => {
  const loopbackOrigin = 'http://127.0.0.1:3102';
  const syntheticAccount = 'http://account.erpxbrowser.test:3102';
  const syntheticHolding = 'http://holding.erpxbrowser.test:3102';
  const seen: Array<{ host?: string; origin?: string; cookie?: string }> = [];
  const owner = createServer((req, res) => {
    seen.push({ host: req.headers.host, origin: req.headers.origin, cookie: req.headers.cookie });
    if (!req.url?.startsWith('/sso/')) {
      req.resume();
      res.writeHead(200, { 'set-cookie': ['device=opaque; Path=/; Domain=account.erpxbrowser.test'] }).end();
      return;
    }
    const replayed = seen.length > 1;
    res.writeHead(303, {
      location: replayed ? syntheticAccount + '/login?reason=sso_expired' : syntheticHolding + '/app',
      'set-cookie': replayed ? ['session=; Path=/; Max-Age=0'] : [
        'product=opaque; Path=/; Domain=holding.erpxbrowser.test; HttpOnly',
        'sso=; Path=/; Max-Age=0',
      ],
    }).end();
  });
  const base = await listen(owner);
  const gateway = createServer((req, res) => void proxyNativeAccount({
    base, req, res, accountOrigin: syntheticAccount,
    browserLoopbackOrigin: loopbackOrigin, ssoClientOrigins: [syntheticHolding],
  }));
  try {
    const ingress = await listen(gateway);
    const path = '/sso/callback?code=opaque%2Bcode&state=opaque%2Bstate';
    async function send(host: string, origin?: string, url = path, method = 'GET') {
      return new Promise<{ status?: number; headers: import('node:http').IncomingHttpHeaders }>((resolve, reject) => {
        const req = request(ingress, { path: url, method, headers: { host, cookie: 'sso=opaque', ...(origin ? { origin } : {}) } }, res => {
          res.resume();
          res.once('end', () => resolve({ status: res.statusCode, headers: res.headers }));
        });
        req.once('error', reject);
        req.end();
      });
    }
    expect((await send('localhost:3102')).status).toBe(404);
    expect((await send('127.0.0.1:3102', 'http://127.0.0.1:3104')).status).toBe(403);
    expect(seen).toEqual([]);

    const issued = await send('127.0.0.1:3102');
    expect(issued.status).toBe(303);
    expect(issued.headers.location).toBe(loopbackOrigin + '/app');
    expect(issued.headers['set-cookie']).toEqual(['product=opaque; Path=/; HttpOnly', 'sso=; Path=/; Max-Age=0']);
    const replay = await send('127.0.0.1:3102', loopbackOrigin);
    expect(replay.status).toBe(303);
    expect(replay.headers.location).toBe(loopbackOrigin + '/login?reason=sso_expired');
    expect(replay.headers['set-cookie']).toEqual(['session=; Path=/; Max-Age=0']);
    const accounts = await send('127.0.0.1:3102', undefined, devices);
    expect(accounts.status).toBe(200);
    expect(accounts.headers['set-cookie']).toEqual(['device=opaque; Path=/']);
    expect((await send('127.0.0.1:3102', undefined, invitations, 'POST')).status).toBe(200);
    const holdingCall = { host: new URL(syntheticHolding).host, origin: syntheticHolding, cookie: 'sso=opaque' };
    const accountCall = { host: new URL(syntheticAccount).host, origin: syntheticAccount, cookie: 'sso=opaque' };
    expect(seen).toEqual([holdingCall, holdingCall, accountCall, accountCall]);
  } finally {
    for (const server of [gateway, owner]) {
      server.closeAllConnections();
      await new Promise<void>((resolve, reject) => server.close(error => error ? reject(error) : resolve()));
    }
  }
});

it('forwards only exact-Account-host GET and HEAD launch/device-return with encoded redirects and no-store', async () => {
  const launch = '/account/launch?next=%2Fmy-profile%3Ftag%3Done%26tag%3Dtwo%23profile';
  const deviceReturn = '/account/device-return?app=finance&next=%2Fholdings%2Facme%2Ffinance%2Fdocuments%3Fqueue%3Dopen';
  const launchLocation = accountOrigin + '/login?next=%2Faccount%2Flaunch%3Fnext%3D%252Fmy-profile%253Ftag%253Done%2526tag%253Dtwo%2523profile';
  const deviceLocation = accountOrigin + '/login?next=%2Faccount%2Fdevice-return%3Fapp%3Dfinance%26next%3D%252Fholdings%252Facme%252Ffinance%252Fdocuments%253Fqueue%253Dopen';
  const calls: Array<{ host?: string; method?: string; url?: string; cookie?: string; contextUser: string | string[] | null }> = [];
  const owner = createServer((req, res) => {
    calls.push({
      host: req.headers.host, method: req.method, url: req.url, cookie: req.headers.cookie,
      contextUser: req.headers['x-erpx-context-user'] ?? null,
    });
    const location = req.url?.startsWith('/account/launch') ? launchLocation : deviceLocation;
    res.writeHead(303, { location, 'cache-control': 'public, max-age=60', 'referrer-policy': 'no-referrer' }).end();
  });
  const base = await listen(owner);
  const gateway = createServer((req, res) => void proxyNativeAccount({
    base, req, res, accountOrigin, allowedOrigins: [holdingOrigin],
  }));
  try {
    const ingress = await listen(gateway);
    function send(path: string, method: string, headers: Record<string, string> = {}) {
      return new Promise<{ status?: number; headers: import('node:http').IncomingHttpHeaders; body: string }>((resolve, reject) => {
        const req = request(ingress, { path, method, headers: { host: accountHost, ...headers } }, res => {
          let body = '';
          res.setEncoding('utf8').on('data', chunk => { body += chunk; });
          res.once('end', () => resolve({ status: res.statusCode, headers: res.headers, body }));
        });
        req.once('error', reject);
        req.end();
      });
    }
    const holdingHost = new URL(holdingOrigin).host;
    for (const path of [launch, deviceReturn]) {
      for (const method of ['GET', 'HEAD']) {
        const crossHost = await send(path, method, { host: holdingHost });
        expect(crossHost.status).toBe(404);
        expect(crossHost.headers['cache-control']).toBe('private, no-store');
        if (method === 'HEAD') expect(crossHost.body).toBe('');
        expect((await send(path, method, { host: 'foreign.example.test' })).status).toBe(404);
      }
      expect((await send(path, 'GET', { origin: 'https://foreign.example.test' })).status).toBe(403);
      expect((await send(path, 'HEAD', { origin: 'https://foreign.example.test' })).status).toBe(403);
    }
    expect((await send('/account/launch/?next=%2Fsecurity', 'GET')).status).toBe(404);
    expect((await send('/account/device-return/?app=finance', 'GET')).status).toBe(404);
    for (const [path, allow] of [[launch, 'GET, HEAD, OPTIONS'], [deviceReturn, 'GET, HEAD, OPTIONS']] as const) {
      for (const method of ['POST', 'PUT', 'PATCH', 'DELETE']) {
        const blocked = await send(path, method, { origin: accountOrigin });
        expect(blocked.status).toBe(405);
        expect(blocked.headers.allow).toBe(allow);
        expect(blocked.headers['cache-control']).toBe('private, no-store');
      }
      const options = await send(path, 'OPTIONS', { origin: holdingOrigin, 'access-control-request-method': 'GET' });
      expect(options.status).toBe(204);
      expect(options.headers.allow).toBe(allow);
      expect(options.headers['cache-control']).toBe('private, no-store');
    }
    expect(calls).toEqual([]);

    const launched = await send(launch, 'GET', { cookie: 'account=signed', 'x-erpx-context-user': 'caller' });
    expect(launched.status).toBe(303);
    expect(launched.headers.location).toBe(launchLocation);
    expect(launched.headers['cache-control']).toBe('private, no-store');
    expect(launched.headers['referrer-policy']).toBe('no-referrer');
    expect(launched.body).toBe('');
    const returned = await send(deviceReturn, 'GET', { cookie: 'account=signed' });
    expect(returned.status).toBe(303);
    expect(returned.headers.location).toBe(deviceLocation);
    expect(returned.headers['cache-control']).toBe('private, no-store');
    expect(returned.headers['referrer-policy']).toBe('no-referrer');
    expect(returned.body).toBe('');
    const head = await send(launch, 'HEAD', { cookie: 'account=signed' });
    expect(head.status).toBe(303);
    expect(head.headers.location).toBe(launchLocation);
    expect(head.headers['cache-control']).toBe('private, no-store');
    expect(head.headers['referrer-policy']).toBe('no-referrer');
    expect(head.body).toBe('');
    const deviceHead = await send(deviceReturn, 'HEAD', { cookie: 'account=signed' });
    expect(deviceHead.status).toBe(303);
    expect(deviceHead.headers.location).toBe(deviceLocation);
    expect(deviceHead.headers['cache-control']).toBe('private, no-store');
    expect(deviceHead.headers['referrer-policy']).toBe('no-referrer');
    expect(deviceHead.body).toBe('');
    expect(calls).toEqual([
      { host: accountHost, method: 'GET', url: launch, cookie: 'account=signed', contextUser: null },
      { host: accountHost, method: 'GET', url: deviceReturn, cookie: 'account=signed', contextUser: null },
      { host: accountHost, method: 'HEAD', url: launch, cookie: 'account=signed', contextUser: null },
      { host: accountHost, method: 'HEAD', url: deviceReturn, cookie: 'account=signed', contextUser: null },
    ]);
  } finally {
    for (const server of [gateway, owner]) {
      server.closeAllConnections();
      await new Promise<void>((resolve, reject) => server.close(error => error ? reject(error) : resolve()));
    }
  }
});
