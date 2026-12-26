import { spawn, type ChildProcess } from 'node:child_process';
import { chmodSync, readFileSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { Client } from 'pg';

type Manifest = { databases: Record<string, string>; slots: { id: string; write: string; read: string; files: string }[] };
type Mode = 'disabled' | 'enforced';
const HOST = 'acme.jesadakorn.com';
const ORIGIN = `https://${HOST}`;
const ACCOUNT_HOST = 'account-dev-erpx.jesadakorn.com';
const HOLDING_HOSTS: Record<string, { slug: string; host: string }> = {
  h001: { slug: 'test', host: HOST },
};

function manifest(): Manifest {
  const path = process.env.ERPX_DATABASE_MANIFEST;
  if (!path) throw new Error('NATIVE_PEOPLE_PAYROLL_TEST_MANIFEST_REQUIRED');
  return JSON.parse(readFileSync(path, 'utf8')) as Manifest;
}

const reserved = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
function freePort(): Promise<number> {
  return new Promise((resolvePort, reject) => {
    const l = createServer(); l.once('error', reject);
    l.listen(0, '127.0.0.1', () => {
      const a = l.address(); const p = typeof a === 'object' && a ? a.port : 0;
      l.close(e => {
        if (e) return reject(e);
        if (reserved.has(p) || (p >= 3200 && p <= 3299)) return resolvePort(freePort());
        resolvePort(p);
      });
    });
  });
}

async function waitForHealth(baseUrl: string, child: ChildProcess, stderr: () => string) {
  const deadline = Date.now() + 30_000;
  while (Date.now() < deadline) {
    if (child.exitCode !== null) throw new Error(`NATIVE_PEOPLE_PAYROLL_EXITED:${stderr().slice(0, 800)}`);
    try { if ((await fetch(`${baseUrl}/api/health`, { headers: { host: new URL(baseUrl).host } })).status === 200) return; } catch {}
    await new Promise(r => setTimeout(r, 100));
  }
  throw new Error(`NATIVE_PEOPLE_PAYROLL_UNREADY:${stderr().slice(0, 800)}`);
}

export type StartedPeoplePayroll = { baseUrl: string; stop: () => Promise<void> };
let companies = new Set<string>();
let active: Mode = 'disabled';
const servers = new Map<Mode, StartedPeoplePayroll>();

/** Browser actor commands must target the actor's own Company even when one
 * Holding serves several Companies in a leased test database. */
export function peoplePayrollConfig(baseUrl: string, ids: string | readonly string[]): string {
  const list = typeof ids === 'string' ? [ids] : ids;
  const holdings = list.map(companyId => ({ origin: ORIGIN, holdingSlug: 'test', holdingId: 'h001', companyId }));
  return JSON.stringify({ privateBaseUrl: baseUrl, timeoutMs: 10_000, holdings });
}

function applyNativeEnv(baseUrl: string) {
  const ids = [...companies];
  process.env.ERPX_NATIVE_PEOPLE_PAYROLL_CONFIG = peoplePayrollConfig(baseUrl, ids);
  process.env.ERPX_NATIVE_WORKFLOW_WAVE3_CONFIG = JSON.stringify({ privateBaseUrl: baseUrl, timeoutMs: 10_000, systemHoldingId: 'h001', holdings: [{ origin: ORIGIN, holdingSlug: 'test', holdingId: 'h001' }] });
  process.env.ERPX_NATIVE_WORKFLOW_COMMAND_CONFIG = JSON.stringify({
    privateBaseUrl: baseUrl, timeoutMs: 10_000, holdingId: 'h001', holdingSlug: 'test', origin: ORIGIN,
  });
  process.env.ERPX_NATIVE_ORGANIZATION_CONFIG = JSON.stringify({
    privateBaseUrl: baseUrl, timeoutMs: 10_000,
    holdings: ids.map(companyId => ({ origin: ORIGIN, holdingSlug: 'test', holdingId: 'h001', companyId })),
  });
  process.env.ERPX_NATIVE_COLLABORATION_CONFIG = JSON.stringify({
    privateBaseUrl: baseUrl, timeoutMs: 10_000,
    holdings: [{ origin: ORIGIN, holdingSlug: 'test', holdingId: 'h001' }],
  });
  process.env.ERPX_NATIVE_COMMERCIAL_WAVE2_CONFIG = JSON.stringify({
    privateBaseUrl: baseUrl, host: HOST, holdingSlug: 'test', origin: ORIGIN, timeoutMs: 10_000,
  });
  process.env.ERPX_NATIVE_COMMERCIAL_OWNER_WRITE_CONFIG = JSON.stringify({
    privateBaseUrl: baseUrl, host: HOST, holdingSlug: 'test', origin: ORIGIN, timeoutMs: 10_000,
  });
  process.env.ERPX_NATIVE_COMMERCIAL_OWNER_READ_CONFIG = JSON.stringify({
    privateBaseUrl: baseUrl, timeoutMs: 10_000,
    holdings: [{ origin: ORIGIN, holdingSlug: 'test' }],
  });
  process.env.ERPX_NATIVE_BENEFITS_LANE32_CONFIG = JSON.stringify({
    privateBaseUrl: baseUrl, host: HOST, holdingSlug: 'test', origin: ORIGIN, timeoutMs: 10_000, companyId: ids[0],
  });
  process.env.ERPX_NATIVE_IDENTITY_ACCESS_LANE_11_CONFIG = JSON.stringify({
    privateBaseUrl: baseUrl, timeoutMs: 10_000,
    holdings: [{ origin: ORIGIN, host: HOST, holdingId: 'h001', holdingSlug: 'test', companyId: ids }],
  });
  process.env.ERPX_NATIVE_FILES_CONFIG = JSON.stringify({
    privateBaseUrl: baseUrl, timeoutMs: 10_000,
    holdings: ids.map(companyId => ({ origin: ORIGIN, host: HOST, holdingId: 'h001', holdingSlug: 'test', companyId, systemUserId: 'system:attachment-reconciliation', systemAssignmentId: 'system:attachment-reconciliation' })),
  });
  process.env.ERPX_NATIVE_LANE_12_CONFIG = JSON.stringify({
    privateBaseUrl: baseUrl, timeoutMs: 10_000,
    holdings: [{ origin: ORIGIN, host: HOST, holdingId: 'h001', holdingSlug: 'test', companyId: 'platform' }],
  });
  process.env.ERPX_NATIVE_PEOPLE_PAYROLL_LANE7_CONFIG = JSON.stringify({
    privateBaseUrl: baseUrl, timeoutMs: 10_000,
    holdings: [{ origin: ORIGIN, host: HOST, holdingId: 'h001', holdingSlug: 'test', companyId: ids[0] }],
  });
  process.env.ERPX_NATIVE_LEAVE_CALENDAR_API = baseUrl;
  process.env.ERPX_NATIVE_PEOPLE_DIRECTORY_API = baseUrl;
}

async function start(mode: Mode): Promise<StartedPeoplePayroll> {
  const current = manifest();
  const control = current.databases.CONTROL_DB;
  if (!control) throw new Error('NATIVE_PEOPLE_PAYROLL_DATABASE_REQUIRED');
  const all = current.slots.filter(s => s.id === 'h001' && current.databases[s.write] && current.databases[s.read]);
  const holdings = all.map(s => ({
    holdingId: s.id, slug: HOLDING_HOSTS[s.id]!.slug, host: HOLDING_HOSTS[s.id]!.host,
    writeBinding: s.write, readBinding: s.read, filesBinding: s.files,
    database: { url: current.databases[s.write]! }, readDatabase: { url: current.databases[s.read]! },
  }));
  const authority = new Client({ connectionString: control });
  await authority.connect();
  try {
    for (const h of holdings) await authority.query(
      `INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status)
       VALUES($1,$2,$3,$4,$5,$6,'active')
       ON CONFLICT (holding_id) DO UPDATE SET slug=excluded.slug,display_name=excluded.display_name,
         write_binding=excluded.write_binding,read_binding=excluded.read_binding,files_binding=excluded.files_binding,status='active'`,
      [h.holdingId, h.slug, `Native test ${h.holdingId}`, h.writeBinding, h.readBinding, h.filesBinding]);
  } finally { await authority.end(); }
  const port = await freePort();
  const root = process.env.ERPX_DATA_DIR ?? process.cwd();
  const path = join(root, `native-people-payroll-${mode}-${process.pid}-${port}.json`);
  const configuration = {
    version: 1, mode: 'test', environment: 'development', transport: 'direct-loopback', listen: `127.0.0.1:${port}`,
    accountHost: ACCOUNT_HOST, requireEmailVerification: false, passwordWorkers: 1, maximumRequests: 64, requestTimeoutMs: 10_000,
    control: { url: control }, holdings,
    productOrigins: [],
    financeJournalReads: all.flatMap(s => [{ holdingId: s.id, companyId: [...companies][0]! }]),
    operationsCompanies: all.flatMap(s => [{ holdingId: s.id, companyId: [...companies][0]! }]),
    accountSecurityKeys: { current: 'native-people-payroll-current', keys: [{ id: 'native-people-payroll-current', keyHex: '33'.repeat(32) }, { id: 'native-people-payroll-previous', keyHex: '44'.repeat(32) }] },
    accountBootstrap: true,
  };
  writeFileSync(path, JSON.stringify(configuration, null, 2) + '\n', { mode: 0o600 }); chmodSync(path, 0o600);
  const binary = process.env.ERPX_NATIVE_ACCOUNT_BIN ?? join(process.cwd(), 'target/debug/erpx-server');
  let stderr = '';
  const child = spawn(binary, ['private-api', '--test-config', path], {
    env: { ...process.env, ERPX_ENVIRONMENT: 'local', ERPX_PROCESS_ROLE: 'app', ERPX_PEOPLE_PACKAGE_ENFORCEMENT: mode },
    stdio: ['ignore', 'ignore', 'pipe'],
  });
  child.stderr.on('data', d => { stderr += String(d); if (stderr.length > 16_384) stderr = stderr.slice(-16_384); });
  const baseUrl = `http://127.0.0.1:${port}`;
  await waitForHealth(baseUrl, child, () => stderr);
  return {
    baseUrl,
    stop: async () => {
      child.kill('SIGTERM');
      await new Promise<void>(resolve => { if (child.exitCode !== null) return resolve(); const t = setTimeout(() => { child.kill('SIGKILL'); resolve(); }, 5_000); child.once('exit', () => { clearTimeout(t); resolve(); }); });
    },
  };
}

async function ensure(mode: Mode): Promise<StartedPeoplePayroll> {
  const existing = servers.get(mode);
  if (existing) return existing;
  const started = await start(mode);
  servers.set(mode, started);
  return started;
}

/** Start the disabled transport and bind every native env to it. */
export async function startNativePeoplePayroll(mode: Mode, companyId: string): Promise<StartedPeoplePayroll> {
  companies = new Set([companyId]);
  active = mode;
  await stopNativePeoplePayroll();
  companies.add(companyId);
  active = mode;
  const started = await ensure(mode);
  applyNativeEnv(started.baseUrl);
  return started;
}

/** Switch native reads/commands to an enforced server sharing the same leased DB. */
export async function enforcePackages(): Promise<string> {
  active = 'enforced';
  const started = await ensure('enforced');
  applyNativeEnv(started.baseUrl);
  return started.baseUrl;
}

/** Add a Company created mid-test and restart the active server so its
 * company-keyed routes discover it. */
export async function allowCompany(companyId: string): Promise<void> {
  companies.add(companyId);
  const mode = active;
  for (const server of servers.values()) await server.stop();
  servers.clear();
  const started = await ensure(mode);
  applyNativeEnv(started.baseUrl);
}

export async function stopNativePeoplePayroll(): Promise<void> {
  for (const server of servers.values()) await server.stop();
  servers.clear();
}
