import { spawn, type ChildProcess } from 'node:child_process';
import { createServer, request as httpRequest, type Server } from 'node:http';
import { chmodSync, existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { Pool } from 'pg';

/**
 * Integration-only native Account SSO fixture.
 *
 * The shared development native Account API is bound to the leased clone
 * Control database, so it cannot authenticate users created in a suite's
 * disposable databases. This fixture starts the actual Rust `private-api
 * --test-config` against the exact `erpx_test_<10 hex>` databases and exposes a
 * loopback proxy. The production transport still performs every host, origin,
 * cookie and redirect check; only the database binding differs.
 */

const ACCOUNT_HOST = 'account-dev-erpx.jesadakorn.com';
const HOLDING_HOSTS: Record<string, string> = {
  h001: 'acme.jesadakorn.com',
  h002: 'northstar.jesadakorn.com',
  h003: 'erpx-internal.jesadakorn.com',
};
const HOLDING_COMPANY: Record<string, string> = { h001: 'acme-co', h002: 'northstar-co', h003: 'erpx-co' };
const PRODUCT_HOSTS = [
  ['admin', 'admin-dev-erpx.jesadakorn.com'],
  ['apps', 'apps-dev-erpx.jesadakorn.com'],
  ['assets', 'assets-dev-erpx.jesadakorn.com'],
  ['booking', 'booking-dev-erpx.jesadakorn.com'],
  ['console', 'console-dev-erpx.jesadakorn.com'],
  ['finance', 'finance-dev-erpx.jesadakorn.com'],
  ['forms', 'forms-dev-erpx.jesadakorn.com'],
  ['learn', 'learn-dev-erpx.jesadakorn.com'],
  ['legal-portal', 'legal-portal-dev-erpx.jesadakorn.com'],
  ['people', 'people-dev-erpx.jesadakorn.com'],
  ['pms', 'pms-dev-erpx.jesadakorn.com'],
  ['portal', 'portal-dev-erpx.jesadakorn.com'],
  ['pos', 'pos-dev-erpx.jesadakorn.com'],
  ['sales', 'sales-dev-erpx.jesadakorn.com'],
  ['shop', 'shop-dev-erpx.jesadakorn.com'],
  ['supply', 'supply-dev-erpx.jesadakorn.com'],
  ['support', 'support-dev-erpx.jesadakorn.com'],
] as const;

type Manifest = {
  databases: Record<string, string>;
  slots: { id: string; write: string; read: string; files: string }[];
};
type Started = { baseUrl: string; stop: () => Promise<void> };

let starting: Promise<Started> | undefined;
let proxy: Server | undefined;

const RESERVED_PORTS = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function reservedPort(port: number): boolean {
  return RESERVED_PORTS.has(port) || (port >= 3200 && port <= 3299);
}

function manifest(): Manifest {
  const path = process.env.ERPX_DATABASE_MANIFEST;
  if (!path) throw new Error('NATIVE_ACCOUNT_TEST_MANIFEST_REQUIRED');
  const value = JSON.parse(readFileSync(path, 'utf8')) as Manifest;
  const prefixes = new Set<string>();
  for (const raw of Object.values(value.databases ?? {})) {
    let url: URL;
    try {
      url = new URL(raw);
    } catch {
      throw new Error('NATIVE_ACCOUNT_TEST_MANIFEST_INVALID');
    }
    const match = /^erpx_test_([a-f0-9]{10})_(?:control|h00[1-3])(?:_read)?_db$/.exec(url.pathname.slice(1));
    if (!['postgres:', 'postgresql:'].includes(url.protocol) || url.hostname !== '127.0.0.1' || !['5432', '49152'].includes(url.port) ||
      url.username !== 'erpx_test_admin' || url.search || url.hash || !match) {
      throw new Error('NATIVE_ACCOUNT_TEST_MANIFEST_INVALID');
    }
    prefixes.add(match[1]);
  }
  if (prefixes.size !== 1) throw new Error('NATIVE_ACCOUNT_TEST_MANIFEST_INVALID');
  for (const slot of value.slots ?? []) {
    if (!HOLDING_HOSTS[slot.id] || slot.write !== `${slot.id.toUpperCase()}_DB` || slot.read !== `${slot.id.toUpperCase()}_READ_DB` ||
      slot.files !== `${slot.id.toUpperCase()}_FILES` || !value.databases[slot.write] || !value.databases[slot.read]) {
      throw new Error('NATIVE_ACCOUNT_TEST_MANIFEST_INVALID');
    }
  }
  return value;
}

async function freePort(): Promise<number> {
  for (let attempt = 0; attempt < 10; attempt++) {
    const port = await new Promise<number>((resolvePort, reject) => {
      const listener = createServer();
      listener.once('error', reject);
      listener.listen(0, '127.0.0.1', () => {
        const address = listener.address();
        const assigned = typeof address === 'object' && address ? address.port : 0;
        listener.close(error => (error ? reject(error) : resolvePort(assigned)));
      });
    });
    if (port && !reservedPort(port)) return port;
  }
  throw new Error('NATIVE_ACCOUNT_TEST_PORT_UNAVAILABLE');
}

async function waitForHealth(baseUrl: string, child: ChildProcess, stderr: () => string) {
  const deadline = Date.now() + 20_000;
  while (Date.now() < deadline) {
    if (child.exitCode !== null) {
      throw new Error(`NATIVE_ACCOUNT_TEST_SERVER_EXITED:${stderr().slice(0, 800)}`);
    }
    try {
      const response = await fetch(`${baseUrl}/api/health`, {
        headers: { host: new URL(baseUrl).host },
        redirect: 'manual',
      });
      // Any HTTP response proves the listener is up. Full-readiness 200 gates
      // on scanner/jobs/migration/billing probes that disposable suite
      // databases cannot satisfy (e.g. attachments-V2 reconciliation rows),
      // which deadlocks first-use planning against this child.
      void response;
      return;
    } catch {
      // The listener is still starting.
    }
    await new Promise(resolveWait => setTimeout(resolveWait, 100));
  }
  throw new Error(`NATIVE_ACCOUNT_TEST_SERVER_UNREADY:${stderr().slice(0, 800)}`);
}

async function seedBindings(controlUrl: string, holdings: Manifest['slots']) {
  const pool = new Pool({ connectionString: controlUrl, max: 1 });
  const deadline = Date.now() + 20_000;
  try {
    for (;;) {
      try {
        for (const slot of holdings) {
          const id = slot.id;
          await pool.query(
            `INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status)
             VALUES($1,$2,$3,$4,$5,$6,'active')
             ON CONFLICT (holding_id) DO UPDATE SET slug=excluded.slug,display_name=excluded.display_name,
               write_binding=excluded.write_binding,read_binding=excluded.read_binding,
               files_binding=excluded.files_binding,status='active'`,
            [id, id === 'h003' ? 'erpx' : id === 'h002' ? 'northstar' : 'acme', `Native test ${id}`, slot.write, slot.read, slot.files],
          );
        }
        return;
      } catch (error) {
        if (Date.now() >= deadline) throw error;
        await new Promise(resolveWait => setTimeout(resolveWait, 100));
      }
    }
  } finally {
    await pool.end();
  }
}

function attachmentOnlySelection(): boolean {
  try {
    const parsed = JSON.parse(process.env.ERPX_SELECTED_TEST_FILES ?? '[]') as unknown;
    const files = Array.isArray(parsed) ? parsed.filter((file): file is string => typeof file === 'string') : [];
    return files.length > 0 && files.every(file => file === 'tests/integration/shared.attachments/file-orphan-preservation.test.ts' || file === 'tests/integration/shared.attachments/attachments-v2.test.ts');
  } catch {
    return false;
  }
}

async function start(): Promise<Started> {
  const current = manifest();
  const holdings = current.slots.filter(slot => HOLDING_HOSTS[slot.id]);
  if (!holdings.length) throw new Error('NATIVE_ACCOUNT_TEST_HOLDING_REQUIRED');
  const controlUrl = current.databases.CONTROL_DB;
  if (!controlUrl) throw new Error('NATIVE_ACCOUNT_TEST_CONTROL_REQUIRED');
  await seedBindings(controlUrl, holdings);
  const port = await freePort();
  const temporaryRoot = process.env.ERPX_DATA_DIR ?? process.cwd();
  const path = join(temporaryRoot, `native-account-sso-${process.pid}-${port}.json`);
  const firstHolding = holdings[0].id;
  const attachmentOnly = attachmentOnlySelection();
  const preregisteredCompanies = Array.from({ length: attachmentOnly ? 0 : 256 }, () => `expense-${crypto.randomUUID()}`);
  process.env.ERPX_TEST_PREREGISTERED_COMPANIES = preregisteredCompanies.join(',');
  const configuration = {
    version: 1,
    mode: 'test',
    environment: 'development',
    transport: 'direct-loopback',
    listen: `127.0.0.1:${port}`,
    accountHost: ACCOUNT_HOST,
    requireEmailVerification: false,
    passwordWorkers: 2,
    maximumRequests: 64,
    requestTimeoutMs: 10_000,
    control: { url: controlUrl },
    holdings: holdings.map(slot => ({
      holdingId: slot.id,
      slug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
      host: HOLDING_HOSTS[slot.id],
      writeBinding: slot.write,
      readBinding: slot.read,
      filesBinding: slot.files,
      database: { url: current.databases[slot.write] },
      ...(current.databases[slot.read] ? { readDatabase: { url: current.databases[slot.read] } } : {}),
    })),
    productOrigins: PRODUCT_HOSTS.map(([key, host]) => ({ host, key, holdingId: firstHolding })),
    accountSecurityKeys: {
      current: 'native-test-current',
      keys: [
        { id: 'native-test-current', keyHex: '11'.repeat(32) },
        { id: 'native-test-previous', keyHex: '22'.repeat(32) },
      ],
    },
    accountBootstrap: true,
    // Mount the per-Holding owner routers (commerce, manufacturing, planning).
    // The assembly gates its owner-router block on at least one configured
    // finance journal read, so register the disposable Holding's fixture
    // company here; the command body/headers still carry the real company.
    financeJournalReads: holdings.map(slot => ({ holdingId: slot.id, companyId: HOLDING_COMPANY[slot.id] ?? 'acme-co' })),
    operationsCompanies: holdings.flatMap(slot => [{ holdingId: slot.id, companyId: HOLDING_COMPANY[slot.id] ?? 'acme-co' }, ...(slot.id === 'h001' ? preregisteredCompanies.map(companyId => ({ holdingId: 'h001', companyId })) : [])]),
    // Mounts the Maintenance router (incl. command-plan) on this instance;
    // without a registered company the router never mounts and every
    // Maintenance plan read 404s before reaching plan_read.
    maintenanceCompanies: holdings.map(slot => ({ holdingId: slot.id, companyId: HOLDING_COMPANY[slot.id] ?? 'acme-co' })),
  };
  writeFileSync(path, JSON.stringify(configuration, null, 2) + '\n', { mode: 0o600 });
  chmodSync(path, 0o600);
  const binary = process.env.ERPX_NATIVE_ACCOUNT_BIN ?? resolve(process.cwd(), 'target/debug/erpx-server');
  let stderr = '';
  const child = spawn(binary, ['private-api', '--test-config', path], {
    env: { ...process.env, ERPX_PROCESS_ROLE: 'app' },
    stdio: ['ignore', 'ignore', 'pipe'],
  });
  child.stderr?.on('data', chunk => {
    stderr += String(chunk);
    if (stderr.length > 16_384) stderr = stderr.slice(-16_384);
    if (process.env.ERPX_NATIVE_ACCOUNT_TEST_DEBUG === '1') console.error('NATIVE_ACCOUNT_TEST_STDERR', String(chunk).slice(0, 400));
  });
  const baseUrl = `http://127.0.0.1:${port}`;
  try {
    await waitForHealth(baseUrl, child, () => stderr);
  } catch (error) {
    child.kill('SIGTERM');
    throw error;
  }
  return {
    baseUrl,
    stop: async () => {
      child.kill('SIGTERM');
      await new Promise<void>(resolveStop => {
        if (child.exitCode !== null) return resolveStop();
        const timer = setTimeout(() => {
          child.kill('SIGKILL');
          resolveStop();
        }, 5_000);
        child.once('exit', () => {
          clearTimeout(timer);
          resolveStop();
        });
      });
    },
  };
}

async function ensureServer(): Promise<Started> {
  if (!starting) {
    starting = start().catch(error => {
      starting = undefined;
      throw error;
    });
  }
  return starting;
}

/** Use the same Account transport as signed product SSO consumers. */
export async function nativeTestSsoRequest(request: Request, action: string): Promise<Response> {
  if (!['start', 'authorize', 'callback'].includes(action) || new URL(request.url).pathname !== `/sso/${action}`) {
    return new Response(null, { status: 404 });
  }
  const { nativeAccountHttp } = await import('@erpx/identity-access-server/public/native-account-http');
  return nativeAccountHttp(request);
}

/** Native Argon2id hash for fixtures that sign in through the test API. */
export async function nativeTestPasswordHash(password: string): Promise<string> {
  const raw = process.env.ERPX_NATIVE_ACCOUNT_SESSION_CONFIG;
  if (!raw) throw new Error('NATIVE_ACCOUNT_TEST_PROXY_REQUIRED');
  const configuration = JSON.parse(raw) as { privateBaseUrl: string };
  const target = new URL('/api/v1/test/account-password-hash', configuration.privateBaseUrl);
  const result = await new Promise<{ status: number; body: string }>((resolveHash, reject) => {
    const outgoing = httpRequest(
      target,
      {
        method: 'POST',
        headers: {
          host: ACCOUNT_HOST,
          origin: `https://${ACCOUNT_HOST}`,
          'content-type': 'application/json',
        },
      },
      response => {
        let body = '';
        response.setEncoding('utf8');
        response.on('data', chunk => (body += chunk));
        response.on('end', () => resolveHash({ status: response.statusCode ?? 0, body }));
      },
    );
    outgoing.once('error', reject);
    outgoing.end(JSON.stringify({ password }));
  });
  let body: { hash?: unknown } | null = null;
  try {
    body = JSON.parse(result.body) as { hash?: unknown };
  } catch {
    body = null;
  }
  if (result.status !== 200 || typeof body?.hash !== 'string' || !body.hash.startsWith('$argon2id$v=19$')) {
    throw new Error(`NATIVE_ACCOUNT_TEST_PASSWORD_HASH_FAILED:${result.status}`);
  }
  return body.hash;
}

/** Starts the lazy proxy and publishes the exact transport configuration. */
export async function startNativeAccountSsoProxy(): Promise<void> {
  if (proxy) return;
  const port = await freePort();
  proxy = createServer((incoming, outgoing) => {
    void (async () => {
      try {
        const native = await ensureServer();
        const target = new URL(incoming.url ?? '/', native.baseUrl);
        const headers = { ...incoming.headers };
        if (target.pathname.includes('/workflow/wave3-command') || target.pathname.includes('/workflow/wave3-execute')) {
          headers['x-erpx-context-user'] ??= process.env.ERPX_TEST_CONTEXT_USER ?? 'user-1';
          headers['x-erpx-context-assignment'] ??= process.env.ERPX_TEST_CONTEXT_ASSIGNMENT ?? 'assignment-1';
        }
        // Node fetch cannot set Host, so a Holding route identifies its target
        // through Origin. Rewrite the implicit proxy host to that registered
        // host; a Host-less system/worker call keeps the loopback listener.
        if (headers.host === `127.0.0.1:${port}`) {
          const originHost = (() => { try { return new URL(String(headers.origin)).host; } catch { return undefined; } })();
          headers.host = originHost ?? new URL(native.baseUrl).host;
        }
        // The expense fixture keeps the historical 'test' Holding slug; the
        // native routes are registered under the manifest slug for h001.
        if (target.pathname.startsWith('/api/v1/holdings/test/') && headers.host === HOLDING_HOSTS.h001) {
          target.pathname = target.pathname.replace('/api/v1/holdings/test/', '/api/v1/holdings/acme/');
        }
        // Portal attachment commands arrive from a product host with the
        // fixture Holding slug; the native route registers the manifest slug.
        if (target.pathname.startsWith('/api/customer-portal/test/')) {
          target.pathname = target.pathname.replace('/api/customer-portal/test/', '/api/customer-portal/acme/');
        }
        // Legal portal list/quick-access arrive from a product host with the
        // fixture Holding slug; the native route registers the manifest slug.
        // The bare list path has no trailing suffix to anchor on.
        if (target.pathname === '/api/legal-portal/test' || target.pathname.startsWith('/api/legal-portal/test/')) {
          target.pathname = target.pathname.replace('/api/legal-portal/test', '/api/legal-portal/acme');
        }
        if (PRODUCT_HOSTS.some(([, host]) => host === headers.host) && target.pathname.startsWith('/api/legal-portal/')) {
          headers.host = HOLDING_HOSTS.h001;
        }
        // Product hosts reach Holding-scoped owner routes with the product Host;
        // the fixture maps every product to the first Holding.
        if (PRODUCT_HOSTS.some(([, host]) => host === headers.host) && target.pathname.startsWith('/api/v1/holdings/')) {
          headers.host = HOLDING_HOSTS.h001;
        }
        const upstream = httpRequest(
          target,
          { method: incoming.method, headers },
          response => {
            outgoing.writeHead(response.statusCode ?? 502, response.headers);
            response.pipe(outgoing);
          },
        );
        upstream.once('error', () => {
          if (!outgoing.headersSent) outgoing.writeHead(503, { 'content-type': 'application/json' });
          outgoing.end(JSON.stringify({ error: { code: 'NATIVE_ACCOUNT_TEST_UNAVAILABLE', message: 'The native test Account API is unavailable.' } }));
        });
        incoming.pipe(upstream);
      } catch (error) {
        if (process.env.ERPX_NATIVE_ACCOUNT_TEST_DEBUG === '1') console.error('NATIVE_ACCOUNT_TEST_PROXY_ERROR', error instanceof Error ? error.message : String(error));
        if (!outgoing.headersSent) outgoing.writeHead(503, { 'content-type': 'application/json' });
        outgoing.end(JSON.stringify({ error: { code: 'NATIVE_ACCOUNT_TEST_UNAVAILABLE', message: error instanceof Error ? error.message : 'unavailable' } }));
      }
    })();
  });
  await new Promise<void>((resolveListen, reject) => {
    proxy!.once('error', reject);
    proxy!.listen(port, '127.0.0.1', () => resolveListen());
  });
  const proxyBaseUrl = `http://127.0.0.1:${port}`;
  if (reservedPort(port)) throw new Error('NATIVE_ACCOUNT_TEST_RESERVED_PORT');
  const holdings = manifest().slots.filter(slot => HOLDING_HOSTS[slot.id]);
  const holdingOrigins = [
    ...holdings.map(slot => `https://${HOLDING_HOSTS[slot.id]}`),
    ...PRODUCT_HOSTS.map(([, host]) => `https://${host}`),
  ];
  process.env.ERPX_NATIVE_IDENTITY_CONTROL_READ_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    origin: `https://${HOLDING_HOSTS.h001}`,
    timeoutMs: 10_000,
    holdings: [{ holdingSlug: 'acme' }],
  });
  process.env.ERPX_NATIVE_ACCOUNT_SESSION_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    accountOrigin: `https://${ACCOUNT_HOST}`,
    holdingOrigins,
    timeoutMs: 10_000,
  });
  process.env.ERPX_NATIVE_FIELD_SERVICE_WORKSPACE_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    holdings: holdings.map(slot => ({
      holdingId: slot.id,
      holdingSlug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
      origin: `https://${HOLDING_HOSTS[slot.id]}`,
    })),
    products: PRODUCT_HOSTS.map(([, host]) => ({ origin: `https://${host}`, holdingId: holdings[0].id })),
  });
  const first = holdings[0];
  const firstSlug = first.id === 'h003' ? 'erpx' : first.id === 'h002' ? 'northstar' : 'acme';
  const firstOrigin = `https://${HOLDING_HOSTS[first.id]}`;
  const ownerWrite = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    host: HOLDING_HOSTS[first.id],
    holdingSlug: firstSlug,
    origin: firstOrigin,
    timeoutMs: 10_000,
  });
  process.env.ERPX_NATIVE_COMMERCE_WAVE2_CONFIG = ownerWrite;
  process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG = ownerWrite;
  process.env.ERPX_NATIVE_COMMERCIAL_WAVE2_CONFIG = ownerWrite;
  process.env.ERPX_NATIVE_COMMERCIAL_OWNER_WRITE_CONFIG = ownerWrite;
  process.env.ERPX_NATIVE_MANUFACTURING_OWNER_WRITE_CONFIG = ownerWrite;
  // Assets attachment descriptor read (native-assets-read.ts): both keys
  // absent fail closed 503 before any fetch; publish the proxy loopback.
  const assetsReadConfig = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    holdings: holdings.map(slot => ({
      origin: `https://${HOLDING_HOSTS[slot.id]}`,
      holdingSlug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
      holdingId: slot.id,
    })),
  });
  process.env.ERPX_NATIVE_ASSETS_CONFIG = assetsReadConfig;
  process.env.ERPX_NATIVE_ASSETS_READ_CONFIG = assetsReadConfig;
  // Legal read-plan transport (native-legal-read bridge): same loopback
  // publication shape as assets; both keys absent fail closed pre-fetch.
  process.env.ERPX_NATIVE_LEGAL_CONFIG = assetsReadConfig;
  process.env.ERPX_NATIVE_LEGAL_READ_CONFIG = assetsReadConfig;
  // Work owner-write transport (native-owner-write.ts): without this
  // publication the ambient .env.local dev-PDA config (127.0.0.1:3197)
  // wins, so calendar command receipts land in the dev database while
  // replay reads the leased test database (layer 11, N418).
  process.env.ERPX_NATIVE_WORK_PROJECTION_OWNER_WRITE_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    holdingSlug: firstSlug,
    holdingId: first.id,
    origin: firstOrigin,
    timeoutMs: 10_000,
  });
  // Benefits owner-read transport (native-benefit-read.ts): without this
  // publication the ambient .env.local key uses the retired
  // ERPX_NATIVE_BENEFITS_CONFIG name, so the bridge stays unconfigured
  // in this harness (BENEFIT_OWNER_READ_UNAVAILABLE, N432 census).
  process.env.ERPX_NATIVE_BENEFITS_OWNER_READ_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    host: HOLDING_HOSTS[first.id],
    holdingSlug: firstSlug,
    origin: firstOrigin,
    timeoutMs: 10_000,
  });
  // Learning owner-read transport (record-purchases.ts): same singular
  // primary-Holding shape as Benefits above; without this publication
  // enforced collab reads fail closed on missing config in this harness.
  process.env.ERPX_NATIVE_LEARNING_OWNER_READ_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    host: HOLDING_HOSTS[first.id],
    holdingSlug: firstSlug,
    origin: firstOrigin,
    timeoutMs: 10_000,
  });
  // Operations command-plan reads (native-operations-read.ts): without this
  // publication the ambient .env.local dev-PDA config (127.0.0.1:3197) wins,
  // so staff-people reads 404 on the shared PDA while the leased suite
  // database holds the engagements (suite 13, N419).
  process.env.ERPX_NATIVE_OPERATIONS_READ_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    holdings: [{ origin: firstOrigin, holdingSlug: firstSlug, holdingId: first.id, companyId: 'acme-co' }],
  });
  // Wave-3 Manufacturing accounting-profile transport (native-manufacturing-wave3.ts):
  // baseUrl/host/origin shape, replacing the retired TS accounting-profile client.
  process.env.ERPX_NATIVE_MANUFACTURING_WAVE3_CONFIG = JSON.stringify({
    baseUrl: proxyBaseUrl,
    host: HOLDING_HOSTS[first.id],
    origin: firstOrigin,
    timeoutMs: 10_000,
  });
  // Manufacturing read-plan transport (native-manufacturing-read.ts): without
  // this publication the bridge stays unconfigured in this harness and
  // MANUFACTURING_NATIVE_READ_UNAVAILABLE masks the expected
  // ATTACHMENT_TARGET_CHANGED probe in suite 06 (N404 census, 12 titles).
  process.env.ERPX_NATIVE_MANUFACTURING_READ_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    holdings: [{ origin: firstOrigin, holdingSlug: firstSlug, holdingId: first.id }],
  });
  process.env.ERPX_NATIVE_FINANCE_COMPANY_MONEY_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
  });
  // The Account profile read is native-only: `account-profile-native` fails
  // closed with 503 unless this loopback transport is published, so the
  // profile/preferences routes that the fixture exercises resolve the mounted
  // `account_profile_read_router` on the exact registered Holding Host.
  process.env.ERPX_NATIVE_ACCOUNT_PROFILE_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    host: HOLDING_HOSTS[first.id],
    holdingSlug: firstSlug,
    timeoutMs: 10_000,
  });
  process.env.ERPX_NATIVE_PROVIDER_CONTEXT_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    host: HOLDING_HOSTS[first.id],
    holdingSlug: firstSlug,
    timeoutMs: 10_000,
  });
  // The Account profile/preferences writers run through the native identity
  // owner-write router; without this transport `nativePrepare` fails closed
  // with 503 on every retained command call site.
  process.env.ERPX_NATIVE_IDENTITY_WRITE_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    holdings: holdings.map(slot => ({
      host: HOLDING_HOSTS[slot.id],
      holdingSlug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
      origin: `https://${HOLDING_HOSTS[slot.id]}`,
      companyId: HOLDING_COMPANY[slot.id] ?? 'acme-co',
      holdingId: slot.id,
    })),
  });
  // The Organization owner-write company router is the only native path for a
  // product-company read. Without this transport `productCompany` keeps the
  // development service from the ambient environment, which has no target for
  // the Company this fixture creates at runtime and answers 404.
  // The expense fixture actor carries holdingSlug 'test' for h001; the
  // Organization command client selects by (holdingId, holdingSlug), so
  // register the fixture slug beside the manifest slug (the proxy rewrites
  // /holdings/test/ to the manifest slug for the h001 Host).
  process.env.ERPX_NATIVE_ORGANIZATION_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    holdings: [
      ...holdings.map(slot => ({
        holdingId: slot.id,
        holdingSlug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
        origin: `https://${HOLDING_HOSTS[slot.id]}`,
      })),
      ...holdings.filter(slot => slot.id === 'h001').map(slot => ({
        holdingId: slot.id,
        holdingSlug: 'test',
        origin: `https://${HOLDING_HOSTS[slot.id]}`,
      })),
    ],
  });
  process.env.ERPX_NATIVE_FILES_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    holdings: holdings.map(slot => ({
      holdingId: slot.id,
      holdingSlug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
      origin: `https://${HOLDING_HOSTS[slot.id]}`,
      companyId: HOLDING_COMPANY[slot.id] ?? 'acme-co',
      systemUserId: 'system:attachment-reconciliation',
      systemAssignmentId: 'system:attachment-reconciliation',
    })),
  });
  // The Position GPO transport (native-position-gpo) reads
  // ERPX_NATIVE_IDENTITY_ACCESS_CONFIG by holdingId. Without this publication
  // the ambient .env.local value wins and the overview GET goes to the
  // development PDA on 3197, which answers 404 for the test Holding. The GPO
  // holdings validator requires unique origin hosts, so unlike the
  // Organization config above there is no second 'test'-slug h001 entry; the
  // manifest slug (acme) is what the test PDA registers for h001.
  process.env.ERPX_NATIVE_IDENTITY_ACCESS_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    holdings: holdings.map(slot => ({
      holdingId: slot.id,
      holdingSlug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
      origin: `https://${HOLDING_HOSTS[slot.id]}`,
    })),
  });
  process.env.ERPX_NATIVE_INVENTORY_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    holdings: holdings.map(slot => ({
      holdingId: slot.id,
      holdingSlug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
      origin: `https://${HOLDING_HOSTS[slot.id]}`,
      companyId: 'acme-co',
    })),
  });
  process.env.ERPX_NATIVE_COLLABORATION_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    holdings: [
      ...holdings.map(slot => ({
        origin: `https://${HOLDING_HOSTS[slot.id]}`,
        holdingSlug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
        holdingId: slot.id,
      })),
      // The expense fixture keeps the historical 'test' Holding slug while the
      // native routes are registered under the manifest slug for h001.
      { origin: `https://${HOLDING_HOSTS.h001}`, holdingSlug: 'test', holdingId: 'h001' },
    ],
  });
  // Legal runtime-mutation dispatch (native-legal-mutation.ts): the
  // messaging upload rollback cleanup asserts through the native
  // `legal-destruction-dispatch` binary, which fails closed
  // (LEGAL_RUNTIME_MUTATION_DISPATCH_UNAVAILABLE) without this private
  // runtime config, so newly written quarantine objects are never
  // deleted. Publish a leased-database config beside the proxy configs;
  // skip publication when the dispatch binary or document tools are
  // absent so the fail-closed behavior is unchanged there.
  {
    const databases = manifest().databases;
    const root = resolve(process.env.ERPX_DATA_DIR ?? process.cwd());
    const bin = resolve(process.env.ERPX_NATIVE_ACCOUNT_BIN ?? join(process.cwd(), 'target/debug/erpx-server'));
    const tools = {
      pdftotext: process.env.ERPX_PDFTOTEXT_BIN ?? '/opt/homebrew/bin/pdftotext',
      pdfinfo: process.env.ERPX_PDFINFO_BIN ?? '/opt/homebrew/bin/pdfinfo',
      pdftoppm: process.env.ERPX_PDFTOPPM_BIN ?? '/opt/homebrew/bin/pdftoppm',
      tesseract: process.env.ERPX_TESSERACT_BIN ?? '/opt/homebrew/bin/tesseract',
      tessdata: process.env.ERPX_TESSDATA_DIR ?? '/opt/homebrew/share/tessdata',
      languages: 'eng',
    };
    const legalHoldings = holdings.filter(slot => databases[slot.write]);
    if (databases.CONTROL_DB && legalHoldings.length === holdings.length && existsSync(bin) &&
      Object.values(tools).every((value, index) => index === 5 || existsSync(value)) &&
      existsSync(join(tools.tessdata, 'eng.traineddata'))) {
      const legalPath = join(root, `native-legal-runtime-${process.pid}.json`);
      writeFileSync(legalPath, JSON.stringify({
        version: 1,
        mode: 'runtime',
        environment: 'development',
        accountHost: ACCOUNT_HOST,
        commercialMode: 'enforced',
        controlDatabaseUrl: databases.CONTROL_DB,
        temporaryRoot: root,
        documentBinary: process.execPath,
        pdfBinary: null,
        tools,
        holdings: legalHoldings.map(slot => ({
          holdingId: slot.id,
          slug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
          host: HOLDING_HOSTS[slot.id],
          companyId: HOLDING_COMPANY[slot.id] ?? 'acme-co',
          databaseUrl: databases[slot.write],
          filesRoot: root,
          writeBinding: slot.write,
          readBinding: slot.read,
          filesBinding: slot.files,
        })),
      }) + '\n', { mode: 0o600 });
      chmodSync(legalPath, 0o600);
      process.env.ERPX_LEGAL_DESTRUCTION_RUNTIME_CONFIG = legalPath;
      process.env.ERPX_LEGAL_DESTRUCTION_DISPATCH_BIN = bin;
    }
  }
  // Maintenance plan reads (finance-record-sources.ts target()): without this
  // publication the ambient .env.local config (registered acme/northstar
  // slugs against the dev PDA) wins and the fixture 'test' slug never
  // resolves. The proxy rewrites /holdings/test/ to the manifest slug for
  // the h001 Host, so the plan fetch lands on the registered route.
  process.env.ERPX_NATIVE_MAINTENANCE_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    holdings: [
      ...holdings.map(slot => ({
        origin: `https://${HOLDING_HOSTS[slot.id]}`,
        holdingSlug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
        holdingId: slot.id,
      })),
      { origin: `https://${HOLDING_HOSTS.h001}`, holdingSlug: 'test', holdingId: 'h001' },
    ],
  });
  process.env.ERPX_NATIVE_WORKFLOW_WAVE3_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    systemHoldingId: first.id,
    holdings: holdings.map(slot => ({
      holdingId: slot.id,
      holdingSlug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
      origin: `https://${HOLDING_HOSTS[slot.id]}`,
    })),
    // The Legal command transport is owner-owned and is not published anywhere
    // else in the test harness; without it every legal.* lane fails closed with
    // NATIVE_LEGAL_COMMAND_UNAVAILABLE before any behavioural assertion runs.
  });
  process.env.ERPX_NATIVE_LEGAL_COMMAND_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    holdings: holdings.map(slot => ({
      holdingId: slot.id,
      holdingSlug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
      origin: `https://${HOLDING_HOSTS[slot.id]}`,
      companyId: 'acme-co',
    })),
  });
  // The Legal portal list/quick-access bridge resolves the incoming Host
  // and fixture 'test' slug against this envelope; the proxy above rewrites
  // both to the manifest Holding host/slug the native router registers.
  process.env.ERPX_NATIVE_LEGAL_PORTAL_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    holdings: [
      ...holdings.map(slot => ({
        origin: `https://${HOLDING_HOSTS[slot.id]}`,
        holdingSlug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
        holdingId: slot.id,
      })),
      ...PRODUCT_HOSTS.map(([, host]) => ({
        origin: `https://${host}`,
        holdingSlug: 'test',
        holdingId: 'h001',
      })),
    ],
  });
  process.env.ERPX_NATIVE_FINANCE_OWNER_WRITE_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    holdings: holdings.map(slot => ({
      holdingId: slot.id,
      holdingSlug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
      origin: `https://${HOLDING_HOSTS[slot.id]}`,
    })),
  });
  // Customer Authority wf3a13 plans its fixed statement in Rust; the caller
  // executes it on the fixture Holding unit. Publish the plan-only transport so
  // the actual Portal projection/evidence calls do not fail closed.
  process.env.ERPX_NATIVE_CUSTOMER_AUTHORITY_WAVE3_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    systemCompanyId: 'acme-co',
    holdings: holdings.map(slot => ({
      holdingId: slot.id,
      holdingSlug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
      origin: `https://${HOLDING_HOSTS[slot.id]}`,
    })),
  });
  process.env.ERPX_NATIVE_CUSTOMER_360_READ_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    portalHoldingSlug: firstSlug,
    holdings: holdings.map(slot => ({
      holdingId: slot.id,
      holdingSlug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
      origin: `https://${HOLDING_HOSTS[slot.id]}`,
      companyId: 'acme-co',
    })),
  });
  process.env.ERPX_NATIVE_CUSTOMER_AUTHORITY_READ_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    portalHoldingSlug: firstSlug,
    holdings: holdings.map(slot => ({
      holdingSlug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
      origin: `https://${HOLDING_HOSTS[slot.id]}`,
      companyId: 'acme-co',
    })),
  });
  process.env.ERPX_NATIVE_CUSTOMER_PORTAL_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    host: HOLDING_HOSTS[first.id],
    holdingSlug: firstSlug,
    timeoutMs: 10_000,
  });
  process.env.ERPX_NATIVE_SUPPORT_READ_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    production: false,
    holdings: holdings.map(slot => ({
      origin: `https://${HOLDING_HOSTS[slot.id]}`,
      holdingSlug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
      holdingId: slot.id,
    })),
  });
  process.env.ERPX_NATIVE_SUPPORT_PLAN_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    holdings: holdings.map(slot => ({
      origin: `https://${HOLDING_HOSTS[slot.id]}`,
      holdingSlug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
      holdingId: slot.id,
      companyId: 'acme-co',
    })),
  });
  process.env.ERPX_NATIVE_PEOPLE_PAYROLL_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    holdings: holdings.map(slot => ({
      origin: `https://${HOLDING_HOSTS[slot.id]}`,
      holdingSlug: slot.id === 'h001' ? 'test' : slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
      holdingId: slot.id,
      companyId: 'acme-co',
    })),
  });
  // Lane-7 authority/clock reads fail closed without this rewrite: the
  // ambient config points at the live PDA and maps only 'acme-co', so the
  // companyId target path never matches a leased fixture company. The
  // expense fixture actor carries holdingSlug 'test' for h001 (the proxy
  // rewrites /holdings/test/ to the manifest slug); pass the actor through
  // at the lane-7 call sites so selection matches on (holdingId, slug).
  process.env.ERPX_NATIVE_PEOPLE_PAYROLL_LANE7_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    holdings: holdings.map(slot => ({
      origin: `https://${HOLDING_HOSTS[slot.id]}`,
      host: HOLDING_HOSTS[slot.id],
      holdingSlug: slot.id === 'h001' ? 'test' : slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
      holdingId: slot.id,
      companyId: 'acme-co',
    })),
  });
  // Person-identity lane-11 reads fail closed without this publication:
  // the ambient config targets the live PDA holdings, so leased fixture
  // companies never resolve. Fixture actors carry holdingSlug 'test' for
  // h001 (the proxy rewrites /holdings/test/ to the manifest slug); entries
  // carry no company pin because fixture companies are ephemeral, and the
  // actor-threaded call sites select on (holdingId, slug).
  process.env.ERPX_NATIVE_IDENTITY_ACCESS_LANE_11_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    holdings: [
      ...holdings.map(slot => ({
        origin: `https://${HOLDING_HOSTS[slot.id]}`,
        host: HOLDING_HOSTS[slot.id],
        holdingSlug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
        holdingId: slot.id,
      })),
      { origin: `https://${HOLDING_HOSTS.h001}`, host: HOLDING_HOSTS.h001, holdingSlug: 'test', holdingId: 'h001' },
    ],
  });
  // Records detail transport (native-employee-request-detail/client.ts):
  // without this publication the client fails closed 503 before any fetch
  // and the ambient .env.local value points at the live dev PDA. The
  // expense fixture actor carries holdingSlug 'test' for h001 (the proxy
  // rewrites /holdings/test/ to the manifest slug), so publish that slug
  // as ERPX_NATIVE_PEOPLE_PAYROLL_CONFIG does above. companyId is the PDA
  // registered company; after the N488 read relax the header company
  // selects the Rust scope and this value is only the holdings-table key.
  process.env.ERPX_NATIVE_RECORDS_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    holdings: holdings.map(slot => ({
      origin: `https://${HOLDING_HOSTS[slot.id]}`,
      holdingSlug: slot.id === 'h001' ? 'test' : slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
      holdingId: slot.id,
      companyId: 'acme-co',
    })),
  });
  // Migration lock/coverage planning is native-only; publish the loopback
  // proxy so disposable suite databases never depend on the live PDA.
  // Register the fixture 'test' slug for h001 beside the manifest slug,
  // as the sibling owner configs do; the proxy rewrites /holdings/test/
  // to the manifest slug for the h001 Host.
  process.env.ERPX_NATIVE_RUNTIME_CONTROL_PLANE_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    holdings: [
      ...holdings.map(slot => ({
        origin: `https://${HOLDING_HOSTS[slot.id]}`,
        holdingSlug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
        holdingId: slot.id,
      })),
      ...holdings.filter(slot => slot.id === 'h001').map(slot => ({
        origin: `https://${HOLDING_HOSTS[slot.id]}`,
        holdingSlug: 'test',
        holdingId: slot.id,
      })),
    ],
  });
  // Portal attachment commands/reads/content resolve the incoming Host against
  // this envelope. Product hosts share the first Holding in the fixture.
  const attachmentHoldings = [
    ...holdings.map(slot => ({
      origin: `https://${HOLDING_HOSTS[slot.id]}`,
      holdingSlug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
      holdingId: slot.id,
    })),
    ...PRODUCT_HOSTS.map(([, host]) => ({
      origin: `https://${host}`,
      holdingSlug: 'acme',
      holdingId: 'h001',
    })),
  ];
  for (const name of [
    'ERPX_NATIVE_ATTACHMENT_READ_CONFIG',
    'ERPX_NATIVE_ATTACHMENT_COMMAND_CONFIG',
    'ERPX_NATIVE_ATTACHMENT_CONTENT_CONFIG',
    'ERPX_NATIVE_SUPPORT_ATTACHMENT_CONFIG',
  ]) {
    process.env[name] = JSON.stringify({
      privateBaseUrl: proxyBaseUrl,
      timeoutMs: 10_000,
      holdings: attachmentHoldings,
    });
  }
  process.env.ERPX_NATIVE_PRIVATE_FILE_DENIAL_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    holdings: holdings.map(slot => ({
      origin: `https://${HOLDING_HOSTS[slot.id]}`,
      holdingId: slot.id,
      holdingSlug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
    })),
  });
  // Sales follow-up reads: the native follow-ups client fails closed 503
  // without ERPX_NATIVE_SALES_FOLLOWUPS_CONFIG, and the read-execute pool
  // bridge behind followup-work and the summaries oracle needs the
  // documents config on this proxy instead of any ambient dev-PDA value.
  // Fixture actors carry slug 'test' for h001 (the proxy rewrites the path
  // to acme); the follow-ups client allows one slug per origin host, so the
  // h001 entry registers as 'test' while the documents entry keeps acme.
  process.env.ERPX_NATIVE_SALES_FOLLOWUPS_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    holdings: holdings.map(slot => ({
      origin: `https://${HOLDING_HOSTS[slot.id]}`,
      holdingSlug: slot.id === 'h001' ? 'test' : slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
      holdingId: slot.id,
    })),
  });
  process.env.ERPX_NATIVE_SALES_DOCUMENTS_CONFIG = JSON.stringify({
    privateBaseUrl: proxyBaseUrl,
    timeoutMs: 10_000,
    holdings: holdings.map(slot => ({
      origin: `https://${HOLDING_HOSTS[slot.id]}`,
      holdingSlug: slot.id === 'h003' ? 'erpx' : slot.id === 'h002' ? 'northstar' : 'acme',
      holdingId: slot.id,
    })),
  });
}

/** Stops the proxy and the native test API. Safe to call repeatedly. */
export async function stopNativeAccountSsoProxy(): Promise<void> {
  if (proxy) {
    const current = proxy;
    proxy = undefined;
    await new Promise<void>(resolveClose => current.close(() => resolveClose()));
  }
  if (starting) {
    try {
      const current = await starting.catch(() => undefined);
      await current?.stop();
    } finally {
      starting = undefined;
    }
  }
}
