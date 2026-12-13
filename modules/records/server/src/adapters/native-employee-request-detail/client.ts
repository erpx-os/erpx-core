import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';

/**
 * Strict private transport for the typed native employee-request detail
 * variant. Rust computes `includeEvidence` and the `uploadPolicy` projection;
 * this bridge emits no SQL, accepts no SQL from a caller and fails closed when
 * the native owner is unavailable or its payload is malformed. No TS fallback.
 *
 * The detail surface remains session/authorization-gated: a caller supplies a
 * normal WorkContext and cookie. Removing that gate is a separate owner change.
 */
type Holding = Readonly<{
  origin: string;
  holdingSlug: string;
  holdingId: string;
  companyId: string;
}>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;

type NativeUploadPolicy = Readonly<{
  canEdit: boolean;
  canWork: boolean;
  canReply: boolean;
  allowedPurpose: 'request_evidence' | 'fulfillment';
  allowedPurposes: readonly ('request_evidence' | 'it_request_evidence' | 'fulfillment')[];
}>;

export type NativeEmployeeRequestDetailVariant = Readonly<{
  request: Readonly<{ id: string; version: number; state: string; [field: string]: unknown }>;
  actions: readonly string[];
  relationship: Readonly<{ own: boolean; assigned: boolean; approval: boolean; team: boolean }>;
  uploadPolicy?: NativeUploadPolicy;
  [field: string]: unknown;
}>;

type DetailVariantOptions = Readonly<{
  includeEvidence?: boolean;
  uploadPolicy?: boolean;
}>;

const ENV = 'ERPX_NATIVE_RECORDS_CONFIG';
const RESERVED_PORTS = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const MAX_SAFE_INTEGER = 9_007_199_254_740_991;

const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const identifier = (value: unknown): value is string =>
  typeof value === 'string' && value.length > 0 && new TextEncoder().encode(value).length <= 200;

const unavailable = (): never => {
  throw new ApiError(
    503,
    'RECORDS_NATIVE_REQUEST_UNAVAILABLE',
    'The native employee-request service is unavailable.',
  );
};
const rejected = (code: string): never =>
  unavailable();
const bool = (value: unknown): boolean => {
  if (typeof value !== 'boolean') return rejected('RECORDS_NATIVE_REQUEST_RESPONSE_INVALID');
  return value;
};
const bigint = (value: unknown): number => {
  if (typeof value !== 'number' || !Number.isSafeInteger(value))
    return rejected('RECORDS_NATIVE_REQUEST_RESPONSE_INVALID');
  if (Math.abs(value) > MAX_SAFE_INTEGER)
    throw new ApiError(503, 'DATABASE_NUMBER_OUT_OF_RANGE', 'The request could not be completed.');
  return value;
};

function configuration(): Settings {
  const raw = process.env[ENV];
  if (!raw) return unavailable();
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return unavailable();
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
    RESERVED_PORTS.has(port) ||
    (port >= 3200 && port <= 3299) ||
    base.username ||
    base.password ||
    base.origin !== value.privateBaseUrl
  )
    return unavailable();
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
      return unavailable();
    let origin: URL;
    try {
      origin = new URL(item.origin);
    } catch {
      return unavailable();
    }
    if (
      origin.protocol !== 'https:' ||
      origin.origin !== item.origin ||
      origin.username ||
      origin.password
    )
      return unavailable();
    const key = `${item.holdingId}\u0000${item.companyId}`;
    if (seen.has(key)) return unavailable();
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

function selected(config: Settings, actor: WorkContext): Holding {
  const holding = config.holdings.find(
    (item) => item.holdingSlug === actor.holdingSlug && item.holdingId === actor.holdingId,
  );
  if (!holding || !actor.authority || !actor.iam)
    return unavailable();
  return holding;
}

function requestHeaders(actor: WorkContext, holding: Holding, cookie: string | null): Record<string, string> {
  const headers: Record<string, string> = {
    host: new URL(holding.origin).host,
    origin: holding.origin,
    accept: 'application/json',
    'content-type': 'application/json',
    'cache-control': 'no-cache',
    'x-erpx-context-company': actor.companyId,
    'x-erpx-context-assignment': actor.assignmentId,
    'x-erpx-context-revision': String(actor.authority!.revision),
    'x-erpx-context-assignment-version': String(actor.authority!.assignmentVersion),
  };
  if (cookie) headers.cookie = cookie;
  if (actor.scope.kind === 'branch') headers['x-erpx-workspace-branch'] = actor.scope.branchSlug;
  if (actor.scope.kind === 'department') {
    if (actor.scope.branchSlug) headers['x-erpx-workspace-branch'] = actor.scope.branchSlug;
    headers['x-erpx-workspace-department'] = actor.scope.departmentSlug;
  }
  return headers;
}

function uploadPolicy(value: unknown): NativeUploadPolicy {
  if (!record(value)) return rejected('RECORDS_NATIVE_REQUEST_RESPONSE_INVALID');
  const purpose = value.allowedPurpose;
  if (purpose !== 'request_evidence' && purpose !== 'fulfillment')
    return rejected('RECORDS_NATIVE_REQUEST_RESPONSE_INVALID');
  if (!Array.isArray(value.allowedPurposes))
    return rejected('RECORDS_NATIVE_REQUEST_RESPONSE_INVALID');
  const allowed = ['request_evidence', 'it_request_evidence', 'fulfillment'] as const;
  if (
    !value.allowedPurposes.every((item) =>
      allowed.includes(item as (typeof allowed)[number]),
    )
  )
    return rejected('RECORDS_NATIVE_REQUEST_RESPONSE_INVALID');
  return {
    canEdit: bool(value.canEdit),
    canWork: bool(value.canWork),
    canReply: bool(value.canReply),
    allowedPurpose: purpose,
    allowedPurposes: value.allowedPurposes as NativeUploadPolicy['allowedPurposes'],
  };
}

function detail(value: unknown, expectPolicy: boolean): NativeEmployeeRequestDetailVariant {
  if (!record(value)) return rejected('RECORDS_NATIVE_REQUEST_RESPONSE_INVALID');
  if (!record(value.request) || !identifier(value.request.id))
    return rejected('RECORDS_NATIVE_REQUEST_RESPONSE_INVALID');
  bigint(value.request.version);
  if (typeof value.request.state !== 'string')
    return rejected('RECORDS_NATIVE_REQUEST_RESPONSE_INVALID');
  if (!Array.isArray(value.actions) || !value.actions.every((item) => typeof item === 'string'))
    return rejected('RECORDS_NATIVE_REQUEST_RESPONSE_INVALID');
  if (!record(value.relationship))
    return rejected('RECORDS_NATIVE_REQUEST_RESPONSE_INVALID');
  for (const key of ['own', 'assigned', 'approval', 'team'] as const)
    bool(value.relationship[key]);
  const result = value as unknown as NativeEmployeeRequestDetailVariant;
  return expectPolicy
    ? { ...result, uploadPolicy: uploadPolicy(value.uploadPolicy) }
    : result;
}

/** Read one typed native detail with explicit evidence/upload-policy options. */
export async function nativeEmployeeRequestDetailVariant(
  actor: WorkContext,
  id: string,
  cookie: string | null,
  options: DetailVariantOptions = {},
): Promise<NativeEmployeeRequestDetailVariant> {
  if (!identifier(id)) return unavailable();
  const config = configuration();
  const holding = selected(config, actor);
  const includeEvidence = options.includeEvidence !== false;
  const withUploadPolicy = options.uploadPolicy === true;
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/requests/${encodeURIComponent(id)}/detail`,
    config.privateBaseUrl,
  );
  let response: Response;
  try {
    response = await fetch(url, {
      method: 'POST',
      headers: requestHeaders(actor, holding, cookie),
      body: JSON.stringify({ includeEvidence, uploadPolicy: withUploadPolicy }),
      cache: 'no-store',
      redirect: 'error',
      signal: AbortSignal.timeout(config.timeoutMs),
    });
  } catch {
    return unavailable();
  }
  if (response.status !== 200) {
    void response.body?.cancel().catch(() => undefined);
    const payload = await response.json().catch((): unknown => null);
    const error = record(payload) && record(payload.error) ? payload.error : undefined;
    if (response.status >= 400 && response.status < 500)
      throw new ApiError(
        response.status,
        typeof error?.code === 'string' ? error.code : 'REQUEST_INVALID',
        typeof error?.message === 'string' ? error.message : 'The request was rejected.',
      );
    return unavailable();
  }
  const payload = await response.json().catch((): unknown => null);
  if (!record(payload) || !record(payload.data))
    return unavailable();
  return detail(payload.data, withUploadPolicy);
}
