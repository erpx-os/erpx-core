import 'server-only';
import { headers } from 'next/headers';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { PackageObligationInput } from '@erpx/commercial-server/adapters/package-obligations';
import type { PackageObligationObservation } from '@erpx/commercial-server/domain/package-obligations';

/**
 * Native HTTP client for the Planning package-obligations read, replacing the
 * retained TS planning reader. The mounted owner route
 * (`POST /api/v1/holdings/{slug}/planning/package-obligations`) owns the
 * session, transaction and source locks; this bridge only transports the
 * closed scope and validates the exact report envelope. Failures keep the
 * exact native/TS error codes via ApiError mapping.
 */
type Holding = Readonly<{
  companyId: string;
  host: string;
  holdingSlug: string;
  origin: string;
}>;
type Configuration = Readonly<{
  privateBaseUrl: string;
  timeoutMs: number;
  holdings: readonly Holding[];
}>;

const ENV = 'ERPX_NATIVE_PLANNING_PACKAGE_OBLIGATIONS_CONFIG';
const reserved = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const contextHeaders = [
  'x-erpx-context-assignment',
  'x-erpx-context-revision',
  'x-erpx-context-assignment-version',
  'x-erpx-workspace-branch',
  'x-erpx-workspace-department',
] as const;

const unavailable = (): ApiError =>
  new ApiError(503, 'NATIVE_PLANNING_PACKAGE_OBLIGATIONS_UNAVAILABLE', 'The native Planning obligations service is unavailable.');
const invalidConfiguration = (): ApiError =>
  new ApiError(503, 'NATIVE_PLANNING_PACKAGE_OBLIGATIONS_CONFIGURATION_INVALID', 'Planning obligations transport is misconfigured.');

function configuration(): Configuration {
  const raw = process.env[ENV];
  if (raw === undefined) throw unavailable();
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    throw invalidConfiguration();
  }
  if (value === null || typeof value !== 'object' || Array.isArray(value)) throw invalidConfiguration();
  const config = value as Record<string, unknown>;
  if (
    typeof config.privateBaseUrl !== 'string' ||
    !Number.isSafeInteger(config.timeoutMs) ||
    (config.timeoutMs as number) < 250 ||
    (config.timeoutMs as number) > 30_000 ||
    !Array.isArray(config.holdings) ||
    config.holdings.length < 1 ||
    config.holdings.length > 64
  )
    throw invalidConfiguration();
  let base: URL;
  try {
    base = new URL(config.privateBaseUrl);
  } catch {
    throw invalidConfiguration();
  }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' ||
    !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    !base.port ||
    reserved.has(port) ||
    (port >= 3200 && port <= 3299) ||
    base.username ||
    base.password ||
    config.privateBaseUrl !== base.origin
  )
    throw invalidConfiguration();
  const holdings: Holding[] = [];
  const companies = new Set<string>();
  for (const item of config.holdings as unknown[]) {
    if (item === null || typeof item !== 'object' || Array.isArray(item)) throw invalidConfiguration();
    const holding = item as Record<string, unknown>;
    if (
      typeof holding.companyId !== 'string' ||
      holding.companyId.length === 0 ||
      holding.companyId.length > 200 ||
      typeof holding.host !== 'string' ||
      holding.host.length === 0 ||
      /[\s/?#@]/.test(holding.host) ||
      typeof holding.holdingSlug !== 'string' ||
      !/^[a-z0-9_-]{1,128}$/.test(holding.holdingSlug) ||
      typeof holding.origin !== 'string' ||
      companies.has(holding.companyId)
    )
      throw invalidConfiguration();
    let origin: URL;
    try {
      origin = new URL(holding.origin);
    } catch {
      throw invalidConfiguration();
    }
    if (
      origin.protocol !== 'https:' ||
      holding.origin !== origin.origin ||
      origin.username ||
      origin.password ||
      origin.host !== holding.host
    )
      throw invalidConfiguration();
    companies.add(holding.companyId);
    holdings.push({
      companyId: holding.companyId,
      host: holding.host,
      holdingSlug: holding.holdingSlug,
      origin: holding.origin,
    });
  }
  return { privateBaseUrl: base.origin, timeoutMs: config.timeoutMs as number, holdings };
}

/** Exact retained TS scope gate (`manufacturingPlanningPackageObligations`). */
function requireScope(input: PackageObligationInput & { moduleId: string }): void {
  if (
    input.moduleId !== 'planning' ||
    !['manufacturing', 'manufacturing-mrp'].includes(input.packageId) ||
    input.packageVersion !== 1 ||
    !Number.isSafeInteger(input.now) ||
    input.now < 0
  )
    throw new Error('MANUFACTURING_PLANNING_PACKAGE_OBLIGATION_SCOPE_REQUIRED');
}

export async function nativePlanningPackageObligations(
  input: PackageObligationInput & { moduleId: string },
): Promise<PackageObligationObservation> {
  requireScope(input);
  const config = configuration();
  const target = config.holdings.find((holding) => holding.companyId === input.companyId);
  if (!target) throw unavailable();
  const outgoing = new Headers({ accept: 'application/json', 'content-type': 'application/json' });
  let incoming: Awaited<ReturnType<typeof headers>> | null = null;
  try {
    incoming = await headers();
  } catch {
    incoming = null;
  }
  const cookie = incoming?.get('cookie');
  if (cookie) outgoing.set('cookie', cookie);
  for (const name of contextHeaders) {
    const value = incoming?.get(name);
    if (value) outgoing.set(name, value);
  }
  outgoing.set('host', target.host);
  outgoing.set('x-erpx-context-company', input.companyId);
  let response: Response;
  try {
    response = await fetch(
      `${config.privateBaseUrl}/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/planning/package-obligations`,
      {
        method: 'POST',
        headers: outgoing,
        body: JSON.stringify({
          packageId: input.packageId,
          packageVersion: input.packageVersion,
          now: input.now,
          moduleId: input.moduleId,
        }),
        cache: 'no-store',
        signal: AbortSignal.timeout(config.timeoutMs),
      },
    );
  } catch {
    throw unavailable();
  }
  const payload = (await response.json().catch(() => null)) as
    | { data?: unknown; error?: { code?: string; message?: string } }
    | null;
  if (!response.ok)
    throw new ApiError(
      response.status,
      payload?.error?.code ?? 'NATIVE_PLANNING_PACKAGE_OBLIGATIONS_FAILED',
      payload?.error?.message ?? 'The Planning obligations request failed.',
    );
  const data = payload?.data;
  if (
    data === null ||
    typeof data !== 'object' ||
    Array.isArray(data) ||
    (data as Record<string, unknown>).companyId !== input.companyId ||
    (data as Record<string, unknown>).packageId !== input.packageId ||
    (data as Record<string, unknown>).moduleId !== 'planning' ||
    (data as Record<string, unknown>).observedAt !== input.now ||
    typeof (data as Record<string, unknown>).revision !== 'string' ||
    !/^[0-9a-f]{64}$/.test((data as Record<string, unknown>).revision as string) ||
    !Number.isSafeInteger((data as Record<string, unknown>).outstanding) ||
    ((data as Record<string, unknown>).outstanding as number) < 0
  )
    throw new ApiError(502, 'NATIVE_PLANNING_PACKAGE_OBLIGATIONS_RESPONSE_INVALID', 'The native Planning obligations report was invalid.');
  return data as PackageObligationObservation;
}
