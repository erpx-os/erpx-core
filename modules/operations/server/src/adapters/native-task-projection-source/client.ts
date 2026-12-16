import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';

/**
 * Strict private transport for the native Operations task projection source
 * read. The axum owner executes the statement on its Holding pool and returns
 * the typed owner row; this bridge emits no SQL, accepts no SQL from a caller
 * and fails closed when the native owner is unavailable or its payload is
 * malformed. There is no TypeScript fallback. Transport uses `nativeRequest`
 * (node:http): Node `fetch` forbids overriding `Host`, so a fetch would
 * silently reach the PDA loopback boundary as loopback instead of the exact
 * Holding target.
 */
type Holding = Readonly<{
  origin: string;
  holdingSlug: string;
  holdingId: string;
  companyId: string;
}>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;

/** The owner row shape. Keys stay snake_case so the workflow consumer is unchanged. */
type NativeTaskProjectionSource = Readonly<{
  state: string;
  version: number;
  company_id: string;
  branch_id: string | null;
  department_id: string | null;
}>;

const ENV = 'ERPX_NATIVE_OPERATIONS_READ_CONFIG';
const RESERVED_PORTS = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const identifier = (value: unknown): value is string =>
  typeof value === 'string' && value.length > 0 && new TextEncoder().encode(value).length <= 200;

const unavailable = (
  code = 'OPERATIONS_TASK_PROJECTION_SOURCE_UNAVAILABLE',
  message = 'The native Operations task projection source read service is unavailable.',
): never => {
  throw new ApiError(503, code, message);
};

function configuration(): Settings {
  const raw = process.env[ENV];
  if (!raw) return unavailable('OPERATIONS_TASK_PROJECTION_SOURCE_CONFIGURATION_REQUIRED');
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return unavailable('OPERATIONS_TASK_PROJECTION_SOURCE_CONFIGURATION_INVALID');
  }
  if (
    !record(value) ||
    typeof value.privateBaseUrl !== 'string' ||
    typeof value.timeoutMs !== 'number' ||
    !Number.isSafeInteger(value.timeoutMs) ||
    value.timeoutMs < 250 ||
    value.timeoutMs > 30_000 ||
    !Array.isArray(value.holdings) ||
    value.holdings.length < 1 ||
    value.holdings.length > 64
  )
    return unavailable('OPERATIONS_TASK_PROJECTION_SOURCE_CONFIGURATION_INVALID');
  let base: URL;
  try {
    base = new URL(value.privateBaseUrl);
  } catch {
    return unavailable('OPERATIONS_TASK_PROJECTION_SOURCE_CONFIGURATION_INVALID');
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
    base.origin !== value.privateBaseUrl
  )
    return unavailable('OPERATIONS_TASK_PROJECTION_SOURCE_CONFIGURATION_INVALID');
  const holdings: Holding[] = [];
  const seen = new Set<string>();
  for (const item of value.holdings) {
    if (
      !record(item) ||
      typeof item.origin !== 'string' ||
      typeof item.holdingSlug !== 'string' ||
      !/^[a-z0-9_-]{1,128}$/.test(item.holdingSlug) ||
      !identifier(item.holdingId) ||
      !identifier(item.companyId)
    )
      return unavailable('OPERATIONS_TASK_PROJECTION_SOURCE_CONFIGURATION_INVALID');
    let origin: URL;
    try {
      origin = new URL(item.origin);
    } catch {
      return unavailable('OPERATIONS_TASK_PROJECTION_SOURCE_CONFIGURATION_INVALID');
    }
    if (
      origin.protocol !== 'https:' ||
      origin.origin !== item.origin ||
      origin.username ||
      origin.password
    )
      return unavailable('OPERATIONS_TASK_PROJECTION_SOURCE_CONFIGURATION_INVALID');
    const key = `${item.holdingId}\u0000${item.holdingSlug}`;
    if (seen.has(key)) return unavailable('OPERATIONS_TASK_PROJECTION_SOURCE_CONFIGURATION_INVALID');
    seen.add(key);
    holdings.push({
      origin: origin.origin,
      holdingSlug: item.holdingSlug,
      holdingId: item.holdingId,
      companyId: item.companyId,
    });
  }
  return { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs, holdings };
}

/** Select the exact registered Holding. There is deliberately no first-holding
 *  default: an unresolved Holding fails closed. */
function selectHolding(config: Settings, holdingId: string): Holding {
  const target = config.holdings.find((holding) => holding.holdingId === holdingId);
  if (!target) return unavailable('OPERATIONS_TASK_PROJECTION_SOURCE_HOLDING_UNRESOLVED');
  return target;
}

function projectionSource(value: unknown): NativeTaskProjectionSource {
  if (
    !record(value) ||
    typeof value.state !== 'string' ||
    typeof value.version !== 'number' ||
    !Number.isSafeInteger(value.version) ||
    typeof value.companyId !== 'string' ||
    (value.branchId !== null && typeof value.branchId !== 'string') ||
    (value.departmentId !== null && typeof value.departmentId !== 'string')
  )
    return unavailable('OPERATIONS_TASK_PROJECTION_SOURCE_RESPONSE_INVALID');
  return {
    state: value.state,
    version: value.version,
    company_id: value.companyId,
    branch_id: value.branchId as string | null,
    department_id: value.departmentId as string | null,
  };
}

/** Read one staff-task projection source row from the native Operations owner.
 *  The owner executes the statement; only the bounded task identity and the
 *  Holding routing cross the wire. A missing row is `null`, exactly like the
 *  retired `.first()` read. */
export async function nativeTaskProjectionSource(
  holdingId: string,
  id: string,
): Promise<NativeTaskProjectionSource | null> {
  if (!identifier(holdingId))
    return unavailable('OPERATIONS_TASK_PROJECTION_SOURCE_HOLDING_INVALID');
  if (!identifier(id)) return unavailable('OPERATIONS_TASK_PROJECTION_SOURCE_ID_INVALID');
  const config = configuration();
  const target = selectHolding(config, holdingId);
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/operations/task-projection-source`,
    config.privateBaseUrl,
  );
  let response: Response;
  try {
    response = await nativeRequest(url, {
      method: 'POST',
      headers: {
        host: new URL(target.origin).host,
        origin: target.origin,
        accept: 'application/json',
        'content-type': 'application/json',
        'cache-control': 'no-cache',
      },
      body: JSON.stringify({ id }),
    }, config.timeoutMs);
  } catch {
    return unavailable();
  }
  if (response.status !== 200) {
    const payload = await response.json().catch((): unknown => null);
    const error = record(payload) && record(payload.error) ? payload.error : undefined;
    if (response.status >= 400 && response.status < 500)
      throw new ApiError(
        response.status,
        typeof error?.code === 'string' ? error.code : 'OPERATIONS_TASK_PROJECTION_SOURCE_FAILED',
        typeof error?.message === 'string'
          ? error.message
          : 'The native Operations task projection source read was rejected.',
      );
    return unavailable();
  }
  const payload = await response.json().catch((): unknown => null);
  if (!record(payload) || !('data' in payload)) return unavailable('OPERATIONS_TASK_PROJECTION_SOURCE_RESPONSE_INVALID');
  if (payload.data === null) return null;
  return projectionSource(payload.data);
}
