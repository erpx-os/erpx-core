import { resolve } from "node:path";
import { existsSync, readFileSync } from "node:fs";
import { appDefinition } from "@erpx/platform-contracts/apps";

const root = resolve(import.meta.dirname, "../..");
export function pinnedNode() {
  const node = process.env.ERPX_NODE_BIN ?? resolve(root, ".runtime/node/node-v26.11.1-darwin-arm64/bin/node");
  if (!existsSync(node) || Bun.spawnSync([node, "--version"]).stdout.toString().trim() !== "v26.11.1") throw new Error("NODE_26_11_1_REQUIRED");
  return node;
}
export function scannerEnv(environment: NodeJS.ProcessEnv = process.env) {
  const provider = environment.ERPX_CLAMAV_PROVIDER || undefined;
  if (provider && provider !== "clamd" && provider !== "clamscan") return {};
  if (!provider && environment.ERPX_CLAMSCAN_BIN && environment.ERPX_CLAMD_SOCKET) return {};
  const resolved = provider ?? (environment.ERPX_CLAMD_SOCKET ? "clamd" : "clamscan");
  return {
    ERPX_CLAMAV_PROVIDER: resolved,
    ...(resolved === "clamscan" ? { ERPX_CLAMSCAN_BIN: environment.ERPX_CLAMSCAN_BIN ?? "/opt/homebrew/bin/clamscan" } : { ERPX_CLAMD_SOCKET: environment.ERPX_CLAMD_SOCKET ?? resolve(root, ".scratch/dev/clamav/clamd.sock") }),
    ERPX_CLAMAV_DATABASE_DIR: environment.ERPX_CLAMAV_DATABASE_DIR ?? resolve(root, ".scratch/dev/clamav/db"),
    ERPX_CLAMAV_VERSION: environment.ERPX_CLAMAV_VERSION ?? "1.5.5",
  };
}
export function appTaskArguments(id: string, mode: "dev" | "build", port?: number, bundler = "webpack") {
  const directory = appDefinition(id).directory;
  if (!["webpack", "turbopack"].includes(bundler)) throw new Error("UNKNOWN_APP_BUNDLER");
  const argv = [resolve(root, "node_modules/next/dist/bin/next"), mode, resolve(root, directory), `--${bundler}`];
  if (mode === "dev") {
    if (!port || port < 3200 || port > 3299) throw new Error("OWNED_APP_PORT_REQUIRED");
    argv.push("--port", String(port), "--hostname", "127.0.0.1");
  }
  return argv;
}
if (import.meta.main) {
  const [mode, ...args] = process.argv.slice(2), selected = args.find(arg => arg.startsWith("--app="))?.slice(6);
  if (!selected || !["dev", "build"].includes(mode)) throw new Error("EXPLICIT_APP_TASK_REQUIRED");
  if(mode === "build"){
    (await import('../assets/workspace-styles')).refreshWorkspaceStyles();
    const settings=JSON.parse(readFileSync(resolve(root,"scripts/local/workspace-settings.json"),"utf8"));
    await (await import("./isolated-app-build")).buildIsolatedApp(selected,settings.bundlers[selected]??"webpack");
    process.exit(0);
  }
  throw new Error('DEVELOPMENT_REQUIRES_ROOT_SUPERVISOR:use bun run dev -- --app='+selected);
}
