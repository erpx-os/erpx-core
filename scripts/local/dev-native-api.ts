/** Host dev PDA spawner (Option A2-ii draft, r58y06). Pins the manual
 * relaunch: run with Bun from the repo root so Bun loads .env.local, then
 * private-api inherits the five AI deployment names explicitly. Log and
 * pidfile carry names only, never values. Opt-in --pos-h001-sandbox binds
 * the fixed H001/Acme sandbox realm beside private-api and spawns one
 * pos-stripe-worker; it is never enabled implicitly. */
import { closeSync, cpSync, existsSync, linkSync, mkdirSync, openSync, readdirSync, readFileSync, renameSync, statSync, unlinkSync, writeFileSync } from "node:fs";
import { spawn, type ChildProcess } from "node:child_process";
import { randomUUID } from "node:crypto";
import { isAbsolute, join, resolve } from "node:path";
import { derivedFinanceJournalLists, derivedWebBundleDir } from "./dev-native-api-config";
import { scannerEnvironment } from "./scanner-environment";

if (Bun.version !== "1.4.3") throw new Error("Development requires Bun 1.4.3.");
const root = resolve(import.meta.dirname, "../..");
const canonicalWebBundleDir = resolve(root, ".scratch/dev/people-drive2/web-bundle");

function ensureCanonicalWebBundle(): void {
  if (existsSync(join(canonicalWebBundleDir, "dom", "index.html"))) return;
  const targetRoot = process.env.CARGO_TARGET_DIR
    ? resolve(process.env.CARGO_TARGET_DIR)
    : join(root, "target");
  const publicDir = join(targetRoot, "dx/erpx-launcher/release/web/public");
  const indexPath = join(publicDir, "index.html");
  if (!existsSync(indexPath)) return;
  if (!readFileSync(indexPath, "utf8").includes("/dom/assets/")) return;
  mkdirSync(join(canonicalWebBundleDir, "dom", "assets"), { recursive: true, mode: 0o700 });
  cpSync(indexPath, join(canonicalWebBundleDir, "dom", "index.html"));
  cpSync(join(publicDir, "assets"), join(canonicalWebBundleDir, "dom", "assets"), { recursive: true });
}

function webBundleCandidates(): string[] {
  ensureCanonicalWebBundle();
  const candidates = [canonicalWebBundleDir];
  const releaseRoot = resolve(root, ".scratch/dev/dioxus-release");
  if (existsSync(releaseRoot)) {
    candidates.push(
      ...readdirSync(releaseRoot, { withFileTypes: true })
        .filter((entry) => entry.isDirectory() && entry.name.startsWith("dom-"))
        .map((entry) => join(releaseRoot, entry.name))
        .sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs),
    );
  }
  return candidates.filter((candidate) =>
    existsSync(join(candidate, "dom", "index.html")),
  );
}
const AI_ENV_NAMES = [
  "AI_BASE_URL",
  "AI_MODEL",
  "AI_API_KEY",
  "AI_CREDENTIAL_KEYS",
  "AI_CREDENTIAL_KEY_ID",
] as const;

const POS_H001_IDENTITY = {
  ERPX_POS_STRIPE_H001_HOLDING_ID: "h001",
  ERPX_POS_STRIPE_H001_COMPANY_ID: "acme-co",
  ERPX_POS_STRIPE_H001_HOLDING_SLUG: "acme",
  ERPX_POS_STRIPE_H001_COMPANY_SLUG: "acme",
  ERPX_POS_STRIPE_H001_ORIGIN: "https://acme.jesadakorn.com",
  ERPX_POS_STRIPE_H001_ACCOUNT_COUNTRY: "TH",
  ERPX_POS_STRIPE_H001_SETTLEMENT_CURRENCY: "THB",
} as const;
const POS_H001_TEST_SECRET = "POS_STRIPE_H001_TEST_SECRET_KEY";
const POS_H001_TEST_WEBHOOK = "POS_STRIPE_H001_TEST_WEBHOOK_SECRET";
const POS_H001_TEST_CLIENT = "POS_STRIPE_H001_TEST_CLIENT_ID";
const PMS_TEST_SECRET = "POS_STRIPE_TEST_SECRET_KEY";
const PMS_TEST_WEBHOOK = "POS_STRIPE_TEST_WEBHOOK_SECRET";

function isLivePos(name: string, value: string | undefined): boolean {
  if (!value) return false;
  if (!name.startsWith("POS_STRIPE_") && !name.startsWith("ERPX_POS_STRIPE_")) return false;
  if (!name.includes("LIVE")) return false;
  return name === "POS_STRIPE_LIVE_ENABLED" ? value === "true" : true;
}

function stripPosEnv(env: NodeJS.ProcessEnv, keep: readonly string[]): void {
  for (const name of Object.keys(env))
    if (
      (name.startsWith("ERPX_POS_STRIPE_") || name.startsWith("POS_STRIPE_")) &&
      !keep.includes(name)
    )
      delete env[name];
}

function shape(value: string | undefined, prefix: string): boolean {
  return (
    value !== undefined &&
    value.startsWith(prefix) &&
    value.length >= 16 &&
    value.length <= 512 &&
    /^[A-Za-z0-9_]+$/.test(value)
  );
}

function applyPosH001Sandbox(env: NodeJS.ProcessEnv): void {
  const live = Object.keys(env).filter((name) => isLivePos(name, env[name])).sort();
  if (live.length) throw new Error(`POS_H001_SANDBOX_LIVE_FORBIDDEN:${live[0]}`);
  const secret = env[POS_H001_TEST_SECRET];
  if (!shape(secret, "sk_test_"))
    throw new Error("POS_H001_SANDBOX_TEST_SECRET_REQUIRED");
  const webhook = env[POS_H001_TEST_WEBHOOK];
  if (!shape(webhook, "whsec_")) throw new Error("POS_H001_SANDBOX_TEST_WEBHOOK_SECRET_REQUIRED");
  for (const [name, fixed] of Object.entries(POS_H001_IDENTITY))
    if (env[name] && env[name] !== fixed)
      throw new Error(`POS_H001_SANDBOX_IDENTITY_MISMATCH:${name}`);
  const client = env[POS_H001_TEST_CLIENT];
  stripPosEnv(env, []);
  for (const [name, fixed] of Object.entries(POS_H001_IDENTITY)) env[name] = fixed;
  env[POS_H001_TEST_SECRET] = secret;
  env[POS_H001_TEST_WEBHOOK] = webhook;
  if (client && !client.startsWith("sk_live_") && !client.startsWith("rk_live_"))
    env[POS_H001_TEST_CLIENT] = client;
  env.ERPX_POS_STRIPE_RUNTIME_ENABLED = "true";
}

function deactivatePosStripe(env: NodeJS.ProcessEnv): void {
  const secret = env[PMS_TEST_SECRET];
  const webhook = env[PMS_TEST_WEBHOOK];
  stripPosEnv(env, []);
  if (shape(secret, "sk_test_")) env[PMS_TEST_SECRET] = secret;
  if (shape(webhook, "whsec_")) env[PMS_TEST_WEBHOOK] = webhook;
}

let config = resolve(root, ".scratch/dev/pda-config.json");
let posH001Sandbox = false;
const args = process.argv.slice(2);
for (let i = 0; i < args.length; i++) {
  const arg = args[i];
  if (arg === "--pos-h001-sandbox") {
    posH001Sandbox = true;
  } else if (arg.startsWith("--pos-h001-sandbox=")) {
    if (arg.slice("--pos-h001-sandbox=".length) !== "true")
      throw new Error(`UNKNOWN_OPTION:${arg}`);
    posH001Sandbox = true;
  } else if (arg === "--development-config") {
    const value = args[++i];
    if (!value) throw new Error("DEVELOPMENT_CONFIG_PATH_REQUIRED");
    config = value;
  } else if (arg.startsWith("--development-config=")) {
    config = arg.slice("--development-config=".length);
  } else {
    throw new Error(`UNKNOWN_OPTION:${arg}`);
  }
}
// The PDA rejects relative config paths (private_development_api.rs:3073).
if (!isAbsolute(config)) throw new Error("DEVELOPMENT_CONFIG_PATH_REQUIRED_ABSOLUTE");
if (!existsSync(config)) throw new Error(`DEVELOPMENT_CONFIG_MISSING:${config}`);

const binary =
  process.env.ERPX_NATIVE_API_BIN ?? resolve(root, "target/debug/erpx-server");
if (!existsSync(binary))
  throw new Error("NATIVE_API_BINARY_MISSING:target/debug/erpx-server; build erpx-server first");

// Fresh allowlist pick from the Bun-loaded environment (never values in logs).
const picked = Object.fromEntries(
  AI_ENV_NAMES.filter((name) => process.env[name]).map((name) => [name, process.env[name]!]),
);
const missing = AI_ENV_NAMES.filter((name) => !(name in picked));
if (missing.length)
  console.error(
    `AI_ENV_MISSING:${missing.join(",")} (configure AI_BASE_URL, AI_MODEL and AI_API_KEY; ai-drafts answers 503 AI_UNAVAILABLE, other routes unaffected)`,
  );
// Manual-launcher parity for every other PDA env read, with the AI names
// forced to exactly the picked set and browser-simulation selectors removed
// so host dev can never fall into the simulation gate.
const env: NodeJS.ProcessEnv = { ...process.env };
for (const name of AI_ENV_NAMES) {
  if (name in picked) env[name] = picked[name];
  else delete env[name];
}
Object.assign(env, scannerEnvironment(root, process.env));
if (env.ERPX_CLAMAV_PROVIDER === "clamscan") delete env.ERPX_CLAMD_SOCKET;
else if (env.ERPX_CLAMAV_PROVIDER === "clamd") delete env.ERPX_CLAMSCAN_BIN;
delete env.ERPX_BROWSER_SIMULATION;
delete env.ERPX_BROWSER_SIMULATION_RUN_ID;
if (posH001Sandbox) applyPosH001Sandbox(env);
else deactivatePosStripe(env);

const directory = resolve(root, ".scratch/dev");
mkdirSync(directory, { recursive: true, mode: 0o700 });
let accountSso = false;
let activeFields: Record<string, unknown> = {};
{
  let document: unknown;
  try {
    document = JSON.parse(readFileSync(config, "utf8")) as unknown;
  } catch {
    throw new Error(`DEV_NATIVE_API_CONFIG_INVALID:${config}`);
  }
  if (!document || typeof document !== "object" || Array.isArray(document))
    throw new Error(`DEV_NATIVE_API_CONFIG_INVALID:${config}`);
  const fields = document as Record<string, unknown>;
  activeFields = fields;
  accountSso = fields.accountBootstrap === true;
  const hasOpsCompanies =
    Array.isArray(fields.operationsCompanies) && fields.operationsCompanies.length > 0;
  const financeLists = derivedFinanceJournalLists(fields);
  if (!accountSso || !hasOpsCompanies || Object.keys(financeLists).length > 0) {
    const hasReadTarget = ["financeJournalReads", "fieldServiceReads"].some(
      (name) => Array.isArray(fields[name]) && (fields[name] as unknown[]).length > 0,
    );
    if (!accountSso && !hasReadTarget)
      throw new Error(
        "DEV_NATIVE_API_ACCOUNT_SSO_CONFIG_REQUIRED:set accountBootstrap:true with financeJournalReads or fieldServiceReads in the development config",
      );
    const opsCompanies = hasOpsCompanies
      ? fields.operationsCompanies
      : Array.isArray(fields.financeJournalReads)
        ? fields.financeJournalReads
        : [];
    const financeJournalReads: unknown[] = Array.isArray(fields.financeJournalReads)
      ? [...fields.financeJournalReads]
      : [];
    const beaconRead = { holdingId: "h001", companyId: "beacon-co" };
    if (
      !financeJournalReads.some(
        (target) =>
          typeof target === "object" &&
          target !== null &&
          (target as Record<string, unknown>).holdingId === beaconRead.holdingId &&
          (target as Record<string, unknown>).companyId === beaconRead.companyId,
      )
    )
      financeJournalReads.push(beaconRead);
    const derived = resolve(directory, "pda-config.sso.json");
    activeFields = {
      ...fields,
      accountBootstrap: true,
      operationsCompanies: opsCompanies,
      financeJournalReads,
      ...derivedFinanceJournalLists({ ...fields, financeJournalReads }),
    };
    writeFileSync(derived, JSON.stringify(activeFields), { mode: 0o600 });
    config = derived;
    accountSso = true;
  }
  const explicitWebBundleDir = process.env.ERPX_DEV_WEB_BUNDLE_DIR || undefined;
  if (
    explicitWebBundleDir &&
    (!isAbsolute(explicitWebBundleDir) || !existsSync(explicitWebBundleDir))
  )
    throw new Error(`DEV_WEB_BUNDLE_DIR_INVALID:${explicitWebBundleDir}`);
  const webBundleDir =
    explicitWebBundleDir ??
    derivedWebBundleDir(activeFields, webBundleCandidates());
  if (webBundleDir && activeFields.webBundleDir !== webBundleDir) {
    const derived = resolve(directory, "pda-config.sso.json");
    activeFields = { ...activeFields, webBundleDir };
    writeFileSync(derived, JSON.stringify(activeFields), { mode: 0o600 });
    config = derived;
  }
  if (!env.ERPX_NATIVE_LEGAL_PORTAL_CONFIG && env.BETTER_AUTH_SECRET && Array.isArray(fields.holdings) && typeof fields.listen === "string" && /^127\.0\.0\.1:\d+$/.test(fields.listen)) {
    const holdings = (fields.holdings as Record<string, unknown>[]).flatMap((holding) =>
      typeof holding.slug === "string" && typeof holding.host === "string" && typeof holding.holdingId === "string"
        ? [{ origin: `https://${holding.host}`, holdingSlug: holding.slug, holdingId: holding.holdingId }]
        : []);
    if (holdings.length)
      env.ERPX_NATIVE_LEGAL_PORTAL_CONFIG = JSON.stringify({ privateBaseUrl: `http://${fields.listen}`, timeoutMs: 10000, holdings });
  }
}
if (
  posH001Sandbox &&
  Array.isArray(activeFields.holdings) &&
  !activeFields.holdings.some(
    (holding) =>
      typeof holding === "object" &&
      holding !== null &&
      (holding as Record<string, unknown>).holdingId === "h001",
  )
)
  throw new Error("POS_H001_SANDBOX_HOLDING_NOT_IN_CONFIG:h001");
const posWorkerPidPath = resolve(directory, "pos-stripe-h001.pid");
const pidPath = resolve(directory, "pda.pid");
const lockPath = resolve(directory, "dev-native-api.lock");
const lockToken = `${process.pid}:${randomUUID()}`;
function isAlive(pid: number): boolean {
  if (!Number.isSafeInteger(pid) || pid <= 1) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}
function livePid(path: string): number {
  if (!existsSync(path)) return 0;
  const raw = readFileSync(path, "utf8").trim();
  const pid = Number(raw);
  if (isAlive(pid)) return pid;
  try {
    if (readFileSync(path, "utf8").trim() === raw) unlinkSync(path);
  } catch {}
  return 0;
}
function acquireLock(path: string): void {
  for (let attempt = 0; attempt < 2; attempt++) {
    try {
      const lockFd = openSync(path, "wx", 0o600);
      try {
        writeFileSync(lockFd, `${lockToken}\n`);
      } finally {
        closeSync(lockFd);
      }
      return;
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "EEXIST") throw error;
    }
    let owner = "";
    try {
      owner = readFileSync(path, "utf8").trim();
    } catch {
      throw new Error("DEV_NATIVE_API_START_IN_PROGRESS");
    }
    const ownerPid = Number(owner.split(":")[0]);
    if (isAlive(ownerPid)) throw new Error(`DEV_NATIVE_API_START_IN_PROGRESS:${ownerPid}`);
    const stale = `${path}.stale-${process.pid}-${randomUUID()}`;
    try {
      renameSync(path, stale);
    } catch {
      throw new Error("DEV_NATIVE_API_START_IN_PROGRESS");
    }
    let movedPid = NaN;
    try {
      movedPid = Number(readFileSync(stale, "utf8").trim().split(":")[0]);
    } catch {}
    if (isAlive(movedPid)) {
      try {
        linkSync(stale, path);
      } catch {}
      try {
        unlinkSync(stale);
      } catch {}
      throw new Error(`DEV_NATIVE_API_START_IN_PROGRESS:${movedPid}`);
    }
    try {
      unlinkSync(stale);
    } catch {}
  }
  throw new Error("DEV_NATIVE_API_START_IN_PROGRESS");
}
function releaseLock(path: string): void {
  try {
    if (readFileSync(path, "utf8").trim() === lockToken) unlinkSync(path);
  } catch {}
}
function exitWithin(
  child: ChildProcess,
  ms: number,
): Promise<{ code: number | null; signal: string | null } | null> {
  return new Promise((resolvePromise) => {
    let settled = false;
    const onExit = (code: number | null, signal: string | null) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      resolvePromise({ code, signal });
    };
    const onError = () => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      resolvePromise({ code: -1, signal: null });
    };
    const timer = setTimeout(() => {
      if (settled) return;
      settled = true;
      child.off("exit", onExit);
      child.off("error", onError);
      resolvePromise(null);
    }, ms);
    child.once("exit", onExit);
    child.once("error", onError);
  });
}
acquireLock(lockPath);
try {
  const runningPda = livePid(pidPath);
  if (runningPda) throw new Error(`DEV_NATIVE_API_ALREADY_RUNNING:${runningPda}`);
  const runningWorker = livePid(posWorkerPidPath);
  if (posH001Sandbox && runningWorker)
    throw new Error(`POS_H001_SANDBOX_WORKER_ALREADY_RUNNING:${runningWorker}`);

  const fd = openSync(resolve(directory, "pda.log"), "a", 0o600);
  let workerFd: number | undefined;
  try {
    const child = spawn(binary, ["private-api", "--development-config", config], {
      cwd: root,
      env,
      detached: true,
      stdio: ["ignore", fd, fd],
    });
    if (!child.pid) throw new Error("DEV_NATIVE_API_START_FAILED");
    const pdaPid = child.pid;
    try {
      writeFileSync(pidPath, `${pdaPid}\n`, { mode: 0o600 });
    } catch (error) {
      try {
        child.kill("SIGTERM");
      } catch {}
      child.unref();
      throw error;
    }
    writeFileSync(
      fd,
      `AI_ENV_${missing.length ? "PARTIAL" : "CONFIGURED"}:${AI_ENV_NAMES.filter((name) => name in picked).join(",")}\n`,
    );
    writeFileSync(fd, `ACCOUNT_SSO_${accountSso ? "ENABLED" : "DISABLED"}:${config}\n`);
    writeFileSync(fd, `WEB_BUNDLE_${typeof activeFields.webBundleDir === "string" ? activeFields.webBundleDir : "NONE"}\n`);
    if (posH001Sandbox) writeFileSync(fd, "POS_H001_SANDBOX_ENABLED:h001/acme-co:test\n");
    let worker: ChildProcess | undefined;
    let workerPid = 0;
    let workerStartFailed = false;
    if (posH001Sandbox) {
      workerFd = openSync(resolve(directory, "pos-h001-sandbox.log"), "a", 0o600);
      try {
        worker = spawn(binary, ["pos-stripe-worker", "--development-config", config], {
          cwd: root,
          env,
          detached: true,
          stdio: ["ignore", workerFd, workerFd],
        });
        if (!worker.pid) throw new Error("POS_H001_SANDBOX_WORKER_START_FAILED");
        workerPid = worker.pid;
        writeFileSync(posWorkerPidPath, `${workerPid}\n`, { mode: 0o600 });
      } catch {
        workerStartFailed = true;
        writeFileSync(workerFd, "POS_H001_SANDBOX_WORKER_START_FAILED\n");
      }
    }
    const [pdaExit, workerExit] = await Promise.all([
      exitWithin(child, 3000),
      worker ? exitWithin(worker, 3000) : Promise.resolve(null),
    ]);
    const stopOwn = (target: ChildProcess | undefined) => {
      if (!target) return;
      try {
        target.kill("SIGTERM");
      } catch {}
      target.unref();
    };
    const clearOwn = (path: string, pid: number) => {
      try {
        if (readFileSync(path, "utf8").trim() === String(pid)) unlinkSync(path);
      } catch {}
    };
    if (pdaExit) {
      const why = `exit=${pdaExit.code ?? pdaExit.signal ?? "unknown"}`;
      writeFileSync(fd, `DEV_NATIVE_API_FAILED:${why}\n`);
      console.error(`DEV_NATIVE_API_FAILED:${pdaPid}:${why}`);
      stopOwn(worker);
      clearOwn(posWorkerPidPath, workerPid);
      clearOwn(pidPath, pdaPid);
      process.exitCode = 1;
    } else if (workerStartFailed || workerExit) {
      const why = workerStartFailed
        ? "spawn"
        : `exit=${workerExit?.code ?? workerExit?.signal ?? "unknown"}`;
      writeFileSync(fd, `POS_H001_SANDBOX_WORKER_FAILED:${why}\n`);
      if (workerFd !== undefined)
        writeFileSync(workerFd, `POS_H001_SANDBOX_WORKER_FAILED:${why}\n`);
      console.error(`POS_H001_SANDBOX_WORKER_FAILED:${workerPid || "none"}:${why}`);
      stopOwn(worker);
      stopOwn(child);
      clearOwn(pidPath, pdaPid);
      clearOwn(posWorkerPidPath, workerPid);
      process.exitCode = 1;
    } else {
      if (worker && workerFd !== undefined)
        writeFileSync(workerFd, `POS_H001_SANDBOX_WORKER_STARTED:${workerPid}:h001/acme-co:test\n`);
      worker?.unref();
      child.unref();
      if (worker) console.log(`POS_H001_SANDBOX_WORKER_STARTED:${workerPid}`);
      console.log(`DEV_NATIVE_API_STARTED:${pdaPid}`);
    }
  } finally {
    closeSync(fd);
    if (workerFd !== undefined) closeSync(workerFd);
  }
} finally {
  releaseLock(lockPath);
}
