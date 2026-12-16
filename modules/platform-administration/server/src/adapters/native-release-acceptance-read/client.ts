import "server-only";
import { Agent, request as httpRequest } from "node:http";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import type { Row } from "@erpx/files-server/public/contracts/attachments-finance";
import type { ReleaseRow, ReviewRow } from "../../domain/release-acceptance";

/**
 * Strict private transport for the native Platform release-acceptance reads.
 *
 * The axum owner executes the retained repository statements on its own pool
 * and owns the response. This bridge emits no SQL, accepts no SQL from a
 * caller and keeps no fallback reader: missing configuration, a transport
 * failure or an incomplete reply fails closed with ApiError(503). Authority,
 * replay and blocker decisions stay in the retained TypeScript application.
 */
type NativeConfig = Readonly<{
  privateBaseUrl: string;
  holdingSlug: string;
  origin: string;
  timeoutMs: number;
}>;

export type ReleaseAcceptanceInputFacts = {
  revision: { revision: number } | null;
  setup: { version: number; status: string } | null;
  branches: { count: number } | null;
  currency: { compatible: boolean } | null;
};

const ENV = "ERPX_NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_CONFIG";
const FALLBACK_ENV = "ERPX_NATIVE_PLATFORM_OWNER_WRITE_CONFIG";
const RESERVED_PORTS = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const SCOPES = new Set(["thai-hotel-v1-crm-analytics", "legal-th-operations-v1"]);

const unavailable = (code = "NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_UNAVAILABLE"): never => {
  throw new ApiError(503, code, "The native Platform release-acceptance read is unavailable.");
};

const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === "object" && !Array.isArray(value);

const identifier = (value: unknown): value is string =>
  typeof value === "string" &&
  /^[A-Za-z0-9:_.-]{1,200}$/.test(value);

const text = (value: unknown, max = 16384): value is string =>
  typeof value === "string" && value.length > 0 && value.length <= max && !value.includes("\0");

const integer = (value: unknown): value is number =>
  typeof value === "number" && Number.isSafeInteger(value);

function parseConfig(raw: string | undefined): NativeConfig {
  let value: unknown;
  try {
    value = raw === undefined ? undefined : JSON.parse(raw);
  } catch {
    return unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_CONFIG_INVALID");
  }
  if (!record(value)) return unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_CONFIG_INVALID");
  const { privateBaseUrl, holdingSlug, holdingId, origin, timeoutMs } = value;
  if (
    typeof privateBaseUrl !== "string" ||
    typeof holdingSlug !== "string" || !/^[a-z0-9_-]{1,128}$/.test(holdingSlug) ||
    typeof holdingId !== "string" || !holdingId || holdingId.length > 200 ||
    typeof origin !== "string" ||
    typeof timeoutMs !== "number" || !Number.isSafeInteger(timeoutMs) ||
    timeoutMs < 250 || timeoutMs > 30000
  ) return unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_CONFIG_INVALID");
  let base: URL;
  let originUrl: URL;
  try {
    base = new URL(privateBaseUrl);
    originUrl = new URL(origin);
  } catch {
    return unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_CONFIG_INVALID");
  }
  const port = Number(base.port);
  if (
    base.protocol !== "http:" ||
    !["127.0.0.1", "[::1]"].includes(base.hostname) ||
    !base.port || RESERVED_PORTS.has(port) || (port >= 3200 && port <= 3299) ||
    base.username || base.password || base.origin !== privateBaseUrl ||
    originUrl.origin !== origin ||
    !(origin === "http://127.0.0.1:3104" || origin === "http://localhost:3104" || origin.startsWith("https://")) ||
    originUrl.username || originUrl.password
  ) return unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_CONFIG_INVALID");
  return { privateBaseUrl: base.origin, holdingSlug, origin, timeoutMs };
}

function configuration(environment: NodeJS.ProcessEnv): NativeConfig {
  const raw = environment[ENV];
  if (raw !== undefined) return parseConfig(raw);
  const fallback = environment[FALLBACK_ENV];
  if (fallback === undefined) return unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_CONFIG_REQUIRED");
  return parseConfig(fallback);
}

function post(
  url: URL,
  headers: Record<string, string>,
  body: string,
  timeoutMs: number,
): Promise<{ status: number; text: string }> {
  return new Promise((resolve, reject) => {
    const agent = new Agent({ keepAlive: false, maxSockets: 1, maxTotalSockets: 1, proxyEnv: {} as import("node:http").ProxyEnv });
    const outgoing = httpRequest(
      url,
      {
        method: "POST", agent,
        headers: { ...headers, "content-length": String(new TextEncoder().encode(body).length) },
        signal: AbortSignal.timeout(timeoutMs), maxHeaderSize: 8192,
      },
      incoming => {
        incoming.once("close", () => agent.destroy());
        const chunks: Buffer[] = [];
        incoming.on("data", chunk => chunks.push(Buffer.from(chunk)));
        incoming.on("end", () => {
          agent.destroy();
          resolve({ status: incoming.statusCode ?? 502, text: Buffer.concat(chunks).toString("utf8") });
        });
        incoming.on("error", error => { agent.destroy(); reject(error); });
      },
    );
    outgoing.once("error", error => { agent.destroy(); reject(error); });
    outgoing.write(body);
    outgoing.end();
  });
}

async function read(
  companyId: string,
  payload: Record<string, unknown>,
  environment: NodeJS.ProcessEnv,
): Promise<Record<string, unknown>> {
  if (!identifier(companyId)) return unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_INPUT_INVALID");
  const config = configuration(environment);
  const body = JSON.stringify(payload);
  if (new TextEncoder().encode(body).length > 16 * 1024) {
    return unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_INPUT_INVALID");
  }
  let response: { status: number; text: string };
  try {
    response = await post(
      new URL(`/api/v1/holdings/${encodeURIComponent(config.holdingSlug)}/platform/release-acceptance/read`, config.privateBaseUrl),
      {
        host: new URL(config.origin).host,
        origin: config.origin,
        accept: "application/json",
        "content-type": "application/json",
        "cache-control": "no-cache",
        "x-erpx-context-company": companyId,
      },
      body,
      config.timeoutMs,
    );
  } catch {
    return unavailable();
  }
  if (response.status !== 200 || response.text.length > 1024 * 1024) {
    return unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_FAILED");
  }
  let parsed: unknown;
  try { parsed = JSON.parse(response.text); } catch {
    return unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_RESPONSE_INVALID");
  }
  if (!record(parsed) || !record(parsed.data)) {
    return unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_RESPONSE_INVALID");
  }
  return parsed.data;
}

function scope(value: string): string {
  if (!SCOPES.has(value)) return unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_INPUT_INVALID");
  return value;
}

function releaseRow(value: unknown): ReleaseRow {
  if (!record(value)) return unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_RESPONSE_INVALID");
  const row = value as Record<string, unknown>;
  if (
    !identifier(row.id) || !identifier(row.company_id) || !text(row.scope_version, 128) ||
    !text(row.software_version, 256) || !integer(row.configuration_revision) ||
    !integer(row.setup_version) || !text(row.evidence_sha256, 128) ||
    !text(row.evidence_json) || !identifier(row.requested_by) || !integer(row.version) ||
    !(row.revoked_at === null || integer(row.revoked_at)) || !text(row.reason) ||
    !integer(row.created_at) || !integer(row.updated_at)
  ) return unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_RESPONSE_INVALID");
  return row as unknown as ReleaseRow;
}

export async function nativeReleaseAcceptanceInputFacts(
  companyId: string,
  scopeVersion: string,
  environment: NodeJS.ProcessEnv = process.env,
): Promise<ReleaseAcceptanceInputFacts> {
  const data = await read(companyId, { kind: "input-facts", scope: scope(scopeVersion) }, environment);
  const revision = data.revision === null ? null : record(data.revision) && integer(data.revision.revision)
    ? { revision: data.revision.revision as number } : unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_RESPONSE_INVALID");
  const setup = data.setup === null ? null : record(data.setup) && integer(data.setup.version) && text(data.setup.status, 128)
    ? { version: data.setup.version as number, status: data.setup.status as string } : unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_RESPONSE_INVALID");
  const branches = data.branches === null ? null : record(data.branches) && integer(data.branches.count)
    ? { count: data.branches.count as number } : unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_RESPONSE_INVALID");
  const currency = data.currency === null ? null : record(data.currency) && typeof data.currency.compatible === "boolean"
    ? { compatible: data.currency.compatible as boolean } : unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_RESPONSE_INVALID");
  return { revision, setup, branches, currency };
}

export async function nativeReleaseAcceptanceRow(
  companyId: string,
  releaseId: string | undefined,
  scopeVersion: string,
  environment: NodeJS.ProcessEnv = process.env,
): Promise<ReleaseRow | null> {
  if (releaseId !== undefined && !identifier(releaseId)) {
    return unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_INPUT_INVALID");
  }
  const data = await read(
    companyId,
    { kind: "row", scope: scope(scopeVersion), ...(releaseId === undefined ? {} : { releaseId }) },
    environment,
  );
  return data.row === null ? null : releaseRow(data.row);
}

export async function nativeReleaseAcceptanceLatest(
  companyId: string,
  scopeVersion: string,
  environment: NodeJS.ProcessEnv = process.env,
): Promise<{ id: string } | null> {
  const data = await read(companyId, { kind: "latest", scope: scope(scopeVersion) }, environment);
  if (data.latest === null) return null;
  if (!record(data.latest) || !identifier(data.latest.id)) {
    return unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_RESPONSE_INVALID");
  }
  return { id: data.latest.id };
}

export async function nativeReleaseAcceptanceReviews(
  companyId: string,
  releaseId: string,
  requestedBy: string,
  environment: NodeJS.ProcessEnv = process.env,
): Promise<ReviewRow[]> {
  if (!identifier(releaseId) || !identifier(requestedBy)) {
    return unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_INPUT_INVALID");
  }
  const data = await read(companyId, { kind: "reviews", releaseId, requestedBy }, environment);
  if (!Array.isArray(data.reviews) || data.reviews.length > 512) {
    return unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_RESPONSE_INVALID");
  }
  return data.reviews.map(value => {
    if (!record(value) || !identifier(value.criterion_id) || !text(value.state, 64) ||
      !identifier(value.reviewer_id) || !text(value.reason) || !integer(value.reviewed_at) ||
      typeof value.authority_current !== "boolean") {
      return unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_RESPONSE_INVALID");
    }
    return value as unknown as ReviewRow;
  });
}

export async function nativeReleaseAcceptanceEvidenceRow(
  companyId: string,
  releaseId: string,
  environment: NodeJS.ProcessEnv = process.env,
): Promise<{ version: number; revoked_at: number | null } | null> {
  if (!identifier(releaseId)) return unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_INPUT_INVALID");
  const data = await read(companyId, { kind: "evidence-row", releaseId }, environment);
  if (data.evidenceRow === null) return null;
  if (!record(data.evidenceRow) || !integer(data.evidenceRow.version) ||
    !(data.evidenceRow.revoked_at === null || integer(data.evidenceRow.revoked_at))) {
    return unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_RESPONSE_INVALID");
  }
  return { version: data.evidenceRow.version, revoked_at: data.evidenceRow.revoked_at as number | null };
}

export async function nativeFinanceReleaseOwnerRow(
  companyId: string,
  targetId: string,
  environment: NodeJS.ProcessEnv = process.env,
): Promise<Row | null> {
  if (!identifier(targetId)) return unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_INPUT_INVALID");
  const data = await read(companyId, { kind: "finance-owner", targetId }, environment);
  if (data.row === null) return null;
  if (!record(data.row) || !identifier(data.row.company_id) ||
    !(data.row.branch_id === null || identifier(data.row.branch_id)) ||
    !(data.row.department_id === null || identifier(data.row.department_id)) ||
    !integer(data.row.version)) {
    return unavailable("NATIVE_PLATFORM_RELEASE_ACCEPTANCE_READ_RESPONSE_INVALID");
  }
  return data.row as unknown as Row;
}
