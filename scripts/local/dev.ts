import { hasPortListener } from "./port-listeners";
import { existsSync, mkdirSync, openSync, closeSync, readFileSync, unlinkSync, writeFileSync } from "node:fs";
import { resolve, dirname } from "node:path";
import { connect } from "node:net";
import { execFileSync } from "node:child_process";
import { appDefinition } from "@erpx/platform-contracts/apps";
import {holdingRoutingEnabled,activeHoldingHosts,accountDevelopmentOrigin} from '@erpx/platform-runtime-ui/lib/holding-hosts';
import { prepareNextDevelopment } from "./prepare-next-development";
import { expandNativeApiPaths, loadNativeApiPaths } from "./native-api-paths";
import { nativeApiBase } from "./native-api-proxy";
import { pinnedNode } from "./app-task";
import { scannerChildEnvironment } from "./scanner-environment";

const root = resolve(import.meta.dirname, "../..");
if (Bun.version !== "1.4.3") throw new Error("Development requires Bun 1.4.3.");
const args = process.argv.slice(2).filter(value => value !== "--");
const selected: string[] = [];
for (const arg of args) {
  if (!arg.startsWith("--app=")) throw new Error(`UNKNOWN_DEVELOPMENT_OPTION:${arg}`);
  for (const id of arg.slice(6).split(",")) { appDefinition(id); selected.push(id); }
}
const occupied = hasPortListener(3100) || await new Promise<boolean>(done => {
  const socket = connect({ host: "127.0.0.1", port: 3100 });
  socket.once("connect", () => { socket.destroy(); done(true); }); socket.once("error", () => done(false));
});
if (occupied) {
  const listeners = execFileSync("lsof", ["-nP", "-tiTCP:3100", "-sTCP:LISTEN"], { encoding: "utf8" }).trim().split(/\s+/).filter(Boolean);
  if (!listeners.length) throw new Error("DEVELOPMENT_PORT_OWNER_UNAVAILABLE:3100");
  for (const pid of listeners) {
    const cwd = execFileSync("lsof", ["-a", "-p", pid, "-d", "cwd", "-Fn"], { encoding: "utf8" }).split("\n").find(line => line.startsWith("n"))?.slice(1);
    const command = execFileSync("ps", ["-p", pid, "-o", "command="], { encoding: "utf8" });
    if (cwd !== root || !/(?:gateway\.mjs|next-server|next dev)/.test(command)) throw new Error("DEVELOPMENT_PORT_OCCUPIED_BY_ANOTHER_PROJECT:3100");
  }
  if (selected.length) {
    const previewFile = resolve(root, ".scratch/dev/apps/preview.json");
    if (!existsSync(previewFile)) throw new Error("EXISTING_DEVELOPMENT_GATEWAY_REQUIRED_FOR_APP_PREWARM");
    const token = JSON.parse(readFileSync(previewFile,"utf8")).token;
    execFileSync(pinnedNode(),[resolve(root,'scripts/local/prewarm-apps.mjs')],{cwd:root,
      input:JSON.stringify({version:1,port:3100,token,apps:[...new Set(selected)].map(id=>holdingRoutingEnabled(process.env)&&id!=='account'?{id,host:activeHoldingHosts()[0].hostname,path:`/__erpx/${id}/api/health`}:{id,host:new URL(id==='account'&&holdingRoutingEnabled(process.env)?accountDevelopmentOrigin():appDefinition(id).origin).host})}),stdio:['pipe','pipe','inherit']});
  }
  console.log("Reusing the existing ERPX development server on 3100."); process.exit(0);
}
const directory = resolve(root, ".scratch/dev"); mkdirSync(directory, { recursive: true, mode: 0o700 });
const lock = resolve(directory, "gateway-start.lock");
if (existsSync(lock)) {
  const pid = Number(readFileSync(lock, "utf8"));
  let alive = false; try { process.kill(pid, 0); alive = true; } catch { /* stale owned startup */ }
  if (alive) throw new Error("DEVELOPMENT_GATEWAY_START_IN_PROGRESS");
  unlinkSync(lock);
}
const descriptor = openSync(lock, "wx", 0o600); writeFileSync(descriptor, String(process.pid)); closeSync(descriptor);
let styleWatcher:ReturnType<typeof import('./workspace-style-watcher').watchWorkspaceStyleSources>|undefined;
try {
  prepareNextDevelopment(root);
  if (!process.env.ERPX_DEV_NATIVE_PATHS) {
    const file = resolve(root, "scripts/local/native-api-paths.json");
    if (existsSync(file)) {
      const expanded = expandNativeApiPaths(loadNativeApiPaths(file), activeHoldingHosts());
      if (expanded.paths) process.env.ERPX_DEV_NATIVE_PATHS = expanded.paths;
      if (expanded.rewrites && !process.env.ERPX_DEV_NATIVE_REWRITES) process.env.ERPX_DEV_NATIVE_REWRITES = expanded.rewrites;
    }
  }
  const portalBase = nativeApiBase(process.env);
  if (portalBase && portalBase.hostname === "127.0.0.1" && portalBase.port && !portalBase.username && !portalBase.password) {
    const portalHoldings = activeHoldingHosts().filter(holding => holding.holdingId === "h001")
      .map(({ hostname, holdingSlug, holdingId }) => ({ origin: `https://${hostname}`, holdingSlug, holdingId }));
    if (!process.env.ERPX_NATIVE_LEGAL_PORTAL_CONFIG && portalHoldings.length)
      process.env.ERPX_NATIVE_LEGAL_PORTAL_CONFIG = JSON.stringify({ privateBaseUrl: portalBase.origin, timeoutMs: 10000, holdings: portalHoldings });
    if (!process.env.ERPX_NATIVE_CUSTOMER_PORTAL_CONFIG && portalHoldings.length)
      process.env.ERPX_NATIVE_CUSTOMER_PORTAL_CONFIG = JSON.stringify({ privateBaseUrl: portalBase.origin, timeoutMs: 10000, holdings: portalHoldings });
    if (!process.env.ERPX_NATIVE_SALES_FOLLOWUPS_CONFIG && portalHoldings.length)
      process.env.ERPX_NATIVE_SALES_FOLLOWUPS_CONFIG = JSON.stringify({ privateBaseUrl: portalBase.origin, timeoutMs: 10000, holdings: portalHoldings });
    if (!process.env.ERPX_NATIVE_CUSTOMER_360_READ_CONFIG && portalHoldings.length)
      process.env.ERPX_NATIVE_CUSTOMER_360_READ_CONFIG = JSON.stringify({ privateBaseUrl: portalBase.origin, timeoutMs: 10000, portalHoldingSlug: portalHoldings[0].holdingSlug, holdings: portalHoldings.map(h => ({ ...h, companyId: 'acme-co' })) });
    if (!process.env.ERPX_NATIVE_MARKETING_LEAD_CONFIG && portalHoldings.length)
      process.env.ERPX_NATIVE_MARKETING_LEAD_CONFIG = JSON.stringify({ privateBaseUrl: portalBase.origin, timeoutMs: 10000, holdings: portalHoldings });
    if (!process.env.ERPX_NATIVE_PMS_REFUND_CONTEXT_CONFIG && portalHoldings.length)
      process.env.ERPX_NATIVE_PMS_REFUND_CONTEXT_CONFIG = JSON.stringify({ privateBaseUrl: portalBase.origin, timeoutMs: 10000, holdings: portalHoldings });
    if (!process.env.ERPX_NATIVE_HOME_METRICS_CONFIG && portalHoldings.length)
      process.env.ERPX_NATIVE_HOME_METRICS_CONFIG = JSON.stringify({ privateBaseUrl: portalBase.origin, timeoutMs: 10000, holdings: portalHoldings });
    if (!process.env.ERPX_NATIVE_TALENT_READ_CONFIG && portalHoldings.length)
      process.env.ERPX_NATIVE_TALENT_READ_CONFIG = JSON.stringify({ privateBaseUrl: portalBase.origin, timeoutMs: 10000, holdings: portalHoldings });
  }
  const styles=await import('../assets/workspace-styles');
  styleWatcher=(await import('./workspace-style-watcher')).watchWorkspaceStyleSources(root,styles.refreshWorkspaceStyles().files);
  const bundled = await Bun.build({ entrypoints: [resolve(root, "scripts/local/dev-gateway.ts")], outdir: directory,
    target: "node", format: "esm", naming: "gateway.mjs", env: "disable" });
  if (!bundled.success) throw new Error(bundled.logs.map(log => log.message).join("\n"));
  const node = pinnedNode();
  const child = Bun.spawn([node, resolve(directory, "gateway.mjs")], { cwd: root, stdin: "inherit", stdout: "inherit", stderr: "inherit",
    env: { ...scannerChildEnvironment(root, process.env), ERPX_REPOSITORY_ROOT: root, ERPX_NODE_BIN: node,
      ERPX_DEV_PREWARM: [...new Set(selected)].join(","), PATH: dirname(process.execPath) + ":" + process.env.PATH } });
  writeFileSync(resolve(directory, "gateway.pid"), String(child.pid) + "\n", { mode: 0o600 });
  // The one-off parser/bundler graph is no longer needed. Keep only the small
  // watcher text snapshot while the independent Node gateway serves requests.
  Bun.gc(true);
  for (const signal of ["SIGTERM", "SIGINT"] as const) process.on(signal, () => child.kill(signal));
  process.exitCode = await child.exited;
} finally { styleWatcher?.close();if (existsSync(lock) && readFileSync(lock, "utf8") === String(process.pid)) unlinkSync(lock); }
