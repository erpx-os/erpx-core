import "server-only";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import {
  LANE39_CONFIG_ENV,
  type NativeLane39Holding,
} from "./native-lane-39/client";

/**
 * Strict private transport for the owner-executed Brand metric read. The axum
 * owner executes the registered RD_METRIC_* statement on its own pool and
 * returns label/value rows; this bridge sends no SQL and no company identity
 * on the wire (the verified company header is authoritative). Missing
 * configuration or any configured failure fails closed with no fallback.
 *
 * Configuration is the shared Brand lane-39 private config
 * (`ERPX_NATIVE_BRAND_LANE39_CONFIG`, also consumed by the workspace-choice,
 * evidence and management bridges); there is no dedicated metric config.
 */
type Holding = NativeLane39Holding;
type Config = Readonly<{
  base: string;
  timeoutMs: number;
  holdings: readonly Holding[];
}>;

const RESERVED_PORTS = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const MAX_ID_LEN = 200;
const MAX_HOLDINGS = 64;
const RESPONSE_LIMIT = 8 * 1024 * 1024;

const unavailable = (code = "NATIVE_BRAND_READ_UNAVAILABLE", status = 503): never => {
  throw new ApiError(status, code, "The native Brand read service is unavailable.");
};
const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === "object" && !Array.isArray(value);
const text = (value: unknown, max = 512): value is string =>
  typeof value === "string" && value.length > 0 && new TextEncoder().encode(value).length <= max;
const labelText = (value: unknown, max = 8192): value is string =>
  typeof value === "string" && new TextEncoder().encode(value).length <= max;
const validId = (value: unknown): value is string =>
  typeof value === "string" &&
  value.length > 0 &&
  value.length <= MAX_ID_LEN &&
  !/[\u0000-\u001f\u007f/\\]/.test(value);
const invalidResponse = (): never => unavailable("NATIVE_BRAND_READ_RESPONSE_INVALID", 502);

function loopback(value: unknown): URL {
  if (!text(value, 512)) return unavailable("NATIVE_BRAND_READ_CONFIGURATION_INVALID");
  let url: URL;
  try {
    url = new URL(value);
  } catch {
    return unavailable("NATIVE_BRAND_READ_CONFIGURATION_INVALID");
  }
  const port = Number(url.port);
  if (
    url.protocol !== "http:" ||
    !["127.0.0.1", "[::1]"].includes(url.hostname) ||
    !url.port ||
    RESERVED_PORTS.has(port) ||
    (port >= 3200 && port <= 3299) ||
    url.username ||
    url.password ||
    url.origin !== value
  )
    return unavailable("NATIVE_BRAND_READ_CONFIGURATION_INVALID");
  return url;
}

function configuration(raw: string | undefined): Config {
  if (!raw) return unavailable("NATIVE_BRAND_READ_CONFIGURATION_REQUIRED");
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return unavailable("NATIVE_BRAND_READ_CONFIGURATION_INVALID");
  }
  if (
    !record(value) ||
    !(
      typeof value.timeoutMs === "number" &&
      Number.isSafeInteger(value.timeoutMs) &&
      value.timeoutMs >= 250 &&
      value.timeoutMs <= 30_000
    ) ||
    !Array.isArray(value.holdings) ||
    value.holdings.length < 1 ||
    value.holdings.length > MAX_HOLDINGS
  )
    return unavailable("NATIVE_BRAND_READ_CONFIGURATION_INVALID");
  const holdings: Holding[] = [];
  const hosts = new Set<string>();
  const identities = new Set<string>();
  for (const item of value.holdings) {
    if (
      !record(item) ||
      !text(item.origin, 512) ||
      !text(item.host, 512) ||
      !text(item.holdingId, MAX_ID_LEN) ||
      !text(item.holdingSlug, 128) ||
      !/^[a-z0-9_-]{1,128}$/.test(item.holdingSlug) ||
      (item.companyId !== undefined && !validId(item.companyId))
    )
      return unavailable("NATIVE_BRAND_READ_CONFIGURATION_INVALID");
    let origin: URL;
    try {
      origin = new URL(item.origin);
    } catch {
      return unavailable("NATIVE_BRAND_READ_CONFIGURATION_INVALID");
    }
    if (
      origin.protocol !== "https:" ||
      origin.origin !== item.origin ||
      origin.username ||
      origin.password ||
      origin.host !== item.host ||
      hosts.has(origin.host) ||
      identities.has(`${item.holdingId}\u0000${item.holdingSlug}`)
    )
      return unavailable("NATIVE_BRAND_READ_CONFIGURATION_INVALID");
    hosts.add(origin.host);
    identities.add(`${item.holdingId}\u0000${item.holdingSlug}`);
    holdings.push({
      origin: origin.origin,
      host: item.host,
      holdingId: item.holdingId,
      holdingSlug: item.holdingSlug,
      ...(item.companyId === undefined ? {} : { companyId: item.companyId }),
    });
  }
  return { base: loopback(value.privateBaseUrl).origin, timeoutMs: value.timeoutMs, holdings };
}

/** Exact WorkContext selection; there is deliberately no first-holding default. */
function selectHolding(config: Config, actor: Pick<WorkContext, "holdingId" | "holdingSlug">): Holding {
  if (!text(actor.holdingId, MAX_ID_LEN) || !text(actor.holdingSlug, 128))
    return unavailable("WORK_CONTEXT_CHANGED", 409);
  const holding = config.holdings.find(
    (item) => item.holdingId === actor.holdingId && item.holdingSlug === actor.holdingSlug,
  );
  if (!holding) return unavailable("WORK_CONTEXT_CHANGED", 409);
  return holding;
}

async function boundedJson(reply: Response, signal: AbortSignal): Promise<unknown> {
  if (reply.status !== 200 || !reply.body) return invalidResponse();
  const reader = reply.body.getReader();
  const chunks: Uint8Array[] = [];
  let size = 0;
  const cancel = () => {
    void reader.cancel().catch(() => undefined);
  };
  signal.addEventListener("abort", cancel, { once: true });
  try {
    for (;;) {
      const part = await reader.read();
      if (signal.aborted) return unavailable();
      if (part.done) break;
      size += part.value.length;
      if (size > RESPONSE_LIMIT) return invalidResponse();
      chunks.push(part.value);
    }
  } finally {
    signal.removeEventListener("abort", cancel);
    reader.releaseLock();
  }
  const bytes = new Uint8Array(size);
  let offset = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, offset);
    offset += chunk.length;
  }
  try {
    return JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  } catch {
    return invalidResponse();
  }
}

export type BrandMetricRow = Readonly<{ label: string; value: string }>;

/** Execute one registered Brand metric kind on the native owner and return
 * its label/value rows. The kind strings mirror the Rust owner allow-list
 * (RD_METRIC_*); updates kinds carry the millisecond range, profiles do not. */
export async function executeBrandMetric(
  kind: string,
  actor: Pick<WorkContext, "holdingId" | "holdingSlug" | "companyId">,
  range: Readonly<{ branchId?: string; from?: number; toExclusive?: number }>,
): Promise<BrandMetricRow[]> {
  const config = configuration(process.env[LANE39_CONFIG_ENV]);
  const target = selectHolding(config, actor);

  const headers = new Headers({
    host: target.host,
    origin: target.origin,
    accept: "application/json",
    "content-type": "application/json",
    "cache-control": "no-cache",
    "x-erpx-context-company": actor.companyId,
  });
  const body = JSON.stringify({
    kind,
    ...(range.branchId !== undefined ? { branchId: range.branchId } : {}),
    ...(range.from !== undefined ? { from: range.from } : {}),
    ...(range.toExclusive !== undefined ? { toExclusive: range.toExclusive } : {}),
  });
  if (new TextEncoder().encode(body).length > 16 * 1024) return unavailable("BRAND_METRIC_INPUT_INVALID", 422);

  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/branding/executive-metric`,
    config.base,
  );
  const signal = AbortSignal.timeout(config.timeoutMs);
  let response: Response;
  try {
    response = await fetch(url, {
      method: "POST",
      headers,
      body,
      cache: "no-store",
      redirect: "error",
      signal,
    });
  } catch {
    return unavailable();
  }
  if (response.status !== 200) {
    const payload = await response.json().catch((): unknown => null);
    const error = record(payload) && record(payload.error) ? payload.error : undefined;
    if (response.status >= 400 && response.status < 500)
      throw new ApiError(
        response.status,
        labelText(error?.code, 100) ? String(error!.code) : "NATIVE_BRAND_READ_FAILED",
        labelText(error?.message, 300) ? String(error!.message) : "The native Brand read was rejected.",
      );
    return unavailable();
  }
  const payload = await boundedJson(response, signal);
  const rows = record(payload) ? payload.rows : undefined;
  if (
    !Array.isArray(rows) ||
    rows.length > 100_000 ||
    !rows.every(
      (row) =>
        record(row) &&
        labelText(row.label, 8192) &&
        (typeof row.value === "string" || typeof row.value === "number"),
    )
  )
    return invalidResponse();
  return rows.map((row) => ({
    label: String(row.label),
    value: String(row.value),
  }));
}
