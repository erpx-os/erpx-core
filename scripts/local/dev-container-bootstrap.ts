/** Bootstrap only the keyed, disposable contributor container; never an operator workspace. */
import { chmodSync, closeSync, copyFileSync, existsSync, mkdirSync, openSync, readFileSync, readdirSync, renameSync, rmdirSync, statSync, unlinkSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { randomBytes } from 'node:crypto';

const key = process.env.ERPX_DEV_WORKSPACE_KEY ?? '';
const root = '/workspace/erpx';
const data = `${root}/.runtime/local`;
const config = `${data}/config`;
const lease = '/run/erpx-secrets/workspace-key';
if (!/^[a-z0-9]+(?:-[a-z0-9]+)*$/.test(key) || process.platform !== 'linux' || process.getuid?.() !== 0 || !existsSync('/.dockerenv') || resolve(process.cwd()) !== root || !existsSync(`${root}/.git`)) throw new Error('ISOLATED_KEYED_WORKSPACE_REQUIRED');
for (const name of readdirSync(root)) if ((name === '.env' || name.startsWith('.env.')) && name !== '.env.example') throw new Error('WORKSPACE_ENV_FILES_FORBIDDEN');
for (const name of Object.keys(process.env)) if ((name.startsWith('ERPX_') && name !== 'ERPX_DEV_WORKSPACE_KEY' && name !== 'ERPX_NATIVE_RUNTIME_CONTROL_PLANE_CONFIG' && name !== 'ERPX_DEV_TARGETS') || name === 'DATABASE_URL' || name === 'BETTER_AUTH_SECRET') throw new Error('EXTERNAL_RUNTIME_ENVIRONMENT_FORBIDDEN');
let devTargets: ReturnType<typeof import('./dev-container-native').parseDevTargets> | undefined;
if (process.env.ERPX_DEV_TARGETS !== undefined) {
  let parsed: unknown;
  try { parsed = JSON.parse(process.env.ERPX_DEV_TARGETS); } catch { throw new Error('NATIVE_DEV_TARGET_INVALID'); }
  devTargets = (await import('./dev-container-native')).parseDevTargets(parsed);
}
if (Bun.version !== '1.4.3' || (await Bun.$`/usr/local/bin/node --version`.text()).trim() !== 'v26.11.1') throw new Error('PINNED_TOOLCHAIN_REQUIRED');
const hasLease = existsSync(lease);
if (hasLease && (readFileSync(lease, 'utf8').trim() !== key || (statSync(lease).mode & 0o077) !== 0)) throw new Error('WORKSPACE_LEASE_MISMATCH');
if (!hasLease) throw new Error('WORKSPACE_LEASE_REQUIRED_USE_HOST_BOOTSTRAP');
if (!statSync(`${root}/.git`).isDirectory()) throw new Error('INDEPENDENT_SOURCE_CLONE_REQUIRED');
mkdirSync(`${root}/.runtime`, { recursive: true, mode: 0o700 });
// Container-private lock remains held after a crash until keyed recovery replaces the namespace.
const lock = '/run/erpx-contributor-bootstrap.lock';
try { mkdirSync(lock, { mode: 0o700 }); } catch (error) {
  if ((error as NodeJS.ErrnoException).code === 'EEXIST') throw new Error('BOOTSTRAP_LOCK_HELD_OR_STALE');
  throw error;
}
try {
const password = readFileSync('/run/erpx-secrets/postgres', 'utf8').trim();
if (!/^[a-f0-9]{64}$/.test(password)) throw new Error('ISOLATED_POSTGRES_SECRET_REQUIRED');
const admin = new URL('postgresql://postgres@127.0.0.1:5432/postgres'); admin.password = password;
const install = Bun.spawn(['bun', '--no-env-file', 'install', '--frozen-lockfile'], { cwd: root, env: { PATH: '/usr/local/bin:/usr/bin:/bin', HOME: '/root' }, stdout: 'inherit', stderr: 'inherit', stdin: 'ignore' });
if (await install.exited !== 0) throw new Error('DEPENDENCY_INSTALL_FAILED');
const { Pool } = await import('pg');
const pool = new Pool({ connectionString: admin.href, max: 1 });
let existing: boolean;
try {
  const identity = await pool.query<{ current_user: string; current_database: string }>('SELECT current_user, current_database()');
  if (identity.rows[0]?.current_user !== 'postgres' || identity.rows[0]?.current_database !== 'postgres') throw new Error('ISOLATED_POSTGRES_IDENTITY_REQUIRED');
  const result = await pool.query<{ present: boolean }>("SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname LIKE 'erpx\\_dev\\_%' ESCAPE '\\') OR EXISTS (SELECT 1 FROM pg_database WHERE datname LIKE 'erpx\\_dev\\_%' ESCAPE '\\') AS present");
  existing = result.rows[0]?.present === true;
} finally { await pool.end(); }
let nativeState: Awaited<ReturnType<typeof import('./dev-container-native').prepareNativeLeases>> | undefined;
if (existing && existsSync(`${config}/native-leases.json`)) {
  if ((statSync(`${config}/native-leases.json`).mode & 0o077) !== 0) throw Error('PRIVATE_CONFIG_REQUIRED');
  nativeState = JSON.parse(readFileSync(`${config}/native-leases.json`, 'utf8'));
  if (!nativeState || !Array.isArray(nativeState.entries)) throw Error('NATIVE_LEASE_MANIFEST_INVALID');
}
const files = ['provisioning.json', 'databases.json', 'databases-jobs.json', 'databases-migrations.json'];
const present = files.map(name => existsSync(`${config}/${name}`));
if (existing !== present.every(Boolean) || (!existing && present.some(Boolean))) throw new Error('INCOMPLETE_PROVISIONING_STATE');
if (existing) {
  for (const name of files) if ((statSync(`${config}/${name}`).mode & 0o077) !== 0) throw new Error('PRIVATE_CONFIG_REQUIRED');
  const roles = JSON.parse(readFileSync(`${config}/provisioning.json`, 'utf8')) as Record<string, unknown>;
  const bindings = ['CONTROL_DB', 'CONTROL_READ_DB', ...['H001', 'H002', 'H003'].flatMap(id => [`${id}_DB`, `${id}_READ_DB`])];
  for (const [name, kind] of [['databases.json', 'app'], ['databases-jobs.json', 'jobs'], ['databases-migrations.json', 'migration']] as const) {
    const manifest = JSON.parse(readFileSync(`${config}/${name}`, 'utf8')) as { databases: Record<string, string> };
    if (!manifest.databases || Object.keys(manifest.databases).length !== bindings.length) throw new Error('INVALID_PERSISTED_MANIFEST');
    for (const binding of bindings) {
      const url = new URL(manifest.databases[binding]);
      const database = `erpx_dev_${binding.toLowerCase().replace(/_db$/, '').replace(/_read$/, '_read').replace(/^(h00[1-3])$/, '$1_write')}`;
      const role = `${database}_${kind}`;
      if (!['postgres:', 'postgresql:'].includes(url.protocol) || url.hostname !== '127.0.0.1' || url.port !== '5432' || url.search || url.hash || ![`/${database}`, ...(nativeState ? [`/${nativeState.entries.find(entry => entry.binding === binding)?.newName}`] : [])].includes(url.pathname) || url.username !== role || typeof roles[role] !== 'string' || !/^[a-f0-9]{64}$/.test(roles[role] as string) || url.password !== roles[role]) throw new Error('INVALID_PERSISTED_MANIFEST');
    }
  }
}
const sourceIdPath = `${root}/.git/erpx-container-source-id`;
const phasePath = `${config}/bootstrap-phase.json`;
type Phase = { key: string; sourceId: string; phase: 'seed-pending' | 'complete' };
let phase: Phase;
function writePhase(value: Phase) {
  const temp = `${phasePath}.${randomBytes(16).toString('hex')}.tmp`;
  const fd = openSync(temp, 'wx', 0o600);
  let renamed = false;
  try { writeFileSync(fd, JSON.stringify(value)); closeSync(fd); renameSync(temp, phasePath); renamed = true; }
  finally { if (!renamed) { try { closeSync(fd); } catch { /* already closed */ } unlinkSync(temp); } }
}
if (existing) {
  if (!existsSync(sourceIdPath) || !existsSync(phasePath) || (statSync(sourceIdPath).mode & 0o077) !== 0 || (statSync(phasePath).mode & 0o077) !== 0) throw new Error('BOOTSTRAP_PHASE_REQUIRED');
  const sourceId = readFileSync(sourceIdPath, 'utf8').trim();
  phase = JSON.parse(readFileSync(phasePath, 'utf8')) as Phase;
  if (!/^[a-f0-9]{64}$/.test(sourceId) || phase.key !== key || phase.sourceId !== sourceId || !['seed-pending', 'complete'].includes(phase.phase)) throw new Error('BOOTSTRAP_PHASE_MISMATCH');
} else {
  if (existsSync(sourceIdPath) || existsSync(phasePath) || existsSync(`${config}/bootstrap-auth-secret`)) throw new Error('INCOMPLETE_PROVISIONING_STATE');
  mkdirSync(config, { recursive: true, mode: 0o700 });
  const sourceId = randomBytes(32).toString('hex');
  writeFileSync(sourceIdPath, sourceId, { mode: 0o600, flag: 'wx' });
  phase = { key, sourceId, phase: 'seed-pending' };
  writePhase(phase);
}
if (nativeState) nativeState = await (await import('./dev-container-native')).prepareNativeLeases(config, key, phase.sourceId, admin.href);
const env: Record<string, string> = { PATH: process.env.PATH ?? '/usr/local/bin:/usr/bin:/bin', HOME: '/root', ERPX_NODE_BIN: '/usr/local/bin/node', ERPX_BUN_BIN: '/usr/local/bin/bun', ERPX_ENVIRONMENT: 'local', ERPX_DATA_DIR: data, ERPX_DATABASE_MANIFEST: `${config}/databases.json`, ERPX_PUBLIC_ORIGIN: 'http://localhost:3100', ERPX_DEV_WORKSPACE_KEY: key };
if (process.env.ERPX_NATIVE_RUNTIME_CONTROL_PLANE_CONFIG !== undefined) env.ERPX_NATIVE_RUNTIME_CONTROL_PLANE_CONFIG = process.env.ERPX_NATIVE_RUNTIME_CONTROL_PLANE_CONFIG;
const authSecretPath = `${config}/bootstrap-auth-secret`;
if (existing && !existsSync(authSecretPath)) throw new Error('EXISTING_AUTH_SECRET_REQUIRED');
if (!existing) {
  const { provision } = await import('./provision');
  await provision({ adminUrl: admin.href, dataDir: data, prefix: 'erpx_dev', beta: false, slots: ['h001', 'h002', 'h003'] });
  writeFileSync(authSecretPath, randomBytes(32).toString('hex'), { mode: 0o600, flag: 'wx' });
}
const authSecret = readFileSync(authSecretPath, 'utf8').trim();
if (!/^[a-f0-9]{64}$/.test(authSecret) || (statSync(authSecretPath).mode & 0o077) !== 0) throw new Error('INVALID_AUTH_SECRET');
env.BETTER_AUTH_SECRET = authSecret;
const legalTools = { pdftotext: '/usr/bin/pdftotext', pdfinfo: '/usr/bin/pdfinfo', pdftoppm: '/usr/bin/pdftoppm', tesseract: '/usr/bin/tesseract', tessdata: '/usr/share/tesseract-ocr/5/tessdata', languages: 'eng' };
for (const tool of [legalTools.pdftotext, legalTools.pdfinfo, legalTools.pdftoppm, legalTools.tesseract, `${legalTools.tessdata}/eng.traineddata`]) if (!existsSync(tool) || !statSync(tool).isFile()) throw new Error('LEGAL_DISPATCH_TOOLS_UNAVAILABLE');
const legalManifest = JSON.parse(readFileSync(`${config}/databases.json`, 'utf8')) as { databases: Record<string, string> };
function legalUrl(binding: string) {
  const raw = legalManifest.databases[binding];
  if (!raw) throw new Error('LEGAL_DISPATCH_MANIFEST_INVALID');
  const url = new URL(raw);
  if (!['postgres:', 'postgresql:'].includes(url.protocol) || url.hostname !== '127.0.0.1' || url.port !== '5432' || url.search || url.hash || !url.password) throw new Error('LEGAL_DISPATCH_MANIFEST_INVALID');
  url.protocol = 'postgresql:';
  return url.href;
}
const legalTmp = `${data}/legal-tmp`;
mkdirSync(legalTmp, { recursive: true, mode: 0o700 });
const legalHoldings = [['h001', 'acme', 'acme-co'], ['h002', 'northstar', 'northstar-co'], ['h003', 'erpx', 'erpx-dev']].map(([id, slug, company]) => {
  const binding = id.toUpperCase();
  const filesRoot = `${data}/files/${id}`;
  mkdirSync(filesRoot, { recursive: true, mode: 0o700 });
  return { holdingId: id, slug, host: `${id === 'h003' ? 'erpx-internal' : slug}.erpx.localhost:3443`, companyId: company, databaseUrl: legalUrl(`${binding}_DB`), filesRoot, writeBinding: `${binding}_DB`, readBinding: `${binding}_READ_DB`, filesBinding: `${binding}_FILES` };
});
const legalConfigPath = `${config}/legal-runtime.json`;
writeFileSync(legalConfigPath, `${JSON.stringify({ version: 1, mode: 'runtime', environment: 'development', accountHost: 'account.erpx.localhost:3443', commercialMode: 'enforced', controlDatabaseUrl: legalUrl('CONTROL_DB'), temporaryRoot: legalTmp, documentBinary: process.execPath, pdfBinary: null, tools: legalTools, holdings: legalHoldings })}\n`, { mode: 0o600 });
chmodSync(legalConfigPath, 0o600);
async function dispatchReady(bin: string) {
  try {
    const child = Bun.spawn([bin], { stdout: 'pipe', stderr: 'pipe', stdin: 'ignore' });
    const [out, err] = await Promise.all([new Response(child.stdout).text(), new Response(child.stderr).text()]);
    await child.exited;
    return `${out}${err}`.includes('legal-destruction-dispatch');
  } catch { return false; }
}
const dispatchBin = `${data}/bin/erpx-server`;
if (!existsSync(dispatchBin) || !statSync(dispatchBin).isFile() || (statSync(dispatchBin).mode & 0o111) === 0 || !(await dispatchReady(dispatchBin))) {
  mkdirSync(`${data}/bin`, { recursive: true, mode: 0o700 });
  const build = Bun.spawn(['cargo', 'build', '--locked', '-j', '1', '-p', 'erpx-platform-composition', '--no-default-features', '--features', 'private-field-api,files-scan-worker,existing-business,legal-document-worker', '--bin', 'erpx-server'], { cwd: root, env: { PATH: '/usr/local/cargo/bin:/usr/local/bin:/usr/bin:/bin', HOME: '/root', CARGO_HOME: '/usr/local/cargo', RUSTUP_HOME: '/usr/local/rustup', SCCACHE_DIR: '/sccache', RUSTC_WRAPPER: '', PKG_CONFIG_PATH: '/opt/erpx-vips/lib/pkgconfig', CARGO_PROFILE_DEV_DEBUG: '0', CARGO_INCREMENTAL: '0' }, stdout: 'inherit', stderr: 'inherit', stdin: 'ignore' });
  if (await build.exited !== 0) throw new Error('LEGAL_DISPATCH_BUILD_FAILED');
  const built = `${root}/target/debug/erpx-server`;
  if (!existsSync(built) || !statSync(built).isFile()) throw new Error('LEGAL_DISPATCH_BUILD_FAILED');
  copyFileSync(built, dispatchBin);
  chmodSync(dispatchBin, 0o700);
  if (!(await dispatchReady(dispatchBin))) throw new Error('LEGAL_DISPATCH_BINARY_INVALID');
}
env.ERPX_LEGAL_DESTRUCTION_RUNTIME_CONFIG = legalConfigPath;
env.ERPX_LEGAL_DESTRUCTION_DISPATCH_BIN = dispatchBin;
async function run(args: string[], extra?: Record<string, string>) {
  const child = Bun.spawn(args, { cwd: root, env: extra ? { ...env, ...extra } : env, stdout: 'inherit', stderr: 'inherit', stdin: 'ignore' });
  if (await child.exited !== 0) throw new Error('BOOTSTRAP_STEP_FAILED');
}
const pdaPort = 44817;
const pdaHosts: Record<string, string> = { h001: 'acme.erpx.localhost', h002: 'northstar.erpx.localhost', h003: 'erpx-internal.erpx.localhost' };
const pdaSlugs: Record<string, string> = { h001: 'acme', h002: 'northstar', h003: 'erpx' };
function pdaDatabase(binding: string, jobs: boolean) {
  if (nativeState) {
    const entry = nativeState.entries.find(candidate => candidate.binding === binding);
    if (!entry) throw new Error('BOOTSTRAP_PDA_CONFIG_INVALID');
    const url = new URL(`postgresql://erpx_test_admin@127.0.0.1:5432/${entry.newName}`); url.password = nativeState.password;
    return { url: url.href, leaseToken: entry.token };
  }
  const manifest = JSON.parse(readFileSync(`${config}/${jobs ? 'databases-jobs.json' : 'databases.json'}`, 'utf8')) as { databases: Record<string, string> };
  const url = manifest.databases[binding];
  if (!url) throw new Error('BOOTSTRAP_PDA_CONFIG_INVALID');
  return { url, direct: true };
}
const pdaHoldings = ['h001', 'h002', 'h003'].map(id => {
  const binding = id.toUpperCase();
  return { holdingId: id, slug: pdaSlugs[id]!, host: pdaHosts[id]!, writeBinding: `${binding}_DB`, readBinding: `${binding}_READ_DB`, filesBinding: `${binding}_FILES`, database: pdaDatabase(`${binding}_DB`, false), readDatabase: pdaDatabase(`${binding}_READ_DB`, false), projectionDatabase: nativeState ? undefined : pdaDatabase(`${binding}_READ_DB`, true) };
});
const pdaConfigPath = `${config}/bootstrap-pda.json`;
writeFileSync(pdaConfigPath, `${JSON.stringify({ version: 1, mode: 'development', transport: 'direct-loopback', listen: `127.0.0.1:${pdaPort}`, environment: 'development', accountHost: 'account.erpx.localhost', requireEmailVerification: true, passwordWorkers: 2, maximumRequests: 16, requestTimeoutMs: 5000, control: pdaDatabase('CONTROL_DB', false), controlRead: pdaDatabase('CONTROL_READ_DB', false), holdings: pdaHoldings, financeJournalReads: [{ holdingId: 'h001', companyId: 'acme-co' }, { holdingId: 'h002', companyId: 'northstar-co' }, { holdingId: 'h003', companyId: 'erpx-co' }], operationsCompanies: [{ holdingId: 'h001', companyId: 'acme-co' }, { holdingId: 'h002', companyId: 'northstar-co' }, { holdingId: 'h003', companyId: 'erpx-co' }], accountBootstrap: true })}\n`, { mode: 0o600 });
chmodSync(pdaConfigPath, 0o600);
const ownerWriteConfig = (holdingId: string, slug: string) => JSON.stringify({ privateBaseUrl: `http://127.0.0.1:${pdaPort}`, holdingSlug: slug, holdingId, origin: `https://${pdaHosts[holdingId]}`, timeoutMs: 15000 });
async function pdaAnswers() {
  try { await fetch(`http://127.0.0.1:${pdaPort}/api/health`, { signal: AbortSignal.timeout(1500) }); return true; } catch { return false; }
}
if (await pdaAnswers()) throw new Error('BOOTSTRAP_PDA_PORT_OCCUPIED');
let pda: ReturnType<typeof Bun.spawn>;
try { pda = Bun.spawn([dispatchBin, 'private-api', '--development-config', pdaConfigPath], { env: { PATH: '/usr/local/bin:/usr/bin:/bin', HOME: '/root' }, stdout: 'ignore', stderr: 'inherit', stdin: 'ignore' }); }
catch { throw new Error('BOOTSTRAP_PDA_SPAWN_FAILED'); }
let pdaExited = false;
void pda.exited.then(() => { pdaExited = true; });
async function stopPda() {
  if (!pdaExited) {
    try { process.kill(pda.pid, 'SIGTERM'); } catch { /* already exited */ }
    let gone = await Promise.race([pda.exited.then(() => true), Bun.sleep(10_000).then(() => false)]);
    if (!gone) {
      try { process.kill(pda.pid, 'SIGKILL'); } catch { /* already exited */ }
      gone = await Promise.race([pda.exited.then(() => true), Bun.sleep(10_000).then(() => false)]);
      if (!gone) throw new Error('BOOTSTRAP_PDA_TERMINATION_FAILED');
    }
  }
  await pda.exited;
  if (existsSync(pdaConfigPath)) unlinkSync(pdaConfigPath);
}
try {
  const pdaDeadline = Date.now() + 30_000;
  let pdaReady = false;
  while (Date.now() < pdaDeadline) {
    if (pdaExited) throw new Error('BOOTSTRAP_PDA_EARLY_EXIT');
    if (await pdaAnswers()) { pdaReady = true; break; }
    await Bun.sleep(250);
  }
  if (!pdaReady) throw new Error('BOOTSTRAP_PDA_READY_TIMEOUT');
  env.ERPX_NATIVE_WORK_PROJECTION_OWNER_WRITE_CONFIG = ownerWriteConfig('h001', 'acme');
  env.ERPX_NATIVE_COMMERCIAL_OWNER_READ_CONFIG = JSON.stringify({ privateBaseUrl: `http://127.0.0.1:${pdaPort}`, timeoutMs: 15000, holdings: pdaHoldings.map(holding => ({ origin: `https://${holding.host}`, holdingSlug: holding.slug })) });
  env.ERPX_NATIVE_ORGANIZATION_CONFIG = JSON.stringify({ privateBaseUrl: `http://127.0.0.1:${pdaPort}`, timeoutMs: 15000, holdings: pdaHoldings.map(holding => ({ origin: `https://${holding.host}`, holdingSlug: holding.slug, holdingId: holding.holdingId })) });
  async function runMigrate() {
    for (let attempt = 1; attempt <= 4; attempt++) {
      try { await run(['bun', '--no-env-file', '--conditions=react-server', 'scripts/local/migrate-development.ts']); return; }
      catch (error) { if (attempt === 4) throw error; await Bun.sleep(5000); }
    }
  }
  env.ERPX_NATIVE_COMMERCIAL_WAVE2_CONFIG = JSON.stringify({ privateBaseUrl: `http://127.0.0.1:${pdaPort}`, host: pdaHosts.h001, holdingSlug: 'acme', origin: `https://${pdaHosts.h001}`, timeoutMs: 15000 });
  if (existing && phase.phase === 'complete') await runMigrate();
  else {
    await runMigrate();
    await run(['bun', '--no-env-file', '--conditions=react-server', 'scripts/local/dev-container-seed.ts', 'local'], { ERPX_SEED_HOLDING: 'h001', ERPX_NATIVE_WORK_PROJECTION_OWNER_WRITE_CONFIG: ownerWriteConfig('h001', 'acme') });
    await run(['bun', '--no-env-file', '--conditions=react-server', 'scripts/local/dev-container-seed.ts', 'local'], { ERPX_SEED_HOLDING: 'h002', ERPX_NATIVE_WORK_PROJECTION_OWNER_WRITE_CONFIG: ownerWriteConfig('h002', 'northstar') });
    for (const step of ['identity', 'commerce', 'staff']) await run(['bun', '--no-env-file', '--conditions=react-server', 'scripts/local/dev-container-seed.ts', step]);
  }
  await run(['bun', '--no-env-file', '--conditions=react-server', 'scripts/local/dev-container-seed.ts', 'contributor-finance']);
  await run(['bun', '--no-env-file', '--conditions=react-server', 'scripts/local/dev-container-seed.ts', 'contributor-pos']);
} finally { await stopPda(); }
// await run(['bun', '--no-env-file', '--conditions=react-server', 'scripts/local/dev-container-seed.ts', 'contributor-work-routines']);
// await run(['bun', '--no-env-file', '--conditions=react-server', 'scripts/local/dev-container-seed.ts', 'contributor-assets']);
// await run(['bun', '--no-env-file', '--conditions=react-server', 'scripts/local/dev-container-seed.ts', 'contributor-assets-preventive']);
// await run(['bun', '--no-env-file', '--conditions=react-server', 'scripts/local/dev-container-seed.ts', 'contributor-people-payroll']);
// await run(['bun', '--no-env-file', '--conditions=react-server', 'scripts/local/dev-container-seed.ts', 'contributor-people']);
// await run(['bun', '--no-env-file', '--conditions=react-server', 'scripts/local/dev-container-seed.ts', 'contributor-service']);
// await run(['bun', '--no-env-file', '--conditions=react-server', 'scripts/local/dev-container-seed.ts', 'verify']);
if (!nativeState) {
  const native = await import('./dev-container-native');
  nativeState = await native.prepareNativeLeases(config, key, phase.sourceId, admin.href);
}
const native = await import('./dev-container-native');
await native.prepareSyntheticCredentials(nativeState, phase.phase === 'seed-pending');
await native.writeNativeConfiguration(config, nativeState, devTargets);
if (phase.phase === 'seed-pending') writePhase({ ...phase, phase: 'complete' });
console.log('BOOTSTRAP_COMPLETE: isolated transitional development data; application and HTTPS unverified');
} finally { rmdirSync(lock); }
