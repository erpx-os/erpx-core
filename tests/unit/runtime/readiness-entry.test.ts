import { describe, expect, it, vi } from "vitest";

// isolated-app-build transitively imports bun-only prepare-pdf-assets
// (import.meta.dir); stub it so the entry-source assertions run under vitest.
vi.mock("../../../scripts/assets/prepare-pdf-assets", () => ({ preparePdfAssets: () => undefined }));
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { isolatedEntrySource } from "../../../scripts/local/isolated-app-build";
import { nativeApiPath } from "../../../scripts/local/native-api-proxy";
import { expandNativeApiPaths, loadNativeApiPaths } from "../../../scripts/local/native-api-paths";

const source = isolatedEntrySource("launcher");

describe("isolated app entry readiness proxy", () => {
  it("owns the explicit owned port and binds loopback only", () => {
    expect(source).toContain("port<3200||port>3299");
    expect(source).toContain("EXPLICIT_OWNED_APP_PORT_REQUIRED");
    expect(source).toContain("listen(port,'127.0.0.1')");
  });

  it("answers /api/ready from the native operator readiness process", () => {
    expect(source).toContain("tools','erpx-operator-readiness'");
    expect(source).toContain("ERPX_OPERATOR_READINESS_ORIGIN");
    expect(source).toContain("path==='/api/ready'");
    expect(source).toContain("proxy(nativeTarget,req,res,true)");
    // Ready proxying must not forward browser credentials or forwarded-for.
    expect(source).toContain("delete headers.cookie");
    expect(source).toContain("delete headers['x-forwarded-for']");
    // The standalone server is a child on an internal port, never imported.
    expect(source).toContain("join(entryDir,'server.js')");
    expect(source).not.toContain("import('./server.js')");
  });

  it("degrades readiness explicitly when no native authority is configured", () => {
    expect(source).toContain("if(!nativeTarget)");
    expect(source).toContain("JSON.stringify({status:'unavailable'})");
    expect(source).toContain("{Allow:'GET, HEAD, OPTIONS'}");
  });

  it("retires every legacy Next ready route (native process owns /api/ready)", () => {
    const root = resolve(dirname(fileURLToPath(import.meta.url)), "../../..");
    const apps = ["account", "admin", "assets", "booking", "finance", "forms", "launcher", "learn", "legal-portal", "legal", "manufacturing", "people", "pms", "portal", "pos", "projects", "recruit", "sales", "service", "supply", "support"];
    for (const app of apps) expect(existsSync(join(root, "apps", app, "src/app/api/ready/route.ts")), app).toBe(false);
    expect(existsSync(join(root, "platform/workplace/src/routes/api/ready/route.ts"))).toBe(false);
    for (const app of readdirSync(join(root, "apps"))) expect(existsSync(join(root, "apps", app, "src/app/api/ready/route.ts")), app).toBe(false);
  });

  it("renders the configured app id and is valid node syntax", () => {
    expect(source).toContain(`process.env.ERPX_APP_ID="launcher";`);
    const dir = mkdtempSync(join(tmpdir(), "erpx-readiness-entry-"));
    try {
      const file = join(dir, "entry.mjs");
      writeFileSync(file, source);
      const check = spawnSync("node", ["--check", file], { encoding: "utf8" });
      expect(check.stderr ?? "", String(check.error ?? "")).toBe(""); expect(check.status).toBe(0);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe("procurement requisition progress GET registration", () => {
  const root = resolve(dirname(fileURLToPath(import.meta.url)), "../../..");
  const progress = (slug: string, id: string) => `/api/v1/holdings/${slug}/procurement/requisitions/${id}/progress`;
  const hosts = [
    { hostname: "acme.jesadakorn.com", holdingSlug: "acme" },
    { hostname: "northstar.jesadakorn.com", holdingSlug: "northstar" },
  ];
  const config = loadNativeApiPaths(join(root, "scripts/local/native-api-paths.json"));
  const env = { ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(config, hosts).paths };

  it("expands the checked-in GET template per holding host with no broad prefix entry", () => {
    expect(config.holdingPaths?.filter(entry => entry.path === "procurement/requisitions/{id}/progress")).toEqual([{ method: "GET", path: "procurement/requisitions/{id}/progress" }]);
    const entries = env.ERPX_DEV_NATIVE_PATHS.split(",");
    for (const { hostname, holdingSlug } of hosts) {
      expect(entries, hostname).toContain(`${hostname}|GET|/api/v1/holdings/${holdingSlug}/procurement/requisitions/{id}/progress`);
      expect(entries, `${hostname} requisitions prefix`).not.toContain(`${hostname}|/api/v1/holdings/${holdingSlug}/procurement/requisitions`);
      expect(entries, `${hostname} procurement prefix`).not.toContain(`${hostname}|/api/v1/holdings/${holdingSlug}/procurement`);
    }
  });

  it("matches exact GET progress only for the routed holding host and method", () => {
    for (const { hostname, holdingSlug } of hosts) {
      expect(nativeApiPath(env, progress(holdingSlug, "req-1"), hostname, "GET"), `${hostname} GET`).toBe(true);
      expect(nativeApiPath(env, `${progress(holdingSlug, "REQ_42")}?x=1`, hostname, "GET"), `${hostname} GET query`).toBe(true);
    }
    for (const [url, host, method] of [
      [progress("acme", "req-1"), "northstar.jesadakorn.com", "GET"],
      [progress("northstar", "req-1"), "acme.jesadakorn.com", "GET"],
      [progress("acme", "req-1"), "unknown.example.test", "GET"],
      [progress("acme", "req-1"), "ACME.jesadakorn.com", "GET"],
      [progress("acme", "req-1"), undefined, "GET"],
      ["/api/v1/holdings/ACME/procurement/requisitions/req-1/progress", "acme.jesadakorn.com", "GET"],
      [progress("acme", "req-1"), "acme.jesadakorn.com", "POST"],
      [progress("acme", "req-1"), "acme.jesadakorn.com", "HEAD"],
      [progress("acme", "req-1"), "acme.jesadakorn.com", "PUT"],
      [progress("acme", "req-1"), "acme.jesadakorn.com", "PATCH"],
      [progress("acme", "req-1"), "acme.jesadakorn.com", "DELETE"],
      [progress("acme", "req-1"), "acme.jesadakorn.com", "OPTIONS"],
      [progress("acme", "req-1"), "acme.jesadakorn.com", "get"],
      [progress("acme", "req-1"), "acme.jesadakorn.com", undefined],
    ] as const) {
      expect(nativeApiPath(env, url, host, method), `${String(method)} ${String(host)} ${url}`).toBe(false);
    }
  });

  it("rejects malformed ids and non-exact tails with no broad prefix admission", () => {
    const host = "acme.jesadakorn.com";
    for (const url of [
      "/api/v1/holdings/acme/procurement/requisitions//progress",
      progress("acme", "."),
      progress("acme", ".."),
      progress("acme", "%2e%2e"),
      progress("acme", "a%2f1"),
      progress("acme", "a%2F1"),
      progress("acme", "a%5c1"),
      progress("acme", "a\\1"),
      progress("acme", "%zz"),
      "/api/v1/holdings/acme/procurement/requisitions/req-1/extra/progress",
      "/api/v1/holdings/acme/procurement/requisitions",
      "/api/v1/holdings/acme/procurement/requisitions/req-1/progress/",
      "/api/v1/holdings/acme/procurement/requisitions/req-1/progress/extra",
      "/api/v1/holdings/acme/procurement/requisitions/req-1/Progress",
      "/api/v1/holdings/acme/procurement/requisitions-extra/req-1/progress",
      "/api/v1/holdings/acme/procurement/requisitions/req-1/progress-extra",
      "/api/v1/holdings/acme/procurement",
    ]) {
      expect(nativeApiPath(env, url, host, "GET"), url).toBe(false);
    }
  });

  it("registers progress GET only on the real procurement service merged by composition", () => {
    const http = readFileSync(join(root, "modules/procurement/server/src/adapters/purchase_request_progress_http.rs"), "utf8");
    const route = http.indexOf('"/api/v1/holdings/{holding_slug}/procurement/requisitions/{id}/progress"');
    expect(route).toBeGreaterThanOrEqual(0);
    expect(http.indexOf("get(read_progress)")).toBeGreaterThan(route);
    expect(http).toContain("if query_present || request_id.trim().is_empty()");
    expect(http).toContain(".get(&(host.to_owned(), slug.to_owned()))");
    expect(http).not.toContain(".route(\n            \"/api/v1/holdings/{holding_slug}/procurement/requisitions/{id}/progress\",\n            post(");
    const composition = readFileSync(join(root, "platform/composition/src/private_development_api.rs"), "utf8");
    expect(composition).toContain("PgPurchaseProgressHttpBackend::new");
    expect(composition.indexOf("purchase_request_progress_router(")).toBeGreaterThan(composition.indexOf("PgPurchaseProgressHttpBackend::new"));
  });
});
