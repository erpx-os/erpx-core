/** Isolated Finance-root gateway fixture. It calls the actual gateway proxy;
 * only the test-owned loopback listener and native upstream are configurable.
 * No cookies, request headers, or upstream responses are logged. */
import { createServer } from "node:http";
import { nativeApiBase, proxyNativeApi } from "../../local/native-api-proxy";

// Disabled until the native upstream PID, working directory and case-specific
// health proof are verified by a crash-safe supervisor before any cookie is sent.
throw new Error("FINANCE_ORACLE_PROXY_UNAVAILABLE");

const listenPort = Number(process.env.ERPX_FINANCE_ORACLE_GATEWAY_PORT);
const upstreamPort = Number(process.env.ERPX_FINANCE_ORACLE_NATIVE_PORT);
if (![listenPort, upstreamPort].every((port) => Number.isInteger(port) && port >= 3200 && port <= 3299) || listenPort === upstreamPort) {
  throw new Error("FINANCE_ORACLE_PORTS_INVALID");
}
const environment: NodeJS.ProcessEnv = {...process.env, ERPX_DEV_NATIVE_API: `http://127.0.0.1:${upstreamPort}`};
const resolved = nativeApiBase(environment);
if (!resolved) throw new Error("FINANCE_ORACLE_UPSTREAM_INVALID");
const upstream: URL = resolved!;

const server = createServer((req, res) => {
  if (req.method !== "GET" || !(req.url ?? "").split("?")[0]!.match(/^\/api\/v1\/holdings\/[^/]+\/finance$/)) {
    res.writeHead(404).end();
    return;
  }
  void proxyNativeApi({base: upstream, req, res, requiresSession: true}).catch(() => {
    if (!res.headersSent) res.writeHead(503, {"Content-Type": "application/json"});
    res.end(JSON.stringify({error: {code: "FINANCE_ORACLE_PROXY_UNAVAILABLE", message: "Gateway unavailable."}}));
  });
});
server.listen(listenPort, "127.0.0.1", () => process.stdout.write("READY\n"));
for (const signal of ["SIGINT", "SIGTERM"] as const) process.on(signal, () => server.close());
