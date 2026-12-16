/** Immutable arguments for the dedicated 18.6 test cluster. This module never
 * starts a process; a reviewed supervisor must verify paths, ownership, binary
 * version, port availability and parent/child identity before using the plan. */
import { join, resolve } from "node:path";

const binaryRoot = "/Library/Application Support/ERPX/runtime/postgres/bin";
const runPattern = /^[a-f0-9]{24}$/;
export type ClusterPlan = Readonly<{
  initdb: string; postgres: string; data: string; socket: string; passwordFile: string;
  initdbArgs: readonly string[]; postgresArgs: readonly string[];
}>;

export function clusterPlan(casePath: string, run: string): ClusterPlan {
  const absolute = resolve(casePath);
  if (!runPattern.test(run) || absolute !== casePath || !absolute.endsWith(`/finance-oracle-${run}`)) {
    throw new Error("FINANCE_ORACLE_CASE_INVALID");
  }
  const data = join(absolute, "postgres-data");
  const socket = join(absolute, "postgres-socket");
  const passwordFile = join(absolute, "postgres-admin-password");
  return Object.freeze({
    initdb: join(binaryRoot, "initdb"), postgres: join(binaryRoot, "postgres"), data, socket, passwordFile,
    initdbArgs: Object.freeze(["-D", data, "-U", `erpxo_${run}_admin`, "--pwfile", passwordFile,
      "--auth-local=scram-sha-256", "--auth-host=scram-sha-256", "--encoding=UTF8", "--locale=C"]),
    postgresArgs: Object.freeze(["-D", data, "-h", "127.0.0.1", "-p", "55432", "-k", socket,
      "-c", "ssl=off", "-c", "logging_collector=off"]),
  });
}
