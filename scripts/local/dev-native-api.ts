/** Host dev PDA spawner (Option A2-ii draft, r58y06). Pins the manual
 * relaunch: run with Bun from the repo root so Bun loads .env.local, then
 * private-api inherits the five AI deployment names explicitly. Log and
 * pidfile carry names only, never values. */
import { closeSync, cpSync, existsSync, mkdirSync, openSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { spawn } from "node:child_process";
import { isAbsolute, join, resolve } from "node:path";
import { derivedFinanceJournalLists, derivedWebBundleDir } from "./dev-native-api-config";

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

let config = resolve(root, ".scratch/dev/pda-config.json");
const args = process.argv.slice(2);
for (let i = 0; i < args.length; i++) {
  const arg = args[i];
  if (arg === "--development-config") {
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
delete env.ERPX_BROWSER_SIMULATION;
delete env.ERPX_BROWSER_SIMULATION_RUN_ID;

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
const pidPath = resolve(directory, "pda.pid");
if (existsSync(pidPath)) {
  const pid = Number(readFileSync(pidPath, "utf8").trim());
  let alive = false;
  try {
    process.kill(pid, 0);
    alive = true;
  } catch { /* stale pidfile */ }
  if (alive && Number.isSafeInteger(pid) && pid > 1)
    throw new Error(`DEV_NATIVE_API_ALREADY_RUNNING:${pid}`);
}

const fd = openSync(resolve(directory, "pda.log"), "a", 0o600);
try {
  const child = spawn(binary, ["private-api", "--development-config", config], {
    cwd: root,
    env,
    detached: true,
    stdio: ["ignore", fd, fd],
  });
  if (!child.pid) throw new Error("DEV_NATIVE_API_START_FAILED");
  writeFileSync(pidPath, `${child.pid}\n`, { mode: 0o600 });
  writeFileSync(
    fd,
    `AI_ENV_${missing.length ? "PARTIAL" : "CONFIGURED"}:${AI_ENV_NAMES.filter((name) => name in picked).join(",")}\n`,
  );
  writeFileSync(fd, `ACCOUNT_SSO_${accountSso ? "ENABLED" : "DISABLED"}:${config}\n`);
  writeFileSync(fd, `WEB_BUNDLE_${typeof activeFields.webBundleDir === "string" ? activeFields.webBundleDir : "NONE"}\n`);
  child.unref();
  console.log(`DEV_NATIVE_API_STARTED:${child.pid}`);
} finally {
  closeSync(fd);
}
