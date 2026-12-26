import { createServer, request, type IncomingMessage } from "node:http";
import type { AddressInfo } from "node:net";
import { afterAll, describe, expect, it, vi } from "vitest";
import { isShellBundlePath, proxyShellBundle, respondToShellBundleMethod } from "../../../scripts/local/native-api-proxy";

describe("shell bundle path matcher", () => {
  it("matches dom and blitz indexes and assets with queries", () => {
    for (const url of ["/dom", "/dom/", "/dom/assets/erpx-launcher-abc.js", "/dom/?task=t1", "/dom/assets/app.wasm?v=2", "/blitz", "/blitz/", "/blitz/assets/app.js?x=1"]) {
      expect(isShellBundlePath(url), url).toBe(true);
    }
  });

  it("rejects lookalikes and unrelated prefixes", () => {
    for (const url of ["/domx", "/domx/y", "/blitzx/", "/api/dom/", "/support/local", "/DOM/", "/Blitz/", "//dom/", "/dom%2f..", "/", "/api/health"]) {
      expect(isShellBundlePath(url), url).toBe(false);
    }
  });
});

describe("shell bundle method gate", () => {
  it("admits GET and HEAD without responding", () => {
    for (const method of ["GET", "HEAD"]) {
      const res = { writeHead: vi.fn(), end: vi.fn() };
      expect(respondToShellBundleMethod(res as never, method)).toBe(false);
      expect(res.writeHead).not.toHaveBeenCalled();
      expect(res.end).not.toHaveBeenCalled();
    }
  });

  it("rejects writes with 405 and Allow GET, HEAD", () => {
    for (const method of ["POST", "PUT", "PATCH", "DELETE", "OPTIONS", undefined]) {
      const res = { writeHead: vi.fn(), end: vi.fn() };
      expect(respondToShellBundleMethod(res as never, method)).toBe(true);
      expect(res.writeHead).toHaveBeenCalledWith(405, { Allow: "GET, HEAD", "Cache-Control": "private, no-store" });
      expect(res.end).toHaveBeenCalledOnce();
    }
  });
});

type Seen = { method?: string; url?: string; host?: string | string[]; cookie?: string | string[]; forged?: string | string[] };

const seen: Seen = {};
const upstream = createServer((req, res) => {
  seen.method = req.method;
  seen.url = req.url;
  seen.host = req.headers.host;
  seen.cookie = req.headers.cookie;
  seen.forged = req.headers["x-erpx-forged"];
  res.writeHead(200, { "Content-Type": "text/html; charset=utf-8", "X-Upstream": "pda" });
  res.end("<html>dom</html>");
});
const upstreamBase = await new Promise<URL>((resolve) => {
  upstream.listen(0, "127.0.0.1", () => resolve(new URL(`http://127.0.0.1:${(upstream.address() as AddressInfo).port}`)));
});

function gatewayWith(base: URL) {
  return createServer((req: IncomingMessage, res) => {
    void (async () => {
      if (!isShellBundlePath(req.url ?? "/")) { res.writeHead(404); res.end(); return; }
      if (respondToShellBundleMethod(res, req.method)) return;
      await proxyShellBundle({ base, req, res, url: req.url ?? "/" });
    })();
  });
}

const gateway = gatewayWith(upstreamBase);
const gatewayPort = await new Promise<number>((resolve) => {
  gateway.listen(0, "127.0.0.1", () => resolve((gateway.address() as AddressInfo).port));
});

function callGateway(path: string, method = "GET") {
  return new Promise<{ status: number; headers: IncomingMessage["headers"]; body: string }>((resolve, reject) => {
    const req = request({ host: "127.0.0.1", port: gatewayPort, path, method, headers: { host: "acme.jesadakorn.com", cookie: "session=synthetic-test", "x-erpx-forged": "1" } }, (res) => {
      const chunks: Buffer[] = [];
      res.on("data", (chunk: Buffer) => chunks.push(chunk));
      res.once("end", () => resolve({ status: res.statusCode ?? 0, headers: res.headers, body: Buffer.concat(chunks).toString("utf8") }));
    });
    req.once("error", reject);
    req.end();
  });
}

afterAll(async () => {
  await Promise.all([
    new Promise<void>((resolve) => gateway.close(() => resolve())),
    new Promise<void>((resolve) => upstream.close(() => resolve())),
  ]);
});

describe("shell bundle proxy", () => {
  it("preserves registered Host, path, query and cookie while stripping forged internal headers", async () => {
    const res = await callGateway("/dom/?task=t1");
    expect(res.status).toBe(200);
    expect(res.body).toBe("<html>dom</html>");
    expect(res.headers["x-upstream"]).toBe("pda");
    expect(seen).toMatchObject({ method: "GET", url: "/dom/?task=t1", host: "acme.jesadakorn.com", cookie: "session=synthetic-test" });
    expect(seen.forged).toBeUndefined();
  });

  it("proxies blitz assets and HEAD without a body", async () => {
    const get = await callGateway("/blitz/assets/app.js");
    expect(get.status).toBe(200);
    expect(seen.url).toBe("/blitz/assets/app.js");
    const head = await callGateway("/dom/", "HEAD");
    expect(head.status).toBe(200);
    expect(head.body).toBe("");
    expect(seen.method).toBe("HEAD");
  });

  it("gates POST at the gateway before any upstream call", async () => {
    seen.method = undefined;
    const res = await callGateway("/dom/", "POST");
    expect(res.status).toBe(405);
    expect(res.headers.allow).toBe("GET, HEAD");
    expect(seen.method).toBeUndefined();
  });

  it("returns 502 when the native bundle owner is unavailable", async () => {
    const probe = createServer();
    const closedPort = await new Promise<number>((resolve) => {
      probe.listen(0, "127.0.0.1", () => resolve((probe.address() as AddressInfo).port));
    });
    await new Promise<void>((resolve) => probe.close(() => resolve()));
    const dead = gatewayWith(new URL(`http://127.0.0.1:${closedPort}`));
    const deadPort = await new Promise<number>((resolve) => {
      dead.listen(0, "127.0.0.1", () => resolve((dead.address() as AddressInfo).port));
    });
    try {
      const body = await new Promise<{ status: number; text: string }>((resolve, reject) => {
        const req = request({ host: "127.0.0.1", port: deadPort, path: "/dom/", headers: { host: "acme.jesadakorn.com" } }, (res) => {
          const chunks: Buffer[] = [];
          res.on("data", (chunk: Buffer) => chunks.push(chunk));
          res.once("end", () => resolve({ status: res.statusCode ?? 0, text: Buffer.concat(chunks).toString("utf8") }));
        });
        req.once("error", reject);
        req.end();
      });
      expect(body.status).toBe(502);
      expect(body.text).toBe("Bad Gateway\n");
    } finally {
      await new Promise<void>((resolve) => dead.close(() => resolve()));
    }
  });
});
