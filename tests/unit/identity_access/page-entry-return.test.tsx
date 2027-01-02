import { beforeEach, expect, it, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { isValidElement, type ReactElement, type ReactNode } from 'react';
import { isRedirectError } from 'next/dist/client/components/redirect-error';
import { getURLFromRedirectError } from 'next/dist/client/components/redirect';
import { accountSelfLoginHref, accountSelfPageReturn, productEntrySsoHref, type EntryPageSearchParams } from '@erpx/identity-access-server/public/rules/page-entry-return';

vi.mock('server-only', () => ({}));
const state = vi.hoisted(() => ({ host: 'account-dev-erpx.jesadakorn.com' }));
const reads = vi.hoisted(() => ({ session: vi.fn(), centralSession: vi.fn(), choices: vi.fn(), preferences: vi.fn(), access: vi.fn(), security: vi.fn(), profile: vi.fn(), products: vi.fn(), existing: vi.fn(), admin: vi.fn(), provider: vi.fn() }));
vi.mock('next/headers', () => ({ headers: async () => new Headers({ host: state.host }), cookies: async () => ({ get: () => undefined }) }));
vi.mock("@erpx/platform-runtime-ui/lib/product-hosts", () => ({
  requestProductOrigin:(key:string)=>`https://${key}-dev-erpx.jesadakorn.com`,configuredProductOrigin: (key: string) => `https://${key}-dev-erpx.jesadakorn.com`,
  configuredProductHandoff: (key: string) => `https://${key}-dev-erpx.jesadakorn.com/`,
  productHostForHost: (host: string | null) => ['apps', 'account', 'admin', 'finance', 'portal', 'legal-portal', 'forms', 'booking'].find(key => host === `${key}-dev-erpx.jesadakorn.com`) ?? null,
}));
vi.mock("@erpx/identity-access-server/public/authorization", () => ({ currentSession: reads.session }));
vi.mock("@erpx/identity-access-server/public/auth", () => ({ createAuth: async () => ({ api: { getSession: reads.centralSession } }) }));
vi.mock("@erpx/identity-access-server/public/account-self-access", () => ({ currentAccountSelfAccess: reads.access }));
vi.mock("@erpx/identity-access-server/public/account-security", () => ({ currentAccountSecurity: reads.security }));
vi.mock("@erpx/identity-access-server/public/account-profile", () => ({ currentAccountProfile: reads.profile }));
vi.mock("@erpx/organization-server/public/workspace-choices", () => ({ workspaceChoices: reads.choices }));
vi.mock("@erpx/identity-access-server/public/native-quick-access", () => ({ readNativeQuickAccessPreferenceForRequest: reads.preferences }));
vi.mock("@erpx/work-projection-server/public/product-launcher", () => ({ productLaunchChoices: reads.products, existingWorkspaceLaunchChoices: reads.existing }));
vi.mock("@erpx/work-projection-server/public/admin-launcher", () => ({ adminLaunchChoices: reads.admin }));
vi.mock("@erpx/work-projection-server/public/workspace-entry-presentation-query", () => ({ savedAppsWorkspaceForPresentation: async () => null }));
vi.mock("@erpx/identity-access-server/public/provider-entry", () => ({ providerEntryOverview: reads.provider }));
vi.mock("@erpx/identity-access-server/public/account-preference-snapshot", () => ({ preferredAccountLanguage: async () => 'en' }));
vi.mock("@erpx/identity-access-server/public/directory-lookup", () => ({ routedConnection: vi.fn(), nativeConnectionById: vi.fn() }));
vi.mock("@erpx/platform-runtime-server/public/presentation-configuration", () => ({ publicBetaEnabled: async () => false }));
vi.mock("@erpx/identity-access-ui/lib/auth-client", () => ({ authClient: { signIn: { email: vi.fn() } } }));

const rustEntry = () => readFileSync(resolve(__dirname, '../../../modules/identity-access/server/src/adapters/account_entry_http.rs'), 'utf8');
const origin = 'https://account-dev-erpx.jesadakorn.com';
const query = (): EntryPageSearchParams => ({ widget: 'account-roles', tag: ['one', 'two'], companyId: 'acme-co', role: ['employee', 'reviewer'], from: '/holdings/acme/home?view=mine', code: 'private-code', state: 'private-state', token: 'private-token', session_token: 'private-session', _rsc: 'private-rsc' });
const deniedReads = [reads.choices, reads.preferences, reads.access, reads.security, reads.profile, reads.products, reads.existing, reads.admin, reads.provider];
beforeEach(() => {
  vi.resetAllMocks(); state.host = 'account-dev-erpx.jesadakorn.com';
  reads.session.mockRejectedValue(new Error('UNAUTHENTICATED'));
  reads.centralSession.mockResolvedValue(null);
  for (const read of deniedReads) read.mockImplementation(() => { throw new Error('UNAUTHORIZED_DISCOVERY_OR_SELECTION'); });
});

async function redirectFrom(work: () => Promise<ReactNode>) {
  try { await work(); } catch (error) {
    if (isRedirectError(error)) return getURLFromRedirectError(error);
    throw error;
  }
  throw new Error('The actual Server page did not redirect.');
}
function assertQuery(target: string, path: string, widget = 'account-roles') {
  const url = new URL(target, origin);
  expect(url.pathname).toBe(path);
  expect(url.searchParams.get('widget')).toBe(widget);
  expect(url.searchParams.getAll('tag')).toEqual(['one', 'two']);
  expect(url.searchParams.get('companyId')).toBe('acme-co');
  expect(url.searchParams.getAll('role')).toEqual(['employee', 'reviewer']);
  expect(url.searchParams.get('from')).toBe('/holdings/acme/home?view=mine');
  for (const key of ['code', 'state', 'token', 'session_token', '_rsc']) expect(url.searchParams.has(key)).toBe(false);
}
function findLogin(node: ReactNode): ReactElement<{ next?: string }> | undefined {
  if (Array.isArray(node)) { for (const child of node) { const found = findLogin(child); if (found) return found; } return; }
  if (!isValidElement<{ children?: ReactNode }>(node)) return;
  if (typeof node.type === 'function' && node.type.name === 'LoginForm') return node as ReactElement<{ next?: string }>;
  return findLogin(node.props.children);
}

it('keeps ordinary duplicate fields and real Account widget targets while applying only the existing secret sanitizer', () => {
  for (const path of ['/my-access', '/security', '/my-profile'] as const) {
    assertQuery(accountSelfPageReturn(path, query()), path);
    const login = new URL(accountSelfLoginHref(path, query()), origin);
    expect(login.pathname).toBe('/login');
    assertQuery(login.searchParams.get('next')!, path);
  }
});
it('uses the existing native SSO return sanitizer for root query data without choosing Company or role authority', () => {
  const start = new URL(productEntrySsoHref(query()), 'https://apps-dev-erpx.jesadakorn.com');
  expect(start.pathname).toBe('/sso/start');
  assertQuery(start.searchParams.get('next')!, '/');
  for (const read of deniedReads) expect(read).not.toHaveBeenCalled();
});
it('retains original no-query defaults and fails closed for control characters or overlong returns', () => {
  expect(accountSelfLoginHref('/my-access')).toBe('/login?next=/my-access');
  expect(accountSelfLoginHref('/security')).toBe('/login?next=/security');
  expect(accountSelfLoginHref('/my-profile')).toBe('/login?next=%2Fmy-profile');
  expect(productEntrySsoHref()).toBe('/sso/start');
  expect(productEntrySsoHref({ code: 'secret', state: 'secret', token: 'secret', session_token: 'secret', _rsc: 'secret' })).toBe('/sso/start');
  for (const value of ['\u0000', '\\', 'x'.repeat(5000)]) {
    expect(accountSelfPageReturn('/security', { widget: value })).toBe('/security');
    expect(productEntrySsoHref({ widget: value })).toBe('/sso/start');
  }
});
it.each(['/my-access', '/security', '/my-profile'] as const)('pins the native account launch allowlist, credential strip and signed-out login bridge for %s', path => {
  const http = rustEntry();
  expect(http).toContain('const LAUNCH_CREDENTIALS: [&str; 5] = ["code", "state", "token", "session_token", "_rsc"];');
  expect(http).toContain(`"${path}"`);
  expect(http).toContain('if !LAUNCH_SELF_PATHS.contains(&pathname.as_str())');
  expect(http).toContain('strip_credentials(&mut url);');
  const handler = http.slice(http.indexOf('async fn launch_handler'), http.indexOf('pub fn account_launch_router'));
  expect(handler.indexOf('account_workspace_target(&pairs[0].1)')).toBeGreaterThan(-1);
  expect(handler.indexOf('account_workspace_target(&pairs[0].1)')).toBeLessThan(handler.indexOf('.execute(AccountLaunchRequest'));
  expect(handler).toContain('error.message == "UNAUTHENTICATED"');
  expect(handler).toContain('account_workspace_login_return(&destination)');
  expect(handler).toContain('"{}/login?next={encoded}"');
  expect(http).toContain('fn account_workspace_target_admits_only_self_paths_and_strips_credentials');
  expect(http).toContain('fn account_workspace_signed_out_redirects_through_login_bridge');
  expect(http).toContain('fn account_workspace_signed_in_redirects_to_clean_self_target');
});
it.each(['apps', 'admin', 'finance'])('preserves %s root query through its actual Server-page SSO redirect without selecting a role', async host => {
  state.host = `${host}-dev-erpx.jesadakorn.com`;
  reads.session.mockResolvedValue({ session: null });
  const { default: Page } = await import('@erpx/platform-workplace/routes/product-entry/page');
  const redirect = new URL(await redirectFrom(() => Page({ searchParams: Promise.resolve(query()) })), `https://${state.host}`);
  expect(redirect.pathname).toBe('/sso/start');
  assertQuery(redirect.searchParams.get('next')!, '/');
  expect(reads.session).toHaveBeenCalledTimes(1);
  for (const read of deniedReads) expect(read).not.toHaveBeenCalled();
});
it('denies an unregistered Account host before any session backend work in the native launch handler', () => {
  const http = rustEntry();
  const handler = http.slice(http.indexOf('async fn launch_handler'), http.indexOf('pub fn account_launch_router'));
  expect(handler).toContain('let Some(target) = state.targets.get(host) else {');
  expect(handler.indexOf('state.targets.get(host)')).toBeGreaterThan(-1);
  expect(handler.indexOf('state.targets.get(host)')).toBeLessThan(handler.indexOf('.execute(AccountLaunchRequest'));
  expect(http).toContain('fn account_workspace_denies_foreign_hosts_and_propagates_session_denial');
  expect(http).toContain('fn account_workspace_rejects_bad_destinations_and_methods_before_session');
});
it('passes the preserved real widget target through the actual central Login Server page and its existing closed Account bridge', async () => {
  const http = rustEntry();
  expect(http).toContain('fn account_workspace_login_return(value: &str) -> Option<String> {');
  expect(http).toContain('"/account/launch?next={encoded}"');
  const next = new URL(accountSelfLoginHref('/security', { ...query(), widget: 'account-security-controls' }), origin).searchParams.get('next')!;
  const { default: Login } = await import('@erpx/platform-workplace/routes/login/page');
  const node = findLogin(await Login({ searchParams: Promise.resolve({ next }) }));
  expect(node).toBeDefined(); if (!node?.props.next) throw new Error('The actual Login page did not preserve its closed return.');
  const bridge = new URL(node.props.next, origin);
  expect(bridge.pathname).toBe('/account/launch');
  assertQuery(bridge.searchParams.get('next')!, '/security', 'account-security-controls');
});

function component(node: ReactNode, name: string): ReactElement<Record<string, unknown>> | undefined {
  if (Array.isArray(node)) { for (const child of node) { const result = component(child, name); if (result) return result; } return; }
  if (!isValidElement<{ children?: ReactNode }>(node)) return;
  if (typeof node.type === 'function' && node.type.name === name) return node as ReactElement<Record<string, unknown>>;
  return component(node.props.children, name);
}
it('keeps Feed home and includes other-product and Admin-only discovery in its Navbar modal', async () => {
  state.host = 'apps-dev-erpx.jesadakorn.com';
  reads.session.mockResolvedValue({ session: { user: { id: 'feed-account', name: 'Feed user' } } });
  const scope = { kind: 'holding', holdingSlug: 'group' };
  const common = { companyId: 'company-one', company: 'Company One', holding: 'Group', workspace: 'Company One', scope, purchasePurpose: 'new-work' };
  const feed = { ...common, productId: 'apps', href: 'https://apps-dev-erpx.jesadakorn.com/sso/start?next=authorized-feed' };
  const finance = { ...common, productId: 'finance', href: 'https://finance-dev-erpx.jesadakorn.com/sso/start?next=authorized-finance' };
  const admin = { ...common, kind: 'company', href: 'https://admin-dev-erpx.jesadakorn.com/sso/start?next=authorized-admin' };
  reads.products.mockResolvedValue([feed, finance]); reads.admin.mockResolvedValue([admin]); reads.existing.mockResolvedValue([]); reads.provider.mockResolvedValue(null);
  const { default: Page } = await import('@erpx/platform-workplace/entries/workspace');
  const root = component(await Page({}), 'AppsLauncher');
  expect(root?.props).toMatchObject({ accountId: 'feed-account', entry: true, companies: [{ workspaces: [{ adminHref: admin.href, apps: [{ productId: 'apps', label: 'Feed', href: feed.href }, { productId: 'finance' }] }] }] });
  expect(await redirectFrom(() => Page({ applications: true }))).toBe('/?launcher=open');
  reads.products.mockResolvedValue([]);
  expect(component(await Page({}), 'AppsLauncher')?.props.companies).toMatchObject([{ workspaces: [{ apps: [], adminHref: admin.href }] }]);
});
it('redirects an old applications bookmark to the Apps modal before discovery', async () => {
  state.host = 'apps-dev-erpx.jesadakorn.com';
  const { default: Page } = await import('@erpx/platform-workplace/entries/workspace');
  expect(await redirectFrom(() => Page({ applications: true }))).toBe('/?launcher=open');
  for (const read of deniedReads) expect(read).not.toHaveBeenCalled();
});
it.each(['apps', 'admin', 'finance'])('isolates the new Apps selector from the actual %s shared Server entry', async host => {
  state.host = `${host}-dev-erpx.jesadakorn.com`;
  reads.session.mockResolvedValue({ session: { user: { id: 'account-one', name: 'One' } } });
  const choice = { companyId: 'company-one', company: 'Company One', holding: 'Group', workspace: 'Company One', scope: { kind: 'holding', holdingSlug: 'group' }, productId: 'finance', href: 'https://finance-dev-erpx.jesadakorn.com/sso/start?next=current', purchasePurpose: 'new-work' };
  reads.products.mockResolvedValue([choice]); reads.admin.mockResolvedValue([]); reads.existing.mockResolvedValue([]); reads.provider.mockResolvedValue(null);
  const { default: Page } = await import('@erpx/platform-workplace/entries/workspace');
  if (host === 'finance') {
    expect(await redirectFrom(() => Page({}))).toBe(choice.href);
    expect(reads.products).toHaveBeenCalledWith('finance');
    expect(reads.admin).not.toHaveBeenCalled(); return;
  }
  const node = await Page({});
  const selector = component(node, 'AppsLauncher');
  if (host === 'apps') {
    expect(selector?.props.accountId).toBe('account-one');
    expect(selector?.props.companies).toMatchObject([{ label: 'Company One', workspaces: [{ apps: [{ productId: 'finance', href: choice.href }] }] }]);
    expect(component(node, 'AppsSidebar')).toBeUndefined();
  } else {
    expect(selector).toBeUndefined(); expect(component(node, 'AppsSidebar')).toBeDefined();
  }
});
