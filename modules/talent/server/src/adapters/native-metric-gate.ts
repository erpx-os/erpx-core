import "server-only";
import { randomUUID } from "node:crypto";
import { hasModuleAccess } from "@erpx/platform-catalogue/module-access";
import { hasPermission } from "@erpx/platform-contracts/permissions";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { nativeRequest } from "@erpx/platform-runtime-server/public/native-http";
import { talentPackageEnforcementMode } from "@erpx/commercial-server/adapters/development-package-enforcement";

type MetricHistory = { "open-requisitions": boolean; "application-stage-counts": boolean };
type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId: string }>;
type Configuration = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;

const reserved = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const unavailable = (): never => {
  throw new ApiError(503, 'NATIVE_TALENT_READ_UNAVAILABLE', 'The native Talent read service is unavailable.');
};
const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);

/** Same strict private-base configuration as the retired exec transport:
 * the verdict now rides the mounted metric-rows route, which executes the
 * authority/history witnesses inside its owner unit and refuses with
 * `METRIC_SOURCE_UNAVAILABLE` when either fails for the probed metric. */
function configuration(actor: WorkContext): { config: Configuration; host: string; holding: Holding } {
  const raw = process.env.ERPX_NATIVE_TALENT_READ_CONFIG;
  if (raw === undefined) return unavailable();
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return unavailable();
  }
  if (!record(value) || typeof value.privateBaseUrl !== 'string' || typeof value.timeoutMs !== 'number' ||
      !Number.isSafeInteger(value.timeoutMs) || value.timeoutMs < 250 || value.timeoutMs > 30_000 ||
      !Array.isArray(value.holdings) || value.holdings.length < 1 || value.holdings.length > 64)
    return unavailable();
  let base: URL;
  try {
    base = new URL(value.privateBaseUrl);
  } catch {
    return unavailable();
  }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port ||
    reserved.has(port) || (port >= 3200 && port <= 3299) || base.username || base.password ||
    value.privateBaseUrl !== base.origin
  )
    return unavailable();
  const holdings: Holding[] = [];
  const hosts = new Set<string>();
  for (const item of value.holdings) {
    if (!record(item) || typeof item.origin !== 'string' || typeof item.holdingSlug !== 'string' ||
        typeof item.holdingId !== 'string')
      return unavailable();
    let origin: URL;
    try {
      origin = new URL(item.origin);
    } catch {
      return unavailable();
    }
    if (origin.protocol !== 'https:' || item.origin !== origin.origin || origin.username || origin.password ||
        !/^[a-z0-9_-]{1,128}$/.test(item.holdingSlug) || hosts.has(origin.host))
      return unavailable();
    hosts.add(origin.host);
    holdings.push({ origin: item.origin, holdingSlug: item.holdingSlug, holdingId: item.holdingId });
  }
  const holding = holdings.find(
    (item) => item.holdingSlug === actor.holdingSlug && item.holdingId === actor.holdingId,
  );
  if (!holding) return unavailable();
  const host = new URL(holding.origin).host;
  if (!host) return unavailable();
  return { config: { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs, holdings }, host, holding };
}

/** One enforced-metric probe against the mounted native metric-rows route.
 * The owner runs the gate witnesses before the selected variant row read;
 * a gate refusal is the verdict `false` for that metric, any other failure
 * keeps the exec transport's fail-closed ApiError mapping unchanged. */
async function metricHistory(
  actor: WorkContext,
  mode: Awaited<ReturnType<typeof talentPackageEnforcementMode>>,
  metric: keyof MetricHistory,
): Promise<boolean> {
  const { config, host, holding } = configuration(actor);
  const flag = (value: boolean) => (value ? '1' : '0');
  const headers: Record<string, string> = {
    host,
    origin: holding.origin,
    'content-type': 'application/json',
    accept: 'application/json',
    'cache-control': 'no-cache',
    'idempotency-key': randomUUID(),
    'x-erpx-context-company': actor.companyId,
    'x-erpx-context-actor': actor.userId,
    'x-erpx-context-assignment': actor.assignmentId,
    'x-erpx-context-role': actor.role,
    'x-erpx-talent-enforcement': mode,
    'x-erpx-talent-module': flag(hasModuleAccess(actor.modules, 'talent')),
    'x-erpx-records-read': flag(hasPermission(actor, 'records.read')),
    'x-erpx-records-review': flag(hasPermission(actor, 'records.review')),
  };
  if (actor.branchId) headers['x-erpx-context-branch'] = actor.branchId;
  if (actor.departmentId) headers['x-erpx-context-department'] = actor.departmentId;
  const body: Record<string, unknown> = { breakdown: 'default' };
  if (metric === 'application-stage-counts') {
    body.from = 0;
    body.toExclusive = 1;
  }
  let response: Response;
  try {
    response = await nativeRequest(
      new URL(
        `/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/talent/executive-metrics/${encodeURIComponent(metric)}`,
        config.privateBaseUrl,
      ),
      { method: 'POST', headers, body: JSON.stringify(body) },
      config.timeoutMs,
    );
  } catch {
    return unavailable();
  }
  const payload = (await response.json().catch(() => null)) as
    | { data?: unknown; error?: { code?: string; message?: string } }
    | null;
  if (!response.ok) {
    const code = typeof payload?.error?.code === 'string' && payload.error.code
      ? payload.error.code
      : 'NATIVE_TALENT_READ_UNAVAILABLE';
    if (code === 'METRIC_SOURCE_UNAVAILABLE') return false;
    throw new ApiError(
      response.status,
      code,
      typeof payload?.error?.message === 'string' && payload.error.message
        ? payload.error.message
        : 'The native Talent read service is unavailable.',
    );
  }
  const data = payload?.data;
  if (!record(data) || !Array.isArray(data.rows) || !data.rows.every(record)) return unavailable();
  return true;
}

/** Native successor of the retired `talentMetricHistoryAccess` gate. The
 * enforcement mode stays an environment fact; non-enforced modes admit
 * both metrics without any owner call, and in enforced mode a missing
 * module/reviewer session fact admits neither — both without touching the
 * owner, exactly as the retired caller-unit gate short-circuited. In
 * enforced mode with a current session the mounted metric-rows route runs
 * the unchanged authority and per-capability history witnesses inside its
 * owner unit, so each metric's verdict is its route outcome. The caller
 * database is retained for signature compatibility only: every caller
 * (metric catalogue, metric-projection drilldown recheck) passes a
 * standalone pooled handle, never an open transaction, so no caller-unit
 * visibility or lock is lost by executing on the owner route. */
export async function talentMetricHistoryAccessFromNative(
  database: SqlDatabase,
  actor: WorkContext,
): Promise<MetricHistory> {
  void database;
  const mode = await talentPackageEnforcementMode();
  if (mode !== 'enforced') return { 'open-requisitions': true, 'application-stage-counts': true };
  const current = hasModuleAccess(actor.modules, 'talent') &&
    hasPermission(actor, 'records.read') && hasPermission(actor, 'records.review');
  if (!current) return { 'open-requisitions': false, 'application-stage-counts': false };
  return {
    'open-requisitions': await metricHistory(actor, mode, 'open-requisitions'),
    'application-stage-counts': await metricHistory(actor, mode, 'application-stage-counts'),
  };
}
