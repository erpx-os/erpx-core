import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';

/**
 * Strict server-side client for native employee-request actions. No SQL,
 * no TypeScript fallback: a missing transport or invalid reply fails closed.
 */
type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId: string; companyId: string }>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;
type Receipt = Readonly<{ id: string; version: number; state: string }>;

const unavailable = (): never => {
  throw new ApiError(
    503,
    'RECORDS_NATIVE_REQUEST_UNAVAILABLE',
    'The native employee-request service is unavailable.',
  );
};
const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const identifier = (value: unknown): value is string =>
  typeof value === 'string' && value.length > 0 && new TextEncoder().encode(value).length <= 200;
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_RECORDS_CONFIG;
  if (!raw) return unavailable();
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return unavailable();
  }
  if (!record(value) || typeof value.privateBaseUrl !== 'string' || !Array.isArray(value.holdings))
    return unavailable();
  const timeoutMs = value.timeoutMs;
  if (typeof timeoutMs !== 'number' || !Number.isSafeInteger(timeoutMs) || timeoutMs < 250 || timeoutMs > 30000)
    return unavailable();
  let base: URL;
  try {
    base = new URL(value.privateBaseUrl);
  } catch {
    return unavailable();
  }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' ||
    !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    !base.port ||
    reservedPorts.has(port) ||
    (port >= 3200 && port <= 3299) ||
    base.username ||
    base.password ||
    value.privateBaseUrl !== base.origin
  )
    return unavailable();
  const holdings = value.holdings.map((item: unknown) => {
    if (!record(item) || typeof item.origin !== 'string' || typeof item.holdingSlug !== 'string' || typeof item.holdingId !== 'string' || typeof item.companyId !== 'string')
      return unavailable();
    let origin: URL;
    try {
      origin = new URL(item.origin);
    } catch {
      return unavailable();
    }
    if (origin.protocol !== 'https:' || item.origin !== origin.origin || origin.username || origin.password || !identifier(item.companyId) || !/^[a-z0-9_-]+$/.test(item.holdingSlug))
      return unavailable();
    return { origin: item.origin, holdingSlug: item.holdingSlug, holdingId: item.holdingId, companyId: item.companyId };
  });
  if (holdings.length < 1 || holdings.length > 64) return unavailable();
  return { privateBaseUrl: value.privateBaseUrl, holdings, timeoutMs };
}

function receipt(value: unknown): Receipt {
  if (!record(value) || !record(value.data)) return unavailable();
  const data = value.data;
  if (!identifier(data.id) || !Number.isSafeInteger(data.version) || Number(data.version) < 1 || typeof data.state !== 'string')
    return unavailable();
  return { id: data.id, version: Number(data.version), state: data.state };
}

/** Retained transport extracted from native-employee-request-http.ts (Save deleted with W1 route).
 *  Actions the Rust Records slice owns; approval/routing actions stay retained. */

type ActInput = Readonly<{
  action: string;
  expectedVersion: number;
  note?: string;
  assetReference?: string;
  assigneeUserId?: string | null;
  teamId?: string | null;
  purchaseOrderId?: string | null;
  override?: boolean;
  approverUserId?: string | null;
  /** File sets bound by the native submit/resolve owner when supplied. */
  attachmentSetIds?: readonly string[];
}>;

/** Apply one simple employee-request action in its owner Axum route. */
export async function nativeEmployeeRequestAct(
  actor: WorkContext,
  id: string,
  input: ActInput,
  key: string,
  cookie: string | null,
): Promise<Receipt> {
  const config = configuration();
  const holding = config.holdings.find(item => item.holdingSlug === actor.holdingSlug && item.holdingId === actor.holdingId);
  if (!holding || !actor.authority || !actor.iam || !identifier(id)) return unavailable();
  if (!/^[A-Za-z0-9:_.-]{8,180}$/.test(key)) return unavailable();
  const headers: Record<string, string> = {
    host: new URL(holding.origin).host,
    origin: holding.origin,
    accept: 'application/json',
    'content-type': 'application/json',
    'cache-control': 'no-cache',
    'idempotency-key': key,
    'x-erpx-context-company': actor.companyId,
    'x-erpx-context-assignment': actor.assignmentId,
    'x-erpx-context-revision': String(actor.authority.revision),
    'x-erpx-context-assignment-version': String(actor.authority.assignmentVersion),
  };
  if (cookie) headers.cookie = cookie;
  if (actor.scope.kind === 'branch') headers['x-erpx-workspace-branch'] = actor.scope.branchSlug;
  if (actor.scope.kind === 'department') {
    if (actor.scope.branchSlug) headers['x-erpx-workspace-branch'] = actor.scope.branchSlug;
    headers['x-erpx-workspace-department'] = actor.scope.departmentSlug;
  }
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/requests/${encodeURIComponent(id)}/actions`,
    config.privateBaseUrl,
  );
  let response: Response;
  try {
    response = await fetch(url, {
      method: 'POST',
      headers,
      body: JSON.stringify({
        action: input.action,
        expectedVersion: input.expectedVersion,
        note: input.note ?? '',
        assetReference: input.assetReference ?? '',
        assigneeUserId: input.assigneeUserId ?? null,
        teamId: input.teamId ?? null,
        purchaseOrderId: input.purchaseOrderId ?? null,
        override: input.override ?? false,
        approverUserId: input.approverUserId ?? null,
        ...(input.attachmentSetIds === undefined
          ? {}
          : { attachmentSetIds: [...input.attachmentSetIds] }),
      }),
      redirect: 'error',
      cache: 'no-store',
      signal: AbortSignal.timeout(config.timeoutMs),
    });
  } catch {
    return unavailable();
  }
  if (response.status !== 200 || response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json') {
    if (response.status >= 400 && response.status < 500) {
      const payload: unknown = await response.json().catch(() => null);
      const error = record(payload) && record(payload.error) ? payload.error : undefined;
      throw new ApiError(
        response.status,
        typeof error?.code === 'string' ? error.code : 'REQUEST_ACTION_INVALID',
        typeof error?.message === 'string' ? error.message : 'The request action was rejected.',
      );
    }
    return unavailable();
  }
  return receipt(await response.json().catch(() => null));
}
