import { createServer, request, type IncomingMessage, type ServerResponse } from 'node:http';
import { PassThrough, type Duplex } from 'node:stream';
import { hasPortListener } from './port-listeners';
import { accountGatewayRoute, accountNativeTransportOptions, accountSsoRoute, proxyNativeAccount } from './native-account-cutover';
import { edgeSsoBase, edgeSsoDelegated, proxyEdgeSso } from './edge-sso-proxy';
import { appIds } from '@erpx/platform-contracts/apps';
import { holdingHostForSlug, holdingUiUrl, oasisDemoAccountHost, oasisDemoHolding, parseHoldingRoute } from '@erpx/platform-contracts/holding-hosts';
import { holdingHostForHost, holdingPathMatches } from '@erpx/platform-runtime-ui/lib/holding-hosts';
import { proxyOperatorReadiness, readinessPath } from './native-api-proxy';
import { isPlatformBillingForecastPath, marketingPublicRoute, nativeApiError, nativeBrandingBrowserUnavailable, nativeGuidedIntakeUnavailable, nativeHandoverAckUnavailable, nativeHoldingRouteUnavailable, nativeMemberProfileUnavailable, nativePortalTicketUnavailable, nativeRequestPreviewUnavailable, nativeSupplierBillPolicyUnavailable, proxyNativeApi, proxyNativeMarketingPublic, renderedSelectionHeaders, stripInternalHeaders, workspacePreferencePreconditions } from './native-api-proxy';
import { holdingBrandingBrowserRoute, respondToBrandingBrowserMethod, holdingSharedWriteAppAllowed, directHoldingResourceRoute, directHoldingResourceAppAllowed, respondToDirectHoldingResourceMethod, holdingNativeCutoverPath, isHoldingAssignmentSelectionPath, isHoldingCompanySelectionPath, isHoldingGuidedIntakePath, isHoldingHandoverAckPath, isHoldingMemberProfilePath, isHoldingMemberProfileViewPath, isHoldingQualityPath, isHoldingRequestPreviewPath, isHoldingSocialActionPath, isHoldingSupplierBillPolicyPath, normalizeHoldingNativePath, portalTicketAcknowledgementSlug, portalTicketFilePreviewSlug, oasisDemoNativeRoute, respondToPostOnlyMethod, respondToHoldingQualityMethod, respondToHoldingWriteMethod, respondToShellPreferenceMethod, respondToSupplierBillPolicyMethod, shellPreferenceRoute, supplierBillPolicyUsesLegacyMethods, type HoldingNativeWorkspace } from './native-cutover-routes';

export type CompiledGatewayRouting = { schema: 'erpx-compiled-routing/v1'; hosts: Record<string,string>; ports: Record<string,number>; api?: number };
export const oasisDemoRouting = {
  schema: 'erpx-oasis-demo-routing/v1', gateway: 3112, api: 3382,
  ports: { account: 3287, sales: 3288, apps: 3289 },
} as const;
export type OasisDemoRouting = {schema: typeof oasisDemoRouting.schema};
export function isOasisDemoRouting(value: unknown): value is OasisDemoRouting {
  return typeof value === 'object' && value !== null && Object.keys(value).length === 1 &&
    (value as OasisDemoRouting).schema === oasisDemoRouting.schema;
}
/** External release orchestration owns processes. This transport never starts jobs or replays requests. */
export function validateCompiledRouting(value: CompiledGatewayRouting) {
  if (value?.schema !== 'erpx-compiled-routing/v1' || !value.hosts || !value.ports || JSON.stringify(Object.keys(value.ports).sort()) !== JSON.stringify([...appIds].sort())) throw new Error('EXACT_COMPILED_ROUTING_REQUIRED');
  const ports = new Set<number>(), routed = new Set<string>();
  for (const port of Object.values(value.ports)) {
    if (!Number.isInteger(port) || port < 3200 || port > 3299 || ports.has(port)) throw new Error('INVALID_COMPILED_APP_PORT');
    ports.add(port);
  }
  if (value.api !== undefined && (!Number.isInteger(value.api) || value.api < 1024 || value.api > 65535 || [3000,3001,8080].includes(value.api) || ports.has(value.api))) throw new Error('INVALID_COMPILED_API_PORT');
  for (const [host,id] of Object.entries(value.hosts)) {
    if (!/^[a-z0-9](?:[a-z0-9.-]*[a-z0-9])?(?::[0-9]{1,5})?$/.test(host) || new URL('http://'+host).host !== host || !appIds.includes(id as typeof appIds[number])) throw new Error('INVALID_COMPILED_HOST');
    routed.add(id);
  }
  if (routed.size !== appIds.length) throw new Error('EXACT_COMPILED_ROUTING_REQUIRED');
  return { ...value, hosts: Object.freeze({...value.hosts}), ports: Object.freeze({...value.ports}) };
}
function unavailable(response: ServerResponse) {
  if (response.headersSent) {response.destroy();return;}
  response.writeHead(503, {'Cache-Control':'no-store','Content-Type':'text/plain; charset=utf-8'});response.end('Application unavailable.');
}
function holdingGuardPath(url: string) {
  const raw = url.split('?', 1)[0]!;
  try {
    const decoded = new URL(raw, 'http://gateway.invalid').pathname
      .replace(/%2f/gi, '/').replace(/%5c/gi, '/')
      .split('/').map(segment => { try { return decodeURIComponent(segment); } catch { return segment; } }).join('/')
      .replace(/\\/g, '/');
    return new URL(decoded, 'http://gateway.invalid').pathname.replace(/\/{2,}/g, '/');
  } catch { return raw; }
}
type OasisTarget = { status: 404 | 405 | 421; allow?: string } |
  { port: number; native: true; path: string; workspace?: HoldingNativeWorkspace; workContext?: true; workspacePreference?: true } | { port: number; native: false; path: string };

export function selectOasisDemoTarget(host: string | undefined, url: string, method: string): OasisTarget {
  if (host !== oasisDemoAccountHost && host !== oasisDemoHolding.hostname) return { status: 421 };
  const account = host === oasisDemoAccountHost;
  const path = url.split('?', 1)[0]!;
  if (!path.startsWith('/') || path.includes('//') || /[\\\u0000-\u0020\u007f]/u.test(path) || /%(?:2f|5c|00)/i.test(path) || /(?:^|\/)(?:\.|%2e){1,2}(?:\/|$)/i.test(path)) return { status: 404 };
  const transport = /^\/__erpx\/(account|sales|apps)(?=\/api(?:\/|$))/.exec(path);
  if (transport && (account !== (transport[1] === 'account'))) return { status: 404 };
  const candidate = transport ? url.slice(transport[0].length) : url;
  const native = oasisDemoNativeRoute(host, candidate);
  if (native) {
    if (!native.methods.includes(method)) return { status: 405, allow: native.methods.join(', ') };
    return { port: oasisDemoRouting.api, native: true, path: native.url, workspace: native.workspace, workContext: native.workContext,
      ...(native.workspacePreference ? {workspacePreference:true} : {}) };
  }
  if (/^\/(?:api|internal|sso)(?:\/|$)/.test(path) || transport || /\/api(?:\/|$)/.test(path) && path.startsWith('/__erpx/')) return { status: 404 };
  if (method !== 'GET' && method !== 'HEAD') return { status: 405, allow: 'GET, HEAD' };
  if (account) return path.startsWith('/__erpx/') ? { status: 404 } : { port: oasisDemoRouting.ports.account, native: false, path: url };
  const route = parseHoldingRoute(oasisDemoHolding.holdingSlug, path, 'oasis-demo-staging', process.env.ERPX_COMPANY_ADDRESS_ROUTING === 'enabled');
  let app = route?.app;
  if (['/launch', '/choose-work-role', '/account/continue'].includes(path)) {
    const navigation = new URL(url, `https://${host}`);
    const declared = navigation.searchParams.get('app');
    const next = navigation.searchParams.get('next');
    if (declared) {
      if (declared !== 'sales' && declared !== 'apps') return { status: 404 };
      app = declared;
    } else if (next) {
      const requested = new URL(next, navigation);
      if (requested.origin === navigation.origin) app = parseHoldingRoute(oasisDemoHolding.holdingSlug, requested.pathname, 'oasis-demo-staging', process.env.ERPX_COMPANY_ADDRESS_ROUTING === 'enabled')?.app;
    }
  }
  if (app !== 'sales' && app !== 'apps') return { status: 404 };
  return { port: oasisDemoRouting.ports[app], native: false, path: url };
}

function oasisNextLocation(host: string, requestPath: string, location: string): string {
  if (host !== oasisDemoHolding.hostname) return location;
  const requestUrl = new URL(requestPath, `https://${host}`), target = new URL(location, requestUrl);
  if (target.origin !== requestUrl.origin) return location;
  return holdingUiUrl(target.href, requestUrl.searchParams.get('company') ?? requestUrl.searchParams.get('companyId') ?? undefined, 'oasis-demo-staging', process.env.ERPX_COMPANY_ADDRESS_ROUTING === 'enabled') ?? location;
}

const oasisRenderedContextHeaders = [...renderedSelectionHeaders, 'x-erpx-workspace-branch', 'x-erpx-workspace-department'];

function oasisCompanySelector(value: string | string[] | undefined) {
  return typeof value === 'string' && /^[a-zA-Z0-9_:-]{1,128}$/.test(value) ? value : undefined;
}

type OasisRoleContext = { valid: boolean; companyId: string; userId: string; assignmentId: string;
  revision: number; assignmentVersion: number; options: {id: string; version: number; modules: string[]}[] };

async function readOasisRoleContext(req: IncomingMessage, workspace: HoldingNativeWorkspace | undefined) {
  const headers = {
    host: oasisDemoHolding.hostname, cookie: req.headers.cookie!, origin: `https://${oasisDemoHolding.hostname}`,
    accept: 'application/json', 'x-erpx-api-transport': 'public',
    ...(workspace?.branch ? {'x-erpx-workspace-branch':workspace.branch} : {}),
    ...(workspace?.department ? {'x-erpx-workspace-department':workspace.department} : {}),
  };
  const selected = oasisCompanySelector(req.headers['x-erpx-requested-company']);
  if (selected) Object.assign(headers, {'x-erpx-context-company': selected});
  const result = await new Promise<{status:number; body:string}>((resolve,reject) => {
    const upstream = request({host:'127.0.0.1', port:oasisDemoRouting.api, method:'GET',
      path:`/api/v1/holdings/${oasisDemoHolding.holdingSlug}/assignments/active`, headers}, response => {
      const chunks: Buffer[] = [];
      let length = 0;
      response.on('data', (chunk: Buffer) => {
        length += chunk.length;
        if (length > 128 * 1024) response.destroy(new Error('OASIS_ROLE_RESPONSE_LIMIT'));
        else chunks.push(chunk);
      });
      response.once('error', reject);
      response.once('end', () => resolve({status:response.statusCode ?? 503,body:Buffer.concat(chunks).toString('utf8')}));
    });
    upstream.setTimeout(5_000, () => upstream.destroy(new Error('OASIS_ROLE_TIMEOUT')));
    upstream.once('error', reject);
    upstream.end();
  });
  if (result.status !== 200) return {result};
  const data = (JSON.parse(result.body) as {data?:OasisRoleContext}).data;
  if (!data?.valid || !data.assignmentId) return {};
  const role = data.options?.find(option => option.id === data.assignmentId && option.version === data.assignmentVersion);
  if (!role || !data.companyId || !data.userId || !Number.isSafeInteger(data.revision) || !Number.isSafeInteger(data.assignmentVersion)) throw new Error('OASIS_ROLE_RESPONSE_INVALID');
  return {context:{'x-erpx-context-company':data.companyId, 'x-erpx-context-user':data.userId,
    'x-erpx-context-assignment':data.assignmentId, 'x-erpx-context-revision':String(data.revision),
    'x-erpx-context-assignment-version':String(data.assignmentVersion), 'x-erpx-context-modules':role.modules.join(','),
    ...(workspace?.branch ? {'x-erpx-workspace-branch':workspace.branch} : {}),
    ...(workspace?.department ? {'x-erpx-workspace-department':workspace.department} : {}),
  } as Record<string, string>};
}

async function proxyOasisDemo(req: IncomingMessage, res: ServerResponse) {
  const host = req.headers.host;
  let target: OasisTarget;
  try { target = selectOasisDemoTarget(host, req.url ?? '/', req.method ?? ''); }
  catch { target = { status: 404 }; }
  if ('status' in target) {
    res.writeHead(target.status, { 'Cache-Control': 'private, no-store',
      ...(target.allow ? {Allow: target.allow} : {}) });
    res.end();
    return;
  }
  const headers = stripInternalHeaders(req.headers);
  if (target.native) {
    headers['x-erpx-api-transport'] = 'public';
    if (target.workspace?.branch) headers['x-erpx-workspace-branch'] = target.workspace.branch;
    if (target.workspace?.department) headers['x-erpx-workspace-department'] = target.workspace.department;
    if (target.workspacePreference) {
      // The owner compares these preconditions against the signed session and
      // the branch/department from the canonical workspace path in the body.
      Object.assign(headers, workspacePreferencePreconditions(req.headers));
    }
    if (target.path.split('?',1)[0]?.endsWith('/assignments/active')) {
      // This is a Company selector. The native IAM owner resolves membership and scope.
      const company = oasisCompanySelector(req.headers['x-erpx-requested-company'] ?? req.headers['x-erpx-context-company']);
      if (company) headers['x-erpx-context-company'] = company;
    }
    if (target.workContext) {
      if (!req.headers.cookie) return nativeApiError(res, 401, 'UNAUTHENTICATED', 'Sign in to continue.');
      let resolved: Awaited<ReturnType<typeof readOasisRoleContext>>;
      try {
        resolved = await readOasisRoleContext(req, target.workspace);
      } catch {
        return nativeApiError(res, 503, 'NATIVE_WORK_CONTEXT_UNAVAILABLE', 'The selected work context is unavailable.');
      }
      const {result, context} = resolved;
      if (result) {
        res.writeHead(result.status, { 'Content-Type':'application/json', 'Cache-Control':'private, no-store' });
        res.end(result.body);
        return;
      }
      if (!context) return nativeApiError(res, 409, 'WORK_ROLE_REQUIRED', 'Choose a work role to continue.');
      if (oasisRenderedContextHeaders.some(name => req.headers[name] !== undefined && req.headers[name] !== context[name]))
        return nativeApiError(res, 409, 'WORK_CONTEXT_CHANGED', 'The work context changed.');
      Object.assign(headers, context);
    }
  } else {
    headers['x-forwarded-host'] = host;
    headers['x-forwarded-proto'] = 'https';
    headers['x-forwarded-port'] = '443';
  }
  if (req.destroyed) return;
  const upstream = request({host:'127.0.0.1', port:target.port, path:target.path, method:req.method, headers}, response => {
    if (!target.native && response.headers.location) response.headers.location = oasisNextLocation(host!, target.path, response.headers.location);
    response.headers['x-robots-tag'] = 'noindex, nofollow';
    res.writeHead(response.statusCode ?? 502, response.statusMessage, response.headers);
    response.pipe(res);
    response.once('error', () => unavailable(res));
  });
  req.once('aborted', () => upstream.destroy());
  res.once('close', () => { if (!res.writableFinished) upstream.destroy(); });
  upstream.once('error', () => unavailable(res));
  req.pipe(upstream);
}

export async function startCompiledWorkspaceGateway(routing: CompiledGatewayRouting | OasisDemoRouting, port: number) {
  const demo = isOasisDemoRouting(routing);
  const config = demo ? null : validateCompiledRouting(routing as CompiledGatewayRouting);
  if (demo && port !== oasisDemoRouting.gateway || config && (!Number.isInteger(port) || port < 1024 || port > 65535 || [3000,3001,8080,...Object.values(config.ports)].includes(port))) throw new Error('EXPLICIT_GATEWAY_PORT_REQUIRED');
  if(hasPortListener(port))throw new Error('GATEWAY_PORT_OCCUPIED');
  const edgeBase = !demo && process.env.ERPX_DEV_EDGE_SSO === 'enabled' ? edgeSsoBase(process.env) : undefined;
  if (!demo && process.env.ERPX_DEV_EDGE_SSO === 'enabled' && !edgeBase) throw new Error('INVALID_DEV_EDGE_SSO_UPSTREAM');
  const sockets = new Set<Duplex>();
  const selected = (req: IncomingMessage) => {
    if (!config) return undefined;
    const app = config.ports[config.hosts[req.headers.host??'']];
    if (!app) return undefined;
    const path = (req.url ?? '').split('?')[0];
    return config.api !== undefined && (path === '/api' || path.startsWith('/api/')) ? { port: config.api, native: true } : { port: app, native: false };
  };
  const server = createServer((req,res) => {
    if (demo) { void proxyOasisDemo(req,res).catch(() => unavailable(res)); return; }
    if (edgeSsoDelegated(process.env, req.headers.host, req.method, req.url ?? '/')) {
      void proxyEdgeSso({ base: edgeBase, req, res }).catch(() => unavailable(res));
      return;
    }
    const accountRouteKind = accountGatewayRoute(req.url ?? '/', process.env);
    const holdingSignOut = accountRouteKind === 'auth-write' && req.method === 'POST' &&
      (req.url ?? '/').split('?', 1)[0] === '/api/auth/sign-out' && !!config!.api &&
      config!.hosts[req.headers.host ?? ''] !== undefined && config!.hosts[req.headers.host ?? ''] !== 'account' &&
      holdingHostForHost(req.headers.host)?.holdingSlug !== undefined;
    if (accountRouteKind && !holdingSignOut) {
      const host = req.headers.host;
      const ssoClient = accountSsoRoute(req.url ?? '/') === 'sso-client';
      const accountHost = ssoClient ? Object.keys(config!.hosts).find(candidate => config!.hosts[candidate] === 'account') : host;
      if (!host || !accountHost || config!.hosts[accountHost] !== 'account' || !Object.hasOwn(config!.hosts, host)) {
        return nativeApiError(res, 404, 'NOT_FOUND', 'Not found.');
      }
      const allowedOrigins = Object.keys(config!.hosts)
        .filter(candidate => holdingHostForHost(candidate))
        .map(candidate => `https://${candidate}`);
      const accountOrigin = `https://${accountHost}`;
      const transport = accountNativeTransportOptions(process.env.ERPX_NATIVE_ACCOUNT_SESSION_CONFIG, accountOrigin, allowedOrigins);
      const ssoClientOrigins = ssoClient ? transport.allowedOrigins.filter(origin => {
        const candidate = new URL(origin).host;
        return Object.hasOwn(config!.hosts, candidate) && config!.hosts[candidate] !== 'account';
      }) : [];
      void proxyNativeAccount({
        base: config!.api === undefined ? undefined : new URL(`http://127.0.0.1:${config!.api}`),
        accountOrigin, ...transport, ssoClientOrigins, req, res,
      }).catch(() => unavailable(res));
      return;
    }
    const target = selected(req);
    if (!target) {res.writeHead(421,{'Cache-Control':'no-store'});res.end();return;}
    if (target.native && readinessPath(req.url ?? '/')) {
      void proxyOperatorReadiness(new URL(`http://127.0.0.1:${target.port}`), req.method, res);
      return;
    }
    const preference = shellPreferenceRoute(req.url ?? '/');
    if (preference) {
      const app = config!.hosts[req.headers.host ?? ''];
      const holding = holdingHostForHost(req.headers.host);
      const prefixedAllowed = !preference.app || preference.app === app ||
        (holding && preference.app !== 'account' && Object.hasOwn(config!.ports, preference.app));
      if (!prefixedAllowed || app === 'account' && preference.kind === 'workspace') {
        nativeApiError(res, 404, 'NOT_FOUND', 'Not found.');
        return;
      }
      if (respondToShellPreferenceMethod(res, req.method, preference.kind, !holding && (app === 'pms' || app === 'pos'))) return;
      if (!config!.api) {
        nativeApiError(res, 503, 'NATIVE_PREFERENCES_UNAVAILABLE', 'The native preference service is unavailable.');
        return;
      }
      void proxyNativeApi({base:new URL(`http://127.0.0.1:${config!.api}`), req, res, url:preference.url, shellPreference:preference.kind})
        .catch(() => unavailable(res));
      return;
    }
    const url = req.url ?? '/';
    const appTransport = /^\/__erpx\/([^/]+)(\/api\/.*)$/.exec(url);
    const actionPath = appTransport?.[2] ?? url;
    const marketing = (req.method === 'GET' || req.method === 'POST') ? marketingPublicRoute(actionPath) : undefined;
    if (marketing) {
      const formsApp = appTransport?.[1] === 'forms' || config!.hosts[req.headers.host ?? ''] === 'forms' ||
        holdingHostForHost(req.headers.host)?.holdingSlug === marketing.slug;
      if (formsApp) {
        const registered = holdingHostForSlug(marketing.slug);
        void proxyNativeMarketingPublic({
          base: config!.api === undefined ? undefined : new URL(`http://127.0.0.1:${config!.api}`),
          req, res, route: marketing, host: registered?.hostname,
          arrivingOrigin: process.env.ERPX_PUBLIC_ORIGIN ?? `https://${req.headers.host}`, versioned: true,
        }).catch(() => unavailable(res));
        return;
      }
    }
    const portalFileSlug = portalTicketFilePreviewSlug(actionPath);
    if (portalFileSlug) {
      if (holdingHostForHost(req.headers.host)?.holdingSlug !== portalFileSlug ||
          (appTransport && appTransport[1] !== 'portal')) {
        return nativeApiError(res, 404, 'NOT_FOUND', 'Not found.');
      }
      if (req.method !== 'GET') {
        res.writeHead(404, { 'Cache-Control': 'private, no-store', 'Content-Type': 'text/plain; charset=utf-8' });
        res.end('Not found');
        return;
      }
      if (!config!.api) return nativePortalTicketUnavailable(res);
      void proxyNativeApi({ base: new URL(`http://127.0.0.1:${config!.api}`), req, res,
        url: actionPath, portalTicketAcknowledgement: true }).catch(() => unavailable(res));
      return;
    }
    const portalSlug = portalTicketAcknowledgementSlug(actionPath);
    if (portalSlug) {
      if (holdingHostForHost(req.headers.host)?.holdingSlug !== portalSlug ||
          (appTransport && appTransport[1] !== 'portal')) {
        return nativeApiError(res, 404, 'NOT_FOUND', 'Not found.');
      }
      if (req.method !== 'POST') {
        res.writeHead(404, { 'Cache-Control': 'private, no-store', 'Content-Type': 'text/plain; charset=utf-8' });
        res.end('Not found');
        return;
      }
      if (!config!.api) return nativePortalTicketUnavailable(res);
      void proxyNativeApi({ base: new URL(`http://127.0.0.1:${config!.api}`), req, res,
        url: actionPath, portalTicketAcknowledgement: true }).catch(() => unavailable(res));
      return;
    }
    const branding = holdingBrandingBrowserRoute(actionPath);
    if (branding) {
      if (branding.privateAlias || holdingHostForHost(req.headers.host)?.holdingSlug !== branding.holdingSlug ||
          (appTransport && appTransport[1] !== 'admin')) {
        return nativeApiError(res, 404, 'NOT_FOUND', 'Not found.');
      }
      if (respondToBrandingBrowserMethod(res, req.method)) return;
      if (!config!.api) return nativeBrandingBrowserUnavailable(res, req.method);
      void proxyNativeApi({base: new URL(`http://127.0.0.1:${config!.api}`), req, res,
        url: branding.url, workspace: branding.workspace, brandingBrowser: true}).catch(() => unavailable(res));
      return;
    }
    const read = directHoldingResourceRoute(actionPath, req.method);
    const assetsNativeRead = !!read && read.resource === 'assets' && req.method === 'GET' && !!config!.api &&
      config!.hosts[req.headers.host ?? ''] !== 'account' &&
      holdingHostForHost(req.headers.host)?.holdingSlug === read.holdingSlug &&
      actionPath.split('?', 1)[0] === `/api/v1/holdings/${read.holdingSlug}/assets`;
    if (read && assetsNativeRead) {
      void proxyNativeApi({ base: new URL(`http://127.0.0.1:${config!.api}`), req, res, url: actionPath })
        .catch(() => unavailable(res));
      return;
    }
    if (read) {
      if (holdingHostForHost(req.headers.host)?.holdingSlug !== read.holdingSlug ||
          (appTransport && !directHoldingResourceAppAllowed(read.resource, appTransport[1]!))) {
        res.writeHead(404, { 'Cache-Control': 'private, no-store', 'Content-Type': 'text/plain; charset=utf-8' });
        res.end('Not found');
        return;
      }
      if (respondToDirectHoldingResourceMethod(res, req.method, read.resource)) return;
      if (read.resource === 'staff-work' && read.missing)
        return nativeApiError(res, 404, 'NOT_FOUND', 'Task resource not found.');
      if (!config!.api) return nativeHoldingRouteUnavailable(res, read.resource);
      void proxyNativeApi({ base: new URL(`http://127.0.0.1:${config!.api}`), req, res,
        url: read.url, workspace: read.workspace, directHoldingResource: read.resource }).catch(() => unavailable(res));
      return;
    }
    if (isPlatformBillingForecastPath(actionPath)) {
      if ((config!.hosts[req.headers.host ?? ''] !== 'admin' && req.headers.host !== 'admin.jesadakorn.com') ||
          (appTransport && appTransport[1] !== 'admin')) {
        return nativeApiError(res, 404, 'NOT_FOUND', 'Not found.');
      }
      if (!config!.api) {
        return nativeApiError(res, 503, 'NATIVE_BILLING_UNAVAILABLE', 'The native Billing forecast is not configured.');
      }
      void proxyNativeApi({ base: new URL(`http://127.0.0.1:${config!.api}`), req, res, url: actionPath })
        .catch(() => unavailable(res));
      return;
    }
    const actionSlug = /^\/api\/v1\/holdings\/([a-z0-9-]+)\//.exec(actionPath)?.[1];
    const action = actionSlug && normalizeHoldingNativePath(actionPath, actionSlug);
    if (actionSlug && action) {
      if (isHoldingMemberProfilePath(action.url, actionSlug)) {
        if (holdingHostForHost(req.headers.host)?.holdingSlug !== actionSlug ||
            (appTransport && !holdingSharedWriteAppAllowed(appTransport[1]!))) {
          return nativeApiError(res, 404, 'NOT_FOUND', 'Not found.');
        }
        if (respondToHoldingWriteMethod(res, req.method, 'PATCH')) return;
        if (!config!.api) return nativeMemberProfileUnavailable(res);
        void proxyNativeApi({ base: new URL(`http://127.0.0.1:${config!.api}`), req, res,
          url: action.url, workspace: action.workspace, contextGuard: 'member-profile' })
          .catch(() => unavailable(res));
        return;
      }
      if (isHoldingMemberProfileViewPath(action.url, actionSlug) && (req.method === 'GET' || req.method === 'HEAD')) {
        if (holdingHostForHost(req.headers.host)?.holdingSlug !== actionSlug) {
          return nativeApiError(res, 404, 'NOT_FOUND', 'Not found.');
        }
        if (!config!.api) return nativeMemberProfileUnavailable(res);
        void proxyNativeApi({ base: new URL(`http://127.0.0.1:${config!.api}`), req, res,
          url: action.url, workspace: action.workspace, contextGuard: 'member-profile-view' })
          .catch(() => unavailable(res));
        return;
      }
      if (isHoldingGuidedIntakePath(action.url, actionSlug)) {
        if (holdingHostForHost(req.headers.host)?.holdingSlug !== actionSlug ||
            (appTransport && !holdingSharedWriteAppAllowed(appTransport[1]!))) {
          return nativeApiError(res, 404, 'NOT_FOUND', 'Not found.');
        }
        if (respondToHoldingQualityMethod(res, req.method)) return;
        if (!config!.api) return nativeGuidedIntakeUnavailable(res);
        void proxyNativeApi({ base: new URL(`http://127.0.0.1:${config!.api}`), req, res,
          url: action.url, workspace: action.workspace, contextGuard: 'guided-intake' })
          .catch(() => unavailable(res));
        return;
      }
      const policyLegacyMethods = supplierBillPolicyUsesLegacyMethods(req.method, target.native);
      if ((req.method === 'POST' || policyLegacyMethods) && isHoldingSupplierBillPolicyPath(action.url, actionSlug)) {
        if (holdingHostForHost(req.headers.host)?.holdingSlug !== actionSlug ||
            (appTransport && appTransport[1] !== 'supply')) {
          return nativeApiError(res, 404, 'NOT_FOUND', 'Not found.');
        }
        if (policyLegacyMethods) return respondToSupplierBillPolicyMethod(res, req.method);
        if (!config!.api) return nativeSupplierBillPolicyUnavailable(res);
        void proxyNativeApi({ base: new URL(`http://127.0.0.1:${config!.api}`), req, res,
          url: action.url, workspace: action.workspace, contextGuard: 'supplier-bill-policy' })
          .catch(() => unavailable(res));
        return;
      }
      const handover = isHoldingHandoverAckPath(action.url, actionSlug);
      const social = isHoldingSocialActionPath(action.url, actionSlug);
      if (handover || social) {
        if (holdingHostForHost(req.headers.host)?.holdingSlug !== actionSlug ||
            (appTransport && appTransport[1] !== 'apps')) {
          return nativeApiError(res, 404, 'NOT_FOUND', 'Not found.');
        }
        if (handover ? respondToHoldingQualityMethod(res, req.method) : respondToHoldingWriteMethod(res, req.method, "PUT")) return;
        if (!config!.api) {
          if (handover) return nativeHandoverAckUnavailable(res);
          return nativeApiError(res, 503, 'NATIVE_SOCIAL_UNAVAILABLE', 'The native Feed is unavailable.');
        }
        void proxyNativeApi({base: new URL(`http://127.0.0.1:${config!.api}`), req, res,
          url: action.url, workspace: action.workspace, contextGuard: handover ? 'handover-ack' : 'social'})
          .catch(() => unavailable(res));
        return;
      }
    }
    const holdingSlug = /^\/api\/v1\/holdings\/([a-z0-9-]+)\//.exec(url)?.[1];
    const scoped = holdingSlug === undefined ? undefined : normalizeHoldingNativePath(url, holdingSlug);
    if (holdingSlug && scoped && holdingHostForHost(req.headers.host)?.holdingSlug === holdingSlug &&
        (isHoldingCompanySelectionPath(scoped.url, holdingSlug) || isHoldingRequestPreviewPath(scoped.url, holdingSlug))) {
      if (respondToPostOnlyMethod(res, req.method)) return;
      if (!target.native) {
        if (isHoldingRequestPreviewPath(scoped.url, holdingSlug)) return nativeRequestPreviewUnavailable(res);
        nativeApiError(res, 503, 'NATIVE_COMPANY_SELECTION_UNAVAILABLE', 'The native Company selection service is unavailable.');
        return;
      }
    }
    if (target.native) {
      const cutover = holdingSlug && scoped && holdingNativeCutoverPath(scoped.url, holdingSlug, req.method);
      const hostHolding = holdingHostForHost(req.headers.host);
      if (hostHolding && !holdingPathMatches(hostHolding.holdingSlug, holdingGuardPath(cutover && scoped ? scoped.url : url))) {
        return nativeApiError(res, 404, 'NOT_FOUND', 'Not found.');
      }
      if (holdingSlug && scoped && (isHoldingQualityPath(scoped.url, holdingSlug) ||
          isHoldingAssignmentSelectionPath(scoped.url, holdingSlug)) && respondToHoldingQualityMethod(res, req.method)) return;
      const priceListWorkspaceNativeRead = cutover === 'native-private-read' && req.method === 'GET' && !!scoped &&
        scoped.url.split('?', 1)[0] === `/api/v1/holdings/${holdingSlug}/sales/price-list-workspace` &&
        holdingHostForHost(req.headers.host)?.holdingSlug === holdingSlug &&
        config!.hosts[req.headers.host ?? ''] !== 'account';
      if (cutover === 'native-private-read' && !priceListWorkspaceNativeRead) {
        res.writeHead(404, {'Cache-Control':'private, no-store'});
        res.end();
        return;
      }
      void proxyNativeApi({ base: new URL(`http://127.0.0.1:${target.port}`), environment: process.env, req, res,
        contextGuard: cutover === 'social' || cutover === 'plugins' || cutover === 'navigation-command' || cutover === 'quotation-summary' || cutover === 'commerce-order-transition' || cutover === 'commerce-order-reservations' || cutover === 'commerce-sales-service-products' || cutover === 'commerce-posting-setup' || cutover === 'manufacturing-posting-setup' || cutover === 'request-preview' || cutover === 'crm-command' ? cutover : undefined,
        url: cutover && scoped ? scoped.url : url, workspace: cutover && scoped ? scoped.workspace : undefined,
        requiresSession: (cutover === 'routine-templates' || cutover === 'routine-schedules') && ['GET', 'HEAD'].includes(req.method ?? ''),
        recordAction: cutover === 'record-action', routineCommand: cutover === 'routine-command', qualityRead: cutover === 'quality-read',
        qualityCommand: cutover === 'quality-command', qualityMissing: cutover === 'quality-missing' }).catch(() => unavailable(res));
      return;
    }
    // Host/Origin, cookie headers, path/query and multipart/RSC/SSE bodies pass unchanged.
    const upstream=request({host:'127.0.0.1',port:target.port,path:req.url,method:req.method,headers:req.headers},response=>{
      res.writeHead(response.statusCode??502,response.statusMessage,response.headers);response.pipe(res);
      response.once('error',()=>unavailable(res));
    });
    req.once('aborted',()=>upstream.destroy());upstream.once('error',()=>unavailable(res));
    res.once('close',()=>{if(!res.writableFinished)upstream.destroy();});req.pipe(upstream);
  });
  server.on('upgrade',(req,downstream,head)=>{
    if (demo) { downstream.end('HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n'); return; }
    const target=selected(req);
    if(!target){downstream.end('HTTP/1.1 421 Misdirected Request\r\nConnection: close\r\nContent-Length: 0\r\n\r\n');return;}
    if(target.native){
      const hostHolding=holdingHostForHost(req.headers.host);
      if(hostHolding && !holdingPathMatches(hostHolding.holdingSlug, holdingGuardPath(req.url ?? '/'))){
        downstream.end('HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n');return;
      }
    }
    const waiting=new PassThrough({highWaterMark:64*1024});
    downstream.once('error',()=>downstream.destroy());downstream.once('end',()=>downstream.destroy());
    downstream.once('close',()=>waiting.destroy());waiting.once('error',()=>downstream.destroy());downstream.pipe(waiting);
    const upstream=request({host:'127.0.0.1',port:target.port,path:req.url,method:req.method,headers:target.native?stripInternalHeaders(req.headers):req.headers});
    downstream.once('close',()=>upstream.destroy());
    upstream.once('upgrade',(response,socket,upstreamHead)=>{
      if(downstream.destroyed){socket.destroy();return;}
      sockets.add(downstream);downstream.once('close',()=>{sockets.delete(downstream);socket.destroy();});socket.once('close',()=>downstream.destroy());
      downstream.write(`HTTP/1.1 ${response.statusCode} ${response.statusMessage}\r\n`+response.rawHeaders.reduce((text,value,index,values)=>index%2?text:text+value+': '+values[index+1]+'\r\n','')+'\r\n');
      if(upstreamHead.length)downstream.write(upstreamHead);if(head.length)socket.write(head);
      socket.pipe(downstream);waiting.pipe(socket);socket.once('error',()=>downstream.destroy());downstream.once('error',()=>socket.destroy());
    });
    upstream.once('response',response=>{downstream.write(`HTTP/1.1 ${response.statusCode} ${response.statusMessage}\r\nConnection: close\r\n\r\n`);response.pipe(downstream);response.once('error',()=>downstream.destroy());});
    upstream.once('error',()=>downstream.destroy());upstream.end();
  });
  await new Promise<void>((done,reject)=>{server.once('error',reject);server.listen(port,'127.0.0.1',()=>{server.off('error',reject);done();});});
  return {server,close:async()=>{for(const socket of sockets)socket.end();await new Promise<void>((done,reject)=>server.close(error=>error?reject(error):done()));}};
}
