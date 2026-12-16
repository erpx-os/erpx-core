import { describe, it, expect, vi, beforeAll, afterAll, beforeEach, afterEach } from "vitest";
import { readFileSync, readdirSync } from "node:fs";
import { createHash } from "node:crypto";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { resolve } from "node:path";

vi.mock("server-only", () => ({}));
import {
  LANE39_CONFIG_ENV,
  nativeWorkspaceChoiceBrands,
  type Lane39HoldingContext,
  type NativeLane39Transport,
} from "../../../modules/brand/server/src/adapters/native-lane-39/client";
import { nativeBrandEvidence } from "../../../modules/brand/server/src/adapters/native-lane-39/evidence-client";

/** Exact dev value for ERPX_NATIVE_BRAND_LANE39_CONFIG (1..64 holdings). */
export const DEV_CONFIG = {
  privateBaseUrl: "http://127.0.0.1:3198",
  timeoutMs: 10000,
  holdings: [
    {
      origin: "https://acme.jesadakorn.com",
      host: "acme.jesadakorn.com",
      holdingId: "h001",
      holdingSlug: "acme",
      companyId: "acme-co",
    },
    {
      origin: "https://northstar.jesadakorn.com",
      host: "northstar.jesadakorn.com",
      holdingId: "h002",
      holdingSlug: "northstar",
    },
    {
      origin: "https://erpx-internal.jesadakorn.com",
      host: "erpx-internal.jesadakorn.com",
      holdingId: "h003",
      holdingSlug: "erpx",
    },
  ],
} as const;

const raw = JSON.stringify(DEV_CONFIG);
const acme: Lane39HoldingContext = { holdingId: "h001", holdingSlug: "acme" };
const northstar: Lane39HoldingContext = { holdingId: "h002", holdingSlug: "northstar" };
const erpx: Lane39HoldingContext = { holdingId: "h003", holdingSlug: "erpx" };

const rows = [
  { scope_kind: "holding", scope_id: "holding-1", primary_publication_id: "pub-1" },
  { scope_kind: "branch", scope_id: "branch-1", primary_publication_id: null },
];

const sha256 = (value: string) => createHash("sha256").update(value).digest("hex");

describe("lane 39 Brand native workspace-choice transport", () => {
  let server: Server;
  let port: number;
  let handler: () => { status: number; body: string };
  const captured: Array<{ url: string; method: string | undefined; body: string; headers: Record<string, string | string[] | undefined> }> = [];
  const priorEnv = process.env[LANE39_CONFIG_ENV];

  beforeAll(async () => {
    handler = () => ({ status: 200, body: JSON.stringify({ brands: rows }) });
    server = createServer((req, res) => {
      const chunks: Buffer[] = [];
      req.on("data", (chunk: Buffer) => chunks.push(chunk));
      req.on("end", () => {
        captured.push({
          url: `http://127.0.0.1:${port}${req.url ?? ""}`,
          method: req.method,
          body: Buffer.concat(chunks).toString("utf8"),
          headers: req.headers,
        });
        const out = handler();
        res.writeHead(out.status, { "content-type": "application/json" });
        res.end(out.body);
      });
    });
    await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
    port = (server.address() as AddressInfo).port;
  });

  afterAll(async () => {
    server.closeAllConnections?.();
    await new Promise<void>((done) => server.close(() => done()));
  });

  beforeEach(() => {
    captured.length = 0;
    handler = () => ({ status: 200, body: JSON.stringify({ brands: rows }) });
    process.env[LANE39_CONFIG_ENV] = JSON.stringify({
      ...DEV_CONFIG,
      privateBaseUrl: `http://127.0.0.1:${port}`,
    });
  });

  afterEach(() => {
    if (priorEnv === undefined) delete process.env[LANE39_CONFIG_ENV];
    else process.env[LANE39_CONFIG_ENV] = priorEnv;
  });

  async function closedPortConfig(): Promise<string> {
    const tmp = createServer();
    await new Promise<void>((done) => tmp.listen(0, "127.0.0.1", done));
    const dead = (tmp.address() as AddressInfo).port;
    await new Promise<void>((done) => tmp.close(() => done()));
    return JSON.stringify({ ...DEV_CONFIG, privateBaseUrl: `http://127.0.0.1:${dead}` });
  }

  it("selects the exact WorkContext holding and pins target, Company set and response shape", async () => {
    expect(await nativeWorkspaceChoiceBrands(["co-a", "co-b"], acme)).toEqual(rows);
    expect(captured).toHaveLength(1);
    expect(captured[0].url).toBe(
      `http://127.0.0.1:${port}/api/v1/holdings/acme/branding/lane39-workspace-choice`,
    );
    expect(captured[0].method).toBe("POST");
    expect(captured[0].body).toBe(JSON.stringify({ companyIds: ["co-a", "co-b"] }));
    expect(captured[0].headers.host).toBe("acme.jesadakorn.com");
    expect(captured[0].headers.origin).toBe("https://acme.jesadakorn.com");
    expect(captured[0].headers["x-erpx-context-company"]).toBe("acme-co");
  });

  it("routes the other two registered holdings by holdingId + holdingSlug", async () => {
    for (const [actor, host, slug] of [
      [northstar, "northstar.jesadakorn.com", "northstar"],
      [erpx, "erpx-internal.jesadakorn.com", "erpx"],
    ] as const) {
      captured.length = 0;
      expect(await nativeWorkspaceChoiceBrands(["co-a"], actor)).toEqual(rows);
      expect(captured[0].url).toBe(
        `http://127.0.0.1:${port}/api/v1/holdings/${slug}/branding/lane39-workspace-choice`,
      );
      expect(captured[0].headers.host).toBe(host);
      expect(captured[0].headers["x-erpx-context-company"]).toBeUndefined();
    }
  });

  it("never falls back to the first holding for an unmatched or absent WorkContext", async () => {
    for (const actor of [undefined, { holdingId: "h404", holdingSlug: "acme" }, { holdingId: "h001", holdingSlug: "northstar" }]) {
      await expect(nativeWorkspaceChoiceBrands(["co-a"], actor)).rejects.toMatchObject({
        status: 503,
        code: "BRAND_WORKSPACE_CHOICE_TARGET_UNAVAILABLE",
      });
    }
    expect(captured).toHaveLength(0);
  });

  it("refuses an unregistered scope kind, extra field, or drifted row", async () => {
    const bad = [
      [{ ...rows[0], scope_kind: "department" }],
      [{ ...rows[0], unexpected: true }],
      [{ ...rows[0], scope_id: "bad id" }],
    ];
    for (const body of bad) {
      handler = () => ({ status: 200, body: JSON.stringify({ brands: body }) });
      await expect(nativeWorkspaceChoiceBrands(["co-a"], acme)).rejects.toMatchObject({
        status: 503,
        code: "BRAND_WORKSPACE_CHOICE_RESPONSE_INVALID",
      });
    }
  });

  it("fails closed when unconfigured, unreachable, rejected, or malformed", async () => {
    delete process.env[LANE39_CONFIG_ENV];
    await expect(nativeWorkspaceChoiceBrands(["co-a"], acme)).rejects.toMatchObject({
      status: 503,
      code: "BRAND_WORKSPACE_CHOICE_UNAVAILABLE",
    });

    process.env[LANE39_CONFIG_ENV] = await closedPortConfig();
    await expect(nativeWorkspaceChoiceBrands(["co-a"], acme)).rejects.toMatchObject({
      status: 503,
      code: "BRAND_WORKSPACE_CHOICE_UNAVAILABLE",
    });

    process.env[LANE39_CONFIG_ENV] = JSON.stringify({
      ...DEV_CONFIG,
      privateBaseUrl: `http://127.0.0.1:${port}`,
    });
    handler = () => ({
      status: 422,
      body: JSON.stringify({ error: { code: "BRAND_WORKSPACE_CHOICE_REQUEST_INVALID", message: "bounded set" } }),
    });
    await expect(nativeWorkspaceChoiceBrands(["co-a"], acme)).rejects.toMatchObject({
      status: 422,
      code: "BRAND_WORKSPACE_CHOICE_REQUEST_INVALID",
    });

    handler = () => ({ status: 200, body: JSON.stringify({ brands: "not-an-array" }) });
    await expect(nativeWorkspaceChoiceBrands(["co-a"], acme)).rejects.toMatchObject({
      status: 503,
      code: "BRAND_WORKSPACE_CHOICE_RESPONSE_INVALID",
    });
  });

  it("rejects 0 or 65 holdings and duplicate targets", async () => {
    process.env[LANE39_CONFIG_ENV] = JSON.stringify({ ...DEV_CONFIG, holdings: [] });
    await expect(nativeWorkspaceChoiceBrands(["co-a"], acme)).rejects.toThrow();
    process.env[LANE39_CONFIG_ENV] = JSON.stringify({
      ...DEV_CONFIG,
      holdings: Array.from({ length: 65 }, () => DEV_CONFIG.holdings[0]),
    });
    await expect(nativeWorkspaceChoiceBrands(["co-a"], acme)).rejects.toThrow();
    process.env[LANE39_CONFIG_ENV] = JSON.stringify({
      ...DEV_CONFIG,
      holdings: [DEV_CONFIG.holdings[0], DEV_CONFIG.holdings[0]],
    });
    await expect(nativeWorkspaceChoiceBrands(["co-a"], acme)).rejects.toThrow();
  });
  it("pins the brand owner SELECT KPI at the count after the r3 scope-head contract cut (0)", () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith(".ts"))
          total += (readFileSync(path, "utf8").match(/SELECT /g) ?? []).length;
      }
    };
    walk(resolve(process.cwd(), "modules/brand/server/src"));
    expect(total).toBe(0);
    expect(
      (readFileSync(
        resolve(process.cwd(), "modules/brand/server/src/adapters/workspace-choice-brand.ts"),
        "utf8",
      ).match(/SELECT /g) ?? []).length,
    ).toBe(0);
  });

  it("pins the rendered SQL/result oracle against the Rust adapter literal", () => {
    const source = readFileSync(
      resolve(process.cwd(), "modules/brand/server/src/adapters/native_lane_39/postgres.rs"),
      "utf8",
    );
    const sql =
      "SELECT scope_kind,scope_id,primary_publication_id FROM organization_brand_profiles " +
      "WHERE scope_kind='holding' OR company_id IN ($1, $2, $3)";
    const headLiteral = source.match(
      /"SELECT scope_kind,scope_id,primary_publication_id FROM organization_brand_profiles[\s\S]*?company_id IN \("/,
    );
    expect(headLiteral).toBeDefined();
    const head = headLiteral![0]
      .replace(/^"|"$/g, "")
      .replace(/\\\s*\n\s*/g, " ")
      .replace(/\s+/g, " ")
      .trim();
    const rendered = `${head}$1, $2, $3)`;
    expect(rendered).toBe(sql);
    expect(source).toContain("QueryBuilder::new(WORKSPACE_CHOICE_SQL_HEAD)");
    expect(sha256(rendered)).toBe(
      "faf1821d5a708d105445aa17732998ee019972fc8474dc58751ec6be92aee62d",
    );
    expect(sha256(JSON.stringify(rows))).toBe(
      "ea79543d73a2a2560cb8afd9c78076be065f74037e8e90fe2cc1c1fcf04c398b",
    );
  });
});

describe("lane 39 Brand native evidence transport", () => {
  const escope = {
    companyId: "co-1", branchId: "br-1",
    from: 1, toExclusive: 2, query: "north",
    cursor: { branchName: "North", id: "profile-1" }, limit: 26,
  };
  const evidenceRows = [{
    id: "profile-1", branch_name: "North", document_mode: "branch", updated_at: 7,
    primary_attachment_id: "image-1", inverse_attachment_id: null,
  }];
  const eok = (value: unknown) =>
    new Response(JSON.stringify(value), {
      status: 200, headers: { "content-type": "application/json" },
    });
  const expectedBody = {
    companyId: "co-1", branchId: "br-1", from: 1, toExclusive: 2, query: "north",
    cursor: { branchName: "North", id: "profile-1" }, limit: 26,
  };
  const priorEnv = process.env[LANE39_CONFIG_ENV];

  async function withFetch<T>(transport: NativeLane39Transport, run: () => Promise<T>): Promise<T> {
    process.env[LANE39_CONFIG_ENV] = raw;
    const spy = vi.spyOn(globalThis, "fetch").mockImplementation(transport as never);
    try {
      return await run();
    } finally {
      spy.mockRestore();
      if (priorEnv === undefined) delete process.env[LANE39_CONFIG_ENV];
      else process.env[LANE39_CONFIG_ENV] = priorEnv;
    }
  }

  it("selects the exact WorkContext holding and pins the owner request and row shape", async () => {
    const transport: NativeLane39Transport = vi.fn(async (url, init) => {
      expect(url.toString()).toBe(
        "http://127.0.0.1:3198/api/v1/holdings/acme/branding/lane39-evidence-search",
      );
      expect(init.method).toBe("POST");
      expect(String(init.body)).toBe(JSON.stringify(expectedBody));
      const headers = init.headers as Headers;
      expect(headers.get("host")).toBe("acme.jesadakorn.com");
      expect(headers.get("origin")).toBe("https://acme.jesadakorn.com");
      expect(headers.get("x-erpx-context-company")).toBe("co-1");
      return eok({ rows: evidenceRows });
    });
    expect(await withFetch(transport, () => nativeBrandEvidence(escope, acme))).toEqual(evidenceRows);
  });

  it("routes the other two registered holdings by holdingId + holdingSlug", async () => {
    for (const [actor, slug, host] of [
      [northstar, "northstar", "northstar.jesadakorn.com"],
      [erpx, "erpx", "erpx-internal.jesadakorn.com"],
    ] as const) {
      const transport: NativeLane39Transport = vi.fn(async (url, init) => {
        expect(url.toString()).toBe(
          `http://127.0.0.1:3198/api/v1/holdings/${slug}/branding/lane39-evidence-search`,
        );
        expect((init.headers as Headers).get("host")).toBe(host);
        return eok({ rows: evidenceRows });
      });
      expect(await withFetch(transport, () => nativeBrandEvidence(escope, actor))).toEqual(evidenceRows);
    }
  });

  it("never falls back to the first holding for an unmatched or absent WorkContext", async () => {
    const transport: NativeLane39Transport = vi.fn(async () => eok({ rows: evidenceRows }));
    await withFetch(transport, async () => {
      for (const actor of [undefined, { holdingId: "h404", holdingSlug: "acme" }, { holdingId: "h001", holdingSlug: "northstar" }]) {
        await expect(nativeBrandEvidence(escope, actor)).rejects.toMatchObject({
          status: 503, code: "BRAND_EVIDENCE_SEARCH_TARGET_UNAVAILABLE",
        });
      }
    });
    expect(transport).not.toHaveBeenCalled();
  });

  it("rejects drifted evidence rows, wrong predicate pairs and malformed envelopes", async () => {
    const badRows = [
      { rows: [{ ...evidenceRows[0], document_mode: "unknown" }] },
      { rows: [{ ...evidenceRows[0], unexpected: true }] },
      { rows: [{ ...evidenceRows[0], updated_at: -1 }] },
      { rows: "not-an-array" },
    ];
    for (const body of badRows) {
      const transport: NativeLane39Transport = vi.fn(async () => eok(body));
      await withFetch(transport, async () => {
        await expect(nativeBrandEvidence(escope, acme)).rejects.toMatchObject({
          status: 503, code: "BRAND_EVIDENCE_SEARCH_RESPONSE_INVALID",
        });
      });
    }
    const okTransport: NativeLane39Transport = vi.fn(async () => eok({ rows: evidenceRows }));
    await withFetch(okTransport, async () => {
      await expect(nativeBrandEvidence({ ...escope, from: 1, toExclusive: undefined }, acme)).rejects.toMatchObject({
        status: 422, code: "BRAND_EVIDENCE_SEARCH_REQUEST_INVALID",
      });
      await expect(nativeBrandEvidence({ ...escope, limit: 52 }, acme)).rejects.toMatchObject({
        status: 422, code: "BRAND_EVIDENCE_SEARCH_REQUEST_INVALID",
      });
    });
  });

  it("fails closed when unconfigured, unreachable, rejected or malformed", async () => {
    delete process.env[LANE39_CONFIG_ENV];
    await expect(nativeBrandEvidence(escope, acme)).rejects.toMatchObject({
      status: 503, code: "BRAND_EVIDENCE_SEARCH_UNAVAILABLE",
    });
    const unreachable: NativeLane39Transport = vi.fn(async () => { throw new Error("offline"); });
    await withFetch(unreachable, async () => {
      await expect(nativeBrandEvidence(escope, acme)).rejects.toMatchObject({
        status: 503, code: "BRAND_EVIDENCE_SEARCH_UNAVAILABLE",
      });
    });
    const rejected: NativeLane39Transport = vi.fn(async () =>
      new Response(JSON.stringify({ error: { code: "BRAND_EVIDENCE_SEARCH_REQUEST_INVALID", message: "bounded search" } }), {
        status: 422, headers: { "content-type": "application/json" },
      }),
    );
    await withFetch(rejected, async () => {
      await expect(nativeBrandEvidence(escope, acme)).rejects.toMatchObject({
        status: 422, code: "BRAND_EVIDENCE_SEARCH_REQUEST_INVALID",
      });
    });
    const malformed: NativeLane39Transport = vi.fn(async () =>
      new Response("not json", { status: 200, headers: { "content-type": "application/json" } }),
    );
    await withFetch(malformed, async () => {
      await expect(nativeBrandEvidence(escope, acme)).rejects.toMatchObject({
        status: 503, code: "BRAND_EVIDENCE_SEARCH_RESPONSE_INVALID",
      });
    });
  });

  it("pins the TS-statement retirement and the exact owner SQL head oracle", () => {
    const owner = readFileSync(
      resolve(process.cwd(), "modules/brand/server/src/adapters/native-lane-39/evidence-client.ts"),
      "utf8",
    );
    expect(owner).not.toMatch(/planBrandRead|BRAND_RD_EVIDENCE_SEARCH|db\.prepare|SELECT /);
    expect(owner).toContain("nativeBrandEvidence");
    expect(() =>
      readFileSync(resolve(process.cwd(), "modules/brand/server/src/adapters/executive-evidence-sources.ts"), "utf8"),
    ).toThrow();
    const evidenceClient = readFileSync(
      resolve(process.cwd(), "modules/brand/server/src/adapters/native-lane-39/evidence-client.ts"),
      "utf8",
    );
    expect(evidenceClient).not.toContain("export function createLane39EvidenceClient(");
    expect(evidenceClient).toContain("function createLane39EvidenceClient(");
    const workspaceClient = readFileSync(
      resolve(process.cwd(), "modules/brand/server/src/adapters/native-lane-39/client.ts"),
      "utf8",
    );
    expect(workspaceClient).not.toContain("export function createLane39BrandClient(");
    expect(workspaceClient).toContain("function createLane39BrandClient(");
    const domain = readFileSync(
      resolve(process.cwd(), "modules/brand/server/src/adapters/native_lane_39/evidence_domain.rs"),
      "utf8",
    );
    expect(domain).toContain("pub const MAX_LIMIT: i64 = 51;");
    const source = readFileSync(
      resolve(process.cwd(), "modules/brand/server/src/adapters/native_lane_39/evidence_postgres.rs"),
      "utf8",
    );
    expect(source).toMatch(/plan_brand_read\(\s*RD_EVIDENCE_SEARCH,/);
    expect(source).toContain("query.into_sql()");
    const head = source.match(/const HEAD: &str = "([^"]+)";/)![1];
    expect(head).toBe(
      "SELECT p.scope_id id,b.display_name branch_name,p.document_mode,p.updated_at," +
      "p.primary_attachment_id,p.inverse_attachment_id FROM organization_brand_profiles p JOIN (",
    );
    expect(sha256(head)).toBe("ce6db0fecf34242f4394cd6476d14c22b12981565f3622e43431bffe18070a2f");
    expect(sha256(JSON.stringify(evidenceRows))).toBe(
      "70bca29d3117a2a7d6ef3041e14db72717c10818999f5eabef0f71cc3c99870a",
    );
  });
});
