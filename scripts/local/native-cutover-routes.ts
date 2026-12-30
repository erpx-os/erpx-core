import type { ServerResponse } from "node:http";
import { oasisDemoAccountHost, oasisDemoHolding } from '@erpx/platform-contracts/holding-hosts';

function validId(segment: string): boolean {
  const id = decodeURIComponent(segment);
  return !!id && id !== "." && id !== ".." && !/[/\\\x00-\x1f\x7f]/.test(id);
}

export type HoldingNativeWorkspace = { branch?: string; department?: string };
export type ShellPreference = 'time' | 'workspace';

export function shellPreferenceRoute(url: string): { kind: ShellPreference; url: string; app?: string } | undefined {
  const prefixed = /^\/__erpx\/([a-z0-9-]+)(\/api\/.*)$/.exec(url);
  const candidate = prefixed?.[2] ?? url;
  const path = candidate.split('?', 1)[0];
  if (path === '/api/v1/account/time-preference') return {kind:'time', url:candidate, app:prefixed?.[1]};
  if (path === '/api/v1/workspace-preference') return {kind:'workspace', url:candidate, app:prefixed?.[1]};
}

export function respondToShellPreferenceMethod(
  response: ServerResponse,
  method: string | undefined,
  kind: ShellPreference,
  readOnly: boolean,
): boolean {
  const allowed = kind === 'workspace' ? ['POST'] : readOnly ? ['GET', 'HEAD'] : ['GET', 'HEAD', 'PATCH'];
  if (method && allowed.includes(method)) return false;
  response.writeHead(method === 'OPTIONS' ? 204 : 405, {
    Allow: [...allowed, 'OPTIONS'].join(', '), 'Cache-Control': 'private, no-store',
  });
  response.end();
  return true;
}

const read = ['GET', 'HEAD'];
const write = ['POST'];
const readWrite = [...read, ...write];
const timePreferenceMethods = [...read, 'PATCH'];
const oasisAccountRoutes: Readonly<Record<string, readonly string[]>> = {
  '/api/auth/get-session': read,
  '/api/auth/sign-in/email': write,
  '/api/auth/sign-out': write,
  '/api/v1/account/device-accounts': [...read, 'DELETE'],
  '/api/v1/account/device-accounts/initialize': write,
  '/api/v1/account/device-accounts/active': write,
  '/api/v1/account/device-accounts/sign-in': write,
  '/api/v1/account/time-preference': timePreferenceMethods,
  '/sso/authorize': ['GET'],
};
const oasisHoldingRoutes: Readonly<Record<string, readonly string[]>> = {
  '/api/auth/get-session': read,
  '/api/auth/sign-out': write,
  '/api/v1/account/time-preference': timePreferenceMethods,
  '/sso/start': ['GET'],
  '/sso/callback': ['GET'],
};
const oasisSalesRoutes: Readonly<Record<string, readonly string[]>> = {
  'assignments/active': readWrite,
  'companies/active': write,
  'crm/activities': readWrite,
  'crm/activities/work': read,
  'crm/identity/changes': write,
  'crm/leads': readWrite,
  'commerce/orders': write,
  'commerce/pending-quotations': read,
  'reports/sales-crm': read,
  'feed': readWrite,
  'plugins': readWrite,
};

/** Public methods of the walkthrough. Private SSR transport is never exposed here. */
export function oasisDemoNativeRoute(host: string, url: string): { url: string; methods: readonly string[]; workspace?: HoldingNativeWorkspace; workContext?: true; workspacePreference?: true } | undefined {
  if (host !== oasisDemoAccountHost && host !== oasisDemoHolding.hostname) return;
  const [path] = url.split('?', 1);
  if (path === '/api/health' || path === '/api/ready') return {url, methods: read};
  const methods = (host === oasisDemoAccountHost ? oasisAccountRoutes : oasisHoldingRoutes)[path!];
  if (methods) return {url, methods};
  if (host !== oasisDemoHolding.hostname) return;
  if (path === '/api/v1/workspace-preference') return {
    url: `/api/v1/holdings/${oasisDemoHolding.holdingSlug}/workspace-preference`,
    methods: write,
    workspacePreference: true,
  };
  const scoped = normalizeHoldingNativePath(url, oasisDemoHolding.holdingSlug);
  const canonical = scoped.url.split('?', 1)[0]!;
  const prefix = `/api/v1/holdings/${oasisDemoHolding.holdingSlug}/`;
  if (!canonical.startsWith(prefix)) return;
  const route = canonical.slice(prefix.length);
  if (Object.hasOwn(oasisSalesRoutes, route)) return {...scoped, methods: oasisSalesRoutes[route]!,
    ...(route === 'assignments/active' || route === 'companies/active' ? {} : {workContext:true})};
  const conversation = /^posts\/([^/]+)\/comments$/.exec(route);
  if (conversation) {
    try { if (!validId(conversation[1]!)) return; } catch { return; }
    return {...scoped, methods: readWrite, workContext:true};
  }
  const pricing = /^commerce\/pricing(?:\/([^/]+)(?:\/edit)?)?$/.exec(route);
  if (pricing) {
    try { if (pricing[1] && !validId(pricing[1])) return; } catch { return; }
    const suffix = route.slice("commerce/pricing".length);
    const query = scoped.url.slice(canonical.length);
    return {...scoped, url: `${prefix}sales/pricing${suffix}${query}`, methods: write, workContext:true};
  }
  const match = /^(crm\/activities|crm\/leads|commerce\/orders)\/([^/]+)(?:\/(changes|opportunity\/changes|transition))?$/.exec(route);
  if (!match) return;
  const [, owner, id, action] = match;
  try { if (!validId(id!)) return; } catch { return; }
  if (owner === 'commerce/orders' && !action) return {...scoped, methods: readWrite, workContext:true};
  if (owner === 'commerce/orders' && action === 'transition' ||
      owner === 'crm/activities' && action === 'changes' ||
      owner === 'crm/leads' && (action === 'changes' || action === 'opportunity/changes')) return {...scoped, methods: write, workContext:true};
}

function canonicalQualityAction(url: string, prefix: string): string {
  const match = /^quality\/([^/?]+)(?:\/([^/?]+))?(\?.*)?$/.exec(url.slice(prefix.length));
  if (!match) return url;
  try {
    const segment = decodeURIComponent(match[1]!);
    if (match[1] !== segment && (segment === "specifications" || !match[2] && ["alerts", "read-plan"].includes(segment)))
      return `${prefix}quality/${segment}${match[2] ? `/${match[2]}` : ""}${match[3] ?? ""}`;
    if (!match[2]?.includes("%")) return url;
    const action = decodeURIComponent(match[2]);
    if (action === "cancellations" || ["acknowledge", "cancel", "inspect", "release", "disposition"].includes(action))
      return `${prefix}quality/${match[1]}/${action}${match[3] ?? ""}`;
  } catch {
    return url;
  }
  return url;
}

export function normalizeHoldingNativePath(url: string, holdingSlug: string): { url: string; workspace?: HoldingNativeWorkspace } {
  const prefix = `/api/v1/holdings/${holdingSlug}/`;
  if (!url.startsWith(prefix)) return { url };
  const scoped = /^(?:branches\/([a-z0-9_-]{1,128})\/(?:departments\/([a-z0-9_-]{1,128})\/)?|departments\/([a-z0-9_-]{1,128})\/)(.+)$/.exec(url.slice(prefix.length));
  if (!scoped) return { url: canonicalQualityAction(url, prefix) };
  const [, branch, nestedDepartment, department, path] = scoped;
  return { url: canonicalQualityAction(prefix + path, prefix), workspace: { branch, department: nestedDepartment ?? department } };
}

export function holdingBrandingBrowserRoute(url: string) {
  const holdingSlug = /^\/api\/v1\/holdings\/([a-z0-9-]+)\//.exec(url)?.[1];
  if (!holdingSlug) return;
  const scoped = normalizeHoldingNativePath(url, holdingSlug);
  const prefix = `/api/v1/holdings/${holdingSlug}/`;
  const path = scoped.url.split("?", 1)[0]!.slice(prefix.length);
  if (path === "branding-browser" || path.startsWith("branding-browser/"))
    return {holdingSlug, privateAlias: true as const};
  if (path === "branding" || path.startsWith("branding/"))
    return {
      holdingSlug,
      privateAlias: false as const,
      url: prefix + path.replace(/^branding/, "branding-browser").replace(/\/$/, ""),
      workspace: scoped.workspace,
    };
}

export function respondToBrandingBrowserMethod(response: ServerResponse, method: string | undefined): boolean {
  if (method === "GET" || method === "HEAD" || method === "PATCH") return false;
  if (method === "OPTIONS") response.writeHead(204, {Allow: "GET, HEAD, OPTIONS, PATCH"});
  else response.writeHead(405);
  response.end();
  return true;
}

const directHoldingResources = ['leave/calendar', 'people-public-directory', 'customer-reviews/counts', 'finance', 'agents', 'assets', 'maintenance', 'maintenance/plans', 'customer-access', 'procurement-rfqs', 'supplier-bills', 'stock-transit', 'inventory/native-transfer-list/read'] as const;
export type DirectHoldingResource = (typeof directHoldingResources)[number] | 'attachment-link-withdraw' | 'staff-work' | 'customer-access-private' | 'finance-project-cost-sources' | 'finance-project-cost-sources-private';

function staffWorkPath(path: string): string | null | undefined {
  const [root, ...segments] = path.replace(/\/$/, '').split('/');
  let staffWork = false;
  try {
    staffWork = decodeURIComponent(root!) === 'staff-tasks';
    if (!staffWork) return;
    const parts = segments.map(decodeURIComponent);
    const [id, action, operation, delegation] = parts;
    if (parts.length === 0) return 'staff-tasks';
    if (!id || id === '.' || id === '..') return null;
    if (parts.length === 1 ||
        (parts.length === 2 && ['revise', 'transition', 'delegate'].includes(action!)) ||
        (parts.length === 4 && action === 'delegate' && operation === 'revoke' && delegation && delegation !== '.' && delegation !== '..')) {
      return 'staff-tasks/' + parts.map(encodeURIComponent).join('/');
    }
    return null;
  } catch {
    return staffWork ? null : undefined;
  }
}

export function directHoldingResourceRoute(url: string, method?: string) {
  const holdingSlug = /^\/api\/v1\/holdings\/([a-z0-9-]+)\//.exec(url)?.[1];
  if (!holdingSlug) return;
  const route = normalizeHoldingNativePath(url, holdingSlug);
  const path = route.url.split('?', 1)[0]!;
  const prefix = `/api/v1/holdings/${holdingSlug}/`;
  const financePrefix = prefix + 'finance/';
  if (path.startsWith(financePrefix)) {
    let parts: string[] = [];
    try {
      parts = path.slice(financePrefix.length).split('/').filter(Boolean).map(decodeURIComponent);
    } catch {
      // The existing catch-all handles malformed path segments.
    }
    if (parts[0] === 'project-cost-sources') {
      if (parts[1] === 'browser-ingress')
        return { ...route, holdingSlug, resource: 'finance-project-cost-sources-private' as const };
      if (method !== 'POST')
        return { ...route, holdingSlug, resource: 'finance-project-cost-sources' as const,
          url: financePrefix + 'project-cost-sources/browser-ingress' + route.url.slice(path.length) };
    }
  }
  const staffWork = staffWorkPath(path.slice(prefix.length));
  if (staffWork !== undefined)
    return { ...route, url: staffWork ? prefix + staffWork + route.url.slice(path.length) : path,
      holdingSlug, resource: 'staff-work' as const, missing: staffWork === null };
  if (/^attachment-links\/[^/]+\/withdraw\/?$/.test(path.slice(prefix.length)))
    return { ...route, url: path.replace(/\/$/, '') + route.url.slice(path.length), holdingSlug, resource: 'attachment-link-withdraw' as const };
  const resource = directHoldingResources.find(resource =>
    path === prefix + resource || path === prefix + resource + '/');
  if (resource) {
    const nativePath = resource === 'customer-access' ? 'customer-access/browser-ingress/root' : resource;
    return { ...route, url: prefix + nativePath + route.url.slice(path.length), holdingSlug, resource };
  }
  if (path.startsWith(prefix + 'procurement-rfqs/'))
    return { ...route, holdingSlug, resource: 'procurement-rfqs' as const };
  if (path.startsWith(prefix + 'stock-transit/'))
    return { ...route, holdingSlug, resource: 'stock-transit' as const };
  if (path.startsWith(prefix + 'customer-access/'))
    return { ...route, holdingSlug, resource: 'customer-access-private' as const };
}

export function directHoldingResourceAppAllowed(resource: DirectHoldingResource, app: string) {
  if (resource === 'leave/calendar') return app === 'people' || app === 'apps';
  if (resource === 'customer-reviews/counts') return app === 'sales';
  if (resource === 'customer-access' || resource === 'customer-access-private') return app === 'sales';
  if (resource === 'finance-project-cost-sources' || resource === 'finance-project-cost-sources-private')
    return app === 'finance' || app === 'sales';
  if (resource === 'finance') return app === 'finance';
  if (resource === 'agents') return app === 'admin';
  if (resource === 'assets' || resource === 'maintenance' || resource === 'maintenance/plans')
    return app === 'assets';
  if (resource === 'staff-work') return app === 'apps' || app === 'projects';
  if (resource === 'attachment-link-withdraw') return holdingSharedWriteAppAllowed(app);
  return holdingSharedWriteAppAllowed(app) && app !== 'pms' && app !== 'pos';
}

export function respondToDirectHoldingResourceMethod(res: ServerResponse, method: string | undefined, resource: DirectHoldingResource): boolean {
  if (resource === 'customer-access-private' || resource === 'finance-project-cost-sources-private') {
    res.writeHead(404, { 'Cache-Control': 'private, no-store', 'Content-Type': 'text/plain; charset=utf-8' });
    res.end('Not found');
    return true;
  }
  if (resource === 'attachment-link-withdraw' || resource === 'assets') {
    if (method === 'POST') return false;
    if (method === 'OPTIONS') res.writeHead(204, { Allow: 'OPTIONS, POST' });
    else res.writeHead(405);
    res.end();
    return true;
  }
  if (resource === 'finance-project-cost-sources' && method === 'OPTIONS') {
    res.writeHead(204, { Allow: 'GET, HEAD, OPTIONS, POST' });
    res.end();
    return true;
  }
  const allowsPost = resource === 'agents' || resource === 'staff-work' ||
    resource === 'maintenance' || resource === 'maintenance/plans' || resource === 'customer-access' ||
    resource === 'procurement-rfqs' || resource === 'supplier-bills' || resource === 'stock-transit' ||
    resource === 'inventory/native-transfer-list/read';
  if (method === 'GET' || method === 'HEAD' || (allowsPost && method === 'POST')) return false;
  if (resource !== 'leave/calendar') {
    if (method === 'OPTIONS') res.writeHead(204, { Allow: allowsPost ? 'GET, HEAD, OPTIONS, POST' : 'GET, HEAD, OPTIONS' });
    else res.writeHead(405);
    res.end();
  } else {
    res.writeHead(404, { 'Cache-Control': 'private, no-store', 'Content-Type': 'text/plain; charset=utf-8' });
    res.end('Not found');
  }
  return true;
}

export function isHoldingQualityPath(url: string, holdingSlug: string): boolean {
  const path = url.split("?", 1)[0];
  const root = `/api/v1/holdings/${holdingSlug}/quality`;
  return path === root || path?.startsWith(root + "/") === true;
}

/** Preserve the former catch-all's automatic HTTP method responses. */
export function respondToHoldingQualityMethod(res: ServerResponse, method: string | undefined): boolean {
  if (method === "GET" || method === "HEAD" || method === "POST") return false;
  if (method === "OPTIONS") res.writeHead(204, { Allow: "GET, HEAD, OPTIONS, POST" });
  else res.writeHead(405);
  res.end();
  return true;
}

/** Native Holding operations and paths reserved for private SSR. */
export function isHoldingAssignmentSelectionPath(url: string, holdingSlug: string): boolean {
  return url.split('?', 1)[0] === `/api/v1/holdings/${holdingSlug}/assignments/active`;
}

export function isHoldingCompanySelectionPath(url: string, holdingSlug: string): boolean {
  return url.split('?', 1)[0] === `/api/v1/holdings/${holdingSlug}/companies/active`;
}

export function isHoldingHandoverAckPath(url: string, holdingSlug: string): boolean {
  const path = url.split('?', 1)[0];
  const prefix = `/api/v1/holdings/${holdingSlug}/handover/`;
  if (!path?.startsWith(prefix)) return false;
  const match = /^([^/]+)\/acknowledgement$/.exec(path.slice(prefix.length));
  try { return match !== null && validId(match[1]!); } catch { return false; }
}

export function isHoldingRequestPreviewPath(url: string, holdingSlug: string): boolean {
  return url.split('?', 1)[0] === `/api/v1/holdings/${holdingSlug}/requests/preview`;
}

export function financeReportsCompanyPagePath(url: string): boolean {
  return url.split('?', 1)[0] === '/holdings/acme/finance/reports/company';
}

export function financeReportsCompanyPageSlug(url: string): string | null {
  const segments = url.split('?', 1)[0]!.split('/');
  if (segments.length !== 6) return null;
  const [empty, holdings, slug, finance, reports, company] = segments;
  if (empty !== '' || holdings !== 'holdings' || finance !== 'finance' ||
      reports !== 'reports' || company !== 'company') return null;
  return slug && /^[a-z0-9_-]{1,128}$/.test(slug) ? slug : null;
}

export function isFinanceReportsCompanyShortPath(url: string): boolean {
  return url.split('?', 1)[0] === '/finance/reports/company';
}

export type FinanceReportsCompanyRoute = {
  kind: 'finance-reports-company';
  holdingSlug: string;
  alias: 'scoped' | 'short';
  url: string;
};

export function financeReportsCompanyRoute(input: {
  url: string;
  holdingSlug: string | undefined;
  env: Readonly<Record<string, string | undefined>>;
}): FinanceReportsCompanyRoute | undefined {
  if (input.env.ERPX_DEV_BRIDGE_FINANCE_REPORTS_COMPANY !== 'enabled') return;
  if (!input.holdingSlug) return;
  const slug = financeReportsCompanyPageSlug(input.url);
  if (slug !== null) {
    if (slug !== input.holdingSlug) return;
    return { kind: 'finance-reports-company', holdingSlug: input.holdingSlug, alias: 'scoped', url: input.url };
  }
  if (!isFinanceReportsCompanyShortPath(input.url)) return;
  const path = input.url.split('?', 1)[0]!;
  return { kind: 'finance-reports-company', holdingSlug: input.holdingSlug, alias: 'short',
    url: `/holdings/${input.holdingSlug}/finance/reports/company${input.url.slice(path.length)}` };
}

function financeSalesReceipt(url: string): { slug: string; detail: boolean } | null {
  const path = url.split('?', 1)[0]!;
  let decoded: string;
  try {
    decoded = decodeURIComponent(path);
  } catch {
    return null;
  }
  if (decoded.includes('\\') || /[\x00-\x1f\x7f]/.test(decoded)) return null;
  if (decoded.split('/').some(segment => segment === '.' || segment === '..')) return null;
  const segments = path.split('/');
  if (segments.length !== 7 && segments.length !== 8) return null;
  const [empty, holdings, slug, finance, documents, sales, receipts, id] = segments;
  if (empty !== '' || holdings !== 'holdings' || finance !== 'finance' ||
      documents !== 'documents' || sales !== 'sales' || receipts !== 'receipts') return null;
  if (!slug || !/^[a-z0-9_-]{1,128}$/.test(slug)) return null;
  if (segments.length === 7) return { slug, detail: false };
  if (!id || id.length > 128 || id === '.' || id === '..') return null;
  if (!/^[A-Za-z0-9\-_.:]+$/.test(id)) return null;
  return { slug, detail: true };
}

function financeSalesReceiptScopedListSlug(url: string): string | null {
  const path = url.split('?', 1)[0]!;
  let decoded: string;
  try {
    decoded = decodeURIComponent(path);
  } catch {
    return null;
  }
  if (decoded.includes('\\') || /[\x00-\x1f\x7f]/.test(decoded)) return null;
  if (decoded.split('/').some(segment => segment === '.' || segment === '..')) return null;
  const segments = path.split('/');
  const valid = (segment: string | undefined): segment is string => !!segment && /^[a-z0-9_-]{1,128}$/.test(segment);
  if (segments[0] !== '' || segments[1] !== 'holdings' || !valid(segments[2])) return null;
  let index = 3;
  if (segments[index] === 'branches') {
    if (!valid(segments[index + 1])) return null;
    index += 2;
    if (segments[index] === 'departments') {
      if (!valid(segments[index + 1])) return null;
      index += 2;
    }
  } else if (segments[index] === 'departments') {
    if (!valid(segments[index + 1])) return null;
    index += 2;
  }
  const tail = segments.slice(index);
  if (tail.length === 4 && tail[0] === 'finance' && tail[1] === 'documents' && tail[2] === 'sales' && tail[3] === 'receipts')
    return segments[2]!;
  return null;
}

function financeSalesReceiptScopedDetailSlug(url: string): string | null {
  const path = url.split('?', 1)[0]!;
  let decoded: string;
  try {
    decoded = decodeURIComponent(path);
  } catch {
    return null;
  }
  if (decoded.includes('\\') || /[\x00-\x1f\x7f]/.test(decoded)) return null;
  if (decoded.split('/').some(segment => segment === '.' || segment === '..')) return null;
  const segments = path.split('/');
  const valid = (segment: string | undefined): segment is string => !!segment && /^[a-z0-9_-]{1,128}$/.test(segment);
  if (segments[0] !== '' || segments[1] !== 'holdings' || !valid(segments[2])) return null;
  let index = 3;
  if (segments[index] === 'branches') {
    if (!valid(segments[index + 1])) return null;
    index += 2;
    if (segments[index] === 'departments') {
      if (!valid(segments[index + 1])) return null;
      index += 2;
    }
  } else if (segments[index] === 'departments') {
    if (!valid(segments[index + 1])) return null;
    index += 2;
  } else {
    return null;
  }
  const tail = segments.slice(index);
  if (tail.length !== 5 || tail[0] !== 'finance' || tail[1] !== 'documents' || tail[2] !== 'sales' || tail[3] !== 'receipts') return null;
  const id = tail[4]!;
  if (!id || id.length > 128 || id === '.' || id === '..') return null;
  if (!/^[A-Za-z0-9\-_.:]+$/.test(id)) return null;
  return segments[2]!;
}

export function financeSalesReceiptPagePath(url: string): boolean {
  const receipt = financeSalesReceipt(url);
  return (!!receipt?.detail && receipt.slug === 'acme') || financeSalesReceiptScopedDetailSlug(url) === 'acme';
}

export function financeSalesReceiptSlug(url: string): string | null {
  return financeSalesReceipt(url)?.slug ?? financeSalesReceiptScopedDetailSlug(url);
}

export function financeSalesReceiptListSlug(url: string): string | null {
  const receipt = financeSalesReceipt(url);
  if (receipt) return receipt.detail ? null : receipt.slug;
  return financeSalesReceiptScopedListSlug(url);
}

export function isFinanceSalesReceiptListShortPath(url: string): boolean {
  return url.split('?', 1)[0] === '/finance/documents/sales/receipts';
}

export type FinanceSalesReceiptListRoute = {
  kind: 'finance-sales-receipt-list';
  holdingSlug: string;
  alias: 'scoped' | 'short';
  url: string;
};

export function financeSalesReceiptListRoute(input: {
  url: string;
  holdingSlug: string | undefined;
  env: Readonly<Record<string, string | undefined>>;
}): FinanceSalesReceiptListRoute | undefined {
  if (input.env.ERPX_DEV_BRIDGE_FINANCE_SALES_RECEIPT_LIST !== 'enabled') return;
  if (!input.holdingSlug) return;
  const slug = financeSalesReceiptListSlug(input.url);
  if (slug !== null) {
    if (slug !== input.holdingSlug) return;
    return { kind: 'finance-sales-receipt-list', holdingSlug: input.holdingSlug, alias: 'scoped', url: input.url };
  }
  if (!isFinanceSalesReceiptListShortPath(input.url)) return;
  const path = input.url.split('?', 1)[0]!;
  return { kind: 'finance-sales-receipt-list', holdingSlug: input.holdingSlug, alias: 'short',
    url: `/holdings/${input.holdingSlug}/finance/documents/sales/receipts${input.url.slice(path.length)}` };
}

export function marketingLandingPageSlug(url: string): string | null {
  const path = url.split('?', 1)[0]!;
  if (path.includes('%') || path.includes('\\') || /[\x00-\x1f\x7f]/.test(path)) return null;
  const parts = path.split('/');
  if (parts.some(segment => segment === '.' || segment === '..')) return null;
  const valid = (segment: string | undefined): segment is string => !!segment && /^[a-z0-9_-]{1,128}$/.test(segment);
  if (parts[0] !== '' || parts[1] !== 'holdings' || !valid(parts[2])) return null;
  let index = 3;
  if (parts[index] === 'branches') {
    if (!valid(parts[index + 1])) return null;
    index += 2;
    if (parts[index] === 'departments') {
      if (!valid(parts[index + 1])) return null;
      index += 2;
    }
  } else if (parts[index] === 'departments') {
    if (!valid(parts[index + 1])) return null;
    index += 2;
  }
  if (parts[index] === '@record') index += 1;
  const tail = parts.slice(index);
  if (tail.length === 1 && tail[0] === 'marketing') return parts[2]!;
  if (tail.length === 2 && tail[0] === 'customers-sales' && tail[1] === 'marketing') return parts[2]!;
  return null;
}

export function isHoldingMemberProfilePath(url: string, holdingSlug: string): boolean {
  return url.split('?', 1)[0] === `/api/v1/holdings/${holdingSlug}/profiles/me`;
}

export function isHoldingMemberProfileViewPath(url: string, holdingSlug: string): boolean {
  const path = url.split('?', 1)[0];
  const prefix = `/api/v1/holdings/${holdingSlug}/profiles/`;
  if (!path?.startsWith(prefix)) return false;
  const tail = path.slice(prefix.length);
  try { return !tail.includes('/') && validId(tail); } catch { return false; }
}

export function isHoldingGuidedIntakePath(url: string, holdingSlug: string): boolean {
  return url.split('?', 1)[0] === `/api/v1/holdings/${holdingSlug}/assistant/intake`;
}

const holdingSharedWriteApps = new Set([
  'admin', 'apps', 'assets', 'finance', 'learn', 'legal', 'manufacturing', 'people',
  'pms', 'pos', 'projects', 'recruit', 'sales', 'service', 'supply', 'support',
]);

export function holdingSharedWriteAppAllowed(app: string): boolean {
  return holdingSharedWriteApps.has(app);
}

export function isHoldingSupplierBillPolicyPath(url: string, holdingSlug: string): boolean {
  return url.split('?', 1)[0] === `/api/v1/holdings/${holdingSlug}/supplier-bills/policy`;
}

export function supplierBillPolicyUsesLegacyMethods(method: string | undefined, nativeRead: boolean): boolean {
  return method !== 'POST' && !(nativeRead && (method === 'GET' || method === 'HEAD'));
}

export function respondToSupplierBillPolicyMethod(response: ServerResponse, method: string | undefined): void {
  if (method === 'OPTIONS') response.writeHead(204, { Allow: 'OPTIONS, POST' });
  else response.writeHead(405);
  response.end();
}

export function portalTicketAcknowledgementSlug(url: string): string | undefined {
  return /^\/api\/customer-portal\/([a-z0-9-]+)\/tickets\/[^/]+\/acknowledgements$/
    .exec(url.split('?', 1)[0]!)?.[1];
}

export function portalTicketFilePreviewSlug(url: string): string | undefined {
  return /^\/api\/customer-portal\/([a-z0-9-]+)\/tickets\/[^/]+\/files\/[^/]+\/content$/
    .exec(url.split('?', 1)[0]!)?.[1];
}

export function isHoldingSocialActionPath(url: string, holdingSlug: string): boolean {
  const path = url.split('?', 1)[0];
  const prefix = `/api/v1/holdings/${holdingSlug}/posts/`;
  if (!path?.startsWith(prefix)) return false;
  const match = /^([^/]+)\/(follow|reaction)$/.exec(path.slice(prefix.length));
  try { return match !== null && validId(match[1]!); } catch { return false; }
}

export function respondToHoldingWriteMethod(response: ServerResponse, method: string | undefined, write: 'PUT' | 'PATCH'): boolean {
  if (method === write) return false;
  if (method === 'OPTIONS') response.writeHead(204, { Allow: `OPTIONS, ${write}` });
  else response.writeHead(405);
  response.end();
  return true;
}

export function respondToPostOnlyMethod(response: ServerResponse, method?: string): boolean {
  if (method === 'POST') return false;
  response.writeHead(method === 'OPTIONS' ? 204 : 405, {
    Allow: 'POST, OPTIONS', 'Cache-Control': 'private, no-store',
  });
  response.end();
  return true;
}

export function holdingNativeCutoverPath(url: string, holdingSlug: string, method: string | undefined): "records" | "record-action" | "routine-templates" | "routine-schedules" | "routine-command" | "native-private-read" | "quality-read" | "quality-command" | "quality-missing" | "plugins" | "social" | "navigation-command" | "quotation-summary" | "commerce-order-transition" | "commerce-order-reservations" | "commerce-order-create" | "commerce-order-update" | "commerce-order-fulfill" | "commerce-sales-service-products" | "commerce-posting-setup" | "manufacturing-posting-setup" | "company-selection" | "assignment-selection" | "request-preview" | "handover-ack" | "supplier-bill-policy" | "guided-intake" | "member-profile" | "member-profile-view" | "crm-command" | undefined {
  const [path] = url.split("?", 1);
  const prefix = `/api/v1/holdings/${holdingSlug}/`;
  if (!path?.startsWith(prefix)) return;
  const [owner, segment, ...tail] = path.slice(prefix.length).split("/");
  if (isHoldingGuidedIntakePath(url, holdingSlug) && readWrite.includes(method ?? "")) return "guided-intake";
  if (method === "PATCH" && isHoldingMemberProfilePath(url, holdingSlug)) return "member-profile";
  if ((method === "GET" || method === "HEAD") && isHoldingMemberProfileViewPath(url, holdingSlug)) return "member-profile-view";
  if (method === "POST" && isHoldingSupplierBillPolicyPath(url, holdingSlug)) return "supplier-bill-policy";
  if (method === "POST" && isHoldingRequestPreviewPath(url, holdingSlug)) return "request-preview";
  if (isHoldingHandoverAckPath(url, holdingSlug) && readWrite.includes(method ?? "")) return "handover-ack";
  if (method === "POST" && isHoldingCompanySelectionPath(url, holdingSlug)) return "company-selection";
  if (isHoldingAssignmentSelectionPath(url, holdingSlug) && ["GET", "HEAD", "POST"].includes(method ?? "")) return "assignment-selection";
  if (owner === "crm" && method === "POST") return "crm-command";
  if (owner === "commerce" && segment === "pending-quotations" && tail.length === 0 && ["GET", "HEAD"].includes(method ?? "")) return "quotation-summary";
  if (owner === "commerce" && segment === "sales-service-products" && tail.length === 0 && ["GET", "HEAD", "POST"].includes(method ?? "")) return "commerce-sales-service-products";
  if (owner === "commerce" && segment === "orders" && method === "POST" && tail.length === 2 && tail[1] === "transition") {
    try { if (validId(tail[0]!)) return "commerce-order-transition"; } catch { return; }
  }
  if (owner === "commerce" && segment === "orders" && method === "POST" && tail.length === 2 && tail[1] === "reservations") {
    try { if (validId(tail[0]!)) return "commerce-order-reservations"; } catch { return; }
  }
  if (owner === "commerce" && segment === "orders" && method === "POST" && tail.length === 0) return "commerce-order-create";
  if (owner === "commerce" && segment === "orders" && method === "POST" && tail.length === 1) {
    try { if (validId(tail[0]!)) return "commerce-order-update"; } catch { return; }
  }
  if (owner === "commerce" && segment === "orders" && method === "POST" && tail.length === 2 && tail[1] === "fulfill") {
    try { if (validId(tail[0]!)) return "commerce-order-fulfill"; } catch { return; }
  }
  if (owner === "commerce" && (segment === "posting-setup" || segment === "sales-goods-posting-setup") && tail.length === 0 && ["GET", "HEAD", "POST"].includes(method ?? "")) return "commerce-posting-setup";
  if (owner === "production" && segment === "posting-setup" && tail.length === 0 && ["GET", "HEAD", "POST"].includes(method ?? "")) return "manufacturing-posting-setup";
  if (owner === "navigation" && segment === undefined) {
    // Expense and domain probes are bound; the workflow routing probe is
    // not (feed-navigation-runtime), so reads carry the explicit
    // workflowRoutingWork gap instead of a fabricated Work count.
    if (method === "POST" || method === "GET" || method === "HEAD") return "navigation-command";
  }
  if (owner === "plugins" && segment === undefined) return "plugins";
  if (owner === "feed" && segment === undefined) return "social";
  if (method === "PUT" && isHoldingSocialActionPath(url, holdingSlug)) return "social";
  if (owner === "posts" && segment && tail.length === 1) {
    const [action] = tail;
    if (action === "comments" || (action === "revisions" && (method === "GET" || method === "HEAD"))) {
      try { if (validId(segment)) return "social"; } catch { return; }
    }
  }
  if (owner === "quality" && method === "POST" && segment === "specifications" && tail.length <= 1) {
    try {
      if (tail.length === 0 || validId(tail[0]!)) return "quality-command";
    } catch {
      return;
    }
  }
  if (owner === "quality" && method === "POST") {
    if (segment === undefined) return "quality-command";
    try {
      if (validId(segment) && tail.length === 1 && ["acknowledge", "cancel", "inspect", "release", "disposition"].includes(tail[0]!)) return "quality-command";
      if (segment === "read-plan" && tail.length === 0) return "quality-missing";
    } catch {
      return;
    }
  }
  if (owner === "quality" && (method === "GET" || method === "HEAD")) {
    if (segment === undefined) return "quality-read";
    try {
      if (!validId(segment)) return;
      if (tail.length === 1 && tail[0] === "cancellations") return "quality-read";
      if (tail.length === 0) return "quality-read";
      if (tail.every(validId)) return "quality-missing";
    } catch {
      return;
    }
  }
  if (owner === "routine-template-editor-context" && segment === undefined) return "native-private-read";
  if (owner === "sales" && segment === "price-list-workspace" && tail.length === 0) return "native-private-read";
  if (owner === "people-payroll" && segment === "leave-policy-history" && tail.length === 0) return "native-private-read";
  if (owner === "routine-templates" || owner === "routine-schedules") {
    try {
      if (segment !== undefined && !validId(segment)) return;
      if (!tail.every(validId)) return;
      return method === "POST" ? "routine-command" : owner;
    } catch {
      return;
    }
  }
  if (owner !== "records" || !segment) return;
  try {
    const module = decodeURIComponent(segment);
    if (!/^[a-z0-9_-]+$/.test(module) || module === "search" || module === "native-search") return;
    if (tail.length === 0) return owner;
    if (!validId(tail[0]!)) return;
    if (tail.length === 1 || tail.length === 2 && ["references", "transition", "mentions", "suggestions"].includes(tail[1]!)) return "record-action";
    if (tail.length === 3 && tail[1] === "suggestions" && validId(tail[2]!)) return "record-action";
  } catch {
    return;
  }
}
