import {afterEach,beforeEach,describe,expect,it,vi} from 'vitest';

const state = vi.hoisted(() => ({
  routing: true,
  hosts: {} as Record<string, {hostname: string} | undefined>,
  accountOrigin: 'https://account-dev-erpx.jesadakorn.com',
  fetch: vi.fn(),
}));

vi.mock('@erpx/platform-runtime-ui/lib/holding-hosts', () => ({
  holdingRoutingEnabled: () => state.routing,
  holdingHostForHost: (host: string | null | undefined) => host ? state.hosts[host] : undefined,
  accountDevelopmentOrigin: () => state.accountOrigin,
}));

import {ssoStart} from './handler';

const authorize = 'https://account-dev-erpx.jesadakorn.com/sso/authorize?transaction=12345678-1234-4234-8234-1234567890ab&state=sssssssssssssssssssssssssssssssssssssssssss&challenge=ccccccccccccccccccccccccccccccccccccccccccc';
const browserCookie = '__Host-erpx-sso=12345678-1234-4234-8234-1234567890ab.bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb.vvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvv; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=300';

function request(host: string, query = '', method = 'GET') {
  return new Request(`https://${host}/sso/start${query}`, {method, headers: {host}});
}

function upstream(status = 303, location: string | null = authorize) {
  const headers = new Headers();
  if (location) headers.set('location', location);
  if (status === 303) headers.set('set-cookie', browserCookie);
  return new Response(status === 303 ? null : 'upstream body', {status, headers});
}

beforeEach(() => {
  state.routing = true;
  state.accountOrigin = 'https://account-dev-erpx.jesadakorn.com';
  state.hosts = {
    'acme.jesadakorn.com': {hostname: 'acme.jesadakorn.com'},
    'northstar.jesadakorn.com': {hostname: 'northstar.jesadakorn.com'},
  };
  state.fetch.mockReset().mockResolvedValue(upstream());
  vi.stubEnv('ERPX_DEV_NATIVE_API', 'http://127.0.0.1:43118');
  delete process.env.ERPX_HOLDING_ADDRESS_API;
  vi.stubGlobal('fetch', state.fetch);
});

afterEach(() => {
  vi.unstubAllEnvs();
  vi.unstubAllGlobals();
});

describe('ssoStart', () => {
  it('forwards only the sanitized next to the native start on the holding host and returns its authorize redirect', async () => {
    const next = '/holdings/acme/finance?status=paid&code=x&state=y&token=z&session_token=w&_rsc=v&page=2';
    const response = await ssoStart(request('acme.jesadakorn.com', `?next=${encodeURIComponent(next)}`));
    expect(state.fetch).toHaveBeenCalledOnce();
    const [target, init] = state.fetch.mock.calls[0] as [URL, RequestInit];
    expect(target.origin).toBe('http://127.0.0.1:43118');
    expect(target.pathname).toBe('/sso/start');
    expect([...target.searchParams.entries()]).toEqual([['next', '/holdings/acme/finance?status=paid&page=2']]);
    expect(new Headers(init.headers).get('host')).toBe('acme.jesadakorn.com');
    expect(response.status).toBe(303);
    expect(response.headers.get('location')).toBe(authorize);
    expect(response.headers.get('set-cookie')).toBe(browserCookie);
    expect(response.headers.get('cache-control')).toBe('private, no-store');
    expect(await response.text()).toBe('');
  });

  it.each([
    ['missing', ''],
    ['empty', '?next='],
    ['protocol-relative', `?next=${encodeURIComponent('//evil.test/x')}`],
    ['encoded protocol-relative', '?next=%2F%2fevil.test%2Fx'],
    ['encoded slash', '?next=%2F%2Fevil.test'],
    ['absolute', `?next=${encodeURIComponent('https://evil.test/x')}`],
    ['backslash', `?next=${encodeURIComponent('\\/evil.test')}`],
    ['encoded backslash', '?next=%2F%5Cevil.test'],
    ['control', '?next=%2Fhome%00x'],
    ['sso loop', `?next=${encodeURIComponent('/sso/start')}`],
    ['encoded sso loop', '?next=%2F%73so%2Fstart'],
    ['auth loop', `?next=${encodeURIComponent('/api/auth/login')}`],
    ['login loop', `?next=${encodeURIComponent('/login')}`],
    ['product-entry loop', `?next=${encodeURIComponent('/product-entry')}`],
  ])('defaults unsafe next (%s) to / at the native start', async (_label, query) => {
    const response = await ssoStart(request('northstar.jesadakorn.com', query));
    expect(response.status).toBe(303);
    const [target] = state.fetch.mock.calls[0] as [URL, RequestInit];
    expect(target.searchParams.get('next')).toBe('/');
  });

  it.each(['account-dev-erpx.jesadakorn.com', 'unknown.jesadakorn.com', 'finance-dev-erpx.jesadakorn.com'])('refuses wrong-audience host %s generically without calling native start', async host => {
    const response = await ssoStart(request(host, '?next=%2F'));
    expect(response.status).toBe(404);
    expect(await response.text()).toBe('Not Found\n');
    expect(response.headers.get('cache-control')).toBe('private, no-store');
    expect(state.fetch).not.toHaveBeenCalled();
  });

  it('refuses generically when holding routing is disabled', async () => {
    state.routing = false;
    const response = await ssoStart(request('acme.jesadakorn.com', '?next=%2F'));
    expect(response.status).toBe(404);
    expect(state.fetch).not.toHaveBeenCalled();
  });

  it.each([
    ['unset', undefined],
    ['invalid', 'not-a-url'],
    ['remote', 'https://native.example.test'],
    ['credentialed', 'http://user:secret@127.0.0.1:43118'],
    ['pathful', 'http://127.0.0.1:43118/api'],
  ])('refuses with 503 when the native base is %s and never redirects by invention', async (_label, base) => {
    if (base === undefined) delete process.env.ERPX_DEV_NATIVE_API;
    else vi.stubEnv('ERPX_DEV_NATIVE_API', base);
    const response = await ssoStart(request('acme.jesadakorn.com', '?next=%2F'));
    expect(response.status).toBe(503);
    expect(response.headers.get('location')).toBeNull();
    expect(state.fetch).not.toHaveBeenCalled();
  });

  it('maps a native 404 to the generic refusal without leaking its body', async () => {
    state.fetch.mockResolvedValue(upstream(404, null));
    const response = await ssoStart(request('acme.jesadakorn.com', '?next=%2F'));
    expect(response.status).toBe(404);
    expect(await response.text()).toBe('Not Found\n');
  });

  it('refuses with 503 when the native start is unreachable', async () => {
    state.fetch.mockRejectedValue(new Error('connect ECONNREFUSED'));
    const response = await ssoStart(request('acme.jesadakorn.com', '?next=%2F'));
    expect(response.status).toBe(503);
    expect(response.headers.get('location')).toBeNull();
  });

  it.each([
    'https://evil.test/sso/authorize?transaction=t&state=s&challenge=c',
    'https://account-dev-erpx.jesadakorn.com/sso/start?next=%2F',
    'https://account-dev-erpx.jesadakorn.com/sso/authorize?next=%2F',
    'https://account-dev-erpx.jesadakorn.com/sso/authorize?transaction=t&state=s',
  ])('refuses a native redirect outside the authorize contract: %s', async location => {
    state.fetch.mockResolvedValue(upstream(303, location));
    const response = await ssoStart(request('acme.jesadakorn.com', '?next=%2F'));
    expect(response.status).toBe(503);
    expect(response.headers.get('location')).toBeNull();
    expect(response.headers.get('set-cookie')).toBeNull();
  });

  it('refuses non-GET methods', async () => {
    const response = await ssoStart(request('acme.jesadakorn.com', '?next=%2F', 'POST'));
    expect(response.status).toBe(405);
    expect(state.fetch).not.toHaveBeenCalled();
  });
});
