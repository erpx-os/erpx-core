import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { GpoRule, GpoRulesOverview } from '@erpx/organization-ui/lib/gpo-rules';
import type { EffectiveRuleRow, GpoRuleRow } from '@erpx/identity-access-server/public/gpo-contract';

type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId: string }>;
type Configuration = Readonly<{
  base: URL;
  holdings: ReadonlyMap<string, Holding>;
  timeout: number;
}>;

const CONTEXT_HEADERS = [
  'cookie',
  'origin',
  'x-erpx-context-company',
  'x-erpx-context-assignment',
  'x-erpx-context-revision',
  'x-erpx-context-assignment-version',
  'x-erpx-workspace-branch',
  'x-erpx-workspace-department',
] as const;

const COMMANDS = new Set([
  'preview',
  'publish',
  'unmap-preview',
  'unmap',
  'retry',
  'retry-config',
  'not-required',
]);

const RESERVED_PORTS = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configurationInvalid(): ApiError {
  return new ApiError(
    503,
    'NATIVE_POSITION_GPO_CONFIGURATION_INVALID',
    'Position GPO transport is misconfigured.',
  );
}

function unavailable(): ApiError {
  return new ApiError(
    503,
    'NATIVE_POSITION_GPO_UNAVAILABLE',
    'The native Position GPO service is unavailable.',
  );
}

function configuration(): Configuration {
  const raw = process.env.ERPX_NATIVE_IDENTITY_ACCESS_CONFIG;
  if (raw === undefined) throw unavailable();
  let value: {
    privateBaseUrl?: unknown;
    holdings?: unknown;
    timeoutMs?: unknown;
  };
  try {
    value = JSON.parse(raw) as typeof value;
  } catch {
    throw configurationInvalid();
  }
  let base: URL;
  try {
    base = new URL(String(value.privateBaseUrl));
  } catch {
    throw configurationInvalid();
  }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' ||
    !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    !base.port ||
    RESERVED_PORTS.has(port) ||
    (port >= 3200 && port <= 3299) ||
    base.username ||
    base.password ||
    value.privateBaseUrl !== base.origin ||
    !Number.isInteger(value.timeoutMs) ||
    (value.timeoutMs as number) < 250 ||
    (value.timeoutMs as number) > 30_000 ||
    !Array.isArray(value.holdings) ||
    value.holdings.length < 1 ||
    value.holdings.length > 64
  )
    throw configurationInvalid();
  const holdings = new Map<string, Holding>();
  for (const item of value.holdings as unknown[]) {
    if (!item || typeof item !== 'object') throw configurationInvalid();
    const holding = item as Holding;
    let origin: URL;
    try {
      origin = new URL(holding.origin);
    } catch {
      throw configurationInvalid();
    }
    if (
      origin.protocol !== 'https:' ||
      holding.origin !== origin.origin ||
      origin.username ||
      origin.password ||
      typeof holding.holdingId !== 'string' ||
      !/^[A-Za-z0-9_.:-]{1,200}$/.test(holding.holdingId) ||
      typeof holding.holdingSlug !== 'string' ||
      !/^[a-z0-9_-]{1,128}$/.test(holding.holdingSlug) ||
      holdings.has(origin.host)
    )
      throw configurationInvalid();
    holdings.set(origin.host, holding);
  }
  return { base, holdings, timeout: value.timeoutMs as number };
}

function holdingFor(
  source: Headers,
  holdingSlug: string,
  configuration: Configuration,
): Holding {
  const origin = source.get('origin');
  let host = source.get('host')?.split(':')[0];
  if (!host && origin) {
    try {
      host = new URL(origin).host.split(':')[0];
    } catch {
      throw unavailable();
    }
  }
  const holding = host ? configuration.holdings.get(host) : undefined;
  if (!holding || holding.holdingSlug !== holdingSlug)
    throw new ApiError(403, 'NATIVE_POSITION_GPO_AUTHORITY_INVALID', 'Use the registered Holding host.');
  return holding;
}

function holdingById(holdingId: string, configuration: Configuration): Holding {
  for (const holding of configuration.holdings.values())
    if (holding.holdingId === holdingId) return holding;
  throw unavailable();
}

function requestHeaders(source: Headers, holding: Holding, idempotencyKey?: string): Headers {
  const headers = new Headers({
    host: new URL(holding.origin).host,
    accept: 'application/json',
  });
  for (const name of CONTEXT_HEADERS) {
    const value = source.get(name);
    if (value) headers.set(name, value);
  }
  // Node fetch cannot set Host, so Holding routes identify their target
  // through Origin (the test proxy rewrites the loopback Host from it, and
  // the PDA boundary resolves the Holding audience from it). A direct
  // programmatic call has no incoming Origin to copy; without this fallback
  // the request reaches the PDA on the loopback Host and the boundary
  // answers a plain 404 before the router runs.
  if (!headers.has('origin')) headers.set('origin', holding.origin);
  if (idempotencyKey) {
    headers.set('content-type', 'application/json');
    headers.set('idempotency-key', idempotencyKey);
  }
  return headers;
}

async function requestHolding(
  source: Headers,
  holding: Holding,
  path: string,
  method: 'GET' | 'POST',
  body?: unknown,
  key?: string,
): Promise<unknown> {
  const config = configuration();
  let response: Response;
  try {
    response = await fetch(
      `${config.base.origin}/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/technology/position-gpo${path}`,
      {
        method,
        headers: requestHeaders(source, holding, key),
        body: body === undefined ? undefined : JSON.stringify(body),
        cache: 'no-store',
        signal: AbortSignal.timeout(config.timeout),
      },
    );
  } catch {
    throw unavailable();
  }
  return payload(response);
}

async function payload(response: Response): Promise<unknown> {
  const value = (await response.json().catch(() => null)) as
    | { data?: unknown; error?: { code?: string; message?: string } }
    | null;
  if (!response.ok)
    throw new ApiError(
      response.status,
      value?.error?.code ?? 'NATIVE_POSITION_GPO_FAILED',
      value?.error?.message ?? 'The Position GPO request failed.',
    );
  return value?.data;
}

/** One read: the Position GPO overview for the current Holding request. */
export function nativePositionGpoOverview(
  request: Request,
  holdingSlug: string,
): Promise<unknown> {
  const config = configuration();
  return requestHolding(request.headers, holdingFor(request.headers, holdingSlug, config), '', 'GET');
}

async function requestSystemOverview(companyId: string): Promise<unknown> {
  const config = configuration();
  let response: Response;
  try {
    response = await fetch(
      `${config.base.origin}/api/v1/companies/${encodeURIComponent(companyId)}/technology/position-gpo`,
      {
        method: 'GET',
        headers: {
          accept: 'application/json',
          'x-erpx-context-company': companyId,
        },
        cache: 'no-store',
        signal: AbortSignal.timeout(config.timeout),
      },
    );
  } catch {
    throw unavailable();
  }
  return payload(response);
}

/**
 * System overview read for programmatic callers outside a Next request scope
 * (jobs drain, direct server calls): there is no session cookie to forward,
 * so the Holding route can only fail 401. The caller has already authorized
 * the actor; read through the loopback-only Company-keyed system route
 * instead (the native-notification-statement fallback pattern). The native
 * side returns `canManage: false` on this route.
 */
export async function nativePositionGpoOverviewSystem(companyId: string): Promise<unknown> {
  return requestSystemOverview(companyId);
}

/** Server-side transport by the selected Holding identity (no browser slug). */
export function nativePositionGpoOverviewForHolding(
  source: Headers,
  holdingId: string,
): Promise<unknown> {
  return requestHolding(source, holdingById(holdingId, configuration()), '', 'GET');
}

/** One reviewed command: preview, publish, unmap, retry, retry-config or not-required. */
export async function nativePositionGpoCommand(
  request: Request,
  holdingSlug: string,
  operation: string,
  body: unknown,
  key: string,
): Promise<unknown> {
  if (!COMMANDS.has(operation))
    throw new ApiError(404, 'NOT_FOUND', 'Position GPO operation not found.');
  const config = configuration();
  return requestHolding(
    request.headers,
    holdingFor(request.headers, holdingSlug, config),
    `/${operation}`,
    'POST',
    body,
    key,
  );
}

/** Project the native overview into the owner's read ports. */
export async function nativeGpoRules(
  source: Headers,
  holdingId: string,
  companyId: string,
): Promise<GpoRuleRow[]> {
  const data = (await nativePositionGpoOverviewForHolding(source, holdingId)) as GpoRulesOverview;
  return data.rules.map(rule => projectRule(rule, companyId));
}

/** System-route variant of `nativeGpoRules` (no browser session). */
export async function nativeGpoRulesSystem(companyId: string): Promise<GpoRuleRow[]> {
  const data = (await requestSystemOverview(companyId)) as GpoRulesOverview;
  return data.rules.map(rule => projectRule(rule, companyId));
}

/** System-route variant of `nativeEffectiveGpoRules` (no browser session). */
export async function nativeEffectiveGpoRulesSystem(companyId: string): Promise<EffectiveRuleRow[]> {
  const data = (await requestSystemOverview(companyId)) as GpoRulesOverview;
  return Object.entries(data.effectiveByPosition).flatMap(([positionId, rules]) =>
    rules.map(rule => ({ ...projectRule(rule, companyId), position_id: positionId })),
  );
}

/** Project the native effective view into the owner's read ports. */
export async function nativeEffectiveGpoRules(
  source: Headers,
  holdingId: string,
  companyId: string,
): Promise<EffectiveRuleRow[]> {
  const data = (await nativePositionGpoOverviewForHolding(source, holdingId)) as GpoRulesOverview;
  return Object.entries(data.effectiveByPosition).flatMap(([positionId, rules]) =>
    rules.map(rule => ({ ...projectRule(rule, companyId), position_id: positionId })),
  );
}

function projectRule(rule: GpoRule, companyId: string): GpoRuleRow {
  return {
    id: rule.id,
    company_id: companyId,
    target_kind: rule.target.kind,
    target_id: rule.target.id,
    target_name: rule.targetName,
    version: rule.version,
    revision: rule.revision,
    connection_id: rule.connectionId,
    gpo_id: rule.gpoId,
    user_filter_group_id: rule.userFilterGroupId,
    computer_target_ou_id: rule.computerTargetOuId,
    active: rule.active,
    directory_config_status: rule.directoryStatus,
    directory_config_error: rule.directoryError,
    legacy_position_id: rule.legacyPositionId,
  };
}
