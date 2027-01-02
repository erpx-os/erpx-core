import { Agent, request, type IncomingHttpHeaders, type IncomingMessage, type ProxyEnv, type ServerResponse } from 'node:http';
import { nativeApiError } from './native-api-proxy';

const deviceAccounts = '/api/v1/account/device-accounts';
const invitationPath = '/api/v1/account-invitations';
const securityPath = '/api/v1/account/security';
const signInPath = '/api/auth/sign-in/email';
const signOutPath = '/api/auth/sign-out';
const sessionPath = '/api/auth/get-session';
const deviceActions = new Set(['initialize', 'active', 'sign-in'].map(action => `${deviceAccounts}/${action}`));

export function accountNativeRoute(url: string) {
  const path = url.split('?', 1)[0];
  if (path === invitationPath) return 'invitation';
  if (path === securityPath) return 'security';
  if (path === deviceAccounts) return 'device-read';
  if (path && deviceActions.has(path)) return 'device-write';
  if (path === signInPath || path === signOutPath) return 'auth-write';
  if (path === sessionPath) return 'auth-read';
  if (path === '/account/device-return') return 'device-return';
  if (path === '/account/launch') return 'account-launch';
  return accountSsoRoute(url);
}

export function accountSsoRoute(url: string) {
  const path = url.split('?', 1)[0];
  if (path === '/sso/authorize') return 'sso-authorize';
  if (path === '/sso/start' || path === '/sso/callback') return 'sso-client';
}

export function accountGatewayRoute(url: string, environment: Readonly<NodeJS.ProcessEnv>) {
  const route = accountNativeRoute(url);
  if ((route === 'device-return' || route === 'account-launch')
      && environment?.ERPX_NATIVE_ACCOUNT_BROWSER_RETURNS !== '1') return undefined;
  return route;
}

const accountPagePaths = new Set(['/login', '/forgot-password', '/reset-password']);
const accountBundles = ['/dom', '/blitz'] as const;

export function accountLoginBundleUrl(url: string) {
  const queryStart = url.indexOf('?');
  const path = queryStart === -1 ? url : url.slice(0, queryStart);
  if (!accountPagePaths.has(path)) return undefined;
  return queryStart === -1 ? '/dom/index.html' : `/dom/index.html?${url.slice(queryStart + 1)}`;
}

export function accountRecoveryCanonicalLocation(url: string, accountOrigin: string) {
  if (url.includes('#') || /[^\x21-\x7e]/.test(url)) return undefined;
  let origin: URL;
  try {
    origin = new URL(accountOrigin);
  } catch {
    return undefined;
  }
  if (origin.origin !== accountOrigin || origin.protocol !== 'https:' || origin.username || origin.password) return undefined;
  const queryStart = url.indexOf('?');
  const path = queryStart === -1 ? url : url.slice(0, queryStart);
  for (const bundle of accountBundles) {
    if (!path.startsWith(`${bundle}/`)) continue;
    const bare = path.slice(bundle.length);
    if (!accountPagePaths.has(bare)) return undefined;
    return queryStart === -1 ? `${accountOrigin}${bare}` : `${accountOrigin}${bare}?${url.slice(queryStart + 1)}`;
  }
  return undefined;
}

const allowedMethods = {
  invitation: ['GET', 'POST'],
  security: ['GET', 'POST'],
  'device-read': ['GET', 'DELETE', 'OPTIONS'],
  'device-write': ['POST', 'OPTIONS'],
  'auth-write': ['POST', 'OPTIONS'],
  'auth-read': ['GET'],
  'sso-authorize': ['GET'],
  'sso-client': ['GET'],
  'device-return': ['GET', 'HEAD'],
  'account-launch': ['GET', 'HEAD'],
} as const;

const requestLimit = 8 * 1024;
const responseLimit = 256 * 1024;
const hopHeaders = ['connection', 'keep-alive', 'transfer-encoding', 'upgrade',
  'proxy-authenticate', 'proxy-authorization', 'te', 'trailer'];

export function accountNativeTransportOptions(raw: string | undefined, accountOrigin: string, allowedOrigins: readonly string[]) {
  if (raw) {
    try {
      const value = JSON.parse(raw) as { accountOrigin?: unknown; holdingOrigins?: unknown; timeoutMs?: unknown };
      if (value.accountOrigin === accountOrigin && Array.isArray(value.holdingOrigins) &&
          value.holdingOrigins.every(origin => typeof origin === 'string' && new URL(origin).origin === origin) &&
          typeof value.timeoutMs === 'number' && Number.isSafeInteger(value.timeoutMs) &&
          value.timeoutMs >= 250 && value.timeoutMs <= 30000) {
        return { allowedOrigins: value.holdingOrigins as string[], timeoutMs: value.timeoutMs };
      }
    } catch {
      // Keep explicit gateway registrations when Account settings are unavailable.
    }
  }
  return { allowedOrigins, timeoutMs: 5000 };
}

export function browserAccountTransportOptions(environment: NodeJS.ProcessEnv, port: number) {
  const run = environment.ERPX_BROWSER_SIMULATION_RUN_ID;
  if (environment.ERPX_NATIVE_ORIGIN_PROFILE !== 'loopback' || !run || !/^[a-f0-9]{12}$/.test(run)
      || ![3102, 3104].includes(port)) return undefined;
  const accountOrigin = 'http://account.erpxbrowser.test:3102';
  const ssoClientOrigins = ['http://holding.erpxbrowser.test:3102'];
  const nativePort = 3300 + (parseInt(run.slice(0, 4), 16) % 100);
  return {
    base: new URL(`http://127.0.0.1:${nativePort}`), accountOrigin, ssoClientOrigins,
    browserLoopbackOrigin: `http://127.0.0.1:${port}`,
  };
}

class PayloadLimit extends Error {}

async function boundedBytes(message: IncomingMessage, limit: number): Promise<Buffer> {
  const chunks: Buffer[] = [];
  let size = 0;
  for await (const chunk of message.iterator({ destroyOnReturn: false })) {
    size += chunk.length;
    if (size > limit) throw new PayloadLimit();
    chunks.push(chunk);
  }
  return Buffer.concat(chunks, size);
}

interface NativeAccountOptions {
  base?: URL;
  accountOrigin: string;
  allowedOrigins?: readonly string[];
  ssoClientOrigins?: readonly string[];
  browserLoopbackOrigin?: string;
  timeoutMs?: number;
  req: IncomingMessage;
  res: ServerResponse;
}

/** Forward only the reviewed public Account routes; Axum owns authentication,
 * invitation proof, saved-device authority and CORS response decisions. */
export async function proxyNativeAccount({ base, accountOrigin, allowedOrigins = [], ssoClientOrigins = [], browserLoopbackOrigin, timeoutMs = 5000, req, res }: NativeAccountOptions): Promise<void> {
  const url = req.url ?? '';
  const route = accountNativeRoute(url);
  const isSso = route === 'sso-client' || route === 'sso-authorize';
  const loopback = route && browserLoopbackOrigin && req.headers.host === new URL(browserLoopbackOrigin).host
    ? browserLoopbackOrigin : undefined;
  const loopbackTarget = loopback ? route === 'sso-client' ? ssoClientOrigins[0] : accountOrigin : undefined;
  const host = loopbackTarget ? new URL(loopbackTarget).host : req.headers.host;
  const allowedHost = route === 'sso-client'
    ? ssoClientOrigins.some(origin => host === new URL(origin).host)
    : host === new URL(accountOrigin).host;
  if (!route || !allowedHost) {
    return nativeApiError(res, 404, 'NOT_FOUND', 'Not found.');
  }
  const method = req.method ?? '';
  const reject = (status: number, code: string) =>
    nativeApiError(res, status, code, 'The native Account request could not be completed.');
  const origin = loopbackTarget ?? req.headers.origin;
  const originForbidden = loopback
    ? !!req.headers.origin && req.headers.origin !== loopback
    : !!origin && origin !== accountOrigin && !allowedOrigins.includes(origin);
  if ((route === 'security' || isSso) && method === 'HEAD') {
    if (!origin || originForbidden) return reject(403, 'NATIVE_ACCOUNT_ORIGIN_FORBIDDEN');
    res.writeHead(405, { allow: 'GET, POST, DELETE, OPTIONS', 'cache-control': 'private, no-store' }).end();
    return;
  }
  const browserReturn = route === 'device-return' || route === 'account-launch';
  if (browserReturn && method === 'OPTIONS') {
    if (originForbidden) return reject(403, 'NATIVE_ACCOUNT_ORIGIN_FORBIDDEN');
    res.writeHead(204, { allow: 'GET, HEAD, OPTIONS', 'cache-control': 'private, no-store' }).end();
    return;
  }
  const methods: readonly string[] = allowedMethods[route];
  if (!methods.includes(method)) {
    const allow = route === 'security' ? 'GET, HEAD, OPTIONS, POST'
      : route === 'sso-client' || route === 'sso-authorize' ? 'GET, HEAD, OPTIONS'
      : [...new Set([...methods, 'OPTIONS'])].join(', ');
    res.writeHead(method === 'OPTIONS' ? 204 : 405, {
      ...(route !== 'security' || method === 'OPTIONS' ? { allow } : {}),
      'cache-control': 'private, no-store',
    }).end();
    return;
  }

  const mutates = method === 'POST' || method === 'DELETE';
  if ((!origin && mutates) || originForbidden) {
    return reject(403, 'NATIVE_ACCOUNT_ORIGIN_FORBIDDEN');
  }
  const queryStart = url.indexOf('?');
  if (queryStart !== -1 && url.length - queryStart > requestLimit) {
    return reject(400, 'NATIVE_ACCOUNT_QUERY_LIMIT');
  }
  const cookie = req.headers.cookie;
  if (cookie && Buffer.byteLength(cookie) > requestLimit) return reject(400, 'NATIVE_ACCOUNT_COOKIE_LIMIT');
  const key = req.headers['idempotency-key'];
  if (key !== undefined && (typeof key !== 'string' || key.length < 8 || key.length > 128)) {
    return reject(400, 'NATIVE_ACCOUNT_HEADER_LIMIT');
  }
  if (!base || base.protocol !== 'http:' || !['127.0.0.1', 'localhost', '[::1]'].includes(base.hostname)
      || base.username || base.password || base.pathname !== '/' || base.search || base.hash) {
    return reject(503, 'NATIVE_ACCOUNT_UNAVAILABLE');
  }

  const headers: IncomingHttpHeaders = {
    host,
    accept: req.headers.accept ?? 'application/json',
    'cache-control': 'no-cache',
    origin,
    cookie,
    'idempotency-key': key,
    'content-type': req.headers['content-type'],
  };
  if (method === 'OPTIONS') {
    for (const name of ['access-control-request-method', 'access-control-request-headers']) {
      headers[name] = req.headers[name];
    }
  }
  for (const name of Object.keys(headers)) {
    if (headers[name] === undefined) delete headers[name];
  }

  let body: Buffer | undefined;
  const deadline = AbortSignal.timeout(timeoutMs);
  try {
    if (mutates) {
      if (Number(req.headers['content-length']) > requestLimit) throw new PayloadLimit();
      body = await new Promise<Buffer>((resolve, reject) => {
        const abort = () => reject(deadline.reason);
        deadline.addEventListener('abort', abort, { once: true });
        void boundedBytes(req, requestLimit).then(resolve, reject).finally(() => {
          deadline.removeEventListener('abort', abort);
        });
      });
      try {
        new TextDecoder('utf-8', { fatal: true }).decode(body);
      } catch {
        return reject(400, 'NATIVE_ACCOUNT_BODY_INVALID');
      }
      if (body.length) headers['content-length'] = String(body.length);
    }
  } catch (error) {
    if (error instanceof PayloadLimit) {
      req.resume();
      return reject(413, 'NATIVE_ACCOUNT_PAYLOAD_LIMIT');
    }
    if (deadline.aborted) res.setHeader('connection', 'close');
    if (!req.destroyed) return reject(503, 'NATIVE_ACCOUNT_UNAVAILABLE');
    return;
  }

  try {
    const incoming = await new Promise<IncomingMessage>((resolve, reject) => {
      const agent = new Agent({ keepAlive: false, maxSockets: 1, proxyEnv: {} as ProxyEnv });
      const upstream = request(new URL(url, base), { method, headers, agent, maxHeaderSize: 16384, signal: deadline }, incoming => {
        incoming.once('close', () => agent.destroy());
        resolve(incoming);
      });
      upstream.once('error', error => { agent.destroy(); reject(error); });
      upstream.end(body);
    });
    let bytes: Buffer;
    try {
      bytes = await boundedBytes(incoming, responseLimit);
    } catch (error) {
      incoming.destroy();
      throw error;
    }
    const outgoing = { ...incoming.headers };
    for (const name of hopHeaders) delete outgoing[name];
    if (loopback) {
      if (outgoing['set-cookie']) {
        outgoing['set-cookie'] = outgoing['set-cookie'].map(cookie => cookie.replace(/;\s*Domain=[^;]*/gi, ''));
      }
      const location = outgoing.location;
      if (location && URL.canParse(location)) {
        const destination = new URL(location);
        if ([accountOrigin, ...ssoClientOrigins].some(value => new URL(value).host === destination.host)) {
          outgoing.location = `${loopback}${destination.pathname}${destination.search}${destination.hash}`;
        }
      }
    }
    res.writeHead(incoming.statusCode ?? 503, { ...outgoing, 'cache-control': 'private, no-store' });
    res.end(bytes);
  } catch (error) {
    if (res.destroyed) return;
    if (error instanceof PayloadLimit) return reject(413, 'NATIVE_ACCOUNT_PAYLOAD_LIMIT');
    reject(503, 'NATIVE_ACCOUNT_UNAVAILABLE');
  }
}
