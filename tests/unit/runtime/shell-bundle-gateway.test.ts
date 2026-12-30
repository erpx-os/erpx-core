import { createServer, request, type IncomingMessage } from "node:http";
import { readFileSync } from "node:fs";
import { connect, type AddressInfo } from "node:net";
import { afterAll, describe, expect, it, vi } from "vitest";
import { isPmsRecordShellPath, isShellBundlePath, isSupportShellPath, pmsRecordPathSlug, proxyShellBundle, respondToShellBundleMethod, supportPathSlug } from "../../../scripts/local/native-api-proxy";
import { accountLoginBundleUrl } from "../../../scripts/local/native-account-cutover";
import { financeReportsCompanyPagePath, financeReportsCompanyPageSlug, financeReportsCompanyRoute, financeSalesReceiptListRoute, financeSalesReceiptListSlug, financeSalesReceiptPagePath, financeSalesReceiptSlug, isFinanceReportsCompanyShortPath, isFinanceSalesReceiptListShortPath } from "../../../scripts/local/native-cutover-routes";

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

describe("pms record shell path matcher", () => {
  it("permits every registered PMS record kind in the plain housekeeping shape", () => {
    for (const kind of ["pms_record", "pms_entry", "pms_hotel_sources", "pms_hotel_record"]) {
      const url = `/front/acme/co1/pms/housekeeping/records/${kind}/t1/overview`;
      expect(isPmsRecordShellPath(url, "acme"), url).toBe(true);
      expect(isShellBundlePath(url), url).toBe(false);
    }
  });

  it("permits holding and department housekeeping record shapes and queries", () => {
    for (const url of [
      "/front/acme/co1/pms/holding/housekeeping/records/pms_record/t1/overview",
      "/front/acme/co1/pms/departments/dp1/housekeeping/records/pms_record/t1/overview",
      "/front/acme/co1/pms/departments/dp1/housekeeping/records/pms_entry/e1/overview",
      "/front/acme/co1/pms/housekeeping/records/pms_record/t1/overview?tab=overview",
    ]) {
      expect(isPmsRecordShellPath(url, "acme"), url).toBe(true);
    }
  });

  it("permits 100 character segments and plain punctuation in company and id", () => {
    const id100 = "a".repeat(100);
    const co100 = "c".repeat(100);
    const dp100 = "d".repeat(100);
    for (const url of [
      `/front/acme/co1/pms/housekeeping/records/pms_record/${id100}/overview`,
      `/front/acme/${co100}/pms/housekeeping/records/pms_record/t1/overview`,
      `/front/acme/co1/pms/departments/${dp100}/housekeeping/records/pms_record/t1/overview`,
      "/front/acme/co-1_2/pms/housekeeping/records/pms_record/t-1_2.3/overview",
    ]) {
      expect(isPmsRecordShellPath(url, "acme"), url).toBe(true);
    }
  });

  it("counts Unicode code points, not UTF-16 units or bytes, toward the 100 limit", () => {
    const astral100 = "\u{1f600}".repeat(100);
    const astral101 = "\u{1f600}".repeat(101);
    const bmp100 = "\u00e9".repeat(100);
    expect(isPmsRecordShellPath(`/front/acme/co1/pms/housekeeping/records/pms_record/${astral100}/overview`, "acme")).toBe(true);
    expect(isPmsRecordShellPath(`/front/acme/${astral100}/pms/housekeeping/records/pms_record/t1/overview`, "acme")).toBe(true);
    expect(isPmsRecordShellPath(`/front/acme/co1/pms/housekeeping/records/pms_record/${bmp100}/overview`, "acme")).toBe(true);
    expect(isPmsRecordShellPath(`/front/acme/co1/pms/housekeeping/records/pms_record/${astral101}/overview`, "acme"), "101 astral").toBe(false);
    expect(isPmsRecordShellPath(`/front/acme/co1/pms/housekeeping/records/pms_record/${"e\u0301".repeat(51)}/overview`, "acme"), "102 combining").toBe(false);
    expect(isPmsRecordShellPath(`/front/acme/co1/pms/housekeeping/records/pms_record/${"e\u0301".repeat(50)}/overview`, "acme"), "100 combining").toBe(true);
  });

  it("rejects every record link when the holding slug gate is disabled", () => {
    const url = "/front/acme/co1/pms/housekeeping/records/pms_record/t1/overview";
    for (const slug of [null, undefined, ""] as const) {
      expect(isPmsRecordShellPath(url, slug), String(slug)).toBe(false);
    }
  });

  it("rejects wrong scope, app, kind, section and shape", () => {
    for (const url of [
      "/front/other/co1/pms/housekeeping/records/pms_record/t1/overview",
      "/front/ACME/co1/pms/housekeeping/records/pms_record/t1/overview",
      "/front/acme/co1/pos/housekeeping/records/pms_record/t1/overview",
      "/holdings/acme/co1/pms/housekeeping/records/pms_record/t1/overview",
      "/front/acme/co1/pms/rooms/records/pms_record/t1/overview",
      "/front/acme/co1/pms/housekeeping/records/pms_unknown/t1/overview",
      "/front/acme/co1/pms/housekeeping/records/PMS_RECORD/t1/overview",
      "/front/acme/co1/pms/housekeeping/records/pms_record/t1/details",
      "/front/acme/co1/pms/housekeeping/records/pms_record/t1/Overview",
      "/front/acme/co1/pms/housekeeping/records/pms_record/t1",
      "/front/acme/co1/pms/housekeeping/records/pms_record/t1/overview/",
      "/front/acme/co1/pms/housekeeping/records/pms_record/t1/overview/extra",
      "/front/acme/co1/pms/housekeeping/pms_record/t1/overview",
      "/front/acme/co1/pms/housekeeping/record/pms_record/t1/overview",
      "/front/acme/co1/pms/holding/housekeeping/records/pms_record/t1/details",
      "/front/other/co1/pms/holding/housekeeping/records/pms_record/t1/overview",
      "/front/acme/co1/pms/departments/dp1/housekeeping/records/pms_record/t1/details",
      "/front/other/co1/pms/departments/dp1/housekeeping/records/pms_record/t1/overview",
      "/front/acme/co1/pms/departments/dp1/holding/housekeeping/records/pms_record/t1/overview",
      "/front/acme/co1/pms/holding/holding/housekeeping/records/pms_record/t1/overview",
      "/front/acme/co1/pms/housekeeping/extra/records/pms_record/t1/overview",
      "/front/acme",
      "/front/acme/co1/pms",
      "/front/acme/co1/pms/housekeeping",
      "/",
    ]) {
      expect(isPmsRecordShellPath(url, "acme"), url).toBe(false);
    }
  });

  it("rejects wrong case in every literal segment, matching the Rust route", () => {
    for (const url of [
      "/FRONT/acme/co1/pms/housekeeping/records/pms_record/t1/overview",
      "/Front/acme/co1/pms/housekeeping/records/pms_record/t1/overview",
      "/front/acme/co1/PMS/housekeeping/records/pms_record/t1/overview",
      "/front/acme/co1/pms/Housekeeping/records/pms_record/t1/overview",
      "/front/acme/co1/pms/housekeeping/RECORDS/pms_record/t1/overview",
      "/front/acme/co1/pms/housekeeping/records/pms_record/t1/OVERVIEW",
      "/front/acme/co1/pms/Holding/housekeeping/records/pms_record/t1/overview",
      "/front/acme/co1/pms/Departments/dp1/housekeeping/records/pms_record/t1/overview",
      "/front/acme/co1/pms/departments/dp1/Housekeeping/records/pms_record/t1/overview",
      "/front/\u00c4cme/co1/pms/housekeeping/records/pms_record/t1/overview",
    ]) {
      expect(isPmsRecordShellPath(url, "acme"), url).toBe(false);
    }
  });

  it("rejects malformed company, department and id segments", () => {
    for (const url of [
      "/front/acme//pms/housekeeping/records/pms_record/t1/overview",
      "/front/acme/co%2f1/pms/housekeeping/records/pms_record/t1/overview",
      "/front/acme/../pms/housekeeping/records/pms_record/t1/overview",
      "/front/acme/./pms/housekeeping/records/pms_record/t1/overview",
      `/front/acme/${"c".repeat(101)}/pms/housekeeping/records/pms_record/t1/overview`,
      "/front/acme/co1/pms/departments//housekeeping/records/pms_record/t1/overview",
      "/front/acme/co1/pms/departments/%2e%2e/housekeeping/records/pms_record/t1/overview",
      `/front/acme/co1/pms/departments/${"d".repeat(101)}/housekeeping/records/pms_record/t1/overview`,
      "/front/acme/co1/pms/housekeeping/records/pms_record//overview",
      "/front/acme/co1/pms/housekeeping/records/pms_record/%2e%2e/overview",
      "/front/acme/co1/pms/housekeeping/records/pms_record/a%2f1/overview",
      "/front/acme/co1/pms/housekeeping/records/pms_record/%74%31/overview",
      "/front/acme/co1/pms/housekeeping/records/pms_record/../overview",
      "/front/acme/co1/pms/housekeeping/records/pms_record/./overview",
      "/front/acme/co1/pms/housekeeping/records/pms_record/ t1/overview",
      "/front/acme/co1/pms/housekeeping/records/pms_record/t1 /overview",
      "/front/acme/co1/pms/housekeeping/records/pms_record/t 1/overview",
      "/front/acme/co1/pms/housekeeping/records/pms_record/t\t1/overview",
      "/front/acme/co1/pms/housekeeping/records/pms_record/a\\b/overview",
      "/front/acme/co1/pms/housekeeping/records/pms_record/t\x7f1/overview",
      `/front/acme/co1/pms/housekeeping/records/pms_record/${"a".repeat(101)}/overview`,
    ]) {
      expect(isPmsRecordShellPath(url, "acme"), url).toBe(false);
    }
  });

  it("rejects Unicode whitespace and C1 controls anywhere in a segment, like Rust", () => {
    for (const bad of ["\u00a0", "\u2003", "\u3000", "\u2028", "\u202f", "\u0085", "\u0080", "\u009f", "\u001f"]) {
      const url = `/front/acme/co1/pms/housekeeping/records/pms_record/t${bad}1/overview`;
      expect(isPmsRecordShellPath(url, "acme"), JSON.stringify(bad)).toBe(false);
      const companyUrl = `/front/acme/t${bad}1/pms/housekeeping/records/pms_record/t1/overview`;
      expect(isPmsRecordShellPath(companyUrl, "acme"), JSON.stringify(bad)).toBe(false);
    }
    expect(isPmsRecordShellPath("/front/acme/co1/pms/housekeeping/records/pms_record/\u200et1/overview", "acme"), "leading LRM trimmed by Rust").toBe(false);
    expect(isPmsRecordShellPath("/front/acme/co1/pms/housekeeping/records/pms_record/t1\u200f/overview", "acme"), "trailing RLM trimmed by Rust").toBe(false);
    expect(isPmsRecordShellPath("/front/acme/co1/pms/housekeeping/records/pms_record/t\u200e1/overview", "acme"), "interior LRM is not whitespace").toBe(true);
  });

  it("extracts the path slug for the gateway host guard without applying it", () => {
    expect(pmsRecordPathSlug("/front/northstar/co1/pms/housekeeping/records/pms_record/t1/overview")).toBe("northstar");
    expect(pmsRecordPathSlug("/front/ACME/co1/pms/departments/dp1/housekeeping/records/pms_entry/e1/overview?x=1")).toBe("ACME");
    for (const url of [
      "/front/acme/co%2f1/pms/housekeeping/records/pms_record/t1/overview",
      "/front/acme/co1/pms/housekeeping/records/pms_record/t1/details",
      "/front/acme/co1/pms/housekeeping/records/pms_unknown/t1/overview",
      `/front/acme/co1/pms/housekeeping/records/pms_record/${"a".repeat(101)}/overview`,
      "/dom/",
      "/",
    ]) {
      expect(pmsRecordPathSlug(url), url).toBeNull();
    }
  });

  it("routes PMS record links through the shell bundle branch in the workspace gateway", () => {
    const source = readFileSync(new URL("../../../scripts/local/workspace-gateway-runtime.ts", import.meta.url), "utf8");
    expect(source).toContain("isPmsRecordShellPath, isShellBundlePath");
    expect(source).toContain("isPmsRecordShellPath(requestUrl, holdingHostForProfile(req.headers.host, profile)?.holdingSlug)");
    expect(source).toContain("pmsRecordPathSlug");
    expect(source).toContain("holdingHostForProfile(req.headers.host, profile)?.holdingSlug !== pmsRecordSlug");
    expect(source).toContain("hostHeaderCount !== 1");
    expect(source.indexOf("holdingHostForProfile(req.headers.host, profile)?.holdingSlug !== pmsRecordSlug"))
      .toBeLessThan(source.indexOf("proxyShellBundle({ base: nativeBase"));
  });
});

describe("support shell path matcher", () => {
  it("permits the bare slug, trailing slash and desk-new shapes with queries", () => {
    for (const url of ["/support/acme", "/support/acme/", "/support/acme?x=1", "/support/acme/desk-new", "/support/acme/desk-new?kind=service"]) {
      expect(isSupportShellPath(url, "acme"), url).toBe(true);
      expect(isShellBundlePath(url), url).toBe(false);
    }
  });

  it("permits every native support kind with a bounded id", () => {
    for (const kind of ["ticket", "desk", "case", "incident", "session", "portal"]) {
      const url = `/support/acme/${kind}/t1`;
      expect(isSupportShellPath(url, "acme"), url).toBe(true);
    }
    expect(isSupportShellPath("/support/acme/ticket/t-1_2.3?tab=overview", "acme")).toBe(true);
    expect(isSupportShellPath(`/support/acme/ticket/${"a".repeat(200)}`, "acme")).toBe(true);
  });

  it("rejects every support link when the holding slug gate is disabled", () => {
    for (const slug of [null, undefined, ""] as const) {
      expect(isSupportShellPath("/support/acme", slug), String(slug)).toBe(false);
      expect(isSupportShellPath("/support/acme/ticket/t1", slug), String(slug)).toBe(false);
    }
  });

  it("rejects wrong scope, kind, section and shape", () => {
    for (const url of [
      "/support/northstar",
      "/support/ACME",
      "/SUPPORT/acme",
      "/support/acme/Ticket/t1",
      "/support/acme/unknown/t1",
      "/support/acme/sla/p1",
      "/support/acme/service-teams/team-1",
      "/support/acme/ticket/t1/overview",
      "/support/acme/ticket/t1/extra",
      "/support/acme/ticket/",
      "/support/acme/ticket//",
      "/support/acme//",
      "/support//ticket/t1",
      "/support",
      "/support/",
      "/supportx/acme",
      "/dom/support/acme",
      "/holdings/acme/support",
      "/",
    ]) {
      expect(isSupportShellPath(url, "acme"), url).toBe(false);
    }
  });

  it("rejects malformed slug and id segments", () => {
    for (const url of [
      "/support/ac%2fme",
      "/support/%2e%2e/ticket/t1",
      "/support/acme/ticket/%2e%2e",
      "/support/acme/ticket/a%2f1",
      "/support/acme/ticket/%74%31",
      "/support/acme/ticket/ t1",
      "/support/acme/ticket/t1 ",
      "/support/acme/ticket/t\t1",
      "/support/acme/ticket/a\\b",
      `/support/${"a".repeat(101)}`,
      `/support/acme/ticket/${"a".repeat(201)}`,
      "/support/acme/ticket/\u200et1",
      "/support/acme/ticket/t1\u200f",
    ]) {
      expect(isSupportShellPath(url, "acme"), url).toBe(false);
    }
  });

  it("extracts the path slug for the gateway host guard without applying it", () => {
    expect(supportPathSlug("/support/northstar")).toBe("northstar");
    expect(supportPathSlug("/support/ACME/ticket/t1?x=1")).toBe("ACME");
    expect(supportPathSlug("/support/acme/")).toBe("acme");
    for (const url of [
      "/support/acme/ticket/t1/overview",
      "/support/acme/sla/p1",
      "/support/acme/unknown/t1",
      "/support/acme/ticket/%2e%2e",
      `/support/acme/ticket/${"a".repeat(201)}`,
      "/dom/",
      "/",
    ]) {
      expect(supportPathSlug(url), url).toBeNull();
    }
  });

  it("routes support links through the shell bundle branch in the workspace gateway", () => {
    const source = readFileSync(new URL("../../../scripts/local/workspace-gateway-runtime.ts", import.meta.url), "utf8");
    expect(source).toContain("isSupportShellPath, marketingPublicRoute");
    expect(source).toContain("supportPathSlug");
    expect(source).toContain("isSupportShellPath(requestUrl, holdingHostForProfile(req.headers.host, profile)?.holdingSlug)");
    expect(source).toContain("holdingHostForProfile(req.headers.host, profile)?.holdingSlug !== supportSlug");
    expect(source.indexOf("holdingHostForProfile(req.headers.host, profile)?.holdingSlug !== supportSlug"))
      .toBeLessThan(source.indexOf("proxyShellBundle({ base: nativeBase"));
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

type Seen = { method?: string; url?: string; host?: string | string[]; cookie?: string | string[]; forged?: string | string[]; forwardedHost?: string | string[] };

const seen: Seen = {};
const upstream = createServer((req, res) => {
  seen.method = req.method;
  seen.url = req.url;
  seen.host = req.headers.host;
  seen.cookie = req.headers.cookie;
  seen.forged = req.headers["x-erpx-forged"];
  seen.forwardedHost = req.headers["x-forwarded-host"];
  res.writeHead(200, { "Content-Type": "text/html; charset=utf-8", "X-Upstream": "pda" });
  res.end("<html>dom</html>");
});
const upstreamBase = await new Promise<URL>((resolve) => {
  upstream.listen(0, "127.0.0.1", () => resolve(new URL(`http://127.0.0.1:${(upstream.address() as AddressInfo).port}`)));
});

const HOLDING_SLUGS: Record<string, string> = {
  "acme.jesadakorn.com": "acme",
  "northstar.jesadakorn.com": "northstar",
};

function gatewayWith(base: URL) {
  return createServer((req: IncomingMessage, res) => {
    void (async () => {
      const pmsSlug = pmsRecordPathSlug(req.url ?? "/");
      const supportSlug = supportPathSlug(req.url ?? "/");
      const hostSlug = HOLDING_SLUGS[req.headers.host ?? ""];
      const hostCount = req.rawHeaders.filter((value, index) => index % 2 === 0 && value.toLowerCase() === "host").length;
      if (pmsSlug !== null && (hostCount !== 1 || hostSlug !== pmsSlug)) { res.writeHead(404); res.end(); return; }
      if (supportSlug !== null && (hostCount !== 1 || hostSlug !== supportSlug)) { res.writeHead(404); res.end(); return; }
      if (!isShellBundlePath(req.url ?? "/") && !isPmsRecordShellPath(req.url ?? "/", hostSlug) && !isSupportShellPath(req.url ?? "/", hostSlug)) { res.writeHead(404); res.end(); return; }
      if (respondToShellBundleMethod(res, req.method)) return;
      await proxyShellBundle({ base, req, res, url: req.url ?? "/" });
    })();
  });
}

const gateway = gatewayWith(upstreamBase);
const gatewayPort = await new Promise<number>((resolve) => {
  gateway.listen(0, "127.0.0.1", () => resolve((gateway.address() as AddressInfo).port));
});

function callGateway(path: string, method = "GET", host: string | null = "acme.jesadakorn.com", extraHeaders: Record<string, string> = {}) {
  return new Promise<{ status: number; headers: IncomingMessage["headers"]; body: string }>((resolve, reject) => {
    const req = request({ host: "127.0.0.1", port: gatewayPort, path, method, setHost: host !== null, headers: { ...(host === null ? {} : { host }), cookie: "session=synthetic-test", "x-erpx-forged": "1", ...extraHeaders } }, (res) => {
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

  it("proxies a permitted PMS record deep link preserving host, path, query and cookie", async () => {
    seen.method = undefined;
    seen.url = undefined;
    const url = "/front/acme/co1/pms/housekeeping/records/pms_record/t1/overview?tab=overview";
    const res = await callGateway(url);
    expect(res.status).toBe(200);
    expect(res.body).toBe("<html>dom</html>");
    expect(seen).toMatchObject({ method: "GET", url, host: "acme.jesadakorn.com", cookie: "session=synthetic-test" });
    expect(seen.forged).toBeUndefined();
  });

  it("proxies department record links and HEAD without a body", async () => {
    const url = "/front/acme/co1/pms/departments/dp1/housekeeping/records/pms_record/t1/overview";
    const get = await callGateway(url);
    expect(get.status).toBe(200);
    expect(seen.url).toBe(url);
    const head = await callGateway(url, "HEAD");
    expect(head.status).toBe(200);
    expect(head.body).toBe("");
    expect(seen.method).toBe("HEAD");
    expect(seen.url).toBe(url);
  });

  it("gates POST on a PMS record deep link before any upstream call", async () => {
    seen.method = undefined;
    const res = await callGateway("/front/acme/co1/pms/housekeeping/records/pms_record/t1/overview", "POST");
    expect(res.status).toBe(405);
    expect(res.headers.allow).toBe("GET, HEAD");
    expect(seen.method).toBeUndefined();
  });

  it("does not proxy disabled or malformed PMS record deep links", async () => {
    for (const url of [
      "/front/other/co1/pms/housekeeping/records/pms_record/t1/overview",
      "/front/acme/co1/pms/housekeeping/records/pms_unknown/t1/overview",
      "/front/acme/co1/pms/housekeeping/records/pms_record/t1/details",
      "/front/acme/co1/pms/housekeeping/records/pms_record/%2e%2e/overview",
      "/front/acme/co%2f1/pms/housekeeping/records/pms_record/t1/overview",
    ]) {
      seen.method = undefined;
      seen.url = undefined;
      const res = await callGateway(url);
      expect(res.status, url).toBe(404);
      expect(seen.method, url).toBeUndefined();
      expect(seen.url, url).toBeUndefined();
    }
  });

  it("proxies a northstar record link only on the northstar host", async () => {
    seen.method = undefined;
    seen.url = undefined;
    const url = "/front/northstar/co1/pms/housekeeping/records/pms_record/t1/overview";
    const res = await callGateway(url, "GET", "northstar.jesadakorn.com");
    expect(res.status).toBe(200);
    expect(seen).toMatchObject({ method: "GET", url, host: "northstar.jesadakorn.com" });
  });

  it("fails closed on cross-holding mismatched hosts for GET, HEAD and POST", async () => {
    const cases = [
      { host: "northstar.jesadakorn.com", url: "/front/acme/co1/pms/housekeeping/records/pms_record/t1/overview" },
      { host: "acme.jesadakorn.com", url: "/front/northstar/co1/pms/housekeeping/records/pms_record/t1/overview" },
      { host: "acme.jesadakorn.com", url: "/front/northstar/co1/pms/departments/dp1/housekeeping/records/pms_entry/e1/overview" },
    ];
    for (const method of ["GET", "HEAD", "POST"]) {
      for (const { host, url } of cases) {
        seen.method = undefined;
        seen.url = undefined;
        const res = await callGateway(url, method, host);
        expect(res.status, `${method} ${host} ${url}`).toBe(404);
        expect(seen.method, `${method} ${host} ${url}`).toBeUndefined();
        expect(seen.url, `${method} ${host} ${url}`).toBeUndefined();
      }
    }
  });

  it("fails closed on invalid, inexact or loopback hosts for a PMS record link", async () => {
    const url = "/front/acme/co1/pms/housekeeping/records/pms_record/t1/overview";
    for (const host of [
      "unknown.example.test",
      "ACME.jesadakorn.com",
      "acme.jesadakorn.com:443",
      "acme.jesadakorn.com.",
      "acme.jesadakorn.com.evil.test",
      `127.0.0.1:${gatewayPort}`,
      `localhost:${gatewayPort}`,
    ]) {
      seen.method = undefined;
      seen.url = undefined;
      const res = await callGateway(url, "GET", host);
      expect(res.status, host).toBe(404);
      expect(seen.method, host).toBeUndefined();
      expect(seen.url, host).toBeUndefined();
    }
    seen.method = undefined;
    const post = await callGateway(url, "POST", "unknown.example.test");
    expect(post.status).toBe(404);
    expect(seen.method).toBeUndefined();
  });

  it("fails closed without a Host header and with duplicate Host headers", async () => {
    const url = "/front/acme/co1/pms/housekeeping/records/pms_record/t1/overview";
    seen.method = undefined;
    seen.url = undefined;
    const missing = await callGateway(url, "GET", null);
    expect([400, 404]).toContain(missing.status);
    expect(seen.method).toBeUndefined();
    expect(seen.url).toBeUndefined();

    const raw = await new Promise<string>((resolve) => {
      const chunks: Buffer[] = [];
      const socket = connect(gatewayPort, "127.0.0.1", () => {
        socket.write(`GET ${url} HTTP/1.1\r\nHost: acme.jesadakorn.com\r\nHost: northstar.jesadakorn.com\r\nConnection: close\r\n\r\n`);
      });
      let settled = false;
      const finish = () => {
        if (!settled) { settled = true; resolve(Buffer.concat(chunks).toString("utf8")); }
      };
      socket.on("data", (chunk: Buffer) => chunks.push(chunk));
      socket.once("error", finish);
      socket.once("end", finish);
      socket.once("close", finish);
      socket.setTimeout(5000, () => socket.destroy());
    });
    expect(seen.method).toBeUndefined();
    expect(seen.url).toBeUndefined();
    expect(raw.split("\r\n")[0]).toMatch(/HTTP\/1\.1 (400|404)/);
  });

  it("ignores and strips spoofed forwarded-host headers, trusting only the real Host", async () => {
    const url = "/front/acme/co1/pms/housekeeping/records/pms_record/t1/overview";
    seen.method = undefined;
    seen.url = undefined;
    seen.forwardedHost = undefined;
    const spoofedMismatch = await callGateway(url, "GET", "northstar.jesadakorn.com", { "x-forwarded-host": "acme.jesadakorn.com" });
    expect(spoofedMismatch.status).toBe(404);
    expect(seen.method).toBeUndefined();
    expect(seen.forwardedHost).toBeUndefined();

    const ok = await callGateway(url, "GET", "acme.jesadakorn.com", { "x-forwarded-host": "northstar.jesadakorn.com" });
    expect(ok.status).toBe(200);
    expect(seen).toMatchObject({ method: "GET", url, host: "acme.jesadakorn.com" });
    expect(seen.forwardedHost).toBeUndefined();
    expect(seen.forged).toBeUndefined();
  });

  it("proxies a permitted support link preserving host, path, query and cookie", async () => {
    seen.method = undefined;
    seen.url = undefined;
    const res = await callGateway("/support/acme?x=1");
    expect(res.status).toBe(200);
    expect(res.body).toBe("<html>dom</html>");
    expect(seen).toMatchObject({ method: "GET", url: "/support/acme?x=1", host: "acme.jesadakorn.com", cookie: "session=synthetic-test" });
    expect(seen.forged).toBeUndefined();
  });

  it("proxies support desk-new and kind links and HEAD without a body", async () => {
    for (const url of ["/support/acme/desk-new?kind=service", "/support/acme/ticket/t1", "/support/acme/portal/por-1"]) {
      seen.method = undefined;
      seen.url = undefined;
      const get = await callGateway(url);
      expect(get.status, url).toBe(200);
      expect(seen.url, url).toBe(url);
    }
    const head = await callGateway("/support/acme", "HEAD");
    expect(head.status).toBe(200);
    expect(head.body).toBe("");
    expect(seen.method).toBe("HEAD");
    expect(seen.url).toBe("/support/acme");
  });

  it("gates POST on a support link before any upstream call", async () => {
    seen.method = undefined;
    const res = await callGateway("/support/acme", "POST");
    expect(res.status).toBe(405);
    expect(res.headers.allow).toBe("GET, HEAD");
    expect(seen.method).toBeUndefined();
  });

  it("does not proxy disabled or malformed support links", async () => {
    for (const url of [
      "/support/northstar",
      "/support/acme/unknown/t1",
      "/support/acme/sla/p1",
      "/support/acme/ticket/t1/overview",
      "/support/acme/ticket/%2e%2e",
      "/support/local",
    ]) {
      seen.method = undefined;
      seen.url = undefined;
      const res = await callGateway(url);
      expect(res.status, url).toBe(404);
      expect(seen.method, url).toBeUndefined();
      expect(seen.url, url).toBeUndefined();
    }
  });

  it("proxies a northstar support link only on the northstar host", async () => {
    seen.method = undefined;
    seen.url = undefined;
    const res = await callGateway("/support/northstar", "GET", "northstar.jesadakorn.com");
    expect(res.status).toBe(200);
    expect(seen).toMatchObject({ method: "GET", url: "/support/northstar", host: "northstar.jesadakorn.com" });
  });

  it("fails closed on cross-holding and invalid hosts for a support link", async () => {
    for (const method of ["GET", "HEAD", "POST"]) {
      seen.method = undefined;
      seen.url = undefined;
      const cross = await callGateway("/support/acme", method, "northstar.jesadakorn.com");
      expect(cross.status, `${method} cross`).toBe(404);
      expect(seen.method, `${method} cross`).toBeUndefined();
      expect(seen.url, `${method} cross`).toBeUndefined();
    }
    for (const host of ["unknown.example.test", "ACME.jesadakorn.com", "acme.jesadakorn.com:443", `127.0.0.1:${gatewayPort}`]) {
      seen.method = undefined;
      seen.url = undefined;
      const res = await callGateway("/support/acme", "GET", host);
      expect(res.status, host).toBe(404);
      expect(seen.method, host).toBeUndefined();
      expect(seen.url, host).toBeUndefined();
    }
    seen.method = undefined;
    const missing = await callGateway("/support/acme", "GET", null);
    expect([400, 404]).toContain(missing.status);
    expect(seen.method).toBeUndefined();
  });
});

describe("account login bundle url", () => {
  it("rewrites only the exact /login and launcher alias paths to the dom index preserving the query verbatim", () => {
    expect(accountLoginBundleUrl("/login")).toBe("/dom/index.html");
    expect(accountLoginBundleUrl("/login?next=%2Fmy-access&sso=opaque%2Bcontinuation")).toBe("/dom/index.html?next=%2Fmy-access&sso=opaque%2Bcontinuation");
    expect(accountLoginBundleUrl("/login?")).toBe("/dom/index.html?");
    expect(accountLoginBundleUrl("/dom/login")).toBe("/dom/index.html");
    expect(accountLoginBundleUrl("/dom/login?next=%2Fmy-access&sso=opaque%2Bcontinuation")).toBe("/dom/index.html?next=%2Fmy-access&sso=opaque%2Bcontinuation");
    expect(accountLoginBundleUrl("/dom/login?")).toBe("/dom/index.html?");
    expect(accountLoginBundleUrl("/blitz/login")).toBe("/dom/index.html");
    expect(accountLoginBundleUrl("/blitz/login?next=%2Fmy-access&sso=opaque%2Bcontinuation")).toBe("/dom/index.html?next=%2Fmy-access&sso=opaque%2Bcontinuation");
    expect(accountLoginBundleUrl("/blitz/login?")).toBe("/dom/index.html?");
  });

  it("rejects lookalikes, subpaths, encoded and fragment forms", () => {
    for (const url of ["/login/", "/login/extra", "/loginx", "/LOGIN", "//login", "/%6cogin", "/login#frag", "/login#frag?x=1", "/dom/login/", "/dom/login/extra", "/dom/loginx", "/DOM/login", "/dom/LOGIN", "//dom/login", "/dom%2flogin", "/dom/login#frag", "/dom/login#frag?x=1", "/blitz/login/", "/blitz/login/extra", "/blitz/loginx", "/BLITZ/login", "/blitz/LOGIN", "//blitz/login", "/blitz%2flogin", "/blitz/login#frag", "/blitz/login#frag?x=1", "", "/", "/blitz/index.html", "/dom/index.html", "/sso/authorize?x=1"]) {
      expect(accountLoginBundleUrl(url), url).toBeUndefined();
    }
  });

  it("routes exact Account-host /login and launcher aliases through the guarded shell bundle branch in the workspace gateway", () => {
    const source = readFileSync(new URL("../../../scripts/local/workspace-gateway-runtime.ts", import.meta.url), "utf8");
    expect(source).toContain("accountLoginBundleUrl");
    expect(source).toContain("req.headers.host === new URL(accountDevelopmentOrigin(profile)).host");
    expect(source).toContain("hostHeaderCount !== 1");
    expect(source).toContain("respondToShellBundleMethod(res, req.method)");
    expect(source).toContain("NATIVE_ACCOUNT_LOGIN_UNAVAILABLE");
    expect(source.indexOf("accountLoginBundleUrl(requestUrl)"))
      .toBeLessThan(source.indexOf("if (isShellBundlePath(requestUrl)"));
    expect(source.indexOf("accountLoginBundleUrl(requestUrl)"))
      .toBeLessThan(source.indexOf("const accountRoute = accountGatewayRoute(requestUrl, environment)"));
    expect(source.indexOf("proxyShellBundle({ base: nativeBase, req, res, url: accountLoginUrl })"))
      .toBeGreaterThan(source.indexOf("accountLoginBundleUrl(requestUrl)"));
    expect(source.indexOf("proxyShellBundle({ base: nativeBase, req, res, url: accountLoginUrl })"))
      .toBeLessThan(source.indexOf("if (isShellBundlePath(requestUrl)"));
  });

  it("serves the dom document at /login and its /dom assets on the same host through an ephemeral gateway", async () => {
    const loginSeen: Seen = {};
    const loginUpstream = createServer((req, res) => {
      loginSeen.method = req.method;
      loginSeen.url = req.url;
      loginSeen.host = req.headers.host;
      loginSeen.forged = req.headers["x-erpx-forged"];
      res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" });
      res.end("<html>dom</html>");
    });
    const loginBase = await new Promise<URL>((resolve) => {
      loginUpstream.listen(0, "127.0.0.1", () => resolve(new URL(`http://127.0.0.1:${(loginUpstream.address() as AddressInfo).port}`)));
    });
    const loginGateway = createServer((req: IncomingMessage, res) => {
      void (async () => {
        const loginUrl = accountLoginBundleUrl(req.url ?? "/");
        const shellUrl = loginUrl ?? (isShellBundlePath(req.url ?? "/") ? req.url : undefined);
        if (!shellUrl) { res.writeHead(404); res.end(); return; }
        if (respondToShellBundleMethod(res, req.method)) return;
        await proxyShellBundle({ base: loginBase, req, res, url: shellUrl });
      })();
    });
    const loginPort = await new Promise<number>((resolve) => {
      loginGateway.listen(0, "127.0.0.1", () => resolve((loginGateway.address() as AddressInfo).port));
    });
    const call = (path: string, method = "GET") => new Promise<{ status: number; body: string }>((resolve, reject) => {
      const req = request({ host: "127.0.0.1", port: loginPort, path, method, headers: { host: "account.example.test", cookie: "session=synthetic-test", "x-erpx-forged": "1" } }, (res) => {
        const chunks: Buffer[] = [];
        res.on("data", (chunk: Buffer) => chunks.push(chunk));
        res.once("end", () => resolve({ status: res.statusCode ?? 0, body: Buffer.concat(chunks).toString("utf8") }));
      });
      req.once("error", reject);
      req.end();
    });
    try {
      const doc = await call("/login?next=%2Fmy-access");
      expect(doc.status).toBe(200);
      expect(doc.body).toBe("<html>dom</html>");
      expect(loginSeen).toMatchObject({ method: "GET", url: "/dom/index.html?next=%2Fmy-access", host: "account.example.test" });
      expect(loginSeen.forged).toBeUndefined();
      for (const alias of ["/dom/login", "/blitz/login"]) {
        const aliasDoc = await call(`${alias}?next=%2Fmy-access&sso=opaque%2Bcontinuation`);
        expect(aliasDoc.status, alias).toBe(200);
        expect(aliasDoc.body, alias).toBe("<html>dom</html>");
        expect(loginSeen, alias).toMatchObject({ method: "GET", url: "/dom/index.html?next=%2Fmy-access&sso=opaque%2Bcontinuation", host: "account.example.test" });
        expect(loginSeen.forged, alias).toBeUndefined();
        loginSeen.method = undefined;
        const aliasPost = await call(alias, "POST");
        expect(aliasPost.status, alias).toBe(405);
        expect(loginSeen.method, alias).toBeUndefined();
      }
      const asset = await call("/dom/assets/app.wasm?v=2");
      expect(asset.status).toBe(200);
      expect(loginSeen).toMatchObject({ method: "GET", url: "/dom/assets/app.wasm?v=2", host: "account.example.test" });
      loginSeen.method = undefined;
      const post = await call("/login", "POST");
      expect(post.status).toBe(405);
      expect(loginSeen.method).toBeUndefined();
    } finally {
      await Promise.all([
        new Promise<void>((resolve) => loginGateway.close(() => resolve())),
        new Promise<void>((resolve) => loginUpstream.close(() => resolve())),
      ]);
    }
  });
});

const receiptList = "/holdings/acme/finance/documents/sales/receipts";
const receiptDetail = `${receiptList}/r-1`;
const receiptListEnv = { ERPX_DEV_BRIDGE_FINANCE_SALES_RECEIPT_LIST: "enabled" };
const reportsEnv = { ERPX_DEV_BRIDGE_FINANCE_REPORTS_COMPANY: "enabled" };

describe("finance sales receipt path matchers", () => {
  it("permits the exact scoped list and detail shapes with queries", () => {
    for (const url of [receiptList, `${receiptList}?tab=open`, `${receiptList}?`]) {
      expect(financeSalesReceiptListSlug(url), url).toBe("acme");
      expect(financeSalesReceiptSlug(url), url).toBe("acme");
      expect(financeSalesReceiptPagePath(url), url).toBe(false);
      expect(isFinanceSalesReceiptListShortPath(url), url).toBe(false);
    }
    for (const url of [receiptDetail, `${receiptDetail}?tab=overview`, `${receiptDetail}?`]) {
      expect(financeSalesReceiptSlug(url), url).toBe("acme");
      expect(financeSalesReceiptListSlug(url), url).toBeNull();
      expect(financeSalesReceiptPagePath(url), url).toBe(true);
    }
    expect(financeSalesReceiptSlug("/holdings/northstar/finance/documents/sales/receipts/n-1"), "northstar detail slug").toBe("northstar");
    expect(financeSalesReceiptPagePath("/holdings/northstar/finance/documents/sales/receipts/n-1"), "acme-only detail page").toBe(false);
    expect(financeSalesReceiptListSlug("/holdings/northstar/finance/documents/sales/receipts"), "northstar list slug").toBe("northstar");
    expect(financeSalesReceiptPagePath(`${receiptList}/r-1_2.3:4`), "punctuation in id").toBe(true);
    expect(financeSalesReceiptListSlug(`/holdings/${"a".repeat(128)}/finance/documents/sales/receipts`), "128 slug").toBe("a".repeat(128));
    expect(financeSalesReceiptPagePath(`${receiptList}/${"r".repeat(128)}`), "128 id").toBe(true);
  });

  it("rejects lookalikes, subpaths and malformed receipt segments", () => {
    for (const url of [
      `${receiptList}/`,
      `${receiptDetail}/`,
      `${receiptDetail}/extra`,
      "/holdings/acme/finance/documents/sales/receipt/r1",
      "/holdings/acme/finance/documents/sales/receipts2",
      "/holdings/ACME/finance/documents/sales/receipts",
      "/holdings/acme/Finance/documents/sales/receipts",
      "/holdings/acme/finance/Documents/sales/receipts",
      "/holdings//finance/documents/sales/receipts",
      `/holdings/${"a".repeat(129)}/finance/documents/sales/receipts`,
      `${receiptList}/${"r".repeat(129)}`,
      `${receiptList}/%2e%2e`,
      `${receiptList}/..`,
      `${receiptList}/.`,
      `${receiptList}/a%2f1`,
      `${receiptList}/%72%31`,
      `${receiptList}/r 1`,
      `${receiptList}/r\\1`,
      `${receiptList}/r\t1`,
      `${receiptList}/%E0%A4%A`,
      `${receiptList}#frag`,
      "/finance/documents/sales/receipts",
      "",
      "/",
    ]) {
      expect(financeSalesReceiptSlug(url), url).toBeNull();
      expect(financeSalesReceiptListSlug(url), url).toBeNull();
      expect(financeSalesReceiptPagePath(url), url).toBe(false);
    }
  });

  it("permits only the exact short list alias with a query", () => {
    for (const url of ["/finance/documents/sales/receipts", "/finance/documents/sales/receipts?tab=open", "/finance/documents/sales/receipts?"]) {
      expect(isFinanceSalesReceiptListShortPath(url), url).toBe(true);
    }
    for (const url of ["/finance/documents/sales/receipts/", "/finance/documents/sales/receipts/r1", "/finance/documents/sales/Receipts", "/finance/documents/sales/receipts#frag", "//finance/documents/sales/receipts"]) {
      expect(isFinanceSalesReceiptListShortPath(url), url).toBe(false);
    }
  });
});

describe("finance sales receipt list route", () => {
  it("returns the scoped list verbatim only when enabled for the same holding", () => {
    expect(financeSalesReceiptListRoute({ url: `${receiptList}?tab=open`, holdingSlug: "acme", env: receiptListEnv })).toEqual({ kind: "finance-sales-receipt-list", holdingSlug: "acme", alias: "scoped", url: `${receiptList}?tab=open` });
    expect(financeSalesReceiptListRoute({ url: `${receiptList}?`, holdingSlug: "acme", env: receiptListEnv })).toEqual({ kind: "finance-sales-receipt-list", holdingSlug: "acme", alias: "scoped", url: `${receiptList}?` });
  });

  it("rewrites only the exact short alias preserving the query verbatim", () => {
    expect(financeSalesReceiptListRoute({ url: "/finance/documents/sales/receipts?next=%2Fa+b", holdingSlug: "northstar", env: receiptListEnv })).toEqual({ kind: "finance-sales-receipt-list", holdingSlug: "northstar", alias: "short", url: "/holdings/northstar/finance/documents/sales/receipts?next=%2Fa+b" });
    expect(financeSalesReceiptListRoute({ url: "/finance/documents/sales/receipts", holdingSlug: "acme", env: receiptListEnv })).toEqual({ kind: "finance-sales-receipt-list", holdingSlug: "acme", alias: "short", url: receiptList });
  });

  it("rejects foreign holdings, a missing holding and detail urls", () => {
    for (const input of [
      { url: receiptList, holdingSlug: "northstar", env: receiptListEnv },
      { url: "/holdings/northstar/finance/documents/sales/receipts", holdingSlug: "acme", env: receiptListEnv },
      { url: receiptList, holdingSlug: undefined, env: receiptListEnv },
      { url: "/finance/documents/sales/receipts", holdingSlug: undefined, env: receiptListEnv },
      { url: receiptDetail, holdingSlug: "acme", env: receiptListEnv },
      { url: `${receiptList}/`, holdingSlug: "acme", env: receiptListEnv },
      { url: "/finance/documents/sales/receipts/r1", holdingSlug: "acme", env: receiptListEnv },
    ]) {
      expect(financeSalesReceiptListRoute(input), input.url).toBeUndefined();
    }
  });

  it("falls back without a route when the list bridge is disabled", () => {
    for (const env of [{}, { ERPX_DEV_BRIDGE_FINANCE_SALES_RECEIPT_LIST: "" }, { ERPX_DEV_BRIDGE_FINANCE_SALES_RECEIPT_LIST: "Enabled" }, { ERPX_DEV_BRIDGE_FINANCE_SALES_RECEIPT_LIST: "true" }, { ERPX_DEV_BRIDGE_FINANCE_SALES_RECEIPT: "enabled" }]) {
      expect(financeSalesReceiptListRoute({ url: receiptList, holdingSlug: "acme", env }), "scoped").toBeUndefined();
      expect(financeSalesReceiptListRoute({ url: "/finance/documents/sales/receipts", holdingSlug: "acme", env }), "short").toBeUndefined();
    }
  });
});

describe("finance reports company paths", () => {
  it("permits the exact scoped path for any lowercase holding slug with queries", () => {
    expect(financeReportsCompanyPageSlug("/holdings/acme/finance/reports/company")).toBe("acme");
    expect(financeReportsCompanyPageSlug("/holdings/acme/finance/reports/company?period=2026")).toBe("acme");
    expect(financeReportsCompanyPageSlug("/holdings/northstar/finance/reports/company")).toBe("northstar");
    expect(financeReportsCompanyPageSlug(`/holdings/${"a".repeat(128)}/finance/reports/company`), "128 slug").toBe("a".repeat(128));
    expect(financeReportsCompanyPagePath("/holdings/acme/finance/reports/company"), "acme page").toBe(true);
    expect(financeReportsCompanyPagePath("/holdings/acme/finance/reports/company?period=2026"), "acme page query").toBe(true);
    expect(financeReportsCompanyPagePath("/holdings/northstar/finance/reports/company"), "northstar page").toBe(false);
    expect(financeReportsCompanyPagePath("/finance/reports/company"), "short page").toBe(false);
  });

  it("rejects lookalikes, subpaths, case variants and malformed slugs", () => {
    for (const url of [
      "/holdings/acme/finance/reports/company/",
      "/holdings/acme/finance/reports/company/extra",
      "/holdings/ACME/finance/reports/company",
      "/Holdings/acme/finance/reports/company",
      "/holdings/acme/finance/reports/Company",
      "/holdings//finance/reports/company",
      "/holdings/a cme/finance/reports/company",
      "/holdings/a%2fc/finance/reports/company",
      `/holdings/${"a".repeat(129)}/finance/reports/company`,
      "/finance/reports/company",
      "",
      "/",
    ]) {
      expect(financeReportsCompanyPageSlug(url), url).toBeNull();
    }
    for (const url of ["/finance/reports/company", "/finance/reports/company?period=2026", "/finance/reports/company?"]) {
      expect(isFinanceReportsCompanyShortPath(url), url).toBe(true);
    }
    for (const url of ["/finance/reports/company/", "/finance/reports/company/extra", "/finance/reports/Company", "/finance/reports/company#frag", "//finance/reports/company"]) {
      expect(isFinanceReportsCompanyShortPath(url), url).toBe(false);
    }
  });
});

describe("finance reports company route", () => {
  it("returns the scoped report verbatim only when enabled for the same holding", () => {
    expect(financeReportsCompanyRoute({ url: "/holdings/acme/finance/reports/company?period=2026", holdingSlug: "acme", env: reportsEnv })).toEqual({ kind: "finance-reports-company", holdingSlug: "acme", alias: "scoped", url: "/holdings/acme/finance/reports/company?period=2026" });
  });

  it("rewrites only the exact short alias preserving the query verbatim", () => {
    expect(financeReportsCompanyRoute({ url: "/finance/reports/company?next=%2Fa+b", holdingSlug: "northstar", env: reportsEnv })).toEqual({ kind: "finance-reports-company", holdingSlug: "northstar", alias: "short", url: "/holdings/northstar/finance/reports/company?next=%2Fa+b" });
    expect(financeReportsCompanyRoute({ url: "/finance/reports/company", holdingSlug: "acme", env: reportsEnv })).toEqual({ kind: "finance-reports-company", holdingSlug: "acme", alias: "short", url: "/holdings/acme/finance/reports/company" });
  });

  it("rejects foreign holdings, a missing holding, subpaths and disabled bridges", () => {
    for (const input of [
      { url: "/holdings/northstar/finance/reports/company", holdingSlug: "acme", env: reportsEnv },
      { url: "/holdings/acme/finance/reports/company", holdingSlug: "northstar", env: reportsEnv },
      { url: "/holdings/acme/finance/reports/company", holdingSlug: undefined, env: reportsEnv },
      { url: "/finance/reports/company", holdingSlug: undefined, env: reportsEnv },
      { url: "/holdings/acme/finance/reports/company/extra", holdingSlug: "acme", env: reportsEnv },
      { url: "/finance/reports/company/", holdingSlug: "acme", env: reportsEnv },
    ]) {
      expect(financeReportsCompanyRoute(input), input.url).toBeUndefined();
    }
    for (const env of [{}, { ERPX_DEV_BRIDGE_FINANCE_REPORTS_COMPANY: "" }, { ERPX_DEV_BRIDGE_FINANCE_REPORTS_COMPANY: "Enabled" }, { ERPX_DEV_BRIDGE_FINANCE_REPORTS_COMPANY: "true" }, { ERPX_DEV_BRIDGE_FINANCE_SALES_RECEIPT_LIST: "enabled" }]) {
      expect(financeReportsCompanyRoute({ url: "/holdings/acme/finance/reports/company", holdingSlug: "acme", env }), "scoped disabled").toBeUndefined();
      expect(financeReportsCompanyRoute({ url: "/finance/reports/company", holdingSlug: "acme", env }), "short disabled").toBeUndefined();
    }
  });
});

describe("finance development cutover gateway routing", () => {
  it("wires the company report, independent receipt detail and receipt list branches with host and loop guards", () => {
    const source = readFileSync(new URL("../../../scripts/local/workspace-gateway-runtime.ts", import.meta.url), "utf8");
    expect(source).toContain("financeReportsCompanyRoute, financeSalesReceiptListRoute");
    expect(source).toContain('environment.ERPX_DEV_BRIDGE_FINANCE_REPORTS_COMPANY === "enabled"');
    expect(source).toContain('environment.ERPX_DEV_BRIDGE_FINANCE_SALES_RECEIPT === "enabled"');
    expect(source).toContain('environment.ERPX_DEV_BRIDGE_FINANCE_SALES_RECEIPT_ANY_HOLDING === "enabled"');
    expect(source).toContain('environment.ERPX_DEV_BRIDGE_FINANCE_SALES_RECEIPT_LIST === "enabled"');
    expect(source).toContain("holdingHostForProfile(req.headers.host, profile)?.holdingSlug !== reportsRoute.holdingSlug");
    expect(source).toContain("holdingHostForProfile(req.headers.host, profile)?.holdingSlug !== 'acme'");
    expect(source).toContain("holdingHostForProfile(req.headers.host, profile)?.holdingSlug !== financeSalesReceiptAnyHoldingSlug");
    expect(source).toContain("holdingHostForProfile(req.headers.host, profile)?.holdingSlug !== receiptListRoute.holdingSlug");
    expect(source).toContain('Number(base.port || 80) === options.port) throw new Error("INVALID_DEV_FINANCE_REPORTS_EDGE")');
    expect(source).toContain('Number(base.port || 80) === options.port) throw new Error("INVALID_DEV_FINANCE_SALES_RECEIPT_EDGE")');
    expect(source).not.toContain("edgeLoopsToGateway(financeReportsEdgeBase)");
    expect(source).not.toContain("edgeLoopsToGateway(financeSalesReceiptEdgeBase)");
    expect(source).toContain("NATIVE_FINANCE_REPORTS_COMPANY_UNAVAILABLE");
    expect(source).toContain("NATIVE_FINANCE_SALES_RECEIPT_UNAVAILABLE");
    const reports = source.indexOf("const reportsRoute = financeReportsCompanyRoute");
    const detail = source.indexOf("financeSalesReceiptPagePath(requestUrl)");
    const anyHolding = source.indexOf("const financeSalesReceiptAnyHoldingSlug");
    const list = source.indexOf("const receiptListRoute = financeSalesReceiptListRoute");
    expect(reports).toBeGreaterThanOrEqual(0);
    expect(detail).toBeGreaterThan(reports);
    expect(anyHolding).toBeGreaterThan(detail);
    expect(list).toBeGreaterThan(anyHolding);
    expect(source.indexOf("financeReportsCompanyPageSlug(requestUrl) !== null || isFinanceReportsCompanyShortPath(requestUrl)")).toBeGreaterThan(reports);
    expect(source.indexOf("financeSalesReceiptListSlug(requestUrl) !== null || isFinanceSalesReceiptListShortPath(requestUrl)")).toBeGreaterThan(list);
  });
});

type FinFlags = { reports?: boolean; receipt?: boolean; anyHolding?: boolean; list?: boolean };
type FinEdge = URL | "self" | null;
type FinSeen = { method?: string; url?: string; host?: string; forged?: string | string[] };

const finSeen: FinSeen = {};
const finUpstream = createServer((req, res) => {
  finSeen.method = req.method;
  finSeen.url = req.url;
  finSeen.host = req.headers.host;
  finSeen.forged = req.headers["x-erpx-forged"];
  res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" });
  res.end("<html>finance</html>");
});
const finBase = await new Promise<URL>((resolve) => {
  finUpstream.listen(0, "127.0.0.1", () => resolve(new URL(`http://127.0.0.1:${(finUpstream.address() as AddressInfo).port}`)));
});

afterAll(async () => {
  await new Promise<void>((resolve) => finUpstream.close(() => resolve()));
});

function resetFin() {
  finSeen.method = undefined;
  finSeen.url = undefined;
  finSeen.host = undefined;
  finSeen.forged = undefined;
}

async function startFinanceGateway(flags: FinFlags, receiptEdgeArg?: FinEdge, reportsEdgeArg?: FinEdge) {
  if (flags.reports && reportsEdgeArg === "self") throw new Error("INVALID_DEV_FINANCE_REPORTS_EDGE");
  if ((flags.receipt || flags.anyHolding || flags.list) && receiptEdgeArg === "self") throw new Error("INVALID_DEV_FINANCE_SALES_RECEIPT_EDGE");
  const edge = (arg: FinEdge | undefined) => arg === null ? undefined : arg instanceof URL ? arg : finBase;
  const enabled = (on: boolean | undefined, name: string) => on ? { [name]: "enabled" } : {};
  const srv = createServer((req: IncomingMessage, res) => {
    void (async () => {
      const url = req.url ?? "/";
      const hostSlug = HOLDING_SLUGS[req.headers.host ?? ""];
      const hostCount = req.rawHeaders.filter((value, index) => index % 2 === 0 && value.toLowerCase() === "host").length;
      const receiptEdge = edge(receiptEdgeArg);
      const reportsEdge = edge(reportsEdgeArg);
      const reportsRoute = financeReportsCompanyRoute({ url, holdingSlug: hostSlug, env: enabled(flags.reports, "ERPX_DEV_BRIDGE_FINANCE_REPORTS_COMPANY") });
      if (reportsRoute) {
        if (hostCount !== 1 || hostSlug !== reportsRoute.holdingSlug) { res.writeHead(404); res.end(); return; }
        if (respondToShellBundleMethod(res, req.method)) return;
        if (!reportsEdge) { res.writeHead(503); res.end("unavailable"); return; }
        await proxyShellBundle({ base: reportsEdge, req, res, url: reportsRoute.url });
        return;
      }
      if (flags.reports && (financeReportsCompanyPageSlug(url) !== null || isFinanceReportsCompanyShortPath(url))) { res.writeHead(404); res.end(); return; }
      if (flags.receipt && financeSalesReceiptPagePath(url)) {
        if (hostCount !== 1 || hostSlug !== "acme") { res.writeHead(404); res.end(); return; }
        if (respondToShellBundleMethod(res, req.method)) return;
        if (!receiptEdge) { res.writeHead(503); res.end("unavailable"); return; }
        await proxyShellBundle({ base: receiptEdge, req, res, url });
        return;
      }
      const anySlug = flags.anyHolding ? financeSalesReceiptSlug(url) : null;
      if (anySlug !== null) {
        if (hostCount !== 1 || hostSlug !== anySlug) { res.writeHead(404); res.end(); return; }
        if (respondToShellBundleMethod(res, req.method)) return;
        if (!receiptEdge) { res.writeHead(503); res.end("unavailable"); return; }
        await proxyShellBundle({ base: receiptEdge, req, res, url });
        return;
      }
      const listRoute = financeSalesReceiptListRoute({ url, holdingSlug: hostSlug, env: flags.list || flags.anyHolding ? { ERPX_DEV_BRIDGE_FINANCE_SALES_RECEIPT_LIST: "enabled" } : {} });
      if (listRoute && (flags.list || listRoute.alias === "scoped")) {
        if (hostCount !== 1 || hostSlug !== listRoute.holdingSlug) { res.writeHead(404); res.end(); return; }
        if (respondToShellBundleMethod(res, req.method)) return;
        if (!receiptEdge) { res.writeHead(503); res.end("unavailable"); return; }
        await proxyShellBundle({ base: receiptEdge, req, res, url: listRoute.url });
        return;
      }
      if ((flags.list && (financeSalesReceiptListSlug(url) !== null || isFinanceSalesReceiptListShortPath(url))) || (flags.anyHolding && financeSalesReceiptListSlug(url) !== null)) { res.writeHead(404); res.end(); return; }
      res.writeHead(418);
      res.end("fallback");
    })();
  });
  const port = await new Promise<number>((resolve) => {
    srv.listen(0, "127.0.0.1", () => resolve((srv.address() as AddressInfo).port));
  });
  return { port, close: () => new Promise<void>((resolve) => srv.close(() => resolve())) };
}

function callFin(port: number, path: string, method = "GET", host: string | null = "acme.jesadakorn.com") {
  return new Promise<{ status: number; headers: IncomingMessage["headers"]; body: string }>((resolve, reject) => {
    const req = request({ host: "127.0.0.1", port, path, method, setHost: host !== null, headers: { ...(host === null ? {} : { host }), cookie: "session=synthetic-test", "x-erpx-forged": "1" } }, (res) => {
      const chunks: Buffer[] = [];
      res.on("data", (chunk: Buffer) => chunks.push(chunk));
      res.once("end", () => resolve({ status: res.statusCode ?? 0, headers: res.headers, body: Buffer.concat(chunks).toString("utf8") }));
    });
    req.once("error", reject);
    req.end();
  });
}

describe("finance development cutover proxy", () => {
  it("proxies the exact scoped receipt list and short alias with query when the list bridge is enabled", async () => {
    const gw = await startFinanceGateway({ list: true });
    try {
      resetFin();
      const scoped = await callFin(gw.port, `${receiptList}?tab=open`);
      expect(scoped.status).toBe(200);
      expect(scoped.body).toBe("<html>finance</html>");
      expect(finSeen).toMatchObject({ method: "GET", url: `${receiptList}?tab=open`, host: "acme.jesadakorn.com" });
      expect(finSeen.forged).toBeUndefined();
      resetFin();
      const short = await callFin(gw.port, "/finance/documents/sales/receipts?next=%2Fa+b");
      expect(short.status).toBe(200);
      expect(finSeen.url).toBe(`${receiptList}?next=%2Fa+b`);
      expect(finSeen.forged).toBeUndefined();
      resetFin();
      const head = await callFin(gw.port, receiptList, "HEAD");
      expect(head.status).toBe(200);
      expect(head.body).toBe("");
      expect(finSeen.method).toBe("HEAD");
      expect(finSeen.url).toBe(receiptList);
      resetFin();
      const post = await callFin(gw.port, "/finance/documents/sales/receipts", "POST");
      expect(post.status).toBe(405);
      expect(post.headers.allow).toBe("GET, HEAD");
      expect(finSeen.method).toBeUndefined();
      expect(finSeen.url).toBeUndefined();
    } finally {
      await gw.close();
    }
  });

  it("proxies the company report scoped and short forms when the reports bridge is enabled", async () => {
    const gw = await startFinanceGateway({ reports: true });
    try {
      resetFin();
      const scoped = await callFin(gw.port, "/holdings/acme/finance/reports/company?period=2026");
      expect(scoped.status).toBe(200);
      expect(scoped.body).toBe("<html>finance</html>");
      expect(finSeen).toMatchObject({ method: "GET", url: "/holdings/acme/finance/reports/company?period=2026", host: "acme.jesadakorn.com" });
      expect(finSeen.forged).toBeUndefined();
      resetFin();
      const short = await callFin(gw.port, "/finance/reports/company?next=%2Fa+b");
      expect(short.status).toBe(200);
      expect(finSeen.url).toBe("/holdings/acme/finance/reports/company?next=%2Fa+b");
      resetFin();
      const post = await callFin(gw.port, "/holdings/acme/finance/reports/company", "POST");
      expect(post.status).toBe(405);
      expect(post.headers.allow).toBe("GET, HEAD");
      expect(finSeen.method).toBeUndefined();
    } finally {
      await gw.close();
    }
  });

  it("does not capture receipt detail under the list bridge alone", async () => {
    const gw = await startFinanceGateway({ list: true });
    try {
      resetFin();
      const res = await callFin(gw.port, `${receiptDetail}?tab=overview`);
      expect(res.status).toBe(418);
      expect(res.body).toBe("fallback");
      expect(finSeen.method).toBeUndefined();
      expect(finSeen.url).toBeUndefined();
    } finally {
      await gw.close();
    }
  });

  it("does not capture the receipt list under the acme detail bridge alone and rejects foreign detail hosts", async () => {
    const gw = await startFinanceGateway({ receipt: true });
    try {
      resetFin();
      const detail = await callFin(gw.port, `${receiptDetail}?tab=overview`);
      expect(detail.status).toBe(200);
      expect(finSeen).toMatchObject({ method: "GET", url: `${receiptDetail}?tab=overview`, host: "acme.jesadakorn.com" });
      expect(finSeen.forged).toBeUndefined();
      for (const path of [receiptList, "/finance/documents/sales/receipts"]) {
        resetFin();
        const res = await callFin(gw.port, path);
        expect(res.status, path).toBe(418);
        expect(res.body, path).toBe("fallback");
        expect(finSeen.method, path).toBeUndefined();
        expect(finSeen.url, path).toBeUndefined();
      }
      resetFin();
      const foreign = await callFin(gw.port, receiptDetail, "GET", "northstar.jesadakorn.com");
      expect(foreign.status).toBe(404);
      expect(finSeen.method).toBeUndefined();
      expect(finSeen.url).toBeUndefined();
    } finally {
      await gw.close();
    }
  });

  it("rejects foreign and unknown hosts before method handling on enabled list and report branches", async () => {
    const gw = await startFinanceGateway({ list: true, reports: true });
    try {
      for (const [path, host] of [
        ["/holdings/northstar/finance/documents/sales/receipts", "acme.jesadakorn.com"],
        [receiptList, "northstar.jesadakorn.com"],
        ["/finance/documents/sales/receipts", "unknown.example.test"],
        ["/holdings/northstar/finance/reports/company", "acme.jesadakorn.com"],
        ["/holdings/acme/finance/reports/company", "northstar.jesadakorn.com"],
        ["/finance/reports/company", "unknown.example.test"],
      ] as const) {
        resetFin();
        const res = await callFin(gw.port, path, "GET", host);
        expect(res.status, `${host} ${path}`).toBe(404);
        expect(finSeen.method, `${host} ${path}`).toBeUndefined();
        expect(finSeen.url, `${host} ${path}`).toBeUndefined();
      }
      resetFin();
      const post = await callFin(gw.port, "/holdings/northstar/finance/documents/sales/receipts", "POST", "acme.jesadakorn.com");
      expect(post.status).toBe(404);
      expect(finSeen.method).toBeUndefined();
      expect(finSeen.url).toBeUndefined();
    } finally {
      await gw.close();
    }
  });

  it("serves scoped receipt paths under any-holding alone but not the short list alias", async () => {
    const gw = await startFinanceGateway({ anyHolding: true });
    try {
      resetFin();
      const detail = await callFin(gw.port, "/holdings/northstar/finance/documents/sales/receipts/n-1", "GET", "northstar.jesadakorn.com");
      expect(detail.status).toBe(200);
      expect(finSeen.url).toBe("/holdings/northstar/finance/documents/sales/receipts/n-1");
      expect(finSeen.host).toBe("northstar.jesadakorn.com");
      resetFin();
      const list = await callFin(gw.port, "/holdings/northstar/finance/documents/sales/receipts?tab=open", "GET", "northstar.jesadakorn.com");
      expect(list.status).toBe(200);
      expect(finSeen.url).toBe("/holdings/northstar/finance/documents/sales/receipts?tab=open");
      resetFin();
      const foreign = await callFin(gw.port, receiptList, "GET", "northstar.jesadakorn.com");
      expect(foreign.status).toBe(404);
      expect(finSeen.method).toBeUndefined();
      expect(finSeen.url).toBeUndefined();
      resetFin();
      const short = await callFin(gw.port, "/finance/documents/sales/receipts?tab=open");
      expect(short.status).toBe(418);
      expect(short.body).toBe("fallback");
      expect(finSeen.method).toBeUndefined();
      expect(finSeen.url).toBeUndefined();
    } finally {
      await gw.close();
    }
  });

  it("falls back without proxying when every finance bridge is disabled", async () => {
    const gw = await startFinanceGateway({});
    try {
      for (const path of [receiptList, "/finance/documents/sales/receipts", "/holdings/acme/finance/reports/company", "/finance/reports/company", receiptDetail]) {
        resetFin();
        const res = await callFin(gw.port, path);
        expect(res.status, path).toBe(418);
        expect(res.body, path).toBe("fallback");
        expect(finSeen.method, path).toBeUndefined();
        expect(finSeen.url, path).toBeUndefined();
      }
      resetFin();
      const foreign = await callFin(gw.port, "/holdings/northstar/finance/reports/company", "GET", "northstar.jesadakorn.com");
      expect(foreign.status).toBe(418);
      expect(finSeen.method).toBeUndefined();
      expect(finSeen.url).toBeUndefined();
    } finally {
      await gw.close();
    }
  });

  it("fails startup when the receipt list edge loops to the gateway itself and returns 503 when it is missing", async () => {
    await expect(startFinanceGateway({ list: true }, "self")).rejects.toThrow("INVALID_DEV_FINANCE_SALES_RECEIPT_EDGE");
    const missing = await startFinanceGateway({ list: true }, null);
    try {
      resetFin();
      const noEdge = await callFin(missing.port, receiptList);
      expect(noEdge.status).toBe(503);
      expect(finSeen.method).toBeUndefined();
      expect(finSeen.url).toBeUndefined();
    } finally {
      await missing.close();
    }
  });

  it("fails startup when the company report edge loops to the gateway itself and returns 503 when it is missing", async () => {
    await expect(startFinanceGateway({ reports: true }, finBase, "self")).rejects.toThrow("INVALID_DEV_FINANCE_REPORTS_EDGE");
    const missing = await startFinanceGateway({ reports: true }, finBase, null);
    try {
      resetFin();
      const noEdge = await callFin(missing.port, "/finance/reports/company?period=2026");
      expect(noEdge.status).toBe(503);
      expect(finSeen.method).toBeUndefined();
      expect(finSeen.url).toBeUndefined();
    } finally {
      await missing.close();
    }
  });
});
