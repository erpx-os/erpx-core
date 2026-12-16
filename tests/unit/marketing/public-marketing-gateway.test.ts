import { createServer, request as httpRequest, type Server } from "node:http";
import { afterEach, describe, expect, it } from "vitest";
import { marketingPublicRoute, proxyNativeMarketingPublic } from "../../../scripts/local/native-api-proxy";

// Pure-transport pin for the anonymous public-form gateway mapping:
// /api/public/marketing/{slug}/{formId} -> native public-forms routes with
// route.ts ingress parity (ids/query, origin, content type, key, edge IP,
// 32 KiB body cap), registered-Host/Origin translation and `versioned`
// injection. Ephemeral loopback ports only; the fake native records hits.

type Hit = { method: string; url: string; headers: Record<string, string | string[] | undefined>; body: string };
let hits: Hit[] = [];
let servers: Server[] = [];

async function listen(server: Server) {
  servers.push(server);
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  return (server.address() as { port: number }).port;
}

async function fakeNative() {
  hits = [];
  const server = createServer((req, res) => {
    const chunks: Buffer[] = [];
    req.on("data", (chunk) => chunks.push(chunk as Buffer));
    req.on("end", () => {
      const body = Buffer.concat(chunks).toString("utf8");
      hits.push({ method: req.method ?? "", url: req.url ?? "", headers: req.headers, body });
      if (req.method === "POST" && body === "{x") {
        res.writeHead(422, { "Content-Type": "application/json" });
        res.end(JSON.stringify({ error: { code: "INVALID_JSON", message: "Invalid form submission." } }));
        return;
      }
      res.writeHead(req.method === "POST" ? 201 : 200, { "Content-Type": "application/json", "Cache-Control": "no-store" });
      res.end(JSON.stringify({ data: { ok: true } }));
    });
  });
  return `http://127.0.0.1:${await listen(server)}`;
}

async function gateway(base: string | undefined, host: string | undefined = "acme.jesadakorn.com", versioned = true) {
  const server = createServer((req, res) => {
    const route = marketingPublicRoute(req.url ?? "/");
    if (!route) { res.writeHead(404); res.end(); return; }
    void proxyNativeMarketingPublic({
      base: base ? new URL(base) : undefined, req, res, route, host,
      arrivingOrigin: "https://forms-dev-erpx.jesadakorn.com", versioned,
    });
  });
  return listen(server);
}

async function call(port: number, path: string, init: { method?: string; headers?: Record<string, string>; body?: string } = {}) {
  return await new Promise<{ status: number; text: string }>((resolve, reject) => {
    const req = httpRequest({ host: "127.0.0.1", port, path, method: init.method ?? "GET", headers: init.headers ?? {} }, (res) => {
      const chunks: Buffer[] = [];
      res.on("data", (chunk) => chunks.push(chunk as Buffer));
      res.on("end", () => resolve({ status: res.statusCode ?? 0, text: Buffer.concat(chunks).toString("utf8") }));
    });
    req.once("error", reject);
    if (init.body !== undefined) req.write(init.body);
    req.end();
  });
}

const validBody = JSON.stringify({ contactName: "Ab", contactDetail: "a@b.c", brief: "brief text", consentAccepted: true, source: "src" });
const postHeaders = (extra: Record<string, string> = {}): Record<string, string> => ({
  host: "forms-dev-erpx.jesadakorn.com", origin: "https://forms-dev-erpx.jesadakorn.com",
  "content-type": "application/json", "idempotency-key": "key-12345678", cookie: "session=secret", ...extra,
});

afterEach(async () => {
  await Promise.all(servers.map((server) => new Promise<void>((resolve) => server.close(() => resolve()))));
  servers = [];
});

describe("marketingPublicRoute", () => {
  it("decodes segments, flags any query and rejects trailing or dot segments", () => {
    expect(marketingPublicRoute("/api/public/marketing/acme/form%3A1")?.formId).toBe("form:1");
    expect(marketingPublicRoute("/api/public/marketing/acme/f1/extra")).toBeUndefined();
    expect(marketingPublicRoute("/api/public/marketing/acme/..")).toBeUndefined();
    expect(marketingPublicRoute("/api/public/marketing/acme/f1?")?.query).toBe(true);
    expect(marketingPublicRoute("/api/public/marketing/acme/f1")?.query).toBe(false);
  });
});

describe("proxyNativeMarketingPublic", () => {
  it("maps GET to presentation, drops the query, translates Host and strips cookies", async () => {
    const base = await fakeNative();
    const port = await gateway(base);
    const res = await call(port, "/api/public/marketing/acme/form-1?x=1", { headers: { host: "forms-dev-erpx.jesadakorn.com", cookie: "session=secret" } });
    expect(res.status).toBe(200);
    expect(hits).toHaveLength(1);
    expect(hits[0]!.url).toBe("/api/v1/holdings/acme/marketing/public-forms/form-1/presentation");
    expect(hits[0]!.headers.host).toBe("acme.jesadakorn.com");
    expect(hits[0]!.headers.cookie).toBeUndefined();
  });

  it("rejects an invalid slug with the presentation code before any forward", async () => {
    const base = await fakeNative();
    const port = await gateway(base);
    const res = await call(port, "/api/public/marketing/Acme/form-1");
    expect(res.status).toBe(422);
    expect(res.text).toContain("MARKETING_PUBLIC_FORM_INVALID");
    expect(hits).toHaveLength(0);
  });

  it("maps POST to submissions, injects versioned and derives the edge IP", async () => {
    const base = await fakeNative();
    const port = await gateway(base);
    const res = await call(port, "/api/public/marketing/acme/form-1", { method: "POST", headers: postHeaders(), body: validBody });
    expect(res.status).toBe(201);
    expect(hits[0]!.url).toBe("/api/v1/holdings/acme/marketing/public-forms/form-1/submissions");
    expect(JSON.parse(hits[0]!.body).versioned).toBe(true);
    expect(hits[0]!.headers.origin).toBe("https://acme.jesadakorn.com");
    expect(hits[0]!.headers["x-erpx-public-ip"]).toBe("local");
    expect(hits[0]!.headers.cookie).toBeUndefined();
    const spoof = await call(port, "/api/public/marketing/acme/form-1", {
      method: "POST", headers: postHeaders({ "cf-connecting-ip": "203.0.113.7" }),
      body: JSON.stringify({ versioned: false, contactName: "Ab", contactDetail: "a@b.c", brief: "brief text", consentAccepted: true, source: "src" }),
    });
    expect(spoof.status).toBe(201);
    expect(JSON.parse(hits[1]!.body).versioned).toBe(true);
    expect(hits[1]!.headers["x-erpx-public-ip"]).toBe("203.0.113.7");
  });

  it("keeps route.ts POST ingress order and codes with no forward on failure", async () => {
    const base = await fakeNative();
    const port = await gateway(base);
    const query = await call(port, "/api/public/marketing/acme/form-1?x=1", { method: "POST", headers: postHeaders(), body: validBody });
    expect([query.status, query.text]).toEqual([422, expect.stringContaining("MARKETING_PUBLIC_SUBMISSION_INVALID")]);
    const bare = await call(port, "/api/public/marketing/acme/form-1?", { method: "POST", headers: postHeaders(), body: validBody });
    expect(bare.status).toBe(422);
    const origin = await call(port, "/api/public/marketing/acme/form-1", { method: "POST", headers: postHeaders({ origin: "https://evil.example" }), body: validBody });
    expect([origin.status, origin.text]).toEqual([403, expect.stringContaining("ORIGIN_FORBIDDEN")]);
    const ct = await call(port, "/api/public/marketing/acme/form-1", { method: "POST", headers: postHeaders({ "content-type": "text/plain", "idempotency-key": "" }), body: validBody });
    expect([ct.status, ct.text]).toEqual([415, expect.stringContaining("CONTENT_TYPE_UNSUPPORTED")]);
    const noKey = postHeaders(); delete noKey["idempotency-key"];
    const key = await call(port, "/api/public/marketing/acme/form-1", { method: "POST", headers: noKey, body: validBody });
    expect([key.status, key.text]).toEqual([422, expect.stringContaining("COMMAND_KEY_REQUIRED")]);
    const cf = await call(port, "/api/public/marketing/acme/form-1", { method: "POST", headers: postHeaders({ "cf-connecting-ip": "203.0.113.7, 198.51.100.2" }), body: validBody });
    expect([cf.status, cf.text]).toEqual([422, expect.stringContaining("MARKETING_PUBLIC_SUBMISSION_INVALID")]);
    expect(hits).toHaveLength(0);
  });

  it("forwards malformed JSON verbatim and caps the body at 32 KiB", async () => {
    const base = await fakeNative();
    const port = await gateway(base);
    const bad = await call(port, "/api/public/marketing/acme/form-1", { method: "POST", headers: postHeaders(), body: "{x" });
    expect(bad.status).toBe(422);
    expect(bad.text).toContain("INVALID_JSON");
    expect(hits[0]!.body).toBe("{x");
    const big = await call(port, "/api/public/marketing/acme/form-1", { method: "POST", headers: postHeaders(), body: "a".repeat(40000) });
    expect([big.status, big.text]).toEqual([413, expect.stringContaining("BODY_TOO_LARGE")]);
    expect(hits).toHaveLength(1);
  });

  it("fails closed for an unknown slug and an absent native base", async () => {
    const base = await fakeNative();
    const unknown = await gateway(base, "");
    const res = await call(unknown, "/api/public/marketing/acme/form-1", { method: "POST", headers: postHeaders(), body: validBody });
    expect([res.status, res.text]).toEqual([404, expect.stringContaining('"NOT_FOUND"')]);
    const down = await gateway(undefined);
    const get = await call(down, "/api/public/marketing/acme/form-1");
    expect([get.status, get.text]).toEqual([503, expect.stringContaining("MARKETING_PUBLIC_FORM_UNAVAILABLE")]);
    expect(hits).toHaveLength(0);
  });
});
