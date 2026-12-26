import { createHash } from 'node:crypto';
import { readFileSync, realpathSync, lstatSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { appDefinition } from '@erpx/platform-contracts/apps';


export function workspaceBrowserApps(raw: string | undefined) {
  if (raw === undefined) return null;
  const apps: unknown = JSON.parse(raw);
  if (!Array.isArray(apps) || !apps.length || apps.length > 22 || new Set(apps).size !== apps.length || apps.some(id => typeof id !== 'string')) throw new Error('EXPLICIT_WORKSPACE_BROWSER_APPS_REQUIRED');
  if (apps.includes('compat') && (apps.length !== 1 || apps[0] !== 'compat')) throw new Error('COMPATIBILITY_BROWSER_PROFILE_MUST_BE_EXPLICIT');
  for (const id of apps) if (id !== 'compat') appDefinition(id);
  return apps as string[];
}

export function workspaceBrowserBundler(raw: string | undefined) {
  if (raw !== undefined && raw !== 'webpack' && raw !== 'turbopack') throw new Error('EXPLICIT_WORKSPACE_BROWSER_BUNDLER_REQUIRED');
  return raw ?? 'webpack';
}
export type WorkspaceFixtureProfile='money-people'|'public-hosts';
export function workspaceBrowserFixtureProfile(raw:string|undefined,apps:readonly string[]|null,consoleRetired:boolean):WorkspaceFixtureProfile|undefined{
 if(raw===undefined)return undefined;
 if(!apps?.length)throw new Error('WORKSPACE_FIXTURE_PROFILE_REQUIRES_WORKSPACE');
 if(raw!=='money-people'&&raw!=='public-hosts')throw new Error('EXPLICIT_WORKSPACE_FIXTURE_PROFILE_REQUIRED');
 const permitted=raw==='money-people'?['compat','account','apps','finance','people','apps']:raw==='public-hosts'?['account','apps','booking','portal','legal-portal','forms']:null;
 if(!permitted||apps.some(app=>!permitted.includes(app))||raw==='money-people'&&consoleRetired||raw==='public-hosts'&&!consoleRetired)throw new Error('EXPLICIT_WORKSPACE_FIXTURE_PROFILE_REQUIRED');
 return raw;
}
export const domHoldingOrigin = 'https://acme.jesadakorn.com';
export function developmentHostHoldingOrigin(value: unknown) {
  if (value === undefined) return undefined;
  if (value !== domHoldingOrigin) throw new Error('DEVELOPMENT_HOST_HOLDING_ORIGIN_REQUIRED');
  return domHoldingOrigin;
}
export type DevelopmentHostProfile = { apps: string[]; entryApp: string; bundler?: 'webpack' | 'turbopack'; consoleRetired?:true; fixtureProfile?:WorkspaceFixtureProfile; holdingOrigin?: string };
export function developmentHostProfile(value: DevelopmentHostProfile): DevelopmentHostProfile {
  const apps = workspaceBrowserApps(JSON.stringify(value.apps));
  if (!apps || !apps.includes(value.entryApp)) throw new Error('DEVELOPMENT_HOST_ENTRY_APP_REQUIRED');
  workspaceBrowserBundler(value.bundler);
  if(value.consoleRetired!==undefined&&value.consoleRetired!==true)throw new Error('EXPLICIT_DEVELOPMENT_CONSOLE_PROFILE_REQUIRED');
  if(value.consoleRetired&&apps.includes('compat'))throw new Error('RETIRED_CONSOLE_PROFILE_REQUIRES_PRODUCT_HOSTS');
  const fixtureProfile=workspaceBrowserFixtureProfile(value.fixtureProfile,apps,!!value.consoleRetired);
  const holdingOrigin=developmentHostHoldingOrigin(value.holdingOrigin);
  if (holdingOrigin && apps.includes('compat')) throw new Error('DEVELOPMENT_HOST_HOLDING_ORIGIN_REQUIRED');
  return { apps, entryApp: value.entryApp, ...(fixtureProfile?{fixtureProfile}:{}), ...(value.bundler ? { bundler: value.bundler } : {}),...(value.consoleRetired?{consoleRetired:true as const}:{}), ...(holdingOrigin?{holdingOrigin}:{}) };
}
export function developmentHostOrigin(app: string) {
  return app === 'compat' ? 'https://console-dev-erpx.jesadakorn.com' : appDefinition(app).origin;
}
export function developmentHostLeasedOrigins(apps: readonly string[], holdingOrigin?: string) {
  const origin = developmentHostHoldingOrigin(holdingOrigin);
  const origins = apps.map(developmentHostOrigin);
  return origin && !origins.includes(origin) ? [...origins, origin] : origins;
}
export function developmentHostOriginsBound(apps: readonly string[], leased: readonly string[], holdingOrigin?: unknown) {
  let expected: string[];
  try { expected = developmentHostLeasedOrigins(apps, holdingOrigin as string | undefined); } catch { return false; }
  const sorted = (values: readonly string[]) => [...values].sort();
  return JSON.stringify(sorted(leased)) === JSON.stringify(sorted(expected));
}
export function developmentHostDomBound(state: { workspaceDom?: unknown; nativeAccount?: { authority?: unknown } | null }, leaseHoldingOrigin: unknown, environmentOrigin?: string) {
  let holdingOrigin: string | undefined;
  try { holdingOrigin = developmentHostHoldingOrigin(leaseHoldingOrigin); } catch { return false; }
  if (Boolean(state.workspaceDom) !== Boolean(holdingOrigin)) return false;
  if (holdingOrigin ? environmentOrigin !== holdingOrigin : environmentOrigin !== undefined) return false;
  if (holdingOrigin && !(Array.isArray(state.nativeAccount?.authority) && state.nativeAccount.authority.includes(holdingOrigin))) return false;
  return true;
}
export function assertDevelopmentHostDomPreflight(environment: NodeJS.ProcessEnv) {
  const bundleDir = environment.ERPX_BROWSER_DOM_BUNDLE_DIR;
  if (!bundleDir || resolve(bundleDir) !== bundleDir) throw new Error('DOM_BUNDLE_REQUIRED');
  let index: string;
  try { index = readFileSync(join(bundleDir, 'dom/index.html'), 'utf8'); } catch { throw new Error('DOM_BUNDLE_REQUIRED'); }
  if (!index.includes('/dom/assets/')) throw new Error('DOM_BUNDLE_REQUIRED');
  if (environment.ERPX_NATIVE_BROWSER_ACCOUNT !== '1') throw new Error('BROWSER_NATIVE_ACCOUNT_REQUIRED');
  const template = environment.ERPX_NATIVE_BROWSER_ACCOUNT_TEMPLATE;
  if (!template) throw new Error('BROWSER_NATIVE_ACCOUNT_TEMPLATE_REQUIRED');
  try { JSON.parse(readFileSync(template, 'utf8')); } catch { throw new Error('BROWSER_NATIVE_ACCOUNT_TEMPLATE_REQUIRED'); }
}

/** Fail closed before launching a browser capable of reaching these host names. */
export function readDevelopmentHostLease(root: string, environment: NodeJS.ProcessEnv) {
  const path = environment.ERPX_DEVELOPMENT_HOST_LEASE;
  if (!path) return null;
  const run = environment.ERPX_DEMO_RUN;
  if (environment.ERPX_BROWSER_EXECUTION_MODE !== 'development-smoke' || !run || !/^[a-f0-9]{12}$/.test(run) || path !== join(root, '.runtime/browser', run, 'workspace-edge.json')) throw new Error('DEVELOPMENT_HOST_LEASE_MODE_REQUIRED');
  const directory = join(root, '.runtime/browser', run);
  function readPrivate(file: string) {
    const stat = lstatSync(file);
    if (realpathSync(file) !== file || !stat.isFile() || (stat.mode & 0o077) !== 0) throw new Error('PRIVATE_DEVELOPMENT_HOST_BINDING_REQUIRED');
    return readFileSync(file);
  }
  const lease = JSON.parse(readPrivate(path).toString()), state = JSON.parse(readPrivate(join(directory, 'state.json')).toString());
  if(Boolean(lease.consoleRetired)!==Boolean(state.workspaceConsoleRetired))throw new Error('DEVELOPMENT_CONSOLE_PROFILE_CHANGED');
  if (lease.schema !== 'erpx-development-host-edge/v1' || lease.acceptance !== false || lease.run !== run || lease.port !== 3102 || lease.upstream !== 3104 || !/^[a-f0-9]{64}$/.test(lease.spki) || state.run !== run || state.executionMode !== 'development-smoke' || !state.ready || state.release || state.diagnostic || state.port !== 3104 || state.sourceFingerprint !== lease.sourceFingerprint) throw new Error('ISOLATED_DEVELOPMENT_HOST_LEASE_REQUIRED');
  const apps = workspaceBrowserApps(JSON.stringify(state.workspaceApps));
  const fixtureProfile=workspaceBrowserFixtureProfile(environment.ERPX_BROWSER_WORKSPACE_FIXTURE_PROFILE,apps,Boolean(state.workspaceConsoleRetired));
  if((state.workspaceFixtureProfile??null)!==(fixtureProfile??null)||(lease.fixtureProfile??null)!==(fixtureProfile??null))throw new Error('WORKSPACE_FIXTURE_PROFILE_CHANGED');
  const leaseHoldingOrigin = (lease as { holdingOrigin?: unknown }).holdingOrigin;
  if (!developmentHostDomBound(state, leaseHoldingOrigin, environment.ERPX_BROWSER_DOM_HOLDING_ORIGIN)) throw new Error('DEVELOPMENT_HOST_DOM_HOLDING_ORIGIN_REQUIRED');
  const originsBound = apps ? developmentHostOriginsBound(apps, lease.origins, leaseHoldingOrigin) : false;
  if (!apps || JSON.stringify(lease.apps) !== JSON.stringify(apps) || !originsBound || !lease.origins.includes(environment.ERPX_E2E_BASE_URL)) throw new Error('DEVELOPMENT_HOST_ORIGIN_BINDING_REQUIRED');
  if (lease.runtime.path !== join(directory, 'workspace-runtime.json') || !lease.certificate.path.startsWith(join(directory, 'workspace-tls-')) || !lease.certificate.path.endsWith('/certificate.pem')) throw new Error('DEVELOPMENT_HOST_RESOURCE_BINDING_REQUIRED');
  for (const binding of [lease.runtime, lease.certificate]) if (createHash('sha256').update(readPrivate(binding.path)).digest('hex') !== binding.sha256) throw new Error('DEVELOPMENT_HOST_BINDING_CHANGED');
  const runtime = JSON.parse(readPrivate(lease.runtime.path).toString());
  if(Boolean(runtime.consoleRetired)!==Boolean(state.workspaceConsoleRetired))throw new Error('DEVELOPMENT_CONSOLE_PROFILE_CHANGED');
  if (runtime.pid !== state.pid || runtime.run !== run || runtime.sourceRoot !== join(directory, 'app') || runtime.sourceFingerprint !== state.sourceFingerprint || JSON.stringify(runtime.apps) !== JSON.stringify(apps) || (runtime.bundler??'webpack')!==(state.workspaceBundler??'webpack')) throw new Error('DEVELOPMENT_HOST_RUNTIME_CHANGED');
  for (const pid of [lease.pid, runtime.pid]) { if (!Number.isSafeInteger(pid) || pid < 1) throw new Error('DEVELOPMENT_HOST_PROCESS_REQUIRED'); process.kill(pid, 0); }
  return lease as { pid: number; spki: string; origins: string[]; apps: string[]; holdingOrigin?: string };
}
