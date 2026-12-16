/**
 * Retained Branding reads and the native presentation consumer client.
 *
 * Branding profile/storefront/media mutations are owned by the native Rust
 * Branding command/HTTP path. The workspace/document brand, profile-list and
 * executive evidence reads consumed by serving callers are the native owner
 * projections reached through the live brand-ui presentation wrappers
 * (`nativeResolveWorkspaceBrand` and its siblings in
 * `@erpx/brand-ui/adapters/server/native-brand-presentation`); this suite
 * proves their 1:1 shape mapping, selected-work forwarding and fail-closed
 * transport against a loopback stub of the native route. Owner-local
 * SQL/authority assertions live in
 * `tests/integration/brand/rust-branding-postgres.test.rs` and the HTTP router
 * boundary in `tests/integration/brand/rust-branding-http.test.rs`.
 */
import sharp from "sharp";
import { createServer, type Server } from "node:http";
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { requireBrandManagement } from "@erpx/brand-server/adapters/native-brand-management";
import {
  nativeBrandProfileEvidence,
  nativeBrandRecordBranch,
  nativeListBrandProfiles,
  nativeResolveDocumentBrand,
  nativeResolveWorkspaceBrand,
} from "@erpx/brand-ui/adapters/server/native-brand-presentation";
import * as brandPresentation from "@erpx/brand-ui/adapters/server/native-brand-presentation";
import { matchesUploadSignature } from "@erpx/files-server/public/upload-validation";
import { applyMigrations, env } from "../../support/runtime-env";
import { expenseDb as db, expenseFixture } from "../../support/helpers/expense-fixture";

const incomingHolder = vi.hoisted(() => ({ current: new Headers() }));
vi.mock("next/headers", () => ({ headers: async () => incomingHolder.current }));

let fixture: Awaited<ReturnType<typeof expenseFixture>>;

beforeAll(async () => {
  await applyMigrations(db, env.STAFF_TEST_MIGRATIONS);
});
beforeEach(async () => {
  fixture = await expenseFixture();
  calls = [];
  responder = () => ({ data: workspaceRow });
  incomingHolder.current = new Headers({ host: "erpx-internal.jesadakorn.com", cookie: "erpx_session=abc" });
  if (validConfig) process.env.ERPX_NATIVE_BRANDING_CONFIG = validConfig;
});

type StubReply = { data?: unknown; status?: number; raw?: string; contentType?: string } | "destroy";
type CapturedCall = { url: URL; headers: Headers };

let server: Server;
let validConfig = "";
let calls: CapturedCall[] = [];
let responder: (url: URL, headers: Headers) => StubReply = () => ({ data: workspaceRow });

beforeAll(async () => {
  server = createServer((req, res) => {
    const url = new URL(req.url ?? "/", "http://127.0.0.1");
    const headers = new Headers();
    for (const [name, value] of Object.entries(req.headers)) {
      if (Array.isArray(value)) for (const item of value) headers.append(name, item);
      else if (value !== undefined) headers.set(name, value);
    }
    calls.push({ url, headers });
    const reply = responder(url, headers);
    if (reply === "destroy") {
      req.socket.destroy();
      return;
    }
    res.writeHead(reply.status ?? 200, { "content-type": reply.contentType ?? "application/json" });
    res.end(reply.raw ?? JSON.stringify({ data: reply.data }));
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const address = server.address();
  if (!address || typeof address === "string") throw new Error("Branding stub server has no port.");
  validConfig = JSON.stringify({
    privateBaseUrl: `http://127.0.0.1:${address.port}`,
    timeoutMs: 5_000,
    holdings: [
      { origin: "https://erpx-internal.jesadakorn.com", holdingSlug: "erpx", holdingId: "h003" },
    ],
  });
  process.env.ERPX_NATIVE_BRANDING_CONFIG = validConfig;
});
afterAll(async () => {
  await new Promise<void>((resolve) => server.close(() => resolve()));
});

const actor = {
  userId: "user-1",
  name: "User",
  email: "user@example.test",
  assignmentId: "assignment-1",
  role: "document-role",
  companyId: "erpx-co",
  branchId: "branch-1",
  departmentId: null,
  holdingId: "h003",
  holdingSlug: "erpx",
  holdingName: "ERPX Holding",
  scope: { kind: "branch", holdingId: "h003", holdingSlug: "erpx", holdingName: "ERPX Holding", companyId: "erpx-co", branchId: "branch-1", branchSlug: "north", branchName: "North Branch" },
  assignmentScope: "branch",
  inherited: false,
  modules: ["brand"],
  assignments: [],
  workspaces: [],
  authority: { sessionId: "session-1", revision: 4, assignmentVersion: 2 },
} as unknown as WorkContext;

const workspaceRow = {
  scopeKind: "branch",
  scopeId: "branch-1",
  label: "North Branch",
  initials: "NB",
  primaryUrl: "/api/public/holdings/erpx/media-publications/pub-1/content",
  inverseUrl: "/api/v1/holdings/erpx/branches/north/attachments/att-2/content",
  documentMode: "both",
};

const storefrontRow = {
  companyId: "erpx-co",
  holdingSlug: "erpx",
  companySlug: "erpx-co",
  companyName: "ERPX Company",
  shortName: "ERPX",
  accentColor: "#224488",
  logoUrl: "/api/public/holdings/erpx/media-publications/pub-2/content",
  identityRevision: 7,
};

function stub(respond: (url: URL, headers: Headers) => StubReply) {
  responder = respond;
}

function failing(status: number, code: string) {
  responder = () => ({ status, raw: JSON.stringify({ error: { code, message: "Native refusal." } }) });
}

it("accepts real PNG/WebP signatures and rejects a MIME mismatch", async () => {
  const png = await sharp({ create: { width: 64, height: 64, channels: 4, background: "transparent" } }).png().toBuffer();
  const webp = await sharp(png).webp().toBuffer();
  expect(matchesUploadSignature("image/png", png)).toBe(true);
  expect(matchesUploadSignature("image/webp", webp)).toBe(true);
  expect(matchesUploadSignature("image/webp", png)).toBe(false);
  expect(matchesUploadSignature("image/png", webp)).toBe(false);
});

it("resolves a document Branch through the native client and keeps the null Branch", async () => {
  stub(() => ({ data: "branch-1" }));
  expect(await nativeBrandRecordBranch(actor, "expense", "expense-1")).toBe("branch-1");
  expect(calls[0]!.url.pathname).toBe("/api/v1/holdings/erpx/branding/presentation");
  expect(calls[0]!.url.searchParams.get("kind")).toBe("record-branch");
  expect(calls[0]!.url.searchParams.get("record")).toBe("expense");
  expect(calls[0]!.url.searchParams.get("id")).toBe("expense-1");
  stub(() => ({ data: null }));
  expect(await nativeBrandRecordBranch(actor, "order", "missing")).toBeNull();
  stub(() => ({ data: 42 }));
  await expect(nativeBrandRecordBranch(actor, "journal", "j-1"))
    .rejects.toMatchObject({ code: "NATIVE_BRAND_PRESENTATION_RESPONSE_INVALID", status: 502 });
});

it("allows the Holding owner to manage brands and rejects ordinary staff", async () => {
  await expect(requireBrandManagement(db, fixture.owner, "holding_brand", fixture.owner.holdingId)).resolves.toBeUndefined();
  await expect(requireBrandManagement(db, fixture.owner, "branch_brand", fixture.branch)).resolves.toBeUndefined();
  await expect(requireBrandManagement(db, fixture.owner, "company_storefront_brand", fixture.company)).resolves.toBeUndefined();
  await expect(requireBrandManagement(db, fixture.claimant, "holding_brand", fixture.owner.holdingId)).rejects.toMatchObject({ code: "BRAND_MANAGEMENT_FORBIDDEN" });
  await expect(requireBrandManagement(db, fixture.claimant, "branch_brand", fixture.branch)).rejects.toMatchObject({ code: "BRAND_MANAGEMENT_FORBIDDEN" });
});

it("retires every TypeScript Branding writer from the public entrypoint", () => {
  for (const writer of ["completeBrandUpload", "completeStorefrontBrandUpload", "updateStorefrontAppBrand", "updateBrandProfile"])
    expect(Object.hasOwn(brandPresentation, writer)).toBe(false);
  for (const read of ["nativeBrandProfileEvidence", "nativeListBrandProfiles"])
    expect(typeof (brandPresentation as unknown as Record<string, unknown>)[read]).toBe("function");
  expect(Object.hasOwn(brandPresentation, "nativeReadStorefrontAppBrand")).toBe(false);
  expect(Object.hasOwn(brandPresentation, "normalizeBrandImage")).toBe(false);
  for (const retired of ["createNativeBrandPresentationClient", "readBrandProfileEvidence", "resolveWorkspaceBrand", "resolveDocumentBrand"])
    expect(Object.hasOwn(brandPresentation, retired)).toBe(false);
  for (const native of ["nativeBrandRecordBranch", "nativeResolveDocumentBrand", "nativeResolveWorkspaceBrand"])
    expect(typeof (brandPresentation as unknown as Record<string, unknown>)[native]).toBe("function");
});

describe("native Brand presentation reads", () => {
  it("maps the native workspace brand 1:1 and forwards the selected work context", async () => {
    stub(() => ({ data: workspaceRow }));
    expect(await nativeResolveWorkspaceBrand(actor)).toEqual(workspaceRow);
    expect(calls).toHaveLength(1);
    const [{ url, headers }] = calls;
    expect(url.pathname).toBe("/api/v1/holdings/erpx/branding/presentation");
    expect(url.searchParams.get("kind")).toBe("workspace");
    expect(url.searchParams.has("branch")).toBe(false);
    expect(headers.get("host")).toBe("erpx-internal.jesadakorn.com");
    expect(headers.get("cookie")).toBe("erpx_session=abc");
    expect(headers.get("x-erpx-context-company")).toBe("erpx-co");
    expect(headers.get("x-erpx-context-assignment")).toBe("assignment-1");
    expect(headers.get("x-erpx-context-revision")).toBe("4");
    expect(headers.get("x-erpx-context-assignment-version")).toBe("2");
    expect(headers.get("x-erpx-workspace-branch")).toBe("north");
    expect(headers.get("x-erpx-holding-name")).toBe("ERPX Holding");
  });

  it("requests the document Branch and mode and keeps the Holding default", async () => {
    const document = { mode: "both", companyName: "ERPX Company", branchName: "North Branch", holding: { ...workspaceRow, scopeKind: "holding", scopeId: "h003", documentMode: "holding" }, branch: workspaceRow };
    stub(() => ({ data: document }));
    expect(await nativeResolveDocumentBrand(actor, { branchId: "branch-1", requestedMode: "both" })).toEqual(document);
    expect(calls[0]!.url.searchParams.get("kind")).toBe("document");
    expect(calls[0]!.url.searchParams.get("branch")).toBe("branch-1");
    expect(calls[0]!.url.searchParams.get("mode")).toBe("both");
    const companyWide = { mode: "holding", companyName: "ERPX Company", branchName: null, holding: document.holding, branch: null };
    stub(() => ({ data: companyWide }));
    calls = [];
    expect(await nativeResolveDocumentBrand(actor, { branchId: null, requestedMode: "branch" })).toEqual(companyWide);
    expect(calls[0]!.url.searchParams.has("branch")).toBe(false);
    expect(calls[0]!.url.searchParams.has("mode")).toBe(false);
  });

  it("maps the native profile list with the storefront identity overlay", async () => {
    stub(() => ({ data: { holding: { ...workspaceRow, scopeKind: "holding", scopeId: "h003", label: "ERPX Holding", initials: "EH", documentMode: "holding" }, branches: [workspaceRow], storefront: storefrontRow } }));
    expect(await nativeListBrandProfiles(actor)).toEqual({
      holding: { ...workspaceRow, scopeKind: "holding", scopeId: "h003", label: "ERPX Holding", initials: "EH", documentMode: "holding" },
      branches: [workspaceRow],
      storefront: storefrontRow,
    });
    expect(calls[0]!.url.searchParams.get("kind")).toBe("profiles");
    // The standalone storefront client method is retired: no production
    // caller reads it, and the profiles read above carries the exact
    // storefront overlay (validated by toStorefrontBrand via toProfiles).
    expect(brandPresentation).not.toHaveProperty("nativeReadStorefrontAppBrand");
  });

  it("maps the native evidence row and keeps the retained null row", async () => {
    const row = { id: "branch-1", branch_name: "North Branch", document_mode: "both", updated_at: 1_700_000_000_000, primary_attachment_id: null, inverse_attachment_id: "att-2" };
    stub(() => ({ data: row }));
    expect(await nativeBrandProfileEvidence(actor, "branch-1")).toEqual(row);
    expect(calls[0]!.url.searchParams.get("kind")).toBe("evidence");
    expect(calls[0]!.url.searchParams.get("branch")).toBe("branch-1");
    stub(() => ({ data: null }));
    expect(await nativeBrandProfileEvidence(actor, "branch-1")).toBeNull();
  });

  it("fails closed on a malformed native payload instead of rendering a partial brand", async () => {
    stub(() => ({ data: { ...workspaceRow, accentColor: "red", documentMode: "elsewhere" } }));
    await expect(nativeResolveWorkspaceBrand(actor)).rejects.toMatchObject({ code: "NATIVE_BRAND_PRESENTATION_RESPONSE_INVALID", status: 502 });
    stub(() => ({ data: { holding: workspaceRow, branches: [], storefront: { ...storefrontRow, accentColor: "blue" } } }));
    await expect(nativeListBrandProfiles(actor)).rejects.toMatchObject({ code: "NATIVE_BRAND_PRESENTATION_RESPONSE_INVALID" });
  });

  it("keeps the native refusal code and status of a missing Company or Branch", async () => {
    failing(409, "COMPANY_REQUIRED");
    await expect(nativeListBrandProfiles(actor)).rejects.toMatchObject({ code: "COMPANY_REQUIRED", status: 409 });
    failing(404, "BRANCH_NOT_FOUND");
    await expect(nativeResolveDocumentBrand(actor, { branchId: "missing" })).rejects.toMatchObject({ code: "BRANCH_NOT_FOUND", status: 404 });
  });

  it("never falls back to the retained SQL read when the transport is down", async () => {
    stub(() => "destroy");
    await expect(nativeResolveWorkspaceBrand(actor)).rejects.toMatchObject({ code: "NATIVE_BRAND_PRESENTATION_UNAVAILABLE", status: 503 });
    stub(() => ({ raw: "", contentType: "text/plain" }));
    await expect(nativeResolveWorkspaceBrand(actor)).rejects.toMatchObject({ code: "NATIVE_BRAND_PRESENTATION_UNAVAILABLE" });
  });

  it("refuses a configured Holding or context the client cannot prove", async () => {
    const wrongSlug = { ...actor, holdingSlug: "acme" } as WorkContext;
    stub(() => ({ data: workspaceRow }));
    await expect(nativeResolveWorkspaceBrand(wrongSlug)).rejects.toMatchObject({ code: "NATIVE_BRAND_PRESENTATION_TARGET_UNAVAILABLE" });
    const noAuthority = { ...actor, authority: undefined } as WorkContext;
    await expect(nativeResolveWorkspaceBrand(noAuthority)).rejects.toMatchObject({ code: "WORK_CONTEXT_CHANGED", status: 409 });
  });

  it("keeps the native switch explicit and unset configurations fail closed", async () => {
    // The dead TS configured predicate is retired; the fail-closed native
    // client construction below is the successor switch check.
    expect(Object.hasOwn(brandPresentation, "nativeBrandPresentationConfigured")).toBe(false);
    process.env.ERPX_NATIVE_BRANDING_CONFIG = "not-json";
    await expect(nativeResolveWorkspaceBrand(actor)).rejects.toMatchObject({ code: "NATIVE_BRAND_PRESENTATION_CONFIGURATION_INVALID" });
    process.env.ERPX_NATIVE_BRANDING_CONFIG = validConfig.replace("127.0.0.1", "0.0.0.0");
    await expect(nativeResolveWorkspaceBrand(actor)).rejects.toMatchObject({ code: "NATIVE_BRAND_PRESENTATION_CONFIGURATION_INVALID" });
    delete process.env.ERPX_NATIVE_BRANDING_CONFIG;
    await expect(nativeResolveWorkspaceBrand(actor)).rejects.toMatchObject({ code: "NATIVE_BRAND_PRESENTATION_CONFIGURATION_REQUIRED" });
  });
});
