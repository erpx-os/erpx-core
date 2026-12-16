import { existsSync, readdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
vi.mock("server-only", () => ({}));
import { LANE39_CONFIG_ENV } from "../../../modules/brand/server/src/adapters/native-lane-39/client";

/**
 * G4 / retire.brand.read-tail-r2: the two Brand management authority guards were
 * owner-planned native reads. r2 folded their old TypeScript statement heads
 * into a Rust plan oracle; lane 40 replaces that intermediary with owner-
 * executed sqlx statements behind two axum routes. The TypeScript adapter now
 * emits no SQL, no plan request and no bind array; it fails closed on every
 * transport or row-shape failure. This suite pins the switched consumer, the
 * exact axum targets and the owner KPI.
 */
const root = resolve(__dirname, "../../../");
const srcRoot = resolve(root, "modules/brand/server/src");
const adapters = resolve(srcRoot, "adapters");
const read = (name: string) => readFileSync(resolve(adapters, name), "utf8");
const uiAdapters = resolve(root, "modules/brand/ui/src/adapters/server");
const readUi = (name: string) => readFileSync(resolve(uiAdapters, name), "utf8");
const count = (s: string, needle: string) => s.split(needle).length - 1;

const envKey = LANE39_CONFIG_ENV;
const original = process.env[envKey];
const requests: { url: URL; init: RequestInit; body: { id: string } }[] = [];

const configure = () => {
  process.env[envKey] = JSON.stringify({
    privateBaseUrl: "http://127.0.0.1:44997",
    timeoutMs: 1000,
    holdings: [{
      origin: "https://acme.example.com",
      host: "acme.example.com",
      holdingSlug: "acme",
      holdingId: "h001",
      companyId: "company-1",
    }],
  });
};
const actor = {
  holdingId: "h001", holdingSlug: "acme", companyId: "company-1", branchId: "branch-1",
  assignmentId: "assignment-1", scope: { kind: "branch", branchSlug: "north" },
} as never;
/** The caller unit is retained only for signature compatibility; lane 40 runs
 * the SQL on the owner's registered pool, so no TypeScript db stub is used. */
const fakeDb = () => ({} as never);

describe("Brand management guard native cutover (lane 40)", () => {
  beforeEach(() => {
    requests.length = 0;
    configure();
    vi.stubGlobal("fetch", vi.fn(async (url: URL, init: RequestInit) => {
      const body = JSON.parse(String(init.body)) as { id: string };
      requests.push({ url, init, body });
      const json = (value: unknown) => new Response(JSON.stringify(value), {
        status: 200, headers: { "content-type": "application/json" },
      });
      const backend = process.env["BRAND_TEST_BACKEND"];
      if (backend === "error")
        return new Response(JSON.stringify({ error: { code: "BRAND_MANAGEMENT_READ_FAILED", message: "rejected" } }), {
          status: 400, headers: { "content-type": "application/json" },
        });
      if (backend === "drift") return json({ branch: { id: "br-1" } });
      const company = url.pathname.endsWith("company");
      return json(company
        ? { exists: body.id === "co-1" }
        : { branch: body.id === "br-1" ? { id: "br-1", display_name: "North" } : null });
    }));
  });
  afterEach(() => {
    if (original === undefined) delete process.env[envKey];
    else process.env[envKey] = original;
    delete process.env["BRAND_TEST_BACKEND"];
    vi.unstubAllGlobals();
  });

  test("both guards execute on the owner axum route with no TypeScript statement", async () => {
    const ports = await import("../../../modules/brand/server/src/adapters/native-brand-management");
    const db = fakeDb();
    expect(await ports.nativeBrandManagementBranch(db, actor, "br-1"))
      .toEqual({ id: "br-1", display_name: "North" });
    expect(requests[0]!.url.toString()).toBe(
      "http://127.0.0.1:44997/api/v1/holdings/acme/branding/lane40-management-branch",
    );
    expect(requests[0]!.body).toEqual({ id: "br-1" });
    expect(String(requests[0]!.body)).not.toContain("SELECT");
    expect((requests[0]!.init.headers as Headers).get("x-erpx-context-company")).toBe("company-1");

    expect(await ports.nativeBrandManagementCompanyExists(db, actor, "co-1")).toBe(true);
    expect(requests[1]!.url.toString()).toBe(
      "http://127.0.0.1:44997/api/v1/holdings/acme/branding/lane40-management-company",
    );
    expect(requests[1]!.body).toEqual({ id: "co-1" });
    expect(await ports.nativeBrandManagementCompanyExists(db, actor, "co-2")).toBe(false);
    expect(await ports.nativeBrandManagementBranch(db, actor, "br-2")).toBeNull();
  });

  test("native guard failures and malformed rows fail closed without a TS fallback", async () => {
    const ports = await import("../../../modules/brand/server/src/adapters/native-brand-management");
    const db = fakeDb();
    await expect(ports.nativeBrandManagementBranch(db, actor, "bad/id"))
      .rejects.toMatchObject({ code: "BRAND_MANAGEMENT_REQUEST_INVALID", status: 422 });
    expect(requests).toHaveLength(0);

    process.env["BRAND_TEST_BACKEND"] = "drift";
    await expect(ports.nativeBrandManagementBranch(db, actor, "br-1"))
      .rejects.toMatchObject({ code: "BRAND_MANAGEMENT_RESPONSE_INVALID", status: 502 });
    delete process.env["BRAND_TEST_BACKEND"];

    delete process.env[envKey];
    await expect(ports.nativeBrandManagementBranch(db, actor, "br-1"))
      .rejects.toMatchObject({ code: "BRAND_MANAGEMENT_CONFIGURATION_REQUIRED" });

    configure();
    process.env["BRAND_TEST_BACKEND"] = "error";
    await expect(ports.nativeBrandManagementCompanyExists(db, actor, "co-1"))
      .rejects.toMatchObject({ code: "BRAND_MANAGEMENT_READ_FAILED", status: 400 });
  });

  test("the switched consumer and native transports author no statement text", () => {
    // W98: the server adapters/branding.ts consumer and public/branding.ts
    // barrel are retired; the guards remain on native-brand-management.ts
    // and the forbidden outcome is owned by the Rust branding adapter.
    expect(existsSync(resolve(adapters, "branding.ts"))).toBe(false);
    expect(readFileSync(resolve(srcRoot, "public/branding.ts"), "utf8")).toMatch(/^export type /); // type-only barrel for UI consumers; no runtime execution
    const management = read("native-brand-management.ts");
    expect(management).not.toMatch(/\bSELECT\s/);
    expect(management).not.toContain("organizationProjectionSources");
    expect(management).not.toContain("read-tail-r1");
    expect(management).toContain("export async function nativeBrandManagementBranch(");
    expect(management).toContain("export async function nativeBrandManagementCompanyExists(");
    expect(read("branding.rs")).toContain("BRAND_MANAGEMENT_FORBIDDEN");
    expect(existsSync(resolve(adapters, "read-tail-r1.ts"))).toBe(false);
    for (const name of ["native-brand-management.ts", "native-brand-read-ports.ts"])
      expect(read(name)).not.toMatch(/\bSELECT\s/);
    // The plan-only intermediary for this family is deleted; SQL now executes in Rust.
    expect(read("native_read_sql.rs")).not.toContain("RD_MANAGEMENT_BRANCH_EXISTS");
    expect(read("native_read_sql.rs")).not.toContain("RD_MANAGEMENT_COMPANY_EXISTS");
    const lane = readFileSync(resolve(adapters, "native_lane_40/http.rs"), "utf8");
    expect(lane).toContain("lane40-management-branch");
    expect(lane).toContain("lane40-management-company");
  });

  test("every live presentation consumer delegates to the mounted native owner", () => {
    // W98: adapters/branding.ts is retired; its evidence delegate is now
    // the @erpx/brand-ui presentation successor export itself.
    expect(existsSync(resolve(adapters, "branding.ts"))).toBe(false);
    const branding = readUi("native-brand-presentation.ts");
    expect(branding).not.toMatch(/\bSELECT\s/);
    expect(branding).not.toContain("db.prepare");
    expect(branding).not.toContain("function resolveWorkspaceBrand");
    expect(branding).not.toContain("function resolveDocumentBrand");
    expect(branding).toContain("export async function nativeBrandProfileEvidence(");
    expect(existsSync(resolve(adapters, "business-document.ts"))).toBe(false);
    const documentUi = readFileSync(resolve(root, "modules/brand/ui/src/components/business-document.tsx"), "utf8");
    expect(documentUi).toContain("const resolvedBranchId = kind && recordId ? await nativeBrandRecordBranch(actor, kind, recordId) : branchId ?? null;");
    expect(documentUi).toContain("await nativeResolveDocumentBrand(actor, { branchId: resolvedBranchId, requestedMode })");
    expect(existsSync(resolve(adapters, "identity.ts"))).toBe(false);
    const router = readFileSync(resolve(srcRoot, "adapters/branding_http.rs"), "utf8");
    for (const kind of ["workspace", "document", "profiles", "storefront", "evidence", "record-branch"])
      expect(router).toContain(`"${kind}"`);
    const composition = readFileSync(
      resolve(root, "platform/composition/src/private_development_api.rs"),
      "utf8",
    );
    expect(composition).toContain("branding_http_router(branding_targets)");
  });

  test("storefront front-projection fragment is deleted after the Organization native cut", () => {
    // The Organization cut landed: companyBrand binds the native
    // front_company_brand_by_slug kind, so the TS SQL fragment and its
    // public barrel are orphaned with zero live consumers and retired.
    expect(existsSync(resolve(adapters, "front-brand-projection.ts"))).toBe(false);
    expect(existsSync(resolve(srcRoot, "public/front-brand-projection.ts"))).toBe(false);
    const consumer = readFileSync(
      resolve(root, "modules/organization/server/src/adapters/front-company-facts.ts"),
      "utf8",
    );
    expect(consumer).not.toContain("@erpx/brand-server/public/front-brand-projection");
    expect(consumer).not.toContain("storefrontBrandJoin");
    expect(consumer).toContain("nativeOrgUnboundOne");
    expect(consumer).toContain("'front_company_brand_by_slug'");
    expect(readFileSync(resolve(srcRoot, "public/branding.ts"), "utf8")).toMatch(/^export type /); // type-only barrel for UI consumers; no runtime execution
    const types = readFileSync(resolve(srcRoot, "domain/branding.ts"), "utf8");
    expect(types).not.toContain("nativeReadStorefrontAppBrand");
    expect(readUi("native-brand-presentation.ts")).not.toContain("nativeReadStorefrontAppBrand");
    expect(readUi("native-brand-presentation.ts")).not.toContain("async storefront(actor: WorkContext");
    // The three native consumer switches stay explicit; an unset switch fails
    // closed rather than falling back to a TypeScript statement.
    expect(readUi("native-brand-presentation.ts")).toContain(
      'const CONFIG_ENV = "ERPX_NATIVE_BRANDING_CONFIG"',
    );
    expect(read("native-brand-read-ports.ts")).not.toContain("ERPX_NATIVE_BRAND_READ_CONFIG");
    expect(read("native-brand-read-ports.ts")).toContain("LANE39_CONFIG_ENV");
    expect(read("native-lane-39/client.ts")).toContain(
      'LANE39_CONFIG_ENV = "ERPX_NATIVE_BRAND_LANE39_CONFIG"',
    );
  });

  test("retirement:ts-statements drops 1 -> 0 for the owner", () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith(".ts")) total += count(readFileSync(path, "utf8"), "SELECT ");
      }
    };
    walk(srcRoot);
    // r1/r2 removed the TypeScript guard literals; lane 40 keeps the owner at 0.
    expect(total).toBe(0);
    expect(total).toBeLessThan(1);
    expect(existsSync(resolve(adapters, "branding.ts"))).toBe(false);
    expect(count(readUi("native-brand-presentation.ts"), "SELECT ")).toBe(0);
  });
});
