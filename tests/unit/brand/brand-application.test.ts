import { describe, expect, test, it, vi, beforeEach, afterEach } from "vitest";
import { readFile } from "node:fs/promises";
vi.mock("server-only", () => ({}));
import { authorizeWorkspaceBrand } from "@erpx/brand-ui/lib/native-brand-identity";

describe("Retained Brand identity contract", () => {
  test("retires the TS brandIdentitySchema runtime to the native BrandIdentity::parse owner", async () => {
    await expect(readFile(new URL("../../../modules/brand/server/src/domain/identity.ts", import.meta.url), "utf8")).rejects.toThrow();
    await expect(readFile(new URL("../../../modules/brand/server/src/public/brand-identity.ts", import.meta.url), "utf8")).rejects.toThrow();
    // The TS BrandIdentity type is retired (zero prod consumers; the brand-ui
    // console derives its row from NativeBrandIdentityWorkspace["initial"]);
    // validation is native:
    // domain/identity.rs BrandIdentity::parse, exercised by
    // tests/unit/brand/rust-brand-identity-policy.test.rs (trim/accent
    // normalisation, omitted-tagline default, unknown-field and bound rejects).
    const rust = await readFile(new URL("../../../modules/brand/server/src/domain/identity.rs", import.meta.url), "utf8");
    expect(rust).toContain("pub fn parse(value: &Value)");
    const pub = await readFile(new URL("../../../modules/brand/server/src/public/identity.rs", import.meta.url), "utf8");
    expect(pub).toContain("BrandIdentity");
    const nativeTest = await readFile(new URL("./rust-brand-identity-policy.test.rs", import.meta.url), "utf8");
    expect(nativeTest).toContain("identity_values_are_trimmed_and_the_accent_is_normalised");
    expect(nativeTest).toContain("identity_rejects_unknown_fields_and_out_of_bounds_values");
  });
  test("retires the TS ActiveBrandIdentity type to the native active-row owner", async () => {
    await expect(readFile(new URL("../../../modules/brand/server/src/public/native/identity.ts", import.meta.url), "utf8")).rejects.toThrow();
    await expect(readFile(new URL("../../../modules/brand/server/src/domain/identity.ts", import.meta.url), "utf8")).rejects.toThrow();
    // BrandIdentity is retired from the public entry (zero prod consumers);
    // the domain TS file is retired to domain/identity.rs.
    await expect(readFile(new URL("../../../modules/brand/server/src/public/brand-identity.ts", import.meta.url), "utf8")).rejects.toThrow();
    // Native successor: domain/identity.rs ActiveBrandIdentity (same fields),
    // re-exported via public/identity.rs; TS consumers derive the active row
    // from the brand-ui NativeBrandIdentityWorkspace["active"] type.
    const rust = await readFile(new URL("../../../modules/brand/server/src/domain/identity.rs", import.meta.url), "utf8");
    expect(rust).toContain("pub struct ActiveBrandIdentity");
    const pub = await readFile(new URL("../../../modules/brand/server/src/public/identity.rs", import.meta.url), "utf8");
    expect(pub).toContain("ActiveBrandIdentity");
    const ui = await readFile(new URL("../../../modules/brand/ui/src/adapters/server/native-brand-identity.ts", import.meta.url), "utf8");
    expect(ui).toContain("active: ActiveRow | null");
  });
  test("retires the TS category-lock and independent-publisher policy to the native owner", async () => {
    await expect(readFile(new URL("../../../modules/brand/server/src/domain/policy.ts", import.meta.url), "utf8")).rejects.toThrow();
    // Native successor: domain/policy.rs assert_brand_category_locks /
    // assert_brand_independent_publisher, exercised by its unit tests and
    // tests/unit/brand/rust-brand-identity-policy.test.rs.
    const rust = await readFile(new URL("../../../modules/brand/server/src/domain/policy.rs", import.meta.url), "utf8");
    expect(rust).toContain("assert_brand_category_locks");
    expect(rust).toContain("assert_brand_independent_publisher");
  });
  test("retires the TS identity-read ports to the native owner", async () => {
    await expect(readFile(new URL("../../../modules/brand/server/src/application/identity-read.ts", import.meta.url), "utf8")).rejects.toThrow();
    // Native successors: adapters/identity_read_use_cases.rs
    // read_published_brand_identity / read_brand_identity_workspace, exercised
    // by tests/integration/brand/rust-brand-identity-postgres.test.rs (incl.
    // scoped history hiding) via public/identity.rs.
    const rust = await readFile(new URL("../../../modules/brand/server/src/adapters/identity_read_use_cases.rs", import.meta.url), "utf8");
    expect(rust).toContain("read_published_brand_identity");
    expect(rust).toContain("read_brand_identity_workspace");
    const pub = await readFile(new URL("../../../modules/brand/server/src/public/identity.rs", import.meta.url), "utf8");
    expect(pub).toContain("read_published_brand_identity");
    expect(pub).toContain("read_brand_identity_workspace");
  });
  test("retires the TS index barrel to the direct native-backed sources", async () => {
    await expect(readFile(new URL("../../../modules/brand/server/src/index.ts", import.meta.url), "utf8")).rejects.toThrow();
    // Successors: the native BrandIdentity type in domain/identity.rs
    // (domain/identity.ts and public/brand-identity.ts retired) and the
    // native identity workspace read (identity_read_use_cases.rs) via
    // authorizeWorkspaceBrand in the brand-ui lib; the TS index barrel and
    // identity adapter are retired.
    await expect(readFile(new URL("../../../modules/brand/server/src/public/brand-identity.ts", import.meta.url), "utf8")).rejects.toThrow();
    await expect(readFile(new URL("../../../modules/brand/server/src/adapters/identity.ts", import.meta.url), "utf8")).rejects.toThrow();
  });
  test("retires every TypeScript identity writer and SQL reader from the public entrypoints", async () => {
    await expect(readFile(new URL("../../../modules/brand/server/src/public/brand-identity.ts", import.meta.url), "utf8")).rejects.toThrow();
    // No TS identity reader remains in the public entry; consumers bind the
    // native-backed authorizeWorkspaceBrand read directly.
    expect(typeof authorizeWorkspaceBrand).toBe("function");
  });
});

describe("Retired TS brand image normalization", () => {
  test("retires validateBrandImageDimensions and normalizeBrandMedia to the native owner", async () => {
    const domain = await readFile(new URL("../../../modules/brand/server/src/domain/branding.ts", import.meta.url), "utf8");
    expect(domain).not.toContain("validateBrandImageDimensions");
    await expect(readFile(new URL("../../../modules/brand/server/src/application/branding.ts", import.meta.url), "utf8")).rejects.toThrow();
    // Native successor: domain/branding.rs validate_brand_image_dimensions,
    // exercised by tests/unit/brand/rust-brand-identity-policy.test.rs.
    const rust = await readFile(new URL("../../../modules/brand/server/src/domain/branding.rs", import.meta.url), "utf8");
    expect(rust).toContain("validate_brand_image_dimensions");
    expect(rust).toContain("LOGO_DIMENSIONS");
    expect(rust).toContain("LOGO_PIXELS");
    const pub = await readFile(new URL("../../../modules/brand/server/src/public/branding.rs", import.meta.url), "utf8");
    expect(pub).toContain("validate_brand_image_dimensions");
  });
  test("retires the dead TS BrandVariant type to the native owner", async () => {
    // W98: adapters/branding.ts and public/branding.ts are retired; the TS
    // types successor is domain/branding.ts and the runtime successor is
    // @erpx/brand-ui/adapters/server/native-brand-presentation.
    await expect(readFile(new URL("../../../modules/brand/server/src/adapters/branding.ts", import.meta.url), "utf8")).rejects.toThrow();
    for (const path of [
      "../../../modules/brand/server/src/domain/branding.ts",
      "../../../modules/brand/ui/src/adapters/server/native-brand-presentation.ts",
    ]) {
      const src = await readFile(new URL(path, import.meta.url), "utf8");
      expect(src).not.toContain("BrandVariant");
    }
    // Native successor: domain/branding.rs BrandVariant (parse/as_str),
    // exercised by tests/unit/brand/rust-brand-identity-policy.test.rs.
    const rust = await readFile(new URL("../../../modules/brand/server/src/domain/branding.rs", import.meta.url), "utf8");
    expect(rust).toContain("pub enum BrandVariant");
    const pub = await readFile(new URL("../../../modules/brand/server/src/public/branding.rs", import.meta.url), "utf8");
    expect(pub).toContain("BrandVariant");
  });
  test("retires the dead TS documentBrandModes list to the native DocumentMode owner", async () => {
    await expect(readFile(new URL("../../../modules/brand/server/src/adapters/branding.ts", import.meta.url), "utf8")).rejects.toThrow();
    for (const path of [
      "../../../modules/brand/server/src/domain/branding.ts",
      "../../../modules/brand/ui/src/adapters/server/native-brand-presentation.ts",
    ]) {
      const src = await readFile(new URL(path, import.meta.url), "utf8");
      expect(src).not.toContain("documentBrandModes");
    }
    // The retained TS DocumentBrandMode type is a literal union; the native
    // successor is domain/branding.rs DocumentMode (parse/as_str over
    // holding/branch/both), re-exported via public/branding.rs.
    const domain = await readFile(new URL("../../../modules/brand/server/src/domain/branding.ts", import.meta.url), "utf8");
    expect(domain).toContain('export type DocumentBrandMode = "holding" | "branch" | "both";');
    const rust = await readFile(new URL("../../../modules/brand/server/src/domain/branding.rs", import.meta.url), "utf8");
    expect(rust).toContain("pub enum DocumentMode");
    expect(rust).toContain('"both" => Some(Self::Both)');
    const pub = await readFile(new URL("../../../modules/brand/server/src/public/branding.rs", import.meta.url), "utf8");
    expect(pub).toContain("DocumentMode");
  });
  test("retires the dead TS BrandOwnerType type to the native BrandAttachmentTarget owner", async () => {
    await expect(readFile(new URL("../../../modules/brand/server/src/adapters/branding.ts", import.meta.url), "utf8")).rejects.toThrow();
    for (const path of [
      "../../../modules/brand/server/src/domain/branding.ts",
      "../../../modules/brand/ui/src/adapters/server/native-brand-presentation.ts",
    ]) {
      const src = await readFile(new URL(path, import.meta.url), "utf8");
      expect(src).not.toContain("BrandOwnerType");
    }
    // Native successor: adapters/branding.rs BrandAttachmentTarget::parse
    // over the same three literals, re-exported via public/branding.rs.
    const rust = await readFile(new URL("../../../modules/brand/server/src/adapters/branding.rs", import.meta.url), "utf8");
    expect(rust).toContain("pub enum BrandAttachmentTarget");
    expect(rust).toContain('"holding_brand" => Some(Self::Holding)');
    expect(rust).toContain('"branch_brand" => Some(Self::Branch)');
    expect(rust).toContain('"company_storefront_brand" => Some(Self::CompanyStorefront)');
    const pub = await readFile(new URL("../../../modules/brand/server/src/public/branding.rs", import.meta.url), "utf8");
    expect(pub).toContain("BrandAttachmentTarget");
  });
  test("retires the dead TS BrandRecordKind type and executeBrandMetric Flags/actor-less branch to the native owners", async () => {
    await expect(readFile(new URL("../../../modules/brand/server/src/adapters/native-brand-presentation.ts", import.meta.url), "utf8")).rejects.toThrow();
    for (const path of [
      "../../../modules/brand/server/src/domain/branding.ts",
      "../../../modules/brand/ui/src/adapters/server/native-brand-presentation.ts",
    ]) {
      const src = await readFile(new URL(path, import.meta.url), "utf8");
      expect(src).not.toContain("BrandRecordKind");
    }
    // Sole kind consumer inlines the union (brand-ui BusinessDocumentBranding
    // header, which never imported the type); the authoritative parse is the
    // Rust owner enum.
    const rustKind = await readFile(new URL("../../../modules/brand/server/src/adapters/branding_use_cases.rs", import.meta.url), "utf8");
    expect(rustKind).toContain("pub enum BrandRecordKind");
    expect(rustKind).toContain("pub fn parse(value: &str) -> Option<Self>");
    const ports = await readFile(new URL("../../../modules/brand/server/src/adapters/native-brand-read-ports.ts", import.meta.url), "utf8");
    expect(ports).not.toContain("Flags");
    expect(ports).not.toContain("flags");
    expect(ports).not.toContain("holdings[0]");
    // Lane 933: the dormant sql+values read-port ingress is retired; the
    // metric reads are owner-executed on branding/executive-metric and the
    // planner remains only as an internal byte-parity oracle.
    const http = await readFile(new URL("../../../modules/brand/server/src/adapters/branding_http.rs", import.meta.url), "utf8");
    expect(http).not.toContain("branding/read-port");
    expect(http).not.toContain("struct ReadPortInput");
    expect(http).not.toContain("planned.sql");
    // Brand executive-metric caller cutover: the platform metrics
    // consumer binds the owner port as owner17; the brand adapter binds
    // executeBrandMetric(kind, a, ...) and the native port owns the kinds.
    const consumer = await readFile(new URL("../../../platform/runtime/server/src/adapters/executive/metrics.ts", import.meta.url), "utf8");
    expect(consumer).not.toContain("executeBrandMetric(kind, a");
    expect(consumer).toContain("readExecutiveMetricProjection as owner17");
    const adapter = await readFile(new URL("../../../modules/brand/server/src/adapters/executive-metric-projections.ts", import.meta.url), "utf8");
    expect(adapter).toContain("executeBrandMetric(kind, a");
    expect(ports).toContain("export async function executeBrandMetric(");
  });
  test("retires the dead TS setPublishedBrandIdentityForTest test seam to the native owner", async () => {
    await expect(readFile(new URL("../../../modules/brand/server/src/adapters/identity.ts", import.meta.url), "utf8")).rejects.toThrow();
    await expect(readFile(new URL("../../../modules/brand/server/src/public/brand-identity.ts", import.meta.url), "utf8")).rejects.toThrow();
    // Native successor: adapters/identity_read_use_cases.rs
    // read_published_brand_identity, exposed via public/identity.rs.
    const rust = await readFile(new URL("../../../modules/brand/server/src/adapters/identity_read_use_cases.rs", import.meta.url), "utf8");
    expect(rust).toContain("read_published_brand_identity");
    const pub = await readFile(new URL("../../../modules/brand/server/src/public/identity.rs", import.meta.url), "utf8");
    expect(pub).toContain("read_published_brand_identity");
  });
  test("retires the dead TS publishedBrandIdentity delegate to the native owner", async () => {
    await expect(readFile(new URL("../../../modules/brand/server/src/adapters/identity.ts", import.meta.url), "utf8")).rejects.toThrow();
    await expect(readFile(new URL("../../../modules/brand/server/src/public/brand-identity.ts", import.meta.url), "utf8")).rejects.toThrow();
    // Successors: the Rust read_published_brand_identity owns the published
    // read; the sole former runtime consumer already binds the mounted
    // authorizeWorkspaceBrand read directly (work-projection adapter).
    const rust = await readFile(new URL("../../../modules/brand/server/src/adapters/identity_read_use_cases.rs", import.meta.url), "utf8");
    expect(rust).toContain("read_published_brand_identity");
  });
  test("retires the dead TS identity workspace delegate to the native owner", async () => {
    await expect(readFile(new URL("../../../modules/brand/server/src/adapters/identity.ts", import.meta.url), "utf8")).rejects.toThrow();
    // Successor: authorizeWorkspaceBrand (@erpx/brand-ui/lib/native-brand-identity)
    // over adapters/identity_read_use_cases.rs read_brand_identity_workspace;
    // live consumers (settings screen, records/front-app adapters) bind it
    // directly and fail closed on an unavailable read.
    expect(typeof authorizeWorkspaceBrand).toBe("function");
    const rust = await readFile(new URL("../../../modules/brand/server/src/adapters/identity_read_use_cases.rs", import.meta.url), "utf8");
    expect(rust).toContain("pub async fn read_brand_identity_workspace");
  });
  test("retires the dead nativeReadStorefrontAppBrand delegate to the native client", async () => {
    const src = await readFile(new URL("../../../modules/brand/ui/src/adapters/server/native-brand-presentation.ts", import.meta.url), "utf8");
    expect(src).not.toContain("nativeReadStorefrontAppBrand");
    // Successor: the profiles read (nativeListBrandProfiles ->
    // client().profiles) carries the storefront overlay, backed by the Rust
    // read_storefront_app_brand / Profiles.storefront owner read. The
    // standalone client().storefront method had no production caller.
    expect(src).not.toContain("async storefront(actor: WorkContext");
    expect(src).toContain("async profiles(actor: WorkContext");
    const types = await readFile(new URL("../../../modules/brand/server/src/domain/branding.ts", import.meta.url), "utf8");
    expect(types).not.toContain("nativeReadStorefrontAppBrand");
    const rust = await readFile(new URL("../../../modules/brand/server/src/adapters/branding_http.rs", import.meta.url), "utf8");
    expect(rust).toContain('"storefront" => Some(Self::Storefront)');
  });
  test("retires the dead nativeBrandPresentationConfigured predicate to the fail-closed native client", async () => {
    const src = await readFile(new URL("../../../modules/brand/ui/src/adapters/server/native-brand-presentation.ts", import.meta.url), "utf8");
    expect(src).not.toContain("nativeBrandPresentationConfigured");
    // Successor: the internal client() fails closed with
    // NATIVE_BRAND_PRESENTATION_CONFIGURATION_REQUIRED when the switch env
    // is unset, and the internal factory throws on invalid configuration.
    expect(src).toContain('failure("NATIVE_BRAND_PRESENTATION_CONFIGURATION_REQUIRED")');
    // The factory is internal-only: zero production consumers import it and
    // its sole caller is the internal client() below. The public re-export
    // stays retired as well.
    expect(src).not.toContain("export function createNativeBrandPresentationClient(");
    expect(src).toContain("function createNativeBrandPresentationClient(");
    expect(src).toContain("return createNativeBrandPresentationClient(raw)");
    // W98: the public/branding.ts barrel is retired; the runtime surface is
    // the brand-ui presentation successor itself (types from domain/branding).
    expect(src).not.toContain("nativeBrandPresentationConfigured");
    // nativeListBrandProfiles, nativeBrandProfileEvidence and the native
    // workspace/document/record-branch reads remain exported for their
    // consumers from the successor; the factory stays internal-only above.
    expect(src).not.toContain("export function createNativeBrandPresentationClient(");
    expect(src).toContain("export async function nativeBrandProfileEvidence(");
    expect(src).toContain("nativeBrandRecordBranch");
    expect(src).toContain("nativeResolveDocumentBrand");
    expect(src).toContain("nativeResolveWorkspaceBrand");
    expect(src).not.toContain("NativeBrandPresentationTransport");
    expect(src).toContain("nativeListBrandProfiles");
  });
  test("retires the test-only NativeActiveBranch/NativeBrandPresentationTransport exports to inferred successors", async () => {
    const mgmt = await readFile(new URL("../../../modules/brand/server/src/adapters/native-brand-management.ts", import.meta.url), "utf8");
    expect(mgmt).not.toContain("NativeActiveBranch");
    expect(mgmt).toContain("async branch(actor: Actor, id: string) {");
    // Successor: Rust lane-40 domain ActiveBranch {id, display_name}; the TS
    // branch() return is inferred from the validated literal (or null).
    const rust = await readFile(new URL("../../../modules/brand/server/src/adapters/native_lane_40/domain.rs", import.meta.url), "utf8");
    expect(rust).toContain("pub struct ActiveBranch");
    const pres = await readFile(new URL("../../../modules/brand/ui/src/adapters/server/native-brand-presentation.ts", import.meta.url), "utf8");
    expect(pres).not.toContain("NativeBrandPresentationTransport");
    // Successor: the transport parameter is `typeof direct`, whose signature
    // is the exact former alias (URL, Headers, AbortSignal) => Promise<Response>.
    expect(pres).toContain("transport: typeof direct = direct");
    expect(pres).toContain("function direct(url: URL, values: Headers, signal: AbortSignal): Promise<Response>");
  });
  test("retires the dead branding-adapter type re-export to the domain owner", async () => {
    await expect(readFile(new URL("../../../modules/brand/server/src/adapters/branding.ts", import.meta.url), "utf8")).rejects.toThrow();
    const domain = await readFile(new URL("../../../modules/brand/server/src/domain/branding.ts", import.meta.url), "utf8");
    expect(domain).not.toContain("export type { DocumentBrandMode,WorkspaceBrand,StorefrontAppBrand,DocumentBrand }");
    expect(domain).not.toMatch(/export type \{[^}]*StorefrontAppBrand/);
    // Successor: domain/branding.ts owns the retained TS contract types
    // directly; public/branding.ts is the typed facade other workspaces
    // import (architecture boundaries require a public entry). The native
    // owner is domain/branding.rs, re-exported via public/branding.rs.
    for (const name of ["DocumentBrandMode", "WorkspaceBrand", "StorefrontAppBrand", "DocumentBrand"])
      expect(domain).toContain(`export type ${name}`);
    const pres = await readFile(new URL("../../../modules/brand/ui/src/adapters/server/native-brand-presentation.ts", import.meta.url), "utf8");
    expect(pres).toContain('from "@erpx/brand-server/public/branding";');
    const rust = await readFile(new URL("../../../modules/brand/server/src/domain/branding.rs", import.meta.url), "utf8");
    expect(rust).toContain("pub struct WorkspaceBrand");
    expect(rust).toContain("pub struct StorefrontAppBrand");
    expect(rust).toContain("pub struct DocumentBrand");
    expect(rust).toContain("pub enum DocumentMode");
  });
  test("retires the TS business-document application query to the brand-ui BusinessDocumentBranding precedent", async () => {
    await expect(readFile(new URL("../../../modules/brand/server/src/application/business-document.ts", import.meta.url), "utf8")).rejects.toThrow();
    await expect(readFile(new URL("../../../modules/brand/server/src/adapters/business-document.ts", import.meta.url), "utf8")).rejects.toThrow();
    await expect(readFile(new URL("../../../modules/brand/server/src/public/business-document.ts", import.meta.url), "utf8")).rejects.toThrow();
    const ui = await readFile(new URL("../../../modules/brand/ui/src/components/business-document.tsx", import.meta.url), "utf8");
    expect(ui).not.toContain("createBusinessDocumentBrandQuery");
    expect(ui).not.toContain("BusinessDocumentBrandPorts");
    // Recorded-Branch precedence inlines in brand-ui BusinessDocumentBranding
    // (business-document.tsx:46-47) over the native presentation reads.
    expect(ui).toContain("const resolvedBranchId = kind && recordId ? await nativeBrandRecordBranch(actor, kind, recordId) : branchId ?? null;");
    expect(ui).toContain("await nativeResolveDocumentBrand(actor, { branchId: resolvedBranchId, requestedMode })");
    // Native successors: branding_http.rs document / record-branch kinds.
    const rust = await readFile(new URL("../../../modules/brand/server/src/adapters/branding_http.rs", import.meta.url), "utf8");
    expect(rust).toContain('"document" => Some(Self::Document)');
    expect(rust).toContain('"record-branch" => Some(Self::RecordBranch)');
  });
});

/** G4 / retire.brand.read-tail-r1: the three pure Brand read tails now plan on
 * the owner-local native read port. No TS SELECT literal remains in the cut
 * adapters; write and authority checks remain owned by their existing paths. */
describe("native Brand pure-read cutover", () => {
  const envKey = "ERPX_NATIVE_BRAND_LANE39_CONFIG";
  const original = process.env[envKey];
  const bodies: { kind: string; values: unknown[] }[] = [];

  beforeEach(() => {
    bodies.length = 0;
    process.env[envKey] = JSON.stringify({
      privateBaseUrl: "http://127.0.0.1:44997",
      timeoutMs: 1000,
      holdings: [{ origin: "https://acme.example.com", host: "acme.example.com", holdingSlug: "acme", holdingId: "h001" }],
    });
    vi.stubGlobal("fetch", vi.fn(async (_url: URL, init: RequestInit) => {
      const body = JSON.parse(String(init.body)) as typeof bodies[number];
      bodies.push(body);
      return new Response(JSON.stringify({ rows: [{ label: "row", value: "1" }] }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    }));
  });
  afterEach(() => {
    if (original === undefined) delete process.env[envKey];
    else process.env[envKey] = original;
    vi.unstubAllGlobals();
  });

  const actor = {
    holdingId: "h001", holdingSlug: "acme", companyId: "company-1", branchId: "branch-1",
    assignmentId: "assignment-1", scope: { kind: "branch", branchSlug: "north" },
  } as never;
  const fakeDb = () => {
    const prepared: string[] = [];
    const bound: unknown[][] = [];
    const db = {
      prepare(sql: string) {
        prepared.push(sql);
        return {
          bind(...values: unknown[]) { bound.push(values); return this; },
          async all() { return { results: [{ row: 1 }], success: true, meta: {} }; },
        };
      },
    };
    return { db, prepared, bound };
  };

  it("exposes only SQL-free read discriminators", async () => {
    const ports = await import("../../../modules/brand/server/src/adapters/native-brand-read-ports");
    // Retired: the exported BRAND_RD_* discriminators had no consumer outside
    // this owner; the platform metrics consumer inlines the literals. Successor:
    // native_read_sql.rs RD_METRIC_* as a crate-internal byte-parity oracle
    // (pinned by the metric/evidence postgres tests); the zero-consumer public
    // brand_read_ports facade that re-exported the planner is retired too.
    await expect(readFile(new URL("../../../modules/brand/server/src/public/brand_read_ports.rs", import.meta.url), "utf8")).rejects.toThrow();
    const rust = await readFile(new URL("../../../modules/brand/server/src/adapters/native_read_sql.rs", import.meta.url), "utf8");
    for (const kind of ["brand_rd_metric_profiles_label", "brand_rd_metric_profiles_branch",
      "brand_rd_metric_updates_month", "brand_rd_metric_updates_branch"]) {
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
      expect(rust).toContain(`= "${kind}"`);
      expect(ports).not.toHaveProperty(kind.toUpperCase());
    }
    const src = await readFile(new URL("../../../modules/brand/server/src/adapters/native-brand-read-ports.ts", import.meta.url), "utf8");
    expect(src).not.toContain("BRAND_RD_");
    // Evidence search is lane-39 owner-executed; no TS planner discriminator.
    expect(ports).not.toHaveProperty("BRAND_RD_EVIDENCE_SEARCH");
    // No env-switch predicate: the planner itself fails closed with no TS SQL
    // fallback when the shared ERPX_NATIVE_BRAND_LANE39_CONFIG is absent (afterEach restores it).
    expect(ports).not.toHaveProperty("nativeBrandReadConfigured");
    delete process.env[envKey];
    await expect(ports.executeBrandMetric("brand_rd_metric_profiles_label", actor, {})).rejects.toMatchObject({
      status: 503, code: "NATIVE_BRAND_READ_CONFIGURATION_REQUIRED",
    });
  });

  it("retires the exported lane39 factory to the internal client and Rust owner", async () => {
    const client = await import("../../../modules/brand/server/src/adapters/native-lane-39/client");
    expect(client).not.toHaveProperty("createLane39BrandClient");
    expect(client).toHaveProperty("nativeWorkspaceChoiceBrands");
    const src = await readFile(new URL("../../../modules/brand/server/src/adapters/native-lane-39/client.ts", import.meta.url), "utf8");
    expect(src).not.toContain("export function createLane39BrandClient(");
    expect(src).toContain("function createLane39BrandClient(");
    const rust = await readFile(new URL("../../../modules/brand/server/src/adapters/native_lane_39/postgres.rs", import.meta.url), "utf8");
    expect(rust).toContain("QueryBuilder::new(WORKSPACE_CHOICE_SQL_HEAD)");
  });

  it("executes evidence search on the native lane 39 owner with no TS statement", async () => {
    const laneEnv = "ERPX_NATIVE_BRAND_LANE39_CONFIG";
    const prior = process.env[laneEnv];
    process.env[laneEnv] = JSON.stringify({
      privateBaseUrl: "http://127.0.0.1:3198",
      timeoutMs: 10000,
      holdings: [
        { origin: "https://acme.jesadakorn.com", host: "acme.jesadakorn.com", holdingId: "h001", holdingSlug: "acme" },
      ],
    });
    const rows = [{
      id: "profile-1", branch_name: "North", document_mode: "branch", updated_at: 7,
      primary_attachment_id: "image-1", inverse_attachment_id: null,
    }];
    vi.stubGlobal("fetch", vi.fn(async (url: URL, init: RequestInit) => {
      expect(url.toString()).toBe("http://127.0.0.1:3198/api/v1/holdings/acme/branding/lane39-evidence-search");
      expect(init.method).toBe("POST");
      expect(String(init.body)).toBe(JSON.stringify({
        companyId: "company-1", branchId: "branch-1",
        from: Date.parse("2026-01-01"), toExclusive: Date.parse("2026-01-31") + 86400000,
        query: "north", cursor: { branchName: "North", id: "profile-1" }, limit: 26,
      }));
      expect((init.headers as Headers).get("x-erpx-context-company")).toBe("company-1");
      return new Response(JSON.stringify({ rows }), {
        status: 200, headers: { "content-type": "application/json" },
      });
    }));
    try {
      const { nativeBrandEvidence } = await import("../../../modules/brand/server/src/adapters/native-lane-39/evidence-client");
      const { bound, prepared } = fakeDb();
      // Native scope is the exact translation the retired wrapper applied:
      // branch, brand-profile-updates range (+1 day), query, cursor, limit+1.
      expect(await nativeBrandEvidence({
        companyId: "company-1", branchId: "branch-1",
        from: Date.parse("2026-01-01"), toExclusive: Date.parse("2026-01-31") + 86400000,
        query: "north", cursor: { branchName: "North", id: "profile-1" }, limit: 26,
      }, actor)).toEqual(rows);
      expect(prepared).toEqual([]);
      expect(bound).toEqual([]);
      expect(bodies).toEqual([]);
    } finally {
      if (prior === undefined) delete process.env[laneEnv];
      else process.env[laneEnv] = prior;
    }
  });

  it("selects the metric read kind per reachable compound breakdown", async () => {
    const { executeBrandMetric } = await import("../../../modules/brand/server/src/adapters/native-brand-read-ports");
    const filters = { from: "2026-01-01", to: "2026-01-31", currency: "THB" };
    // Kinds formerly selected by the retired TS projection wrapper (now the
    // platform metrics consumer); the native port sends each kind verbatim.
    await executeBrandMetric("brand_rd_metric_profiles_label", actor, { branchId: "branch-1" });
    await executeBrandMetric("brand_rd_metric_profiles_branch", actor, { branchId: "branch-1" });
    await executeBrandMetric("brand_rd_metric_updates_month", actor, {
      branchId: "branch-1", from: Date.parse(filters.from), toExclusive: Date.parse(filters.to) + 86400000,
    });
    expect(bodies.map((b) => b.kind)).toEqual([
      "brand_rd_metric_profiles_label",
      "brand_rd_metric_profiles_branch",
      "brand_rd_metric_updates_month",
    ]);
    expect(bodies[2]).toEqual({
      kind: "brand_rd_metric_updates_month",
      branchId: "branch-1",
      from: Date.parse("2026-01-01"),
      toExclusive: Date.parse("2026-01-31") + 86400000,
    });
  });

  it("surfaces the native 4xx code and message instead of a generic fallback", async () => {
    const { executeBrandMetric } = await import("../../../modules/brand/server/src/adapters/native-brand-read-ports");
    vi.stubGlobal("fetch", vi.fn(async () => new Response(JSON.stringify({
      error: { code: "BRAND_READ_PLAN_INVALID", message: "Use one bounded native Brand read plan." },
    }), { status: 422, headers: { "content-type": "application/json" } })));
    await expect(executeBrandMetric("brand_rd_metric_profiles_label", actor, {}))
      .rejects.toMatchObject({ code: "BRAND_READ_PLAN_INVALID", status: 422 });
  });

  it("leaves no TypeScript SELECT literal in the three cut adapters", async () => {
    // Retired wrappers deleted; successors are the native evidence/metric
    // ports plus the retained workspace-choice adapter.
    for (const path of ["native-lane-39/evidence-client", "native-brand-read-ports", "workspace-choice-brand"]) {
      const src = await readFile(new URL(`../../../modules/brand/server/src/adapters/${path}.ts`, import.meta.url), "utf8");
      expect(src).not.toMatch(/\bSELECT\s/);
    }
  });
});

describe("Retired dead Brand native-transport type exports", () => {
  test("retires the unreferenced native presentation/lane-39 type exports to the Rust owners", async () => {
    // No consumer referenced these type exports outside their defining
    // transport files; the wire shapes stay file-local for the retained
    // clients, whose owners are domain/branding.rs (WorkspaceBrand,
    // StorefrontAppBrand, DocumentBrand, BrandProfileEvidence) and the
    // native_lane_39 Rust reads (workspace-choice + evidence).
    const cases: Array<[string, string[]]> = [
      ["../../../modules/brand/ui/src/adapters/server/native-brand-presentation.ts", ["NativeBrandProfileEvidence", "NativeBrandProfiles", "NativeBrandDocumentScope"]],
      ["../../../modules/brand/server/src/adapters/native-lane-39/client.ts", ["NativeWorkspaceBrandChoice"]],
      ["../../../modules/brand/server/src/adapters/native-lane-39/evidence-client.ts", ["NativeEvidenceRow", "EvidenceCursorScope", "EvidenceScope"]],
      ["../../../modules/brand/server/src/adapters/native-brand-read-ports.ts", ["BrandMetricRow"]],
    ];
    await expect(readFile(new URL("../../../modules/brand/server/src/adapters/native-brand-presentation.ts", import.meta.url), "utf8")).rejects.toThrow();
    for (const [path, names] of cases) {
      const src = await readFile(new URL(path, import.meta.url), "utf8");
      for (const name of names) expect(src).not.toContain(`export type ${name}`);
    }
    const rust = await readFile(new URL("../../../modules/brand/server/src/domain/branding.rs", import.meta.url), "utf8");
    for (const name of ["pub struct WorkspaceBrand", "pub struct StorefrontAppBrand", "pub struct DocumentBrand", "pub struct BrandProfileEvidence"]) expect(rust).toContain(name);
  });
});
