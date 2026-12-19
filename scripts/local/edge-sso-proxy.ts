import { request as httpRequest, type IncomingMessage, type ServerResponse } from "node:http";

const holdingHosts = new Set([
  "acme.jesadakorn.com",
  "northstar.jesadakorn.com",
  "admin.jesadakorn.com",
  "ezze-dev.jesadakorn.com",
]);

export function edgeSsoBase(environment: Readonly<Record<string, string | undefined>>): URL | undefined {
  const raw = environment.ERPX_DEV_EDGE_SSO_UPSTREAM;
  if (raw === undefined || raw === "") return undefined;
  let base: URL;
  try { base = new URL(raw); } catch { throw new Error("INVALID_DEV_EDGE_SSO_UPSTREAM"); }
  if (base.protocol !== "http:" || !["127.0.0.1", "localhost"].includes(base.hostname) || base.pathname !== "/" || base.search !== "" || base.hash !== "" || base.username !== "" || base.password !== "") throw new Error("INVALID_DEV_EDGE_SSO_UPSTREAM");
  return base;
}

export function edgeSsoDelegated(environment: Readonly<Record<string, string | undefined>>, host: string | undefined, method: string | undefined, url: string): boolean {
  if (environment.ERPX_DEV_EDGE_SSO !== "enabled") return false;
  if (method !== "GET" || !host) return false;
  const normalized = host.toLowerCase().replace(/:443$/, "");
  const path = url.split("?")[0];
  if (normalized === "account-dev-erpx.jesadakorn.com") return path === "/sso/authorize";
  return holdingHosts.has(normalized) && (path === "/login" || path === "/sso/start" || path === "/sso/callback");
}

export async function proxyEdgeSso(options: { base: URL | undefined; req: IncomingMessage; res: ServerResponse }): Promise<void> {
  const { base, req, res } = options;
  if (!base) throw new Error("INVALID_DEV_EDGE_SSO_UPSTREAM");
  const headers = { ...req.headers };
  for (const name of Object.keys(headers)) {
    if (["forwarded", "x-forwarded-host", "x-forwarded-proto", "x-forwarded-port", "x-original-host", "x-forwarded-for", "x-real-ip"].includes(name.toLowerCase())) delete headers[name];
  }
  delete headers["x-erpx-workspace-preview"];
  await new Promise<void>((resolve, reject) => {
    const upstream = httpRequest({ host: "127.0.0.1", port: Number(base.port || 80), method: req.method, path: req.url, headers }, response => {
      res.writeHead(response.statusCode ?? 502, response.statusMessage, response.headers);
      response.pipe(res);
      response.once("end", resolve);
      response.once("error", reject);
    });
    req.once("aborted", () => upstream.destroy());
    res.once("close", () => { if (!res.writableFinished) upstream.destroy(); });
    upstream.once("error", reject);
    req.pipe(upstream);
  });
}
