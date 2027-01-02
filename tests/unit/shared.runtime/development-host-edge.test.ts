import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it } from 'vitest';
import { appProcessAccepted, edgeLeasedOrigins, isRetryableProbeError, leasedAppProcess, leasedIdentityAccepted, leasedListenerAccepted, ownedListenerAccepted, probeTarget, probeUntilReady, provisionTriggerRequests } from '../../../scripts/testing/development-host-edge';
import { assertDevelopmentHostDomPreflight, developmentHostDomBound, developmentHostHoldingOrigin, developmentHostLeasedOrigins, developmentHostOriginsBound, developmentHostProfile, domHoldingOrigin } from '../../../scripts/testing/development-host-profile';

it('admits only the exact entry app on 200, 503 and 404', () => {
  for (const status of [200, 503, 404]) {
    expect(appProcessAccepted(status, 'finance', 'finance'), `${status} exact`).toBe(true);
    expect(appProcessAccepted(status, 'sales', 'sales'), `${status} other entry`).toBe(true);
  }
});
it('rejects 500 and every non-admitted status even with the exact entry header', () => {
  for (const status of [undefined, 0, 100, 201, 204, 301, 302, 400, 401, 403, 500, 502]) {
    expect(appProcessAccepted(status, 'finance', 'finance'), `${status}`).toBe(false);
  }
});
it('rejects wrong-app, empty and lookalike headers on 200, 503 and 404, including wrong-app 404', () => {
  for (const status of [200, 503, 404]) {
    for (const app of ['sales', '', 'Finance', ' finance', 'finance ', 'finance/x']) {
      expect(appProcessAccepted(status, app, 'finance'), `${status} ${JSON.stringify(app)}`).toBe(false);
    }
    expect(appProcessAccepted(status, 'finance', 'sales'), `${status} swapped entry`).toBe(false);
  }
});
it('rejects a missing header on 200, 503 and 404', () => {
  for (const status of [200, 503, 404]) {
    expect(appProcessAccepted(status, undefined, 'finance'), `${status} missing`).toBe(false);
  }
});
it('rejects duplicate header values on 200, 503 and 404', () => {
  for (const status of [200, 503, 404]) {
    for (const app of [['finance'], ['finance', 'finance'], ['finance', 'sales'], ['sales', 'finance']]) {
      expect(appProcessAccepted(status, app, 'finance'), `${status} ${JSON.stringify(app)}`).toBe(false);
    }
  }
});
const loopbackAuthority = ['http://account.erpxbrowser.test:3102', 'http://holding.erpxbrowser.test:3102'];
it('probes the gateway entry host when no native authority is leased', () => {
  expect(probeTarget('finance', 'finance-dev-erpx.jesadakorn.com', undefined, 3250)).toEqual({ port: 3104, host: 'finance-dev-erpx.jesadakorn.com', path: '/api/health' });
});
it('probes the gateway entry host when the leased authority contains it', () => {
  expect(probeTarget('apps', 'apps-dev-erpx.jesadakorn.com', ['https://account-dev-erpx.jesadakorn.com', 'https://apps-dev-erpx.jesadakorn.com'], 3250)).toEqual({ port: 3104, host: 'apps-dev-erpx.jesadakorn.com', path: '/api/health' });
});
it('probes the owned loopback app port when the leased loopback authority excludes the entry host', () => {
  for (const [entry, host] of [['apps', 'apps-dev-erpx.jesadakorn.com'], ['assets', 'assets-dev-erpx.jesadakorn.com']] as const) {
    expect(probeTarget(entry, host, loopbackAuthority, 3250), entry).toEqual({ port: 3250, host: '127.0.0.1:3250', path: '/api/health' });
    expect(probeTarget(entry, host, loopbackAuthority, 3299), `${entry} 3299`).toEqual({ port: 3299, host: '127.0.0.1:3299', path: '/api/health' });
  }
});
it('keeps the compat console probe on the gateway', () => {
  expect(probeTarget('compat', 'console-dev-erpx.jesadakorn.com', loopbackAuthority, 3250)).toEqual({ port: 3104, host: 'console-dev-erpx.jesadakorn.com', path: '/api/health' });
  expect(probeTarget('compat', 'console-dev-erpx.jesadakorn.com', undefined, 3250)).toEqual({ port: 3104, host: 'console-dev-erpx.jesadakorn.com', path: '/api/health' });
});
it('fails closed without an owned app port for a loopback-only authority', () => {
  for (const port of [undefined, null, '3250', 80, 3102, 3104, 3199, 3200, 3216, 3249, 3300, 3250.5]) {
    expect(() => probeTarget('apps', 'apps-dev-erpx.jesadakorn.com', loopbackAuthority, port), `${port}`).toThrow('DEVELOPMENT_HOST_APP_PORT_REQUIRED');
  }
});
it('fails closed on malformed leased authority', () => {
  for (const authority of [[], ['not a url'], ['http://account.erpxbrowser.test:3102/path'], [123], null]) {
    expect(() => probeTarget('apps', 'apps-dev-erpx.jesadakorn.com', authority, 3250), `${JSON.stringify(authority)}`).toThrow('DEVELOPMENT_HOST_NATIVE_AUTHORITY_REQUIRED');
    expect(() => probeTarget('compat', 'console-dev-erpx.jesadakorn.com', authority, 3250), `compat ${JSON.stringify(authority)}`).toThrow('DEVELOPMENT_HOST_NATIVE_AUTHORITY_REQUIRED');
  }
});
it('plans gateway provision triggers only from the holding launch route and entry host', () => {
  expect(provisionTriggerRequests('apps', 'apps-dev-erpx.jesadakorn.com', 'https://acme.jesadakorn.com')).toEqual([{ host: 'acme.jesadakorn.com', path: '/launch?app=apps' }, { host: 'apps-dev-erpx.jesadakorn.com', path: '/' }]);
  expect(provisionTriggerRequests('finance', 'finance-dev-erpx.jesadakorn.com')).toEqual([{ host: 'finance-dev-erpx.jesadakorn.com', path: '/' }]);
  expect(provisionTriggerRequests('account', 'account-dev-erpx.jesadakorn.com', 'https://acme.jesadakorn.com')).toEqual([{ host: 'acme.jesadakorn.com', path: '/launch?app=account' }, { host: 'account-dev-erpx.jesadakorn.com', path: '/' }]);
  expect(provisionTriggerRequests('compat', 'console-dev-erpx.jesadakorn.com', 'https://acme.jesadakorn.com')).toEqual([]);
  expect(() => provisionTriggerRequests('apps', 'apps-dev-erpx.jesadakorn.com', 'https://northstar.jesadakorn.com')).toThrow('DEVELOPMENT_HOST_HOLDING_ORIGIN_REQUIRED');
});
const leasedIdentity = { command: '/node node_modules/next/dist/bin/next dev /repo/apps/launcher --port 3250 --hostname 127.0.0.1', cwd: '/repo', started: 'Mon Jan  1 00:00:00 2026' };
const gatewayLease = (apps: unknown[]) => ({ version: 2, gatewayPid: 4242, root: '/repo', apps });
it('accepts the exact gateway-leased app process', () => {
  expect(leasedAppProcess(gatewayLease([{ id: 'apps', pid: 5151, port: 3250, identity: leasedIdentity }]), '/repo', 4242, 'apps', 3250)).toEqual({ id: 'apps', pid: 5151, port: 3250, identity: leasedIdentity });
});
it('fails closed when the entry app is not leased by the gateway', () => {
  for (const lease of [gatewayLease([]), gatewayLease([{ id: 'assets', pid: 5151, port: 3250, identity: leasedIdentity }]), gatewayLease([{ id: 'apps', pid: 5151, port: 3250, identity: leasedIdentity }, { id: 'apps', pid: 5152, port: 3251, identity: leasedIdentity }])]) {
    expect(() => leasedAppProcess(lease, '/repo', 4242, 'apps', 3250)).toThrow('DEVELOPMENT_HOST_APP_NOT_LEASED');
  }
});
it('fails closed on a changed gateway lease, port or identity', () => {
  const app = { id: 'apps', pid: 5151, port: 3250, identity: leasedIdentity };
  for (const [lease, pid, root, port] of [
    [{ ...gatewayLease([app]), version: 1 }, 4242, '/repo', 3250],
    [{ ...gatewayLease([app]), gatewayPid: 9999 }, 4242, '/repo', 3250],
    [gatewayLease([app]), 4242, '/elsewhere', 3250],
    [gatewayLease([{ ...app, port: 3251 }]), 4242, '/repo', 3250],
    [gatewayLease([{ ...app, port: 3249 }]), 4242, '/repo', 3249],
    [gatewayLease([{ ...app, pid: 0 }]), 4242, '/repo', 3250],
    [gatewayLease([{ ...app, identity: { ...leasedIdentity, cwd: '/elsewhere' } }]), 4242, '/repo', 3250],
    [gatewayLease([{ ...app, identity: { ...leasedIdentity, command: '/node node_modules/next/dist/bin/next dev /repo/apps/launcher --port 3299 --hostname 127.0.0.1' } }]), 4242, '/repo', 3250],
    [gatewayLease([{ ...app, identity: { ...leasedIdentity, started: '' } }]), 4242, '/repo', 3250],
    [null, 4242, '/repo', 3250],
  ] as const) {
    expect(() => leasedAppProcess(lease, root, pid, 'apps', port)).toThrow('DEVELOPMENT_HOST_APP_LEASE_CHANGED');
  }
});
it('admits only the sole leased listener pid', () => {
  expect(leasedListenerAccepted([5151], 5151)).toBe(true);
  for (const listeners of [[], [5152], [5151, 5152], [5152, 5151]]) {
    expect(leasedListenerAccepted(listeners, 5151), `${listeners}`).toBe(false);
  }
});
it('admits only the sole next-server child of the leased CLI pid in the leased cwd', () => {
  const leased = { pid: 5151, identity: leasedIdentity };
  const child = { command: 'next-server (v16.4.1)', cwd: '/repo', started: 'Mon Jan  1 00:00:00 2026', parent: 5151 };
  expect(ownedListenerAccepted([5152], leased, child)).toBe(true);
  expect(ownedListenerAccepted([5152], leased, { ...child, command: 'next-server' })).toBe(true);
  for (const [listeners, listener] of [
    [[], child],
    [[5151, 5152], child],
    [[5152], null],
    [[5152], { ...child, parent: 9999 }],
    [[5152], { ...child, parent: 5152 }],
    [[5152], { ...child, cwd: '/elsewhere' }],
    [[5152], { ...child, command: 'next-server-evil' }],
    [[5152], { ...child, command: 'xnext-server (v16.4.1)' }],
    [[5152], { ...child, command: '/node node_modules/next/dist/bin/next dev /repo/apps/launcher --port 3250 --hostname 127.0.0.1' }],
    [[5152], { ...child, command: 'node /elsewhere/server.js' }],
  ] as const) {
    expect(ownedListenerAccepted(listeners, leased, listener), `${listeners} ${JSON.stringify(listener)}`).toBe(false);
  }
});
it('admits only an exact live process identity match', () => {
  expect(leasedIdentityAccepted(leasedIdentity, { ...leasedIdentity })).toBe(true);
  for (const live of [null, { ...leasedIdentity, command: `${leasedIdentity.command} ` }, { ...leasedIdentity, cwd: '/elsewhere' }, { ...leasedIdentity, started: 'other' }]) {
    expect(leasedIdentityAccepted(leasedIdentity, live), `${JSON.stringify(live)}`).toBe(false);
  }
});
it('classifies only transport and lease-startup failures as retryable', () => {
  for (const error of [Object.assign(new Error('refused'), { code: 'ECONNREFUSED' }), Object.assign(new Error('reset'), { code: 'ECONNRESET' }), new Error('DEVELOPMENT_HOST_APP_START_TIMEOUT'), new Error('DEVELOPMENT_HOST_APP_NOT_LEASED'), new Error('DEVELOPMENT_HOST_APP_LEASE_CHANGED'), new Error('DEVELOPMENT_HOST_APP_LISTENER_REQUIRED'), new Error('DEVELOPMENT_HOST_APP_IDENTITY_CHANGED')]) {
    expect(isRetryableProbeError(error), error.message).toBe(true);
  }
  for (const error of [new Error('DEVELOPMENT_HOST_APP_PROCESS_REQUIRED:404:missing'), new Error('DEVELOPMENT_HOST_NATIVE_AUTHORITY_REQUIRED'), new Error('DEVELOPMENT_HOST_APP_PORT_REQUIRED'), undefined, null]) {
    expect(isRetryableProbeError(error)).toBe(false);
  }
});
it('retries a not-leased then refused probe until the leased app is ready', async () => {
  let calls = 0;
  await probeUntilReady(async () => {
    calls++;
    if (calls === 1) throw new Error('DEVELOPMENT_HOST_APP_NOT_LEASED');
    if (calls === 2) throw Object.assign(new Error('connect ECONNREFUSED'), { code: 'ECONNREFUSED' });
  }, 1000, 1);
  expect(calls).toBe(3);
});
it('does not retry a completed response with a rejected app identity', async () => {
  let calls = 0;
  await expect(probeUntilReady(async () => { calls++; throw new Error('DEVELOPMENT_HOST_APP_PROCESS_REQUIRED:500:missing'); }, 1000, 1)).rejects.toThrow('DEVELOPMENT_HOST_APP_PROCESS_REQUIRED:500:missing');
  expect(calls).toBe(1);
});
it('stops retrying refused probes at the deadline', async () => {
  let calls = 0;
  await expect(probeUntilReady(async () => { calls++; throw Object.assign(new Error('connect ECONNREFUSED'), { code: 'ECONNREFUSED' }); }, 20, 5)).rejects.toThrow('ECONNREFUSED');
  expect(calls).toBeGreaterThan(1);
});
it('accepts only the exact acme holding origin in a development host profile', () => {
  expect(domHoldingOrigin).toBe('https://acme.jesadakorn.com');
  expect(developmentHostHoldingOrigin(undefined)).toBeUndefined();
  expect(developmentHostHoldingOrigin(domHoldingOrigin)).toBe(domHoldingOrigin);
  expect(developmentHostProfile({ apps: ['account', 'apps', 'learn'], entryApp: 'learn', holdingOrigin: domHoldingOrigin })).toEqual({ apps: ['account', 'apps', 'learn'], entryApp: 'learn', holdingOrigin: domHoldingOrigin });
  expect(developmentHostProfile({ apps: ['account', 'apps', 'learn'], entryApp: 'learn' })).toEqual({ apps: ['account', 'apps', 'learn'], entryApp: 'learn' });
  for (const holdingOrigin of ['http://acme.jesadakorn.com', 'https://northstar.jesadakorn.com', 'https://acme.jesadakorn.com/', '']) {
    expect(() => developmentHostProfile({ apps: ['account', 'apps', 'learn'], entryApp: 'learn', holdingOrigin }), holdingOrigin).toThrow('DEVELOPMENT_HOST_HOLDING_ORIGIN_REQUIRED');
    expect(() => developmentHostHoldingOrigin(holdingOrigin), holdingOrigin).toThrow('DEVELOPMENT_HOST_HOLDING_ORIGIN_REQUIRED');
  }
  expect(() => developmentHostHoldingOrigin(null)).toThrow('DEVELOPMENT_HOST_HOLDING_ORIGIN_REQUIRED');
  expect(() => developmentHostProfile({ apps: ['compat'], entryApp: 'compat', holdingOrigin: domHoldingOrigin })).toThrow('DEVELOPMENT_HOST_HOLDING_ORIGIN_REQUIRED');
});
it('leases the acme host only on explicit DOM holding opt-in', () => {
  const apps = ['account', 'apps', 'learn'];
  const leased = developmentHostLeasedOrigins(apps, domHoldingOrigin);
  expect(leased).toContain(domHoldingOrigin);
  expect(leased).toHaveLength(apps.length + 1);
  const plain = developmentHostLeasedOrigins(apps);
  expect(plain).not.toContain(domHoldingOrigin);
  expect(plain).toHaveLength(apps.length);
  expect(() => developmentHostLeasedOrigins(apps, 'https://northstar.jesadakorn.com')).toThrow('DEVELOPMENT_HOST_HOLDING_ORIGIN_REQUIRED');
  expect(edgeLeasedOrigins(['https://apps-dev-erpx.jesadakorn.com'], domHoldingOrigin)).toEqual(['https://apps-dev-erpx.jesadakorn.com', domHoldingOrigin]);
  expect(edgeLeasedOrigins([domHoldingOrigin], domHoldingOrigin)).toEqual([domHoldingOrigin]);
  expect(edgeLeasedOrigins(['https://apps-dev-erpx.jesadakorn.com'])).toEqual(['https://apps-dev-erpx.jesadakorn.com']);
  expect(() => edgeLeasedOrigins(['https://apps-dev-erpx.jesadakorn.com'], 'https://northstar.jesadakorn.com')).toThrow('DEVELOPMENT_HOST_HOLDING_ORIGIN_REQUIRED');
});
it('binds leased origins to the actual apps plus the optional acme host only', () => {
  const apps = ['account', 'apps', 'learn'];
  const leased = developmentHostLeasedOrigins(apps, domHoldingOrigin);
  expect(developmentHostOriginsBound(apps, leased, domHoldingOrigin)).toBe(true);
  expect(developmentHostOriginsBound(apps, [...leased].reverse(), domHoldingOrigin)).toBe(true);
  expect(developmentHostOriginsBound(apps, leased, undefined)).toBe(false);
  expect(developmentHostOriginsBound(apps, developmentHostLeasedOrigins(apps), domHoldingOrigin)).toBe(false);
  expect(developmentHostOriginsBound(apps, [...leased, 'https://northstar.jesadakorn.com'], domHoldingOrigin)).toBe(false);
  expect(developmentHostOriginsBound(apps, [...leased, 'https://evil.example.test'], domHoldingOrigin)).toBe(false);
  expect(developmentHostOriginsBound(apps, developmentHostLeasedOrigins(apps), undefined)).toBe(true);
  expect(developmentHostOriginsBound(apps, leased, 'https://northstar.jesadakorn.com')).toBe(false);
  expect(developmentHostOriginsBound(apps, leased, null)).toBe(false);
});
const domState = { workspaceDom: true, nativeAccount: { authority: ['https://account-dev-erpx.jesadakorn.com', domHoldingOrigin] } };
it('binds a DOM lease only to saved workspaceDom state, native authority and the explicit env origin', () => {
  expect(developmentHostDomBound(domState, domHoldingOrigin, domHoldingOrigin)).toBe(true);
  expect(developmentHostDomBound({}, undefined, undefined)).toBe(true);
  expect(developmentHostDomBound({ workspaceDom: false }, undefined, undefined)).toBe(true);
});
it('rejects a forged DOM lease without saved workspaceDom state', () => {
  for (const state of [{}, { workspaceDom: false }, { nativeAccount: domState.nativeAccount }]) {
    expect(developmentHostDomBound(state, domHoldingOrigin, domHoldingOrigin), JSON.stringify(state)).toBe(false);
  }
  expect(developmentHostDomBound(domState, undefined, domHoldingOrigin)).toBe(false);
  expect(developmentHostDomBound(domState, undefined, undefined)).toBe(false);
});
it('rejects a DOM lease without native authority for the holding origin', () => {
  for (const state of [
    { workspaceDom: true },
    { workspaceDom: true, nativeAccount: null },
    { workspaceDom: true, nativeAccount: {} },
    { workspaceDom: true, nativeAccount: { authority: 'https://acme.jesadakorn.com' } },
    { workspaceDom: true, nativeAccount: { authority: ['https://account-dev-erpx.jesadakorn.com'] } },
  ]) {
    expect(developmentHostDomBound(state, domHoldingOrigin, domHoldingOrigin), JSON.stringify(state)).toBe(false);
  }
});
it('rejects a DOM lease without the exact explicit env origin and a plain lease with a stray env origin', () => {
  for (const env of [undefined, '', 'http://acme.jesadakorn.com', 'https://northstar.jesadakorn.com', `${domHoldingOrigin}/`]) {
    expect(developmentHostDomBound(domState, domHoldingOrigin, env), JSON.stringify(env)).toBe(false);
  }
  expect(developmentHostDomBound({}, undefined, domHoldingOrigin)).toBe(false);
  expect(developmentHostDomBound({}, 'https://northstar.jesadakorn.com', 'https://northstar.jesadakorn.com')).toBe(false);
  expect(developmentHostDomBound(domState, null, domHoldingOrigin)).toBe(false);
});
it('requires a validated DOM bundle and the explicit native arm in runner preflight', () => {
  const dir = mkdtempSync(join(tmpdir(), 'erpx-dom-preflight-'));
  try {
    const bundle = join(dir, 'bundle'), template = join(dir, 'native-template.json');
    expect(() => assertDevelopmentHostDomPreflight({ NODE_ENV: 'test' }), 'no env').toThrow('DOM_BUNDLE_REQUIRED');
    expect(() => assertDevelopmentHostDomPreflight({ NODE_ENV: 'test', ERPX_BROWSER_DOM_BUNDLE_DIR: 'relative/bundle' }), 'relative bundle').toThrow('DOM_BUNDLE_REQUIRED');
    expect(() => assertDevelopmentHostDomPreflight({ NODE_ENV: 'test', ERPX_BROWSER_DOM_BUNDLE_DIR: bundle }), 'missing bundle index').toThrow('DOM_BUNDLE_REQUIRED');
    mkdirSync(join(bundle, 'dom'), { recursive: true });
    writeFileSync(join(bundle, 'dom', 'index.html'), '<html>plain</html>');
    expect(() => assertDevelopmentHostDomPreflight({ NODE_ENV: 'test', ERPX_BROWSER_DOM_BUNDLE_DIR: bundle }), 'bundle without dom assets').toThrow('DOM_BUNDLE_REQUIRED');
    writeFileSync(join(bundle, 'dom', 'index.html'), '<script src="/dom/assets/index.js"></script>');
    const validBundle = { ERPX_BROWSER_DOM_BUNDLE_DIR: bundle };
    expect(() => assertDevelopmentHostDomPreflight({ ...validBundle, NODE_ENV: 'test' }), 'native arm off').toThrow('BROWSER_NATIVE_ACCOUNT_REQUIRED');
    expect(() => assertDevelopmentHostDomPreflight({ ...validBundle, NODE_ENV: 'test', ERPX_NATIVE_BROWSER_ACCOUNT: 'true' }), 'native arm not exact').toThrow('BROWSER_NATIVE_ACCOUNT_REQUIRED');
    expect(() => assertDevelopmentHostDomPreflight({ ...validBundle, NODE_ENV: 'test', ERPX_NATIVE_BROWSER_ACCOUNT: '1' }), 'template missing').toThrow('BROWSER_NATIVE_ACCOUNT_TEMPLATE_REQUIRED');
    const native = { ...validBundle, ERPX_NATIVE_BROWSER_ACCOUNT: '1' };
    expect(() => assertDevelopmentHostDomPreflight({ ...native, NODE_ENV: 'test', ERPX_NATIVE_BROWSER_ACCOUNT_TEMPLATE: join(dir, 'absent.json') }), 'template absent').toThrow('BROWSER_NATIVE_ACCOUNT_TEMPLATE_REQUIRED');
    writeFileSync(template, 'not json');
    expect(() => assertDevelopmentHostDomPreflight({ ...native, NODE_ENV: 'test', ERPX_NATIVE_BROWSER_ACCOUNT_TEMPLATE: template }), 'template malformed').toThrow('BROWSER_NATIVE_ACCOUNT_TEMPLATE_REQUIRED');
    writeFileSync(template, '{"listen":"127.0.0.1:3300"}');
    expect(() => assertDevelopmentHostDomPreflight({ ...native, NODE_ENV: 'test', ERPX_NATIVE_BROWSER_ACCOUNT_TEMPLATE: template })).not.toThrow();
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
