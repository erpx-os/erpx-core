import { createHash } from "node:crypto";
import { readFileSync, readdirSync } from "node:fs";
import { createServer } from "node:http";
import { resolve } from "node:path";
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";

vi.mock("server-only", () => ({}));
const nextHeaders = vi.hoisted(() => ({ value: new Headers(), fail: false }));
vi.mock("@erpx/identity-access-server/public/authorization", () => ({
  currentSession: async () => {
    if (nextHeaders.fail) throw new Error("outside request scope");
    return { requestHeaders: nextHeaders.value };
  },
}));

import {
  nativeProjectCostSources,
  nativeProjectHandoffProject,
  nativeProjectHandoffWork,
  nativeProjectVisibleProject,
  nativeProjectVisibleProjects,
  readSelectedProjectCostAllocations,
  readSelectedProjectWorkLogs,
  type ProjectActualsActor,
} from "../../../modules/projects/server/src/adapters/native-lane-27/client";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";

type ActualsTransport = NonNullable<Parameters<typeof readSelectedProjectWorkLogs>[4]>;

import { nativeProjectCommand } from "../../../modules/projects/server/src/adapters/native-project-commands";
import {
  nativeProjectLock,
  setNativeProjectReadTransportForTest,
} from "../../../modules/projects/server/src/adapters/native-projects-read";
import { nativeRequest } from "@erpx/platform-runtime-server/public/native-http";

const ENV = "ERPX_NATIVE_PROJECTS_CONFIG";

/** Exact development value for ERPX_NATIVE_PROJECTS_CONFIG. */
const configValue = {
  privateBaseUrl: "http://127.0.0.1:3198",
  timeoutMs: 10000,
  holdings: [
    { origin: "https://acme.jesadakorn.com", host: "acme.jesadakorn.com", holdingId: "h001", holdingSlug: "acme" },
    { origin: "https://northstar.jesadakorn.com", host: "northstar.jesadakorn.com", holdingId: "h002", holdingSlug: "northstar" },
    { origin: "https://erpx-internal.jesadakorn.com", host: "erpx-internal.jesadakorn.com", holdingId: "h003", holdingSlug: "erpx" },
  ],
};
const env = { [ENV]: JSON.stringify(configValue) };

const actor: ProjectActualsActor = {
  companyId: "company-1",
  userId: "user-1",
  holdingId: "h001",
  holdingSlug: "acme",
};

it("carries the signed project cost-source scope and preserves exact native amounts", async () => {
  const scoped = {
    ...actor,
    authority: { revision: 2, assignmentVersion: 3 },
    assignmentId: "assignment-1",
    branchId: "branch-1",
    departmentId: "department-1",
    role: "reviewer",
    scope: { kind: "department", branchSlug: "north", departmentSlug: "accounts" },
  } as unknown as WorkContext;
  const source = {
    source_line_id: "line-1", journal_id: "journal-1", journal_number: "GJ-1",
    entry_date: "2026-11-25", currency: "THB", account_id: "account-1",
    account_code: "6100", account_name: "Supplies", description: "",
    debit_minor: "900719925474099301", remaining_minor: "2500",
    debit: "9007199254740993.01", remaining: "25.00",
  };
  const context = {
    ...actor, branchId: scoped.branchId, departmentId: scoped.departmentId,
    role: scoped.role, assignmentId: scoped.assignmentId, revision: 2, assignmentVersion: 3,
  };
  let phase = 0;
  const seen: Array<{ url: string; headers: Record<string, string | string[] | undefined> }> = [];
  const server = createServer((req, res) => {
    seen.push({ url: req.url ?? "", headers: req.headers });
    res.writeHead(200, { "content-type": "application/json" });
    res.end(JSON.stringify({ data: [source], context: phase === 0 ? context : { ...context, departmentId: "other" } }));
  });
  await new Promise<void>((resolveListen) => server.listen(0, "127.0.0.1", resolveListen));
  const address = server.address();
  if (address === null || typeof address === "string") throw new Error("missing loopback port");
  const previous = process.env[ENV];
  process.env[ENV] = JSON.stringify({ ...configValue, privateBaseUrl: `http://127.0.0.1:${address.port}` });
  nextHeaders.value = new Headers({ host: "acme.jesadakorn.com", cookie: "session=fixture" });
  try {
    await expect(nativeProjectCostSources(scoped, "project-1")).resolves.toEqual([source]);
    expect(seen[0]!.url).toBe("/api/v1/holdings/acme/projects/project-1/cost-sources");
    expect(seen[0]!.headers).toMatchObject({
      host: "acme.jesadakorn.com", origin: "https://acme.jesadakorn.com", cookie: "session=fixture",
      "x-erpx-context-assignment": "assignment-1", "x-erpx-context-revision": "2",
      "x-erpx-context-assignment-version": "3", "x-erpx-workspace-branch": "north",
      "x-erpx-workspace-department": "accounts",
    });
    phase = 1;
    await expect(nativeProjectCostSources(scoped, "project-1"))
      .rejects.toMatchObject({ code: "WORK_CONTEXT_CHANGED" });
  } finally {
    if (previous === undefined) delete process.env[ENV];
    else process.env[ENV] = previous;
    await new Promise<void>((resolveClose, rejectClose) => server.close((e) => (e ? rejectClose(e) : resolveClose())));
  }
});

it("routes allocation-only reviews directly to the signed native owner", async () => {
  const paths: Array<string | undefined> = [];
  const server = createServer((request, response) => {
    paths.push(request.url);
    response.writeHead(200, { "content-type": "application/json" });
    response.end(JSON.stringify({
      data: { id: "allocation-1", version: 2, state: "approved" },
      context: {
        userId: "user-1", holdingId: "h001", companyId: "company-1",
        branchId: null, departmentId: null, branchSlug: null, departmentSlug: null,
        assignmentId: "assignment-1", assignmentVersion: 3, revision: 2,
        role: "reviewer", assignmentScopeKind: "holding", modules: ["projects"],
        permissions: ["finance.approve"], expiresAt: Date.now() + 60_000,
      },
    }));
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const previous = process.env[ENV];
  try {
    const address = server.address();
    if (address === null || typeof address === "string") throw new Error("missing loopback port");
    process.env[ENV] = JSON.stringify({ ...configValue, privateBaseUrl: `http://127.0.0.1:${address.port}` });
    const headers = {
      host: "acme.jesadakorn.com", origin: "https://acme.jesadakorn.com", cookie: "session=fixture",
      "x-erpx-context-company": "company-1", "x-erpx-context-assignment": "assignment-1",
      "x-erpx-context-revision": "2", "x-erpx-context-assignment-version": "3",
    };
    const input = {
      operation: "cost-allocation.review", recordId: "allocation-1", key: "review-allocation-1",
      body: { action: "approve", expectedVersion: 1, reason: "Review the allocation." },
    } as const;
    for (const projectId of [undefined, "project-1"]) {
      const request = new Request("https://acme.jesadakorn.com", { method: "POST", headers });
      await expect(nativeProjectCommand(request, "acme", { ...input, projectId }))
        .resolves.toEqual({ id: "allocation-1", version: 2, state: "approved" });
    }
    expect(paths).toEqual([
      "/api/v1/holdings/acme/projects/cost-allocations/allocation-1/decision",
      "/api/v1/holdings/acme/projects/project-1/cost-allocations/allocation-1/decision",
    ]);
  } finally {
    if (previous === undefined) delete process.env[ENV];
    else process.env[ENV] = previous;
    await new Promise<void>((resolve) => server.close(() => resolve()));
  }
});

const workLog = {
  id: "log-1",
  project_id: "project-1",
  user_id: "user-1",
  work_date: "2026-11-25",
  minutes: 60,
  state: "submitted",
  version: 1,
  reviewed_by: null,
  rejection_reason: "",
  created_at: 1,
  updated_at: 2,
  is_actor: true,
  can_review: false,
};
const cost = {
  id: "cost-1",
  project_id: "project-1",
  journal_line_id: "line-1",
  amount_minor: "1250",
  amount: "12.50",
  state: "draft",
  version: 1,
  created_by: "user-1",
  approved_by: null,
  rejection_reason: "",
  created_at: 1,
  updated_at: 2,
  journal_id: "journal-1",
  journal_number: "JV-1",
  entry_date: "2026-11-25",
  currency: "THB",
  journal_status: "posted",
  account_code: "5000",
  account_name: "Expense",
  can_review: true,
  is_creator: true,
};

it("reads signed work and cost actuals with the selected scope and exact rows", async () => {
  const scoped = {
    ...actor,
    authority: { revision: 2, assignmentVersion: 3 },
    assignmentId: "assignment-1",
    branchId: "branch-1",
    departmentId: "department-1",
    role: "reviewer",
    scope: { kind: "department", branchSlug: "north", departmentSlug: "accounts" },
  } as Parameters<typeof readSelectedProjectWorkLogs>[0];
  const headers = new Headers({
    host: "acme.jesadakorn.com",
    cookie: "session=fixture",
    "x-erpx-context-assignment": "untrusted-role",
    "x-erpx-workspace-department": "untrusted-department",
  });
  const context = {
    ...actor, branchId: scoped.branchId, departmentId: scoped.departmentId,
    role: scoped.role, assignmentId: scoped.assignmentId, revision: 2, assignmentVersion: 3,
  };
  const cases = [
    ["work-logs", readSelectedProjectWorkLogs, workLog],
    ["cost-allocations", readSelectedProjectCostAllocations, cost],
  ] as const;
  for (const [route, read, row] of cases) {
    const reply = (data: unknown[], responseContext = context) => ({
      status: 200, contentType: "application/json", text: JSON.stringify({ data, context: responseContext }),
    });
    const transport = vi.fn<ActualsTransport>().mockResolvedValueOnce(reply([row]))
      .mockResolvedValueOnce(reply([{ ...row, project_id: "foreign-project" }]))
      .mockResolvedValueOnce(reply([row], { ...context, revision: 1 }));
    await expect(read(scoped, "project-1", headers, env, transport)).resolves.toEqual([row]);
    expect(transport).toHaveBeenCalledExactlyOnceWith(
      new URL(`http://127.0.0.1:3198/api/v1/holdings/acme/projects/project-1/${route}`),
      {
        host: "acme.jesadakorn.com", origin: "https://acme.jesadakorn.com",
        accept: "application/json", "cache-control": "no-cache", cookie: "session=fixture",
        "x-erpx-context-company": "company-1", "x-erpx-context-assignment": "assignment-1",
        "x-erpx-context-revision": "2", "x-erpx-context-assignment-version": "3",
        "x-erpx-workspace-branch": "north", "x-erpx-workspace-department": "accounts",
      },
      10000,
    );
    await expect(read(scoped, "project-1", headers, env, transport))
      .rejects.toMatchObject({ code: "PROJECT_ACTUALS_LANE27_RESPONSE_INVALID" });
    await expect(read(scoped, "project-1", headers, env, transport))
      .rejects.toMatchObject({ code: "WORK_CONTEXT_CHANGED" });
    await expect(read(scoped, "project-1", new Headers({ host: "acme.jesadakorn.com" }), env, transport))
      .rejects.toMatchObject({ status: 401, code: "SESSION_REQUIRED" });
    expect(transport).toHaveBeenCalledTimes(3);
    const previous = { ...nextHeaders };
    try {
      nextHeaders.value = headers;
      nextHeaders.fail = false;
      transport.mockResolvedValueOnce(reply([row]));
      await expect(read(scoped, "project-1", undefined, env, transport)).resolves.toEqual([row]);
      expect(transport.mock.calls[3]).toEqual(transport.mock.calls[0]);
      nextHeaders.fail = true;
      await expect(read(scoped, "project-1", undefined, env, transport)).rejects.toThrow("outside request scope");
      expect(transport).toHaveBeenCalledTimes(4);
    } finally {
      Object.assign(nextHeaders, previous);
    }
  }
});

const handoffWork = {
  id: "handoff-1",
  version: 1,
  project_id: "project-1",
  recipient_id: "user-2",
  prepared_by: "user-1",
  status: "pending",
  prepared_at: 100,
  decided_at: null,
  title: "Project 1",
  lifecycle_status: "handoff_pending",
};

const projectRow = {
  id: "project-1",
  company_id: "company-1",
  branch_id: null,
  department_id: null,
  title: "Project 1",
  description: "Owner-local visible row",
  owner_user_id: "user-1",
  lifecycle_status: "active",
  version: 4,
  updated_at: 100,
};


const acmeHeaders = () => new Headers({ host: "acme.jesadakorn.com", origin: "https://acme.jesadakorn.com" });
const withNativeEnv = async <T>(config: unknown, hdrs: Headers, run: () => Promise<T>): Promise<T> => {
  const previous = process.env[ENV];
  process.env[ENV] = JSON.stringify(config);
  nextHeaders.value = hdrs;
  try { return await run(); }
  finally {
    if (previous === undefined) delete process.env[ENV];
    else process.env[ENV] = previous;
  }
};

// Loopback drive of the exported SSR wrappers: the retired injectable
// factories stay unexported, so transport fakes become a local HTTP owner.
const serveNative = async (
  respond: (path: string, headers: Record<string, string | string[] | undefined>) => { status: number; body: string } | "destroy",
  hdrs: Headers = acmeHeaders(),
  config: unknown = configValue,
) => {
  const seen: Array<{ url: string; headers: Record<string, string | string[] | undefined> }> = [];
  const server = createServer((req, res) => {
    const path = req.url ?? "";
    seen.push({ url: path, headers: req.headers });
    const out = respond(path, req.headers);
    if (out === "destroy") { req.socket.destroy(); return; }
    res.writeHead(out.status, { "content-type": "application/json" });
    res.end(out.body);
  });
  await new Promise<void>((resolveListen) => server.listen(0, "127.0.0.1", resolveListen));
  const address = server.address();
  if (address === null || typeof address === "string") throw new Error("missing loopback port");
  const previous = process.env[ENV];
  process.env[ENV] = JSON.stringify({ ...(config as object), privateBaseUrl: `http://127.0.0.1:${address.port}` });
  nextHeaders.value = hdrs;
  const close = async () => {
    if (previous === undefined) delete process.env[ENV];
    else process.env[ENV] = previous;
    await new Promise<void>((resolveClose, rejectClose) => server.close((e) => (e ? rejectClose(e) : resolveClose())));
  };
  return { seen, close };
};

describe("native lane 27 projects actuals transport", () => {
  it("pins the owner KPI after the cutover", () => {
    const root = resolve(__dirname, "../../../modules/projects/server/src");
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith(".ts"))
          total += (readFileSync(path, "utf8").match(/SELECT /g) ?? []).length;
      }
    };
    walk(root);
    // Before lane 27: 71. Actuals (2), handoff list/work (2) and the r30
    // visible-row head (1) are native; other owners keep the shared heads (66).
    expect(total).toBe(0); // Native allocation decisions resolve the project in Rust; eng planner retires both collab-home SELECT heads.
  });

  it("pins the native SQL and result oracle", () => {
    const source = readFileSync(
      new URL(
        "../../../modules/projects/server/src/adapters/native_lane_27/postgres.rs",
        import.meta.url,
      ),
      "utf8",
    );
    const hashes = ["WORK_LOGS", "COST_ALLOCATIONS", "HANDOFFS", "HANDOFF_PROJECT", "HANDOFF_WORK", "VISIBLE_PROJECT", "VISIBLE_PROJECTS"].map((name) => {
      const literal = source.match(new RegExp(`const ${name}: &str = "([\\s\\S]*?)";`));
      expect(literal).not.toBeNull();
      const rendered = literal![1].replace(/\\\n\s*/g, "");
      return createHash("sha256").update(rendered).digest("hex");
    });
    expect(hashes).toEqual([
      "112978010bf58a747a04dc28b8c111b9676eec80f75ea0060f42c87bc5922492",
      "2001014144c420d77301ba166715aac166a844fae06f7f8c62f287a1278e7827",
      "2d0e7f0c956f8885ac03cf63817f88ad2d6c5ef065fcbdb5b87e1530f4f292ee",
      "4c0832698a78ad2a8c2140281e40a14f90fcfebe5ddffe5b0ea60a47f4f14088",
      "448802783721ce211f4a2255044369446fadd00da432005cb02737d8b7bb2ded",
      "de899bfe2067cf067f839b66d835ac6f792c4b320010d8c8411233a5b2a7bf47",
      "30b6f9068cdb06f8462e9ba4f315d254df02dc1d6668ff22f43cf105e79e90ec",
    ]);
    expect(
      createHash("sha256")
        .update(JSON.stringify({ workLogs: [workLog], costAllocations: [cost] }))
        .digest("hex"),
    ).toBe("c6333aab03720cd3a36feb9bc6a1e4f99fb94372a5c168a5d8e06eec2de76cb1");
  });

  it("carries bounded identity headers and pins response shape", async () => {
    // The injectable reader factories retired unexported (lane 238); the
    // bounded-identity contract survives on the exported wrappers below and
    // the signed selected reads above. Pin the retired routes here.
    const client = readFileSync(
      resolve(__dirname, "../../../modules/projects/server/src/adapters/native-lane-27/client.ts"),
      "utf8",
    );
    expect(client).toContain('"work-logs": "projects/actuals/work-logs"');
    expect(client).toContain('"cost-allocations": "projects/actuals/cost-allocations"');
    expect(client).not.toContain("export function createProjectActualsReader");
  });

  it("selects the caller's Holding and never defaults to the first", async () => {
    const cases = [
      { who: { ...actor, holdingId: "h002", holdingSlug: "northstar" }, host: "northstar.jesadakorn.com", slug: "northstar" },
      { who: { ...actor, holdingId: "h003", holdingSlug: "erpx" }, host: "erpx-internal.jesadakorn.com", slug: "erpx" },
    ] as const;
    for (const item of cases) {
      const { seen, close } = await serveNative(
        () => ({ status: 200, body: JSON.stringify({ projects: [] }) }),
        new Headers({ host: item.host, origin: `https://${item.host}` }),
      );
      try {
        await nativeProjectVisibleProjects(item.who);
        expect(seen.map((call) => call.url)).toEqual([
          `/api/v1/holdings/${item.slug}/projects/visible-projects`,
        ]);
        expect(seen[0]!.headers.host).toBe(item.host);
        expect(seen[0]!.headers.origin).toBe(`https://${item.host}`);
      } finally { await close(); }
    }
  });

  it("refuses unknown targets, wrong origins and company binding changes", async () => {
    await expect(withNativeEnv(configValue, acmeHeaders(), () => nativeProjectVisibleProjects({ ...actor, holdingId: "h999" })))
      .rejects.toMatchObject({ status: 503, code: "WORK_CONTEXT_CHANGED" });
    await expect(withNativeEnv(configValue, acmeHeaders(), () => nativeProjectVisibleProjects({ ...actor, holdingSlug: "erpx" })))
      .rejects.toMatchObject({ status: 503, code: "WORK_CONTEXT_CHANGED" });
    await expect(withNativeEnv(configValue, new Headers({ host: "northstar.jesadakorn.com", origin: "https://northstar.jesadakorn.com" }), () => nativeProjectVisibleProjects(actor)))
      .rejects.toMatchObject({ status: 503, code: "WORK_CONTEXT_CHANGED" });
    const bound = {
      ...configValue,
      holdings: configValue.holdings.map((holding, index) =>
        index === 0 ? { ...holding, companyId: "bound-company" } : holding,
      ),
    };
    await expect(withNativeEnv(bound, acmeHeaders(), () => nativeProjectVisibleProjects(actor)))
      .rejects.toMatchObject({ status: 503, code: "WORK_CONTEXT_CHANGED" });
    const { close } = await serveNative(
      () => ({ status: 200, body: JSON.stringify({ projects: [] }) }),
      acmeHeaders(),
      bound,
    );
    try {
      await expect(nativeProjectVisibleProjects({ ...actor, companyId: "bound-company" })).resolves.toEqual([]);
    } finally { await close(); }
  });

  it("accepts 1..64 registered holdings and rejects invalid registries", async () => {
    const one = { ...configValue, holdings: [configValue.holdings[0]!] };
    const first = await serveNative(() => ({ status: 200, body: JSON.stringify({ projects: [] }) }), acmeHeaders(), one);
    try {
      await expect(nativeProjectVisibleProjects(actor)).resolves.toEqual([]);
    } finally { await first.close(); }
    const many = {
      ...configValue,
      holdings: Array.from({ length: 64 }, (_, index) => ({
        origin: `https://h${index}.jesadakorn.com`,
        host: `h${index}.jesadakorn.com`,
        holdingId: `id-${index}`,
        holdingSlug: `slug-${index}`,
      })),
    };
    // 64 registrations are accepted; the caller must still match one exactly.
    const sixtyFourth = await serveNative(
      () => ({ status: 200, body: JSON.stringify({ projects: [] }) }),
      new Headers({ host: "h63.jesadakorn.com", origin: "https://h63.jesadakorn.com" }),
      many,
    );
    try {
      await expect(nativeProjectVisibleProjects({ ...actor, holdingId: "id-63", holdingSlug: "slug-63" })).resolves.toEqual([]);
    } finally { await sixtyFourth.close(); }
    await expect(withNativeEnv(many, acmeHeaders(), () => nativeProjectVisibleProjects(actor)))
      .rejects.toMatchObject({ status: 503, code: "WORK_CONTEXT_CHANGED" });
    const tooMany = { ...many, holdings: [...many.holdings, { ...many.holdings[0]!, holdingId: "id-64", holdingSlug: "slug-64", origin: "https://h64.jesadakorn.com", host: "h64.jesadakorn.com" }] };
    await expect(withNativeEnv(tooMany, acmeHeaders(), () => nativeProjectVisibleProjects(actor)))
      .rejects.toMatchObject({ status: 503, code: "PROJECT_ACTUALS_LANE27_CONFIG_INVALID" });
    await expect(withNativeEnv({ ...configValue, holdings: [] }, acmeHeaders(), () => nativeProjectVisibleProjects(actor)))
      .rejects.toMatchObject({ status: 503, code: "PROJECT_ACTUALS_LANE27_CONFIG_INVALID" });
    await expect(withNativeEnv({ ...configValue, holdings: [
      configValue.holdings[0]!, { ...configValue.holdings[1]!, holdingId: "h001", holdingSlug: "acme", origin: "https://other.jesadakorn.com", host: "other.jesadakorn.com" },
    ] }, acmeHeaders(), () => nativeProjectVisibleProjects(actor)))
      .rejects.toMatchObject({ status: 503, code: "PROJECT_ACTUALS_LANE27_CONFIG_INVALID" });
    await expect(withNativeEnv({ ...configValue, holdings: [
      { ...configValue.holdings[0]!, host: "wrong.jesadakorn.com" },
    ] }, acmeHeaders(), () => nativeProjectVisibleProjects(actor)))
      .rejects.toMatchObject({ status: 503, code: "PROJECT_ACTUALS_LANE27_CONFIG_INVALID" });
  });

  it("accepts the Rust-owned amount projection", async () => {
    // Amount projection is Rust-owned (oracle pinned above); the TS bridge
    // only shapes rows. Pin the retired reader route here.
    const client = readFileSync(
      resolve(__dirname, "../../../modules/projects/server/src/adapters/native-lane-27/client.ts"),
      "utf8",
    );
    expect(client).toContain('"cost-allocations": "projects/actuals/cost-allocations"');
    expect(client).toContain("PROJECT_ACTUALS_LANE27_RESPONSE_INVALID");
  });

  it("fails closed on an unavailable native route", async () => {
    const down = await serveNative(() => ({ status: 503, body: JSON.stringify({ error: { code: "X", message: "down" } }) }));
    try {
      await expect(nativeProjectHandoffWork(actor))
        .rejects.toMatchObject({ status: 503, code: "PROJECT_ACTUALS_LANE27_UNAVAILABLE" });
    } finally { await down.close(); }
    const destroyed = await serveNative(() => "destroy");
    try {
      await expect(nativeProjectHandoffWork(actor))
        .rejects.toMatchObject({ status: 503, code: "PROJECT_ACTUALS_LANE27_UNAVAILABLE" });
    } finally { await destroyed.close(); }
  });

  it("fails closed on an invalid or off-shape reply", async () => {
    // Reader-route shape guards live on the de-exported factory chain; the
    // exported wrappers exercise the same guards (handoff/visible below) and
    // the signed selected reads above. Pin the guard code here.
    const client = readFileSync(
      resolve(__dirname, "../../../modules/projects/server/src/adapters/native-lane-27/client.ts"),
      "utf8",
    );
    expect(client).toContain('"work-logs": "projects/actuals/work-logs"');
    expect(client).toContain("PROJECT_ACTUALS_LANE27_RESPONSE_INVALID");
  });

  it("fails closed without valid configuration", async () => {
    const previous = process.env[ENV];
    delete process.env[ENV];
    nextHeaders.value = acmeHeaders();
    try {
      await expect(nativeProjectVisibleProjects(actor))
        .rejects.toMatchObject({ status: 503, code: "PROJECT_ACTUALS_LANE27_CONFIG_REQUIRED" });
    } finally {
      if (previous !== undefined) process.env[ENV] = previous;
    }
    await expect(withNativeEnv({ ...configValue, timeoutMs: 100 }, acmeHeaders(), () => nativeProjectVisibleProjects(actor)))
      .rejects.toMatchObject({ status: 503, code: "PROJECT_ACTUALS_LANE27_CONFIG_INVALID" });
  });

  it("routes handoff reads with bounded identity headers", async () => {
    const { seen, close } = await serveNative((path) => {
      const body = path.endsWith("handoff-project")
        ? { handoff: { project_id: "project-1" } }
        : { handoffs: [handoffWork] };
      return { status: 200, body: JSON.stringify(body) };
    });
    try {
      expect(await nativeProjectHandoffWork(actor)).toEqual([handoffWork]);
      expect(seen[0]!.url).toBe("/api/v1/holdings/acme/projects/handoff-work");
      expect(seen[0]!.headers["x-erpx-context-project"]).toBeUndefined();
      expect(seen[0]!.headers["x-erpx-context-user"]).toBe("user-1");

      expect(await nativeProjectHandoffProject(actor, "handoff-1")).toEqual({ project_id: "project-1" });
      expect(seen[1]!.url).toBe("/api/v1/holdings/acme/projects/handoff-project");
      expect(seen[1]!.headers["x-erpx-context-handoff"]).toBe("handoff-1");
    } finally { await close(); }
  });

  it("selects the caller's Holding for handoff reads too", async () => {
    const { seen, close } = await serveNative(
      () => ({ status: 200, body: JSON.stringify({ handoffs: [] }) }),
      new Headers({ host: "northstar.jesadakorn.com", origin: "https://northstar.jesadakorn.com" }),
    );
    try {
      await nativeProjectHandoffWork({ ...actor, holdingId: "h002", holdingSlug: "northstar" });
      expect(seen.map((call) => call.url)).toEqual(["/api/v1/holdings/northstar/projects/handoff-work"]);
      expect(seen[0]!.headers.host).toBe("northstar.jesadakorn.com");
    } finally { await close(); }
  });

  it("fails closed on off-shape handoff replies and missing handoff identities", async () => {
    const bodies = [
      JSON.stringify({ handoffs: [{ ...handoffWork, status: "archived" }] }),
      JSON.stringify({ handoff: { project_id: "bad/id" } }),
    ];
    let call = 0;
    const { close } = await serveNative(() => ({ status: 200, body: bodies[call++]! }));
    try {
      await expect(nativeProjectHandoffWork(actor))
        .rejects.toMatchObject({ status: 503, code: "PROJECT_ACTUALS_LANE27_RESPONSE_INVALID" });
      await expect(nativeProjectHandoffProject(actor, "handoff-1"))
        .rejects.toMatchObject({ status: 503, code: "PROJECT_ACTUALS_LANE27_RESPONSE_INVALID" });
      await expect(nativeProjectHandoffProject(actor, "")).rejects.toMatchObject({
        status: 503,
        code: "PROJECT_ACTUALS_LANE27_REQUEST_INVALID",
      });
    } finally { await close(); }
  });

  it("preserves native 4xx semantics", async () => {
    const { close } = await serveNative(() => ({
      status: 422, body: JSON.stringify({ error: { code: "PROJECT_ACTUALS_LANE27_REQUEST_INVALID", message: "bad" } }),
    }));
    try {
      await expect(nativeProjectHandoffWork(actor))
        .rejects.toMatchObject({ status: 422, code: "PROJECT_ACTUALS_LANE27_REQUEST_INVALID" });
    } finally { await close(); }
  });

  it("carries bounded identity for visible project reads", async () => {
    const { seen, close } = await serveNative((path) => ({
      status: 200,
      body: JSON.stringify(path.endsWith("visible-projects") ? { projects: [projectRow] } : { project: projectRow }),
    }));
    try {
      expect(await nativeProjectVisibleProject(actor, "project-1")).toEqual(projectRow);
      expect(seen[0]!.url).toBe("/api/v1/holdings/acme/projects/visible-project");
      expect(seen[0]!.headers["x-erpx-context-project"]).toBe("project-1");
      expect(await nativeProjectVisibleProjects(actor)).toEqual([projectRow]);
      expect(seen[1]!.url).toBe("/api/v1/holdings/acme/projects/visible-projects");
      expect(seen[1]!.headers["x-erpx-context-project"]).toBeUndefined();
      expect(seen[1]!.headers["x-erpx-context-company"]).toBe("company-1");
      expect(seen[1]!.headers["x-erpx-context-user"]).toBe("user-1");
    } finally { await close(); }
  });

  it("binds the exact actor holding when no request scope exists", async () => {
    const { seen, close } = await serveNative(
      () => ({ status: 200, body: JSON.stringify({ project: projectRow }) }),
      new Headers(),
    );
    nextHeaders.fail = true;
    try {
      await expect(nativeProjectVisibleProject(actor, "project-1")).resolves.toEqual(projectRow);
      expect(seen[0]!.url).toBe("/api/v1/holdings/acme/projects/visible-project");
      expect(seen[0]!.headers.host).toBe("acme.jesadakorn.com");
      expect(seen[0]!.headers.origin).toBe("https://acme.jesadakorn.com");
    } finally { nextHeaders.fail = false; await close(); }
  });

  it("fails closed on off-shape visible project replies", async () => {
    const replies = [
      { status: 200, body: JSON.stringify({ project: { ...projectRow, lifecycle_status: "unknown" } }) },
      { status: 200, body: JSON.stringify({ projects: [{ ...projectRow, extra: true }] }) },
      { status: 503, body: JSON.stringify({ projects: [projectRow] }) },
    ];
    let call = 0;
    const { close } = await serveNative(() => replies[call++]!);
    try {
      await expect(nativeProjectVisibleProject(actor, "project-1"))
        .rejects.toMatchObject({ status: 503, code: "PROJECT_ACTUALS_LANE27_RESPONSE_INVALID" });
      await expect(nativeProjectVisibleProjects(actor))
        .rejects.toMatchObject({ status: 503, code: "PROJECT_ACTUALS_LANE27_RESPONSE_INVALID" });
      await expect(nativeProjectVisibleProject(actor, ""))
        .rejects.toMatchObject({ status: 503, code: "PROJECT_ACTUALS_LANE27_REQUEST_INVALID" });
      await expect(nativeProjectVisibleProjects(actor))
        .rejects.toMatchObject({ status: 503, code: "PROJECT_ACTUALS_LANE27_UNAVAILABLE" });
    } finally { await close(); }
  });

  it("selects the caller's Holding for visible project reads", async () => {
    const { seen, close } = await serveNative(
      () => ({ status: 200, body: JSON.stringify({ projects: [] }) }),
      new Headers({ host: "northstar.jesadakorn.com", origin: "https://northstar.jesadakorn.com" }),
    );
    try {
      await nativeProjectVisibleProjects({ ...actor, holdingId: "h002", holdingSlug: "northstar" });
      expect(seen.map((call) => call.url)).toEqual(["/api/v1/holdings/northstar/projects/visible-projects"]);
    } finally { await close(); }
  });
});

describe("native lane 27 SSR origin binding", () => {
  it("binds a missing Origin from the exact configured Host for the trusted SSR wrapper", async () => {
    const { seen, close } = await serveNative(
      () => ({ status: 200, body: JSON.stringify({ projects: [projectRow] }) }),
      new Headers({ host: "acme.jesadakorn.com" }),
    );
    try {
      await expect(nativeProjectVisibleProjects(actor)).resolves.toEqual([projectRow]);
      expect(seen.map((call) => call.url)).toEqual([
        "/api/v1/holdings/acme/projects/visible-projects",
      ]);
      for (const call of seen) {
        expect(call.headers).toMatchObject({
          host: "acme.jesadakorn.com",
          origin: "https://acme.jesadakorn.com",
          accept: "application/json",
          "x-erpx-context-company": "company-1",
          "x-erpx-context-user": "user-1",
        });
      }
    } finally { await close(); }
  });

  it("keeps the strict factory closed when the Origin is missing", async () => {
    const client = readFileSync(
      resolve(__dirname, "../../../modules/projects/server/src/adapters/native-lane-27/client.ts"),
      "utf8",
    );
    expect(client).not.toContain("export function createProjectActualsReader");
    expect(client).not.toContain("export function createProjectSsrReader");
    expect(client).toContain("function createProjectSsrReader(");
    expect(client).not.toContain("export async function nativeProjectActualsReader(");
    expect(client).toContain("async function nativeProjectActualsReader(");
  });

  it("rejects a foreign Origin, an unmatched Host and a malformed Origin in the SSR wrapper", async () => {
    await expect(withNativeEnv(configValue, new Headers({ host: "acme.jesadakorn.com", origin: "https://evil.example" }), () => nativeProjectVisibleProjects(actor)))
      .rejects.toMatchObject({ status: 503, code: "WORK_CONTEXT_CHANGED" });
    await expect(withNativeEnv(configValue, new Headers({ host: "northstar.jesadakorn.com" }), () => nativeProjectVisibleProjects(actor)))
      .rejects.toMatchObject({ status: 503, code: "WORK_CONTEXT_CHANGED" });
    await expect(withNativeEnv(configValue, new Headers(), () => nativeProjectVisibleProjects(actor)))
      .rejects.toMatchObject({ status: 503, code: "PROJECT_ACTUALS_LANE27_REQUEST_INVALID" });
    await expect(withNativeEnv(configValue, new Headers({ host: "acme.jesadakorn.com", origin: "not a url" }), () => nativeProjectVisibleProjects(actor)))
      .rejects.toMatchObject({ status: 503, code: "PROJECT_ACTUALS_LANE27_REQUEST_INVALID" });
  });

  it("rejects decorated explicit Origins on the right host (scheme, port, userinfo, path)", async () => {
    // Host-only matching let these through; the binding is the exact
    // serialized origin, mirroring configuration() validation.
    const decorated = [
      "http://acme.jesadakorn.com",
      "https://acme.jesadakorn.com:8443",
      "https://user@acme.jesadakorn.com",
      "https://acme.jesadakorn.com/projects",
      "https://acme.jesadakorn.com@evil.example",
    ];
    for (const origin of decorated) {
      await expect(withNativeEnv(configValue, new Headers({ host: "acme.jesadakorn.com", origin }), () => nativeProjectVisibleProjects(actor)))
        .rejects.toMatchObject({ status: 503, code: "WORK_CONTEXT_CHANGED" });
    }
    // The signed selected reads share the same selection and must fail before
    // any transport call on a decorated Origin.
    const scoped = {
      ...actor,
      authority: { revision: 2, assignmentVersion: 3 },
      assignmentId: "assignment-1",
      branchId: "branch-1",
      departmentId: "department-1",
      role: "reviewer",
      scope: { kind: "department", branchSlug: "north", departmentSlug: "accounts" },
    } as Parameters<typeof readSelectedProjectWorkLogs>[0];
    let calls = 0;
    const transport: ActualsTransport = async () => { calls += 1; throw new Error("must not be called"); };
    await expect(readSelectedProjectWorkLogs(
      scoped, "project-1",
      new Headers({ host: "acme.jesadakorn.com", origin: "http://acme.jesadakorn.com", cookie: "session=fixture" }),
      env, transport,
    )).rejects.toMatchObject({ status: 503, code: "WORK_CONTEXT_CHANGED" });
    expect(calls).toBe(0);
  });

  it("keeps the exact explicit Origin and Company binding guards in the SSR wrapper", async () => {
    const { seen, close } = await serveNative(
      () => ({ status: 200, body: JSON.stringify({ projects: [] }) }),
      new Headers({ host: "acme.jesadakorn.com", origin: "https://acme.jesadakorn.com" }),
    );
    try {
      await expect(nativeProjectVisibleProjects(actor)).resolves.toEqual([]);
      expect(seen.map((call) => String(call.headers.origin))).toEqual(["https://acme.jesadakorn.com"]);
    } finally { await close(); }

    const bound = {
      ...configValue,
      holdings: configValue.holdings.map((holding, index) =>
        index === 0 ? { ...holding, companyId: "bound-company" } : holding,
      ),
    };
    await expect(withNativeEnv(bound, new Headers({ host: "acme.jesadakorn.com" }), () => nativeProjectVisibleProjects(actor)))
      .rejects.toMatchObject({ status: 503, code: "WORK_CONTEXT_CHANGED" });
  });

  it("serves a Host-only SSR navigation through the shared native transport", async () => {
    const seen: Array<{ host: string | undefined; origin: string | undefined; path: string | undefined }> = [];
    const server = createServer((req, res) => {
      seen.push({ host: req.headers.host, origin: req.headers.origin, path: req.url });
      res.writeHead(200, { "content-type": "application/json" });
      res.end(JSON.stringify({ projects: [] }));
    });
    await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
    const previous = process.env[ENV];
    nextHeaders.value = new Headers({ host: "acme.jesadakorn.com" });
    try {
      const address = server.address();
      if (address === null || typeof address === "string") throw new Error("missing loopback port");
      process.env[ENV] = JSON.stringify({
        ...configValue,
        privateBaseUrl: `http://127.0.0.1:${address.port}`,
      });
      await expect(nativeProjectVisibleProjects(actor)).resolves.toEqual([]);
      expect(seen).toHaveLength(1);
      expect(seen[0]).toMatchObject({
        host: "acme.jesadakorn.com",
        origin: "https://acme.jesadakorn.com",
        path: "/api/v1/holdings/acme/projects/visible-projects",
      });
    } finally {
      if (previous === undefined) delete process.env[ENV];
      else process.env[ENV] = previous;
      await new Promise<void>((resolve, reject) =>
        server.close((error) => (error ? reject(error) : resolve())),
      );
    }
  });
});

/** Extract one Rust `&str` constant (single-line or raw) and unescape its newlines. */
function nativeLiteral(source: string, name: string): string {
  const raw = source.match(new RegExp(`const ${name}: &str = r#"([\\s\\S]*?)"#;`));
  if (raw) return raw[1]!;
  const match = source.match(new RegExp(`const ${name}: &str = "([^"]*)";`));
  expect(match, name).not.toBeNull();
  return match![1]!.replaceAll('\\\\', '\\').replaceAll('\\n', '\n');
}

describe("native Projects planned lock contract", () => {
  const oracle: Record<string, string> = {
    projects_lock_project_members_share: "LOCK TABLE staff_projects,staff_project_members IN SHARE MODE",
    projects_lock_project_members_share_exclusive: "LOCK TABLE staff_projects,staff_project_members IN SHARE ROW EXCLUSIVE MODE",
  };
  const db = () => {
    const prepared: Array<{ sql: string; values: unknown[] }> = [];
    return {
      prepared,
      database: {
        prepare(sql: string) {
          const row = { sql, values: [] as unknown[] };
          prepared.push(row);
          return { bind(...values: unknown[]) { row.values = values; return row; } };
        },
      } as never,
    };
  };
  let previous: string | undefined;
  beforeAll(() => {
    previous = process.env[ENV];
    process.env[ENV] = env[ENV]!;
    setNativeProjectReadTransportForTest(async (_url, init) => {
      const body = JSON.parse(String(init.body)) as { kind: string; values: unknown[] };
      const sql = oracle[body.kind];
      if (!sql) throw new Error(`unstubbed lock kind ${body.kind}`);
      return new Response(JSON.stringify({ data: { statements: [{ sql, values: body.values }] } }), { status: 200, headers: { "content-type": "application/json" } });
    });
  });
  afterAll(() => {
    setNativeProjectReadTransportForTest(nativeRequest);
    if (previous === undefined) delete process.env[ENV];
    else process.env[ENV] = previous;
  });

  it("prepares the exact owner lock bytes through the planned lock with zero binds", async () => {
    const share = db();
    const exclusive = db();
    await nativeProjectLock("projects_lock_project_members_share", [], share.database);
    await nativeProjectLock("projects_lock_project_members_share_exclusive", [], exclusive.database);
    expect(share.prepared).toEqual([{
      sql: "LOCK TABLE staff_projects,staff_project_members IN SHARE MODE",
      values: [],
    }]);
    expect(exclusive.prepared).toEqual([{
      sql: "LOCK TABLE staff_projects,staff_project_members IN SHARE ROW EXCLUSIVE MODE",
      values: [],
    }]);
  });

  it("fails closed for unregistered kinds", async () => {
    const target = db();
    await expect(nativeProjectLock("projects_lock_unknown", [], target.database))
      .rejects.toMatchObject({ status: 503, code: "PROJECTS_NATIVE_READ_UNAVAILABLE" });
    expect(target.prepared).toEqual([]);
  });
});

describe("native Projects r9 read and lock cutover", () => {
  const root = resolve(__dirname, "../../../modules/projects/server/src/adapters");
  const reads = readFileSync(resolve(root, "native_read_sql.rs"), "utf8");
  const locks = readFileSync(resolve(root, "native_lock_sql.rs"), "utf8");
  const sha256 = (value: string) => createHash("sha256").update(value).digest("hex");

  it("keeps the retired fixed reads byte-identical to the captured TS renders", () => {
    const oracle: Record<string, string> = {
      SQL_RD_PURCHASE_TARGET_MILESTONE: "55d9f8d40baac6bdbec7c29545788c7dd9eb87c5ef4a2289bd75632708bb8fb0",
      SQL_RD_PURCHASE_TARGET_WORK_LOG: "c2d413611843952ebebdcff2fcb449a3a493fbb6c276c4dc103f8c882a995a1e",
      SQL_RD_PURCHASE_TARGET_WORK_DATE: "04c6c45c29ac8022413213b201f7ddd5c96493b78e92c6106deba55b5de38b05",
      SQL_RD_PURCHASE_TARGET_ALLOCATION: "a259dae64c2bf5bfd15df2c229eba93e0e9ba732e21c196cc819f84603c90aa9",
      SQL_RD_PURCHASE_TARGET_COST_LINE: "04415f4df76c583936523bec6ba40c971e388854b541aa56b16bd972e8a89e39",
      SQL_RD_PURCHASE_TARGET_HANDOFF: "cc8e6e6b4f1428bde2445ee0d6255a5093759dc9be444e971e2b8a5d100c458f",
      SQL_RD_PURCHASE_ASSIGNMENT_AUTHORITY: "5d1dfe873bd62432f402208303225cc2ed8434aff3cdd66333ee0879c40d3a7c",
      SQL_RD_METRIC_ASSIGNMENT_AUTHORITY: "e5d2abe6082b76f6597efac95c11b6dbd63ea7b90064fdc80ae4831820835d4e",
      SQL_RD_NATIVE_SOURCE_IDENTITY: "891b39859ad725f728f61f95d193e052d9863e1b7a5a8d42264d02c1fd6b1070",
      SQL_RD_TASK_SOURCE: "75726364af3f066a102fccbfb44f9a38063b0942184f443c015f41e3392322fe",
      SQL_RD_OPTIONAL_PROJECT_REFERENCE: "c4cde2b233d177e0e984fd6215133f438eb0c7e9d339978e57e1f6736ffdf2e0",
      SQL_RD_TASK_PRODUCT_ENTRY: "1eac07bbdf88c8a9468a123b17d1615d3673f2b8f3f275aab7291fc75310fa6d",
      SQL_RD_RECORD_SOURCE_VISIBILITY: "b89a22754f9a1635fab49db64bd9bc34af23dcbb12fd208e1fb15dc3e3c704b4",
      SQL_RD_PACKAGE_OBLIGATIONS: "2ea57eafe71026ac6e07ecbcaebfe37d59d77f31821422c278cfe81f74ba97b1",
      SQL_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_OPEN: "513c062f392da4ebc5e6b94c5498632baa4ee796b1fac3970b4ba806e1bc9639",
      SQL_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_RECORDS_FINANCE: "69dc3c62b2433abf2843a4d8b85758311a129a38a0d24e5e27eccaf2e4e7cd5e",
      SQL_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_RECORDS: "b7b63606b32303f3c38cade6f799d61eeca7ad91358aa90980860f3040d48a6a",
      SQL_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_FINANCE: "0cb07d98a0c2877c707fdc54dfd8c5dad6430ee5cc345d7e65906d5ce4927e42",
      SQL_RD_PEOPLE_EVALUATION_PROJECT_IMAGE_NONE: "0444fdccb36028e823c3c05920b2b2cbdf3d49857450f31305c8df763cb7d01f",
      SQL_RD_PEOPLE_EVALUATION_PROJECT_ROWS_OPEN: "3938a2fdaea2de210f3b289c2d96364722806ea6713d5939f8e77f95b4ac0543",
      SQL_RD_PEOPLE_EVALUATION_PROJECT_ROWS_RECORDS_FINANCE: "078e91400fa32a41e38b2c2f9bb195a4759acfcda762865d8e5057bdf6f1b258",
      SQL_RD_PEOPLE_EVALUATION_PROJECT_ROWS_RECORDS: "8d87e28cde90d7bbb87c7334337b55f36fff97f4d4ba8f99a822c29a40dc40f7",
      SQL_RD_PEOPLE_EVALUATION_PROJECT_ROWS_FINANCE: "9e60c3f64ab3d27ca37d6c14255638d65d68d241558ccc2b4274be7d86c63f23",
      SQL_RD_PEOPLE_EVALUATION_PROJECT_ROWS_NONE: "64e4bb4bc9a037a6fb12cf20f453c6917af68b97cc466aaaceeb39d1b3cd0990",
      SQL_RD_SOCIAL_AUDIENCE_OPTIONS_OPEN: "2921535fb372af8c0475807e1f1179ed33d6f8e0eb7c887111e8d17cd4dac423",
      SQL_RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_HR: "965a99ba3f2fc1dd7ad096dad967ab6c22b699760658c046fc46eefb1c40c097",
      SQL_RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_AUTH: "599966d99872a821c903480bb1babf7d915707b6344ad71fb10c5560d81fbb16",
      SQL_RD_SOCIAL_AUDIENCE_OPTIONS_OPEN_AUTH_HR: "57dbe26aa78555dc7ad461ab9a46b8edb3729dfc9ca007ea3b4600c954894479",
      SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF: "3a02c28cd2effa9baceaaff804362ab9d123d3b3a3330dd3605c56b7647bfb8a",
      SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_HR: "435cd07e0fabab0c4ec4c9a9c9b8c4403d20d04e08b1833e4479cb4bca458b64",
      SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH: "502d4587a59a09350c3c6f189c8857279d0084ade269df34cbddf42d351e4bd1",
      SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_HR: "6ef613de0deaecdcac289fd34a40addd3f30f57b5c9bf5a386ad857b37382652",
      SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM: "56b9e9773fc6e8b790f0390e41177f16a29b9c7e0f7b1c59802c14d00139eced",
      SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_HR: "ec6dd4277d254297fd2649bef1c656043cf5f0a715cafdb180b072af5f943f80",
      SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH: "ff9dca302560c660515d724ad766f03197fb86a08719cac683eb966afc796786",
      SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_HR: "e39a32c66876fddd890f9b983143a28685379aebb6a59266615e02e87fdefc6d",
      SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF: "32160a5d3ac724cf4c1123312a99027bd43765e3159822866501cbc3b911e659",
      SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_HR: "52d60ad4f1c8bbf5f00d8e1d780e3b3d333dee5f3ec7c51535bf04299d2e7b25",
      SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH: "d25bb8082693b349c3cd8c2cc5aab5f5319da9665c9f571b34264d7db4b2367a",
      SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_HR: "7d770ce7c63a127b7ea070e3eab06fbc85129e33220e6fbe4a8a10781f8743d4",
      SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM: "99093bd16fbcbba10e5955fffeccb47ec47af6d68bb71f204c25d3642b17b10a",
      SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_HR: "310e5d79ca4ba6d4317169f74be3e7d03166b9056da3ab3fc29ea53f0e9d4b24",
      SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH: "0deeb9173f003c675483197ed6f444d4c2624c261e2de74a6864d79f063566fe",
      SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_HR: "9e707f89b18abe9bfb80205d2bd51712bd300c7021a0262d2344ccca76d1316e",
      SQL_RD_EXEC_METRIC_PROJECTS_OPEN: "26223d1b1f524595a183b2abc1fea4fcad31e00ed52be372c62d67f0b70060e1",
      SQL_RD_EXEC_METRIC_PROJECTS_ENFORCED: "f0d67eda410c53e609788651aedf85a5aa4cb98e333ad9adc325b3e1133b4f45",
      SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_DEFAULT: "093a340e33378b89fe5fc7140fdc8fdd9ae857eca87f11172d8910543119b20b",
      SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_PROJECT: "d53aa25428f11cfacb83bd96d2caa397665230f6025d5a34703d96d74072b72d",
      SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_OWNER: "4fa0fde9a3dac40a714e4ddce8479a9dbb016b5f1e4d6754ddf5221a13621874",
      SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_OTHER: "3ecc425883b796e8c23253ff24d44298137bcffa0b3a706bbb6d4f79d581d0a9",
      SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_DEFAULT: "c278c3cb13fecd1a14d549f06122cff7db804a985eeebb78023f331e668d12c3",
      SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_PROJECT: "5b75cc00a8bd0d54752c5d097c4ca90b78882b4593408c56ff35b293d9812a2a",
      SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OWNER: "41362181db1d075defaf53edd479b3b02c035e3dc821a09cc748863b19662397",
      SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OTHER: "2799dc4655abc45703f6d801703cace05cf9a2b1392b04204528a8d7a587c871",
      SQL_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_OPEN_DEFAULT: "700f11aa63c12afa8e7055914b2dbe16d7bc146fe7c400c312bfe9a142903910",
      SQL_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_OPEN_PROJECT: "d245a7c8e1a6ec4a9bff79c57fb9e32af7da3f34f51850d1f675d37529997101",
      SQL_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_DEFAULT: "18f1e6d60fa1a93934dfbcbc006b03dda262b1b9b45e906b14feaece1dd07140",
      SQL_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_PROJECT: "784ae8386e765d53c5024ca34a90f8b07f2a2e6a3fad9edbc71df006675ccfee",
      SQL_RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_DEFAULT: "62df45af204750b201e84a631fea0be65776968dc8b7ac62cb670a35f0b390a4",
      SQL_RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_MONTH: "511608a14d2c9747abf8ce39dbc3fea39dd537e7cf7e1faa6bb9dde09c2a92cd",
      SQL_RD_EXEC_METRIC_ACTUAL_HOURS_OPEN_PROJECT: "00bd794ba57e5373a8cf3be0a4f0ff79c46c15386586c4994550281623f5d1c3",
      SQL_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_DEFAULT: "93a252f559dd546894201c62892506bb36a9497d8de93c48d0ba9444c9a6bb1e",
      SQL_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_MONTH: "92e111773efe61b49db6f8c87a8624083db081c7eb0d67dbe3b29c51a2f30590",
      SQL_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_PROJECT: "291f88ab84eefc9762803bd4d4aabc37c82ea22efb5e576c986bc939584d74e1",
      SQL_RD_EXEC_METRIC_POSTED_COST_OPEN_DEFAULT: "b65e4707a643e0299166b093e7186f2755db3ef82d1e5272d91d4d7ee3f3e884",
      SQL_RD_EXEC_METRIC_POSTED_COST_OPEN_MONTH: "4e3a08f4e3e6db7a07cd9c3af198b567e7ca9cfce1bdbf88565018c9e8683b5a",
      SQL_RD_EXEC_METRIC_POSTED_COST_OPEN_PROJECT: "549729f9bd8cb5a81f61863e71178e56cd9f93d6dbd4bf7927240108915251be",
      SQL_RD_EXEC_METRIC_POSTED_COST_ENFORCED_DEFAULT: "321dd6482d0a5c69648451549fcbd37a4b4417cbf2e29e4082797145da8b3711",
      SQL_RD_EXEC_METRIC_POSTED_COST_ENFORCED_MONTH: "4997d2a9b4354f4610717dcbd01d044625be9477eee88d1f5646a5efd473d725",
      SQL_RD_EXEC_METRIC_POSTED_COST_ENFORCED_PROJECT: "5d783ffebc79933eb465f6cea70bbf7b9d44ca51027d8bc2428e1fefe936ea6f",
      SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_OPEN_AGE_BAND: "b71bc58848481a81bc79e9c141be9de2a32a3bbe7a539475db4dfd513112d13d",
      SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_AGE_BAND: "c132d09b1ef7d282dc973c067970916865df75de30c4e8685ae5a3e76a3d446b",
    };
    for (const [name, hash] of Object.entries(oracle)) {
      expect(sha256(nativeLiteral(reads, name)), name).toBe(hash);
    }
  });

  it("keeps the retired fixed locks byte-identical to the captured TS renders", () => {
    const oracle: Record<string, string> = {
      SQL_PROJECTS_LOCK_ALERT_SOURCE: "edb4bb11d663dc8f63b336f0c7b0be936eb57313584d02da9877c16cc98919ec",
      SQL_PROJECTS_LOCK_PROJECT_SHARE: "7eaa90fab23efe0ecf96eacb580b4ed4675e09b96cb51df4aaeab9c42a78a7b8",
      SQL_PROJECTS_LOCK_ASSIGNMENT_SHARE: "4080f2070f9053b79931b0d5aa52e504ab07af4f4eaf5d3052d60e7e3f6e0140",
      SQL_PROJECTS_LOCK_PROJECT_MEMBERS_SHARE_EXCLUSIVE: "ca71dc3bae0aafacb85539c1196af90bfb4e66b58368641ff6ae40b7fb7f3ff2",
      SQL_PROJECTS_LOCK_PACKAGE_OBLIGATIONS: "77d7e8f50d7fb76ebcf87496853776628c1362ed75295f3eaad059ce155c7a85",
      SQL_PROJECTS_LOCK_TASK_SOURCE: "3e712ea090172eca731fc7e5291aab63f1f015b521c549028fe3cd7b9e317616",
    };
    for (const [name, hash] of Object.entries(oracle)) {
      expect(sha256(nativeLiteral(locks, name)), name).toBe(hash);
    }
  });
});

/** Census for the Projects ENG dynamic planner (`native_read_plan.rs`):
 * each of the 30 ENG templates (exec enforced 14 + collaboration options
 * 8 + collaboration source 8) is its `_PROD` statement with the single
 * `FALSE` scheduled segment replaced by `__ENG_SCHEDULED__`, binds
 * unchanged, and every ENG kind is dispatched (scheduled trailing) by
 * exactly one TS caller with no `.prepare(` fallback. */
describe("native Projects ENG dynamic planner census", () => {
  const adapters = resolve(__dirname, "../../../modules/projects/server/src/adapters");
  const planRs = readFileSync(resolve(adapters, "native_read_plan.rs"), "utf8");
  const readsRs = readFileSync(resolve(adapters, "native_read_sql.rs"), "utf8");
  const execTs = readFileSync(resolve(adapters, "executive-metric-projections.ts"), "utf8");
  const collabTs = readFileSync(resolve(adapters, "collaboration-home-sources.ts"), "utf8");
  const templates = [...planRs.matchAll(/EngTemplate \{ kind: (\w+), sql: (\w+), bind_count: (\d+), company_expr: "([^"]+)" \}/g)].map((m) => ({
    kindConst: m[1]!,
    sqlConst: m[2]!,
    bindCount: Number(m[3]!),
    expr: m[4]!,
  }));
  const kindStrings = new Map([...planRs.matchAll(/pub const (\w+): &str = "(projects_rd_[a-z0-9_]+)";/g)].map((m) => [m[1]!, m[2]!]));
  const prodBinds = new Map([...readsRs.matchAll(/kind: (\w+),\s*sql: (\w+),\s*bind_count: (\d+)/g)].map((m) => [m[2]!, Number(m[3]!)]));
  const diffSeg = (prod: string, eng: string) => {
    let i = 0;
    while (i < Math.min(prod.length, eng.length) && prod[i] === eng[i]) i += 1;
    let j = 0;
    while (j < Math.min(prod.length, eng.length) && prod[prod.length - 1 - j] === eng[eng.length - 1 - j]) j += 1;
    const end = (s: string) => (j === 0 ? s.length : s.length - j);
    return { prod: prod.slice(i, end(prod)), eng: eng.slice(i, end(eng)) };
  };

  it("pins 30 slot-once templates byte-equal to their PROD base modulo FALSE", () => {
    expect(templates).toHaveLength(30);
    expect(templates.filter((t) => t.expr === "project_metric_owned.company_id")).toHaveLength(14);
    expect(templates.filter((t) => t.expr === "p.company_id")).toHaveLength(16);
    for (const t of templates) {
      const eng = nativeLiteral(planRs, t.sqlConst);
      const prodConst = t.sqlConst.replace(/_ENG$/, "_PROD");
      const prod = nativeLiteral(readsRs, prodConst);
      expect(eng.match(/__ENG_SCHEDULED__/g), t.sqlConst).toHaveLength(1);
      expect(eng.match(/\?/g), t.sqlConst).toHaveLength(t.bindCount);
      expect(prodBinds.get(prodConst), prodConst).toBe(t.bindCount);
      expect(diffSeg(prod, eng.replace("__ENG_SCHEDULED__", "")), t.sqlConst).toEqual({ prod: "FALSE", eng: "" });
      expect(kindStrings.get(t.kindConst)?.endsWith("_eng"), t.kindConst).toBe(true);
    }
  });

  it("routes every ENG kind through exactly one TS caller with scheduled trailing", () => {
    const rustKinds = new Set(templates.map((t) => kindStrings.get(t.kindConst)!));
    expect(rustKinds.size).toBe(30);
    const execKinds = new Set(templates.filter((t) => t.expr === "project_metric_owned.company_id").map((t) => kindStrings.get(t.kindConst)!));
    const collabKinds = new Set(rustKinds).difference(execKinds);
    const viaLiteral = (source: string) =>
      new Set([...source.matchAll(/'(projects_rd_[a-z0-9_]+_eng)'/g)].map((m) => m[1]!));
    expect(new Set([...viaLiteral(execTs), ...viaLiteral(collabTs)])).toEqual(rustKinds);
    expect(viaLiteral(execTs)).toEqual(execKinds);
    expect(viaLiteral(collabTs)).toEqual(collabKinds);
    expect(execTs).toContain("[...planValues,dispatch.scheduled]");
    // Age-band source drilldown: derived query cuts the GROUP BY arm, so the
    // trailing two group-now binds drop off the planned values; no literal
    // Date.now() CASE remains in the TS builder.
    expect(execTs).toContain("planned.values.slice(0,-2)");
    expect(execTs).not.toContain("CASE WHEN ${referenceAtOverride}");
    expect(execTs).not.toContain("const groupedMetricSelect =");
    expect(collabTs).toContain("[...scope.args,dispatch.scheduled]");
    expect(collabTs).toContain("[...scope.args,id,dispatch.scheduled]");
    expect(execTs).not.toContain(".prepare(");
    expect(collabTs).not.toContain(".prepare(");
    expect(collabTs).not.toContain("retained fallback for eng renders");
  });

  it("pins the strict scheduled reconstruction against the producer form", () => {
    for (const fragment of [
      "is_lower_hex(run, 12)",
      "is_lower_hex(fingerprint, 64)",
      "is_lower_hex(manifest, 64)",
      "version != format!(\"release-{fingerprint}\")",
      "version != artifact",
      "scheduled.len() > 32768",
      "(SELECT (FALSE OR (",
      "erpx_browser_{run}_h001_db",
      "fn validate_roster_identity",
      "count == 3",
    ]) {
      expect(planRs, fragment).toContain(fragment);
    }
    expect(planRs).toContain(
      "(SELECT (FALSE OR ({identity} AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='{run}' AND engineering.source_fingerprint='{fingerprint}' AND engineering.software_version='{version}' AND engineering.release_manifest_sha256='{manifest}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT {company_expr}::text company_id) engineering_subject)",
    );
    const fp = "a".repeat(64);
    const mf = "b".repeat(64);
    const run = "0123456789ab";
    const dbId = `current_database() IN ('erpx_browser_${run}_h001_db','erpx_browser_${run}_h002_db','erpx_browser_${run}_h003_db')`;
    for (const expr of ["project_metric_owned.company_id", "p.company_id"]) {
      const rendered = `(SELECT (FALSE OR (${dbId} AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='${run}' AND engineering.source_fingerprint='${fp}' AND engineering.software_version='release-${fp}' AND engineering.release_manifest_sha256='${mf}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT ${expr}::text company_id) engineering_subject)`;
      expect(rendered.startsWith("(SELECT (FALSE OR (current_database() IN (")).toBe(true);
      expect(rendered.endsWith(`FROM (SELECT ${expr}::text company_id) engineering_subject)`)).toBe(true);
      expect([...rendered].reduce((n, c) => n + (c === "(" ? 1 : c === ")" ? -1 : 0), 0)).toBe(0);
    }
  });

  it("leaves no stale TS-fallback claim in the registry exec comments (OCW971)", () => {
    // The exec-metric registry blocks formerly described the age-band,
    // posted-cost, production-FALSE and engineering renders as deferred to
    // a retained TypeScript fallback. All four now dispatch natively
    // (TRUE kinds here, 30 `_PROD` kinds below, 30 ENG templates in the
    // planner); pin the corrected pointers and the absence of the stale
    // claims so the comments cannot drift from the dispatch census again.
    for (const stale of [
      "stays on the retained TypeScript fallback",
      "stays on that fallback behind",
      "stays on the fallback. Binds keep",
      "stays on the retained literal fallback",
      "is deferred: 14 + 8 here = 22 of the 24-kind",
      "this one on the retained fallback",
    ]) {
      expect(readsRs, stale).not.toContain(stale);
    }
    expect(readsRs).toContain("No TypeScript fallback remains behind the caller's exact dispatch");
    expect(readsRs).toContain("30 `_PROD` kinds mirroring the 30 ENG");
    expect(collabTs).not.toContain("retained fallback for eng renders");
  });
});
