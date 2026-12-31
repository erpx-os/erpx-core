import { join, resolve } from "node:path";

export function scannerEnvironment(root: string, environment: NodeJS.ProcessEnv = process.env) {
  const provider = environment.ERPX_CLAMAV_PROVIDER || undefined;
  if (provider && provider !== "clamd" && provider !== "clamscan") return {};
  const socket = environment.ERPX_CLAMD_SOCKET || undefined;
  const standard = socket ? resolve(root, socket) === resolve(root, ".scratch/dev/clamav/clamd.sock") : false;
  if (!provider && socket && !standard && environment.ERPX_CLAMSCAN_BIN) return {};
  const resolved = provider ?? (socket && !standard ? "clamd" : "clamscan");
  return {
    ERPX_CLAMAV_PROVIDER: resolved,
    ...(resolved === "clamscan" ? { ERPX_CLAMSCAN_BIN: environment.ERPX_CLAMSCAN_BIN ?? "/opt/homebrew/bin/clamscan" } : { ERPX_CLAMD_SOCKET: socket ?? join(root, ".scratch/dev/clamav/clamd.sock") }),
    ERPX_CLAMAV_DATABASE_DIR: environment.ERPX_CLAMAV_DATABASE_DIR ?? join(root, ".scratch/dev/clamav/db"),
    ERPX_CLAMAV_VERSION: environment.ERPX_CLAMAV_VERSION ?? "1.5.5",
  };
}

const scannerKeys = ["ERPX_CLAMAV_PROVIDER", "ERPX_CLAMD_SOCKET", "ERPX_CLAMSCAN_BIN", "ERPX_CLAMAV_DATABASE_DIR", "ERPX_CLAMAV_VERSION"] as const;
export function scannerChildEnvironment(root: string, base: NodeJS.ProcessEnv, source: NodeJS.ProcessEnv = base) {
  const env = { ...base };
  for (const key of scannerKeys) delete env[key];
  return { ...env, ...scannerEnvironment(root, source) };
}
