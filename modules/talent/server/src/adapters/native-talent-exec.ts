import 'server-only';
import { randomUUID } from 'node:crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import { talentPackageEnforcementMode } from '@erpx/commercial-server/adapters/development-package-enforcement';
import { hasModuleAccess } from '@erpx/platform-catalogue/module-access';
import { hasPermission } from '@erpx/platform-contracts/permissions';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';

/**
 * Strict owner transport for the mounted native Talent executive
 * evidence-search and metric-row routes on the evidence router. The axum
 * owner executes the owner-authored statements (and the enforced-mode
 * metric gate witnesses) and returns complete rows; this bridge emits
 * no SQL, accepts no SQL and keeps no TypeScript fallback. The
 * enforcement mode stays an environment fact read here and carried as a
 * header, exactly as the retired plan gate read it. Missing
 * configuration or any failed configured request fails closed with the
 * retained `NATIVE_TALENT_READ_UNAVAILABLE` code.
 */
type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId: string }>;
type Configuration = Readonly<{
  privateBaseUrl: string;
  timeoutMs: number;
  holdings: readonly Holding[];
}>;

const reserved = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const unavailable = (): never => {
  throw new ApiError(503, 'NATIVE_TALENT_READ_UNAVAILABLE', 'The native Talent read service is unavailable.');
};
const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const row = (value: unknown): value is Record<string, unknown> => record(value);

function configuration(actor: WorkContext): { config: Configuration; host: string } {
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
  return { config: { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs, holdings }, host };
}

type ExecRange = Readonly<{ from: number; toExclusive: number }>;

async function post(
  actor: WorkContext,
  path: string,
  body: Record<string, unknown>,
): Promise<Record<string, unknown>> {
  const { config, host } = configuration(actor);
  const holding = config.holdings.find(
    (item) => item.holdingSlug === actor.holdingSlug && item.holdingId === actor.holdingId,
  )!;
  const mode = await talentPackageEnforcementMode();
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
  let response: Response;
  try {
    response = await nativeRequest(
      new URL(path, config.privateBaseUrl),
      { method: 'POST', headers, body: JSON.stringify(body) },
      config.timeoutMs,
    );
  } catch {
    return unavailable();
  }
  const payload = (await response.json().catch(() => null)) as
    | { data?: unknown; error?: { code?: string; message?: string } }
    | null;
  if (!response.ok)
    throw new ApiError(
      response.status,
      typeof payload?.error?.code === 'string' && payload.error.code ? payload.error.code : 'NATIVE_TALENT_READ_UNAVAILABLE',
      typeof payload?.error?.message === 'string' && payload.error.message ? payload.error.message : 'The native Talent read service is unavailable.',
    );
  const data = payload?.data;
  if (!record(data)) return unavailable();
  return data;
}

/** Bounded evidence list rows from the mounted native search route. */
export async function nativeTalentEvidenceSearch(
  actor: WorkContext,
  input: Readonly<{
    metric: string;
    query?: string;
    cursor?: unknown;
    range?: ExecRange;
    limit: number;
  }>,
): Promise<Record<string, unknown>[]> {
  const body: Record<string, unknown> = { limit: input.limit };
  if (input.query) body.query = input.query;
  if (input.cursor !== undefined && input.cursor !== null) body.cursor = input.cursor;
  if (input.range) {
    body.from = input.range.from;
    body.toExclusive = input.range.toExclusive;
  }
  const data = await post(
    actor,
    `/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/talent/executive-evidence/${encodeURIComponent(input.metric)}/search`,
    body,
  );
  if (!Array.isArray(data.rows) || !data.rows.every(row)) return unavailable();
  return data.rows;
}

/** Metric rows plus the retired plan identity (`kind` and positional
 * `values`) the retained drilldown consumer forwards unchanged. */
export async function nativeTalentMetricRows(
  actor: WorkContext,
  input: Readonly<{ metric: string; breakdown: string; range?: ExecRange }>,
): Promise<{ rows: Record<string, unknown>[]; kind: string; values: unknown[] }> {
  const body: Record<string, unknown> = { breakdown: input.breakdown };
  if (input.range) {
    body.from = input.range.from;
    body.toExclusive = input.range.toExclusive;
  }
  const data = await post(
    actor,
    `/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/talent/executive-metrics/${encodeURIComponent(input.metric)}`,
    body,
  );
  if (!Array.isArray(data.rows) || !data.rows.every(row) ||
      typeof data.kind !== 'string' || !Array.isArray(data.values))
    return unavailable();
  return { rows: data.rows, kind: data.kind, values: data.values };
}
