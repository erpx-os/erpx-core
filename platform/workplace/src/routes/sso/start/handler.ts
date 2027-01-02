import {safeProductReturnPath} from '@erpx/platform-contracts/product-return-path';
import {accountDevelopmentOrigin,holdingHostForHost,holdingRoutingEnabled} from '@erpx/platform-runtime-ui/lib/holding-hosts';

const headers = {
  'Cache-Control': 'private, no-store',
  'Referrer-Policy': 'no-referrer',
  'X-Content-Type-Options': 'nosniff',
  'X-Robots-Tag': 'noindex, nofollow',
} as const;

function refused(status: 404 | 405 | 503, body: string) {
  return new Response(body, {status, headers});
}

function nativeBase() {
  const raw = process.env.ERPX_HOLDING_ADDRESS_API ?? process.env.ERPX_DEV_NATIVE_API;
  if (!raw) return undefined;
  let base: URL;
  try {
    base = new URL(raw);
  } catch {
    return undefined;
  }
  if (base.protocol !== 'http:' || base.hostname !== '127.0.0.1' || base.username || base.password || base.pathname !== '/' || base.search || base.hash) return undefined;
  return base;
}

function authorizeLocation(location: string | null) {
  if (!location || !URL.canParse(location)) return false;
  const target = new URL(location);
  return target.host === new URL(accountDevelopmentOrigin()).host
    && target.pathname === '/sso/authorize'
    && target.searchParams.has('transaction')
    && target.searchParams.has('state')
    && target.searchParams.has('challenge');
}

export async function ssoStart(request: Request) {
  if (request.method !== 'GET') return refused(405, 'Method not allowed\n');
  const registration = holdingRoutingEnabled(process.env) ? holdingHostForHost(request.headers.get('host') ?? new URL(request.url).host) : undefined;
  if (!registration) return refused(404, 'Not Found\n');
  const base = nativeBase();
  if (!base) return refused(503, 'Service Unavailable\n');
  const next = safeProductReturnPath(new URL(request.url).searchParams.get('next'));
  const target = new URL('/sso/start', base);
  target.searchParams.set('next', next);
  let upstream: Response;
  try {
    upstream = await fetch(target, {
      method: 'GET',
      headers: {host: registration.hostname, accept: 'text/html'},
      redirect: 'manual',
      signal: AbortSignal.timeout(5000),
    });
  } catch {
    return refused(503, 'Service Unavailable\n');
  }
  if (upstream.status === 404) return refused(404, 'Not Found\n');
  const location = upstream.headers.get('location');
  if (upstream.status !== 303 || !authorizeLocation(location)) return refused(503, 'Service Unavailable\n');
  const response = new Response(null, {status: 303, headers});
  response.headers.set('location', location!);
  const cookies = typeof upstream.headers.getSetCookie === 'function'
    ? upstream.headers.getSetCookie()
    : [upstream.headers.get('set-cookie')].filter((value): value is string => !!value);
  for (const cookie of cookies) response.headers.append('set-cookie', cookie);
  return response;
}
