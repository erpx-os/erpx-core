import { describe, expect, it, vi } from "vitest";

// isolated-app-build transitively imports bun-only prepare-pdf-assets
// (import.meta.dir); stub it so the entry-source assertions run under vitest.
vi.mock("../../../scripts/assets/prepare-pdf-assets", () => ({ preparePdfAssets: () => undefined }));
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { isolatedEntrySource } from "../../../scripts/local/isolated-app-build";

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
