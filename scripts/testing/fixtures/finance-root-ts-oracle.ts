/** Launch the retained Finance Next app inside an already-created private case.
 * Caller owns the synthetic databases, native service and reserved ports. This
 * runner never creates, migrates or drops databases and never logs credentials.
 */
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { open, readFile, realpath, stat } from "node:fs/promises";
import { join, resolve } from "node:path";
import { Pool } from "pg";

async function main(): Promise<void> {
// Disabled until a case-owned roster, scoped non-CREATEDB runtime role, native
// process attestation and crash-safe supervisor are implemented and reviewed.
// A lease marker alone does not prove a database belongs to this case.
throw new Error("FINANCE_ORACLE_LAUNCHER_UNAVAILABLE");
const repo = await realpath(process.cwd());
const caseDir = resolve(process.env.ERPX_FINANCE_ORACLE_CASE ?? "");
const manifestPath = resolve(process.env.ERPX_FINANCE_ORACLE_MANIFEST ?? "");
const port = Number(process.env.ERPX_FINANCE_ORACLE_NEXT_PORT);
const nativePort = Number(process.env.ERPX_FINANCE_ORACLE_NATIVE_PORT);
const scratchRoot = await realpath(join(repo, ".scratch/dev"));
if (!caseDir.startsWith(`${scratchRoot}/`) || await realpath(caseDir) !== caseDir ||
    manifestPath !== join(caseDir, "databases.json") || port !== 3297 || nativePort !== 3298) {
  throw new Error("FINANCE_ORACLE_CASE_INVALID");
}
const info = await stat(caseDir);
const manifestInfo = await stat(manifestPath);
if (!info.isDirectory() || (info.mode & 0o077) !== 0 || !manifestInfo.isFile() || (manifestInfo.mode & 0o077) !== 0) {
  throw new Error("FINANCE_ORACLE_PRIVATE_CASE_REQUIRED");
}
const manifest = JSON.parse(await readFile(manifestPath, "utf8")) as {databases?: Record<string, string>};
const entries = Object.values(manifest.databases ?? {});
if (entries.length === 0) throw new Error("FINANCE_ORACLE_DATABASES_REQUIRED");
for (const raw of new Set(entries)) {
  const url = new URL(raw);
  const name = url.pathname.slice(1);
  if (url.protocol !== "postgresql:" || url.hostname !== "127.0.0.1" || url.port !== "5432" ||
      url.username !== "erpx_test_admin" || !url.password || !/^erpx_dev_rust_[a-f0-9]{32}$/.test(name) || url.search || url.hash) {
    throw new Error("FINANCE_ORACLE_DATABASE_INVALID");
  }
  const pool = new Pool({connectionString: raw, max: 1});
  try {
    const result = await pool.query("SELECT current_database() AS name, pg_get_userbyid(datdba) AS owner, shobj_description(oid,'pg_database') AS lease FROM pg_database WHERE datname=current_database()");
    const row = result.rows[0];
    if (!row || row.name !== name || row.owner !== "erpx_test_admin" || row.lease !== `erpx-rust-test:${name.slice("erpx_dev_rust_".length)}`) {
      throw new Error("FINANCE_ORACLE_DATABASE_LEASE_INVALID");
    }
  } finally { await pool.end(); }
}
const app = join(caseDir, "apps/finance");
if (!(await stat(join(app, "next.config.mjs"))).isFile() || !(await stat(join(caseDir, "node_modules/next/dist/bin/next"))).isFile()) {
  throw new Error("FINANCE_ORACLE_CASE_INCOMPLETE");
}
const node = join(repo, ".runtime/node/node-v26.11.1-darwin-arm64/bin/node");
const native = JSON.stringify({privateBaseUrl:`http://127.0.0.1:${nativePort}`,accountOrigin:"https://account-dev-erpx.jesadakorn.com",holdingOrigins:["https://acme.jesadakorn.com","https://northstar.jesadakorn.com"],timeoutMs:5000});
const finance = JSON.stringify({privateBaseUrl:`http://127.0.0.1:${nativePort}`,holdings:[{origin:"https://acme.jesadakorn.com",holdingSlug:"acme",holdingId:"h001"}],timeoutMs:5000});
const log = await open(join(caseDir, "finance-next.log"), "a", 0o600);
const child = spawn(node, [join(caseDir, "node_modules/next/dist/bin/next"), "dev", app, "--webpack", "--hostname", "127.0.0.1", "--port", String(port)], {
  cwd: caseDir,
  env: {PATH: "/usr/bin:/bin:/usr/sbin:/sbin", NODE_ENV:"development", ERPX_ENVIRONMENT:"local", ERPX_PRODUCT_ENVIRONMENT:"development", ERPX_HOLDING_ROUTING:"enabled", ERPX_PRODUCT_ROUTING:"enabled", ERPX_PRODUCT_SSO:"enabled", ERPX_PUBLIC_ORIGIN:"https://acme.jesadakorn.com", ERPX_DATA_DIR:caseDir, ERPX_DATABASE_MANIFEST:manifestPath, ERPX_NATIVE_ACCOUNT_SESSION_CONFIG:native, ERPX_NATIVE_FINANCE_JOURNAL_CONFIG:finance, BETTER_AUTH_SECRET:randomBytes(32).toString("hex"), ERPX_BUILD_DIR:".next-finance-oracle", ERPX_REPOSITORY_ROOT:caseDir, ERPX_NODE_BIN:node, ERPX_APP_ID:"finance", ERPX_APP_PORT:String(port), NEXT_TELEMETRY_DISABLED:"1"},
  stdio:["ignore", log.fd, log.fd],
});
await log.close();
child.once("error", () => { process.exitCode = 1; });
child.once("exit", () => { process.exitCode = 1; });
for (const signal of ["SIGINT", "SIGTERM"] as const) process.once(signal, () => child.kill("SIGTERM"));
// Readiness is verified by the parent via the owned listener, not a startup log.
process.stdout.write("STARTED\n");

}
void main().catch(() => { process.stderr.write("FINANCE_ORACLE_START_FAILED\n"); process.exitCode = 1; });
