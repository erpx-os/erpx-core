import "server-only";
import { Agent, request } from "node:http";
import { headers } from "next/headers";
import { nativeHoldingConfiguration } from "@erpx/platform-native-sdk/benefits";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { MetricSourceGroup, MetricSourcePage, MetricSourceRow } from "@erpx/platform-runtime-server/domain/executive/metric-sources";

/**
 * Native client for the Executive reads endpoint mounted by
 * `executive_reads_router` (composition): POST `executive/metric-sources`.
 * Mirrors the Benefits evidence client in `evidence.ts` (configuration,
 * forwarded proof headers, context echo); the transport is inline because
 * no native-sdk fn serves this path yet. Fails closed: any configuration,
 * transport or shape problem throws.
 */

type NativeRawMetricRow = {
  label: string;
  unit?: string;
  value?: unknown;
  numerator?: unknown;
  denominator?: unknown;
  total?: unknown;
  count_value?: unknown;
  partial_count?: unknown;
  configured_count?: unknown;
};

type NativeMetricSourcesInput = {
  metric: string;
  owner: string;
  kind: string;
  values: unknown[];
  selection: MetricSourceGroup;
  raw: NativeRawMetricRow[];
  description: string;
  reported?: string;
  breakdown?: string;
};

const ENV = "ERPX_NATIVE_EXECUTIVE_READS_CONFIG";
function object(value: unknown): value is Record<string, unknown> { return !!value && typeof value === "object" && !Array.isArray(value); }
function text(value: unknown): value is string { return typeof value === "string" && value.length > 0; }
function integer(value: unknown): value is number { return typeof value === "number" && Number.isSafeInteger(value); }
function sameSet(left: readonly string[], right: unknown) { return Array.isArray(right) && right.every(text) && left.length === right.length && new Set(left).size === new Set(right).size && left.every(value => right.includes(value)); }
function fail(code: string): never { throw new Error(code); }

function configuration() {
  const raw = process.env[ENV];
  if (!raw) fail("NATIVE_EXECUTIVE_READS_CONFIGURATION_REQUIRED");
  const profile = process.env.NODE_ENV === "development" && process.env.NEXT_PUBLIC_ERPX_DEV_ORIGIN_PROFILE === "container-localhost" ? "contributor" : "public";
  try {
    return nativeHoldingConfiguration(raw, profile);
  } catch {
    return fail("NATIVE_EXECUTIVE_READS_CONFIGURATION_INVALID");
  }
}

async function requestTarget(actor: WorkContext, method: "GET" | "POST", suffix: string, body?: string): Promise<{ status: number; body: unknown }> {
  const config = configuration();
  const incoming = await headers();
  const target = config.holdings.find(candidate => new URL(candidate.origin).host === incoming.get("host") && candidate.holdingId === actor.holdingId && candidate.holdingSlug === actor.holdingSlug);
  if (!target || !actor.authority || !actor.iam) fail("WORK_CONTEXT_CHANGED");
  const origin = incoming.get("origin");
  if (origin !== null && origin !== target.origin) fail("ORIGIN_FORBIDDEN");
  const record: Record<string, string> = {
    host: new URL(target.origin).host,
    accept: "application/json",
    "cache-control": "no-cache",
    "x-erpx-context-company": actor.companyId,
    "x-erpx-context-assignment": actor.assignmentId,
    "x-erpx-context-revision": String(actor.authority.revision),
    "x-erpx-context-assignment-version": String(actor.authority.assignmentVersion),
  };
  if (body !== undefined) record["content-type"] = "application/json";
  const cookie = incoming.get("cookie");
  if (cookie) {
    if (Buffer.byteLength(cookie) > 8192) fail("NATIVE_EXECUTIVE_READS_UNAVAILABLE");
    record.cookie = cookie;
  }
  if (origin) record.origin = origin;
  if (actor.scope.kind !== "holding" && actor.scope.branchSlug) record["x-erpx-workspace-branch"] = actor.scope.branchSlug;
  if (actor.scope.kind === "department") record["x-erpx-workspace-department"] = actor.scope.departmentSlug;
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/executive/${suffix}`, config.privateBaseUrl);
  return new Promise((resolve, reject) => {
    const agent = new Agent({ keepAlive: false, maxSockets: 1, maxTotalSockets: 1, proxyEnv: {} as import("node:http").ProxyEnv });
    const outgoing = request(url, { method, agent, headers: record, signal: AbortSignal.timeout(config.timeoutMs), maxHeaderSize: 8192 }, incomingResponse => {
      const chunks: Buffer[] = [];
      let size = 0;
      incomingResponse.on("data", (chunk: Buffer) => {
        size += chunk.length;
        if (size > 2 * 1024 * 1024) outgoing.destroy(new Error("NATIVE_EXECUTIVE_READS_UNAVAILABLE"));
        chunks.push(chunk);
      });
      incomingResponse.on("end", () => {
        agent.destroy();
        let value: unknown = null;
        try {
          value = JSON.parse(Buffer.concat(chunks).toString("utf8")) as unknown;
        } catch {
          reject(new Error("NATIVE_EXECUTIVE_READS_UNAVAILABLE"));
          return;
        }
        resolve({ status: incomingResponse.statusCode ?? 502, body: value });
      });
      incomingResponse.on("error", error => { agent.destroy(); reject(error); });
    });
    outgoing.on("error", error => { agent.destroy(); reject(error.message === "NATIVE_EXECUTIVE_READS_UNAVAILABLE" ? error : new Error("NATIVE_EXECUTIVE_READS_UNAVAILABLE")); });
    outgoing.end(body);
  });
}

function verifiedData(actor: WorkContext, body: unknown): unknown {
  if (!object(body) || !object(body.context) || !(object(body.data) || Array.isArray(body.data))) fail("NATIVE_EXECUTIVE_READS_RESPONSE_INVALID");
  const c = body.context;
  const expected = {
    holdingId: actor.holdingId,
    userId: actor.userId,
    companyId: actor.companyId,
    branchId: actor.branchId,
    departmentId: actor.departmentId,
    branchSlug: actor.scope.kind === "holding" ? null : actor.scope.branchSlug ?? null,
    departmentSlug: actor.scope.kind === "department" ? actor.scope.departmentSlug : null,
    assignmentId: actor.assignmentId,
    assignmentVersion: actor.authority?.assignmentVersion,
    revision: actor.authority?.revision,
    role: actor.role,
    assignmentScopeKind: actor.assignmentScope,
  };
  if (Object.entries(expected).some(([key, value]) => c[key] !== value) || !actor.iam || !sameSet(actor.modules, c.modules) || !sameSet(actor.iam.permissions, c.permissions) || !integer(c.expiresAt) || c.expiresAt <= Date.now()) fail("WORK_CONTEXT_CHANGED");
  return body.data;
}

function requireContext(actor: WorkContext, body: unknown): Record<string, unknown> {
  return verifiedData(actor, body) as Record<string, unknown>;
}

function errorCode(body: unknown): string | undefined {
  return object(body) && object(body.error) && text(body.error.code) ? body.error.code : undefined;
}

function validRawRow(value: unknown): value is NativeRawMetricRow {
  return object(value) && text(value.label) && value.label.length <= 1024;
}

function validSourceRow(value: unknown): value is MetricSourceRow {
  return object(value) && text(value.id)
    && object(value.facts)
    && (value.owner_kind === null || text(value.owner_kind))
    && (value.owner_id === null || text(value.owner_id))
    && (value.owner_args === null || object(value.owner_args));
}

/**
 * One bounded drilldown page from the native metric-sources endpoint. The
 * owner kind and values are the trusted owner-planned input the retained
 * TypeScript carrier handed to its local reader unchanged.
 */
export async function nativeMetricSources(actor: WorkContext, input: NativeMetricSourcesInput): Promise<MetricSourcePage> {
  if (!text(input.metric) || input.metric.length > 128
    || !text(input.owner) || input.owner.length > 128
    || !text(input.kind) || input.kind.length > 128
    || typeof input.description !== "string" || input.description.length > 1024
    || !object(input.selection) || !text(input.selection.label) || input.selection.label.length > 1024
    || !integer(input.selection.page) || input.selection.page < 1
    || !Array.isArray(input.values) || !Array.isArray(input.raw) || input.raw.length > 1000 || !input.raw.every(validRawRow)) {
    fail("NATIVE_EXECUTIVE_READS_REQUEST_INVALID");
  }
  const body = JSON.stringify({
    metric: input.metric,
    owner: input.owner,
    kind: input.kind,
    values: input.values,
    selection: input.selection,
    raw: input.raw,
    description: input.description,
    reported: input.reported ?? null,
    breakdown: input.breakdown ?? null,
  });
  if (new TextEncoder().encode(body).length > 256_000) fail("NATIVE_EXECUTIVE_READS_REQUEST_INVALID");
  const reply = await requestTarget(actor, "POST", "metric-sources", body);
  if (reply.status !== 200) {
    const code = errorCode(reply.body);
    fail(code ?? "NATIVE_EXECUTIVE_READS_UNAVAILABLE");
  }
  const data = requireContext(actor, reply.body);
  if (!object(data.row) || !Array.isArray(data.rows) || data.rows.length > 31 || !data.rows.every(validSourceRow)
    || !integer(data.page) || data.page !== input.selection.page
    || typeof data.hasNext !== "boolean" || data.hasNext !== (data.rows.length > 30)
    || data.row.name !== input.selection.label || !text(data.row.description)
    || !(data.row.reported_total === null || data.row.reported_total === undefined || text(data.row.reported_total))) {
    fail("NATIVE_EXECUTIVE_READS_RESPONSE_INVALID");
  }
  const row = data.row as Record<string, unknown>;
  return {
    row: {
      name: row.name as string,
      reported_total: (row.reported_total ?? undefined) as string | undefined,
      description: row.description as string,
    },
    rows: data.rows as MetricSourceRow[],
    page: data.page as number,
    hasNext: data.hasNext as boolean,
  };
}
