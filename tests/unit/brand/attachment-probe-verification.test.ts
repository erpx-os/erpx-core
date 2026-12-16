import { existsSync, readFileSync } from "node:fs";
import { createServer, type IncomingHttpHeaders } from "node:http";
import type { AddressInfo } from "node:net";
import { resolve } from "node:path";
import { afterEach, describe, expect, test, vi } from "vitest";
import { holdingBrandingBrowserRoute } from "../../../scripts/local/native-cutover-routes";
import { proxyNativeApi } from "../../../scripts/local/native-api-proxy";

vi.mock('server-only', () => ({}));
import {
  createNativeAttachmentReadClient, nativeAttachmentReadConfiguration, NativeBrandLinkContentError,
  type NativeAttachmentPageContext,
} from '../../../modules/files/server/src/public/native-attachments';

afterEach(() => vi.unstubAllEnvs());

const actor: NativeAttachmentPageContext = {
  userId: 'actor', holdingId: 'h001', holdingSlug: 'acme', companyId: 'company', branchId: null,
  departmentId: null, assignmentId: 'assignment-actor', role: 'owner', assignmentScope: 'holding',
  scope: { kind: 'holding' }, authority: { revision: 7, assignmentVersion: 3 }, modules: ['records'],
  iam: { permissions: ['records.read'] },
};
test('accepts shared Brand bytes and preserves direct owner denial', async () => {
  vi.stubEnv('ERPX_ATTACHMENTS_V2', 'false');
  vi.stubEnv('ERPX_ATTACHMENTS_READ_ONLY', 'false');
  const transport = vi.fn()
    .mockResolvedValueOnce(new Response('bytes', { headers: {
      'content-type': 'application/pdf', 'content-disposition': 'inline; filename*=UTF-8\'\'preview-file.pdf',
      'x-erpx-link-content-owner': 'brand',
    }}))
    .mockResolvedValueOnce(Response.json({ error: {
      code: 'FILE_UNAVAILABLE', message: 'The private file is temporarily unavailable.',
    }}, { status: 503 }))
    .mockResolvedValueOnce(new Response(null, { status: 204 }));
  const client = createNativeAttachmentReadClient(nativeAttachmentReadConfiguration(JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44993', timeoutMs: 1000,
    holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }],
  })), transport);
  const incoming = new Headers({ host: 'acme.example.com', 'x-erpx-brand-attachment-id': 'forged' });
  const response = await client.sharedLinkContent(incoming, actor, 'acme', 'brand-link', 'preview');
  expect(await response?.text()).toBe('bytes');
  expect(response?.headers.get('x-erpx-link-content-owner')).toBeNull();
  expect(transport.mock.calls[0]?.[2].get('x-erpx-brand-link-disabled')).toBe('1');
  expect(transport.mock.calls[0]?.[2].get('x-erpx-brand-attachment-id')).toBeNull();
  const denial = client.brandLinkContent(incoming, actor, 'acme', 'brand/link', 'preview', 'ไฟล์+1');
  await expect(denial).rejects.toBeInstanceOf(NativeBrandLinkContentError);
  await expect(denial).rejects.toMatchObject({status: 503, code: 'FILE_UNAVAILABLE'});
  expect(transport.mock.calls[1]?.[1].pathname).toBe('/api/v1/holdings/acme/attachment-links/brand%2Flink/shared-brand-content');
  expect(transport.mock.calls[1]?.[2].get('x-erpx-brand-attachment-id')).toBe(encodeURIComponent('ไฟล์+1'));
  expect(transport.mock.calls[1]?.[2].get('x-erpx-brand-link-disabled')).toBeNull();
  await expect(client.brandLinkContent(incoming, actor, 'acme', 'brand-link', 'original', 'attachment')).resolves.toBeNull();
});

const root = resolve(__dirname, "../../../");
const read = (path: string) => readFileSync(resolve(root, path), "utf8");

describe("Brand private attachment retirement", () => {
  test("removes the private-reader family and leaves publication bindings intact", () => {
    for (const path of [
      "modules/brand/server/src/adapters/attachment-read.ts",
      "modules/brand/server/src/adapters/attachment-read-sources.ts",
      "modules/brand/server/src/adapters/attachment-scope-head.ts",
      "modules/brand/server/src/adapters/native-brand-attachment-statement.ts",
      "modules/brand/server/src/public/attachment-read.ts",
      "modules/organization/server/src/adapters/brand-attachment-read-sources.ts",
      "modules/organization/server/src/public/brand-attachment-read-sources.ts",
    ]) expect(existsSync(resolve(root, path)), path).toBe(false);
    const service = read("modules/files/server/src/adapters/attachments/service.ts");
    expect(service).not.toContain("withBrandAttachmentContentRead");
    expect(service).toContain("BRAND_FILES_NATIVE_REQUIRED");
    expect(service).not.toContain("attachmentServiceBrandFacts");
    for (const kind of ["BRAND_PUB_71P", "BRAND_PUB_71I", "BRAND_PUB_72", "BRAND_PUB_73P", "BRAND_PUB_73I", "BRAND_PUB_74"])
      expect(service).toContain(kind);
    const policy = read("modules/files/server/src/adapters/attachments/policy.ts");
    expect(policy).toContain('requireBrandManagement: async (actor, type, id) => await (await import("@erpx/brand-server/public/native-brand-management")).requireBrandManagement(db, actor, type, id)');
  });
});

describe("Admin Branding browser cutover", () => {
  test("keeps the three retired Next routes and their unused browser bridges unresolvable", () => {
    for (const file of [
      "products/admin/ui/src/routes/api/v1/holdings/[holdingSlug]/branding/[[...path]]/route.ts",
      "apps/admin/src/app/api/v1/holdings/[holdingSlug]/branding/[[...path]]/route.ts",
      "apps/compat/src/app/api/v1/holdings/[holdingSlug]/branding/[[...path]]/route.ts",
      "modules/brand/ui/src/lib/native-branding.ts",
      "modules/brand/ui/src/adapters/server/native-branding-page.ts",
      "modules/brand/ui/src/adapters/server/native-branding.ts",
    ]) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  test("routes the public catch-all through the private browser adapter", () => {
    expect(holdingBrandingBrowserRoute("/api/v1/holdings/acme/branding/presentation?kind=private"))
      .toMatchObject({holdingSlug: "acme", privateAlias: false, url: "/api/v1/holdings/acme/branding-browser/presentation"});
    expect(holdingBrandingBrowserRoute("/api/v1/holdings/acme/branches/north/departments/ops/branding/branches/branch-1"))
      .toMatchObject({holdingSlug: "acme", privateAlias: false, url: "/api/v1/holdings/acme/branding-browser/branches/branch-1",
        workspace: {branch: "north", department: "ops"}});
    expect(holdingBrandingBrowserRoute("/api/v1/holdings/acme/branding-browser/storefront"))
      .toEqual({holdingSlug: "acme", privateAlias: true});
    expect(holdingBrandingBrowserRoute("/api/v1/holdings/acme/brand")).toBeUndefined();
  });

  test("forwards the PATCH body and rendered preconditions without trusting actor or workspace headers", async () => {
    const payload = {shortName: "Fixture Store", accentColor: "#114488"};
    const observed: {method?: string; url?: string; headers: IncomingHttpHeaders; body: string}[] = [];
    const upstream = createServer(async (req, res) => {
      let body = "";
      req.setEncoding("utf8");
      for await (const chunk of req) body += chunk;
      observed.push({method: req.method, url: req.url, headers: req.headers, body});
      res.writeHead(200, {"content-type": "application/json", "cache-control": "private, no-store"});
      res.end(JSON.stringify({data: payload}));
    });
    const listen = (server: ReturnType<typeof createServer>) => new Promise<URL>(resolve => {
      server.listen(0, "127.0.0.1", () =>
        resolve(new URL(`http://127.0.0.1:${(server.address() as AddressInfo).port}`)));
    });
    const base = await listen(upstream);
    const gateway = createServer((req, res) => {
      const route = holdingBrandingBrowserRoute(req.url ?? "/");
      if (!route || route.privateAlias) return res.writeHead(404).end();
      void proxyNativeApi({base, req, res, url: route.url, workspace: route.workspace, brandingBrowser: true})
        .catch(() => res.writeHead(500).end());
    });
    try {
      const ingress = await listen(gateway);
      const url = new URL("/api/v1/holdings/acme/branches/north/branding/storefront", ingress);
      const result = await fetch(url, {
        method: "PATCH",
        body: JSON.stringify(payload),
        headers: {
          origin: "https://acme.jesadakorn.com",
          cookie: "__Host-erpx-product=fixture-session",
          "idempotency-key": "branding-fixture",
          "x-erpx-context-revision": "7",
          "x-erpx-context-assignment-version": "3",
          "x-erpx-context-company": "company",
          "x-erpx-context-assignment": "rendered-assignment",
          "x-erpx-context-user": "forged-user",
          "x-erpx-api-transport": "forged",
          "x-erpx-workspace-branch": "forged-branch",
        },
      });
      expect(result.status).toBe(200);
      expect(result.headers.get("cache-control")).toBe("private, no-store");
      expect(await result.json()).toEqual({data: payload});
      expect(observed).toHaveLength(1);
      expect(observed[0]).toMatchObject({
        method: "PATCH", url: "/api/v1/holdings/acme/branding-browser/storefront",
        body: JSON.stringify(payload),
        headers: {
          origin: "https://acme.jesadakorn.com",
          cookie: "__Host-erpx-product=fixture-session",
          "idempotency-key": "branding-fixture",
          "x-erpx-context-revision": "7",
          "x-erpx-context-assignment-version": "3",
          "x-erpx-context-company": "company",
          "x-erpx-context-assignment": "rendered-assignment",
          "x-erpx-workspace-branch": "north",
          "x-erpx-api-transport": "public",
        },
      });
      expect(observed[0]?.headers["x-erpx-context-user"]).toBeUndefined();
      expect((await fetch(new URL("/api/v1/holdings/acme/branding-browser/storefront", ingress))).status).toBe(404);
      await new Promise<void>(resolve => upstream.close(() => resolve()));
      const unavailable = await fetch(url);
      expect(unavailable.status).toBe(503);
      expect((await unavailable.json()).error.code).toBe("NATIVE_BRANDING_UNAVAILABLE");
    } finally {
      await Promise.all([gateway, upstream].filter(server => server.listening).map(server =>
        new Promise<void>(resolve => server.close(() => resolve())),
      ));
    }
  });
});
