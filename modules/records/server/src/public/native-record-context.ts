import 'server-only';
import { Agent, request } from 'node:http';
import { Readable } from 'node:stream';

/** Rendering facts from retained page authorization, never a grant. */
type NativeRecordsPageContext = {
  userId: string;
  holdingId: string;
  holdingSlug: string;
  companyId: string;
  branchId: string | null;
  departmentId: string | null;
  branchSlug?: string | null;
  departmentSlug?: string | null;
  assignmentId: string;
  role: string;
  assignmentScope: string;
  modules: readonly string[];
  authority: { revision: number; assignmentVersion: number };
  iam: { permissions: readonly string[] };
};

type NativeRecordContextConfiguration = Readonly<{
  privateBaseUrl: string;
  holdings: readonly Readonly<{ origin: string; holdingSlug: string; holdingId: string }>[];
  timeoutMs: number;
}>;

type Row = Record<string, unknown>;
type Context = Row & { modules: string[]; permissions: string[] };

type NativeRecordField = Readonly<{
  key: string;
  label: string;
  type: string;
  value: string | number | boolean;
  options?: string[];
}>;

type NativeRecordView = Readonly<{
  moduleId: string;
  id: string;
  sectionId: string;
  title: string;
  description: string;
  status: string;
  fields: NativeRecordField[];
  version: number;
  createdBy: string;
  updatedAt: number;
}>;

type NativeRecordHistory = Readonly<{
  from_status: string;
  to_status: string;
  action: 'submit' | 'approve' | 'reject' | 'complete' | 'reopen';
  note: string;
  actor_id: string;
  record_version: number;
  created_at: number;
}>;

type NativeRecordContextTransport = (
  method: 'GET' | 'POST',
  url: URL,
  headers: Headers,
  body: string | undefined,
  signal: AbortSignal,
) => Promise<Response>;

class NativeRecordContextError extends Error {
  readonly code: string;
  readonly status?: number;
  constructor(code: string, status?: number, message?: string) {
    super(message ?? 'The native Records request could not be completed.');
    this.name = 'NativeRecordContextError';
    this.code = code;
    this.status = status;
  }
}

const failure = (code: string, status?: number, message?: string): never => {
  throw new NativeRecordContextError(code, status, message);
};
const record = (value: unknown): value is Row =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const exact = (value: unknown, keys: readonly string[]): value is Row =>
  record(value) &&
  Object.keys(value).length === keys.length &&
  keys.every((key) => Object.hasOwn(value, key));
const text = (value: unknown, maximum = 4096): value is string =>
  typeof value === 'string' && new TextEncoder().encode(value).length <= maximum;
const trimmed = (value: unknown, minimum: number, maximum: number): value is string =>
  text(value, maximum) &&
  [...value].length >= minimum &&
  value.trim() === value &&
  !/[\u0000-\u001f\u007f]/.test(value);
const identifier = (value: unknown): value is string =>
  text(value, 200) && value.length > 0 && !/[\u0000-\u001f\u007f]/.test(value);
const integer = (value: unknown, minimum = 0): value is number =>
  typeof value === 'number' && Number.isSafeInteger(value) && value >= minimum;

const statuses = new Set(['draft', 'in_review', 'approved', 'completed', 'rejected']);
const actions = new Set(['submit', 'approve', 'reject', 'complete', 'reopen']);

const field = (value: unknown): value is NativeRecordField => {
  if (
    !record(value) ||
    !['key', 'label', 'type', 'value'].every((key) => Object.hasOwn(value, key)) ||
    Object.keys(value).some(
      (key) => !['key', 'label', 'type', 'value', 'options'].includes(key),
    )
  )
    return false;
  if (
    !trimmed(value.key, 1, 80) ||
    !trimmed(value.label, 1, 120) ||
    !trimmed(value.type, 1, 30) ||
    !(
      typeof value.value === 'string' ||
      typeof value.value === 'number' ||
      typeof value.value === 'boolean'
    )
  )
    return false;
  if (typeof value.value === 'number' && !Number.isFinite(value.value)) return false;
  if (value.options !== undefined) {
    if (
      !Array.isArray(value.options) ||
      value.options.length > 50 ||
      !value.options.every((option) => trimmed(option, 1, 120))
    )
      return false;
  }
  return true;
};

const history = (value: unknown): value is NativeRecordHistory =>
  exact(value, [
    'from_status',
    'to_status',
    'action',
    'note',
    'actor_id',
    'record_version',
    'created_at',
  ]) &&
  typeof value.from_status === 'string' &&
  statuses.has(value.from_status) &&
  typeof value.to_status === 'string' &&
  statuses.has(value.to_status) &&
  typeof value.action === 'string' &&
  actions.has(value.action) &&
  text(value.note, 1_000) &&
  (typeof value.note === 'string' && !value.note.includes('\u0000')) &&
  trimmed(value.actor_id, 1, 200) &&
  integer(value.record_version, 1) &&
  integer(value.created_at);

function context(value: unknown, actor: NativeRecordsPageContext): Context {
  if (
    !exact(value, [
      'userId',
      'holdingId',
      'companyId',
      'branchId',
      'departmentId',
      'assignmentId',
      'assignmentVersion',
      'revision',
      'role',
      'scopeKind',
      'modules',
      'permissions',
      'expiresAt',
    ])
  )
    return failure('NATIVE_RECORD_CONTEXT_RESPONSE_INVALID');
  const parsed = value as Context;
  if (
    parsed.userId !== actor.userId ||
    parsed.holdingId !== actor.holdingId ||
    parsed.companyId !== actor.companyId ||
    parsed.branchId !== actor.branchId ||
    parsed.departmentId !== actor.departmentId ||
    parsed.assignmentId !== actor.assignmentId ||
    parsed.assignmentVersion !== actor.authority.assignmentVersion ||
    parsed.revision !== actor.authority.revision ||
    parsed.role !== actor.role ||
    parsed.scopeKind !== actor.assignmentScope ||
    !integer(parsed.expiresAt, 1) ||
    !Array.isArray(parsed.modules) ||
    parsed.modules.length > 128 ||
    !parsed.modules.every((item) => identifier(item)) ||
    parsed.modules.length !== actor.modules.length ||
    !parsed.modules.every((item) => actor.modules.includes(item)) ||
    !Array.isArray(parsed.permissions) ||
    parsed.permissions.length > 512 ||
    !parsed.permissions.every((item) => identifier(item)) ||
    parsed.permissions.length !== actor.iam.permissions.length ||
    !parsed.permissions.every((item) => actor.iam.permissions.includes(item))
  )
    return failure('NATIVE_RECORD_CONTEXT_CONTEXT_CHANGED');
  return parsed;
}

const reserved = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configuration(raw: NativeRecordContextConfiguration) {
  let base: URL;
  try {
    base = new URL(raw.privateBaseUrl);
  } catch {
    return failure('NATIVE_RECORD_CONTEXT_CONFIGURATION_INVALID');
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
    raw.privateBaseUrl !== base.origin ||
    !integer(raw.timeoutMs, 250) ||
    raw.timeoutMs > 30_000 ||
    !Array.isArray(raw.holdings) ||
    raw.holdings.length < 1 ||
    raw.holdings.length > 64
  )
    return failure('NATIVE_RECORD_CONTEXT_CONFIGURATION_INVALID');
  const holdings = new Map<string, { holdingId: string; holdingSlug: string }>();
  for (const holding of raw.holdings) {
    let origin: URL;
    try {
      origin = new URL(holding.origin);
    } catch {
      return failure('NATIVE_RECORD_CONTEXT_CONFIGURATION_INVALID');
    }
    if (
      origin.protocol !== 'https:' ||
      holding.origin !== origin.origin ||
      origin.port ||
      origin.username ||
      origin.password ||
      !identifier(holding.holdingId) ||
      !text(holding.holdingSlug, 128) ||
      !/^[a-z0-9_-]+$/.test(holding.holdingSlug) ||
      holdings.has(origin.host)
    )
      return failure('NATIVE_RECORD_CONTEXT_CONFIGURATION_INVALID');
    holdings.set(origin.host, {
      holdingId: holding.holdingId,
      holdingSlug: holding.holdingSlug,
    });
  }
  return { base, holdings, timeout: raw.timeoutMs };
}

async function boundedBytes(response: Response, limit: number): Promise<Uint8Array> {
  if (!response.body) return new Uint8Array();
  const reader = response.body.getReader();
  const chunks: Uint8Array[] = [];
  let bytes = 0;
  try {
    for (;;) {
      const next = await reader.read();
      if (next.done) break;
      bytes += next.value.byteLength;
      if (bytes > limit) {
        await reader.cancel();
        return failure('NATIVE_RECORD_CONTEXT_RESPONSE_LIMIT');
      }
      chunks.push(next.value);
    }
  } finally {
    reader.releaseLock();
  }
  const data = new Uint8Array(bytes);
  let offset = 0;
  for (const chunk of chunks) {
    data.set(chunk, offset);
    offset += chunk.length;
  }
  return data;
}

async function boundedJson(response: Response): Promise<unknown> {
  if (response.redirected) {
    void response.body?.cancel().catch(() => undefined);
    return failure('NATIVE_RECORD_CONTEXT_UNAVAILABLE', response.status);
  }
  const contentType = response.headers.get('content-type')?.split(';')[0]?.trim();
  if (response.status !== 200) {
    const body = await boundedBytes(response, 64 * 1024);
    let code: string | undefined;
    let message: string | undefined;
    if (contentType === 'application/json') {
      try {
        const value: unknown = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(body));
        if (record(value) && record(value.error)) {
          if (text(value.error.code, 200)) code = value.error.code;
          if (text(value.error.message, 2000)) message = value.error.message;
        }
      } catch {
        // A malformed owner error keeps the bounded transport failure.
      }
    }
    return failure(code ?? 'NATIVE_RECORD_CONTEXT_UNAVAILABLE', response.status, message);
  }
  if (contentType !== 'application/json') {
    void response.body?.cancel().catch(() => undefined);
    return failure('NATIVE_RECORD_CONTEXT_RESPONSE_INVALID');
  }
  const data = await boundedBytes(response, 2 * 1024 * 1024);
  try {
    return JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(data));
  } catch {
    return failure('NATIVE_RECORD_CONTEXT_RESPONSE_INVALID');
  }
}

function parseRecordContextConfiguration(
  raw: string,
): NativeRecordContextConfiguration {
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    throw new NativeRecordContextError('NATIVE_RECORD_CONTEXT_CONFIGURATION_INVALID');
  }
  if (
    !exact(value, ['privateBaseUrl', 'timeoutMs', 'holdings']) ||
    !text(value.privateBaseUrl) ||
    !integer(value.timeoutMs) ||
    !Array.isArray(value.holdings) ||
    !value.holdings.every(
      (holding: unknown) =>
        exact(holding, ['origin', 'holdingSlug', 'holdingId']) &&
        text(holding.origin) &&
        text(holding.holdingSlug) &&
        text(holding.holdingId),
    )
  )
    return failure('NATIVE_RECORD_CONTEXT_CONFIGURATION_INVALID');
  return value as unknown as NativeRecordContextConfiguration;
}

/** Fresh bounded socket; bypasses patched fetch/HMR and ambient proxies. */
export function directHttp(
  method: 'GET' | 'POST' | 'PATCH' | 'DELETE',
  url: URL,
  headers: Headers,
  body: string | undefined,
  signal: AbortSignal,
): Promise<Response> {
  return new Promise((resolve, reject) => {
    const agent = new Agent({
      keepAlive: false,
      maxSockets: 1,
      maxTotalSockets: 1,
      proxyEnv: {} as import('node:http').ProxyEnv,
    });
    const outgoing = request(
      url,
      {
        method,
        agent,
        headers: { ...Object.fromEntries(headers) },
        signal,
        maxHeaderSize: 8192,
      },
      (incoming) => {
        incoming.once('close', () => agent.destroy());
        try {
          const status = incoming.statusCode ?? 502;
          const values = new Headers();
          for (let index = 0; index < incoming.rawHeaders.length; index += 2)
            values.append(incoming.rawHeaders[index]!, incoming.rawHeaders[index + 1]!);
          resolve(
            new Response(Readable.toWeb(incoming) as unknown as ReadableStream<Uint8Array>, {
              status: status >= 200 && status <= 599 ? status : 502,
              headers: values,
            }),
          );
        } catch (error) {
          incoming.destroy();
          agent.destroy();
          reject(error);
        }
      },
    );
    outgoing.once('error', (error) => {
      agent.destroy();
      reject(error);
    });
    outgoing.end(body);
  });
}

/** Bounded drawer-detail read for one Records-owned workspace record. */
type NativeRecordDetailsInput = Readonly<{
  holdingSlug: string;
  moduleId: string;
  recordId: string;
  page?: number;
}>;

type NativeRecordDetailRelated = Readonly<{ kind: string; id: string }>;

type NativeRecordDetail = Readonly<{
  kind: 'workspace_record';
  row: NativeRecordView;
  related: NativeRecordDetailRelated[];
  history: NativeRecordHistory[];
  page: number;
  hasNext: boolean;
}>;

class NativeRecordDetailsError extends Error {
  readonly code: string;
  readonly status?: number;
  constructor(code: string, status?: number, message?: string) {
    super(message ?? 'The native Records detail request could not be completed.');
    this.name = 'NativeRecordDetailsError';
    this.code = code;
    this.status = status;
  }
}

const detailsFailure = (code: string, status?: number, message?: string): never => {
  throw new NativeRecordDetailsError(code, status, message);
};

const RECORD_DETAILS_PAGE_SIZE = 20;
const RECORD_DETAILS_MAX_PAGE = 100_000;

const detailRow = (
  value: unknown,
  moduleId: string,
  recordId: string,
): value is NativeRecordView =>
  exact(value, [
    'moduleId',
    'id',
    'sectionId',
    'title',
    'description',
    'status',
    'fields',
    'version',
    'createdBy',
    'updatedAt',
  ]) &&
  value.moduleId === moduleId &&
  value.id === recordId &&
  trimmed(value.sectionId, 1, 128) &&
  trimmed(value.title, 1, 160) &&
  text(value.description, 2_000) &&
  (typeof value.description === 'string' && !value.description.includes('\u0000')) &&
  typeof value.status === 'string' &&
  statuses.has(value.status) &&
  Array.isArray(value.fields) &&
  value.fields.length >= 1 &&
  value.fields.length <= 64 &&
  value.fields.every(field) &&
  new Set((value.fields as NativeRecordField[]).map((item) => item.key)).size ===
    value.fields.length &&
  integer(value.version, 1) &&
  trimmed(value.createdBy, 1, 200) &&
  integer(value.updatedAt);

const detailRelated = (value: unknown): value is NativeRecordDetailRelated =>
  exact(value, ['kind', 'id']) &&
  trimmed(value.kind, 1, 64) &&
  /^[a-z0-9_-]+$/.test(value.kind as string) &&
  identifier(value.id);

function detailData(value: unknown, input: NativeRecordDetailsInput): NativeRecordDetail {
  const page = input.page ?? 1;
  if (
    !exact(value, ['kind', 'row', 'related', 'history', 'page', 'hasNext']) ||
    value.kind !== 'workspace_record' ||
    !detailRow(value.row, input.moduleId, input.recordId) ||
    !Array.isArray(value.related) ||
    value.related.length > 50 ||
    !value.related.every(detailRelated) ||
    new Set(
      (value.related as NativeRecordDetailRelated[]).map((item) => `${item.kind}/${item.id}`),
    ).size !== value.related.length ||
    !Array.isArray(value.history) ||
    value.history.length > RECORD_DETAILS_PAGE_SIZE ||
    !value.history.every(history) ||
    value.page !== page ||
    typeof value.hasNext !== 'boolean'
  )
    return detailsFailure('NATIVE_RECORD_DETAILS_RESPONSE_INVALID');
  return value as unknown as NativeRecordDetail;
}

export function nativeRecordDetailsConfiguration(
  raw: string,
): NativeRecordContextConfiguration {
  try {
    return parseRecordContextConfiguration(raw);
  } catch (error) {
    if (error instanceof NativeRecordContextError)
      return detailsFailure('NATIVE_RECORD_DETAILS_CONFIGURATION_INVALID');
    throw error;
  }
}

export function nativeRecordDetailsFailure(
  error: unknown,
): { status: number; code: string; message: string } | undefined {
  if (!(error instanceof NativeRecordDetailsError)) return undefined;
  if (error.code === 'NATIVE_RECORD_DETAILS_CONTEXT_CHANGED')
    return {
      status: 409,
      code: 'WORK_CONTEXT_CHANGED',
      message: 'Your work role changed. Reload and review before retrying.',
    };
  if (error.status === 401)
    return { status: 401, code: 'UNAUTHENTICATED', message: 'Sign in to continue.' };
  if (error.status === 403)
    return {
      status: 403,
      code: error.code === 'NATIVE_RECORD_DETAILS_UNAVAILABLE' ? 'FORBIDDEN' : error.code,
      message: error.message,
    };
  if (error.status === 404)
    return {
      status: 404,
      code: error.code === 'NATIVE_RECORD_DETAILS_UNAVAILABLE' ? 'NOT_FOUND' : error.code,
      message: error.message,
    };
  if (error.status === 409)
    return { status: 409, code: error.code, message: error.message };
  if (error.status === 422)
    return { status: 422, code: error.code, message: error.message };
  if (error.status === 503)
    return {
      status: 503,
      code: 'NATIVE_RECORD_DETAILS_UNAVAILABLE',
      message: 'The native Records detail reader is unavailable.',
    };
  if (error.code === 'NATIVE_RECORD_DETAILS_CONFIGURATION_INVALID')
    return {
      status: 503,
      code: 'NATIVE_RECORD_DETAILS_UNAVAILABLE',
      message: 'The native Records detail reader is unavailable.',
    };
  if (error.code === 'NATIVE_RECORD_DETAILS_REQUEST_INVALID')
    return {
      status: 422,
      code: 'RECORD_TARGET_REQUIRED',
      message: 'Choose a valid source record.',
    };
  if (
    error.code === 'NATIVE_RECORD_DETAILS_AUTHORITY_INVALID' ||
    error.code === 'NATIVE_RECORD_DETAILS_COOKIE_LIMIT' ||
    error.code === 'NATIVE_RECORD_DETAILS_RESPONSE_INVALID' ||
    error.code === 'NATIVE_RECORD_DETAILS_RESPONSE_LIMIT'
  )
    return {
      status: 503,
      code: 'NATIVE_RECORD_DETAILS_UNAVAILABLE',
      message: 'The native Records detail reader is unavailable.',
    };
  return undefined;
}

export function createNativeRecordDetailsClient(
  raw: NativeRecordContextConfiguration,
  transport: NativeRecordContextTransport = directHttp,
) {
  let config: ReturnType<typeof configuration>;
  try {
    config = configuration(raw);
  } catch (error) {
    if (error instanceof NativeRecordContextError)
      return detailsFailure('NATIVE_RECORD_DETAILS_CONFIGURATION_INVALID');
    throw error;
  }
  return {
    supplement: async (
      incoming: Pick<Headers, 'get'>,
      actor: NativeRecordsPageContext,
      input: NativeRecordDetailsInput,
      signal?: AbortSignal,
    ): Promise<NativeRecordDetail> => {
      const page = input.page ?? 1;
      if (!actor.authority || !actor.iam || actor.holdingSlug !== input.holdingSlug)
        return detailsFailure('NATIVE_RECORD_DETAILS_CONTEXT_CHANGED');
      const host = incoming.get('host');
      const holding = host ? config.holdings.get(host) : undefined;
      if (
        !holding ||
        holding.holdingSlug !== input.holdingSlug ||
        holding.holdingId !== actor.holdingId
      )
        return detailsFailure('NATIVE_RECORD_DETAILS_AUTHORITY_INVALID');
      if (
        !/^[a-z0-9_-]{1,64}$/.test(input.moduleId) ||
        !identifier(input.recordId) ||
        input.recordId.length > 180 ||
        input.recordId.includes('/') ||
        input.recordId.includes('\\') ||
        !integer(page, 1) ||
        page > RECORD_DETAILS_MAX_PAGE
      )
        return detailsFailure('NATIVE_RECORD_DETAILS_REQUEST_INVALID');
      const headers = new Headers({
        host: host!,
        accept: 'application/json',
        'cache-control': 'no-cache',
      });
      const cookie = incoming.get('cookie');
      if (cookie) {
        if (new TextEncoder().encode(cookie).length > 8192)
          return detailsFailure('NATIVE_RECORD_DETAILS_COOKIE_LIMIT');
        headers.set('cookie', cookie);
      }
      const url = new URL(
        `/api/v1/holdings/${encodeURIComponent(input.holdingSlug)}/records/${encodeURIComponent(input.moduleId)}/${encodeURIComponent(input.recordId)}/detail`,
        config.base,
      );
      url.searchParams.set('page', String(page));
      const controller = new AbortController();
      const cancel = () => controller.abort();
      signal?.addEventListener('abort', cancel, { once: true });
      if (signal?.aborted) controller.abort();
      const timer = setTimeout(cancel, config.timeout);
      const response = await transport('GET', url, headers, undefined, controller.signal)
        .catch((error: unknown) => {
          if (error instanceof NativeRecordDetailsError) throw error;
          return detailsFailure('NATIVE_RECORD_DETAILS_UNAVAILABLE');
        })
        .finally(() => {
          clearTimeout(timer);
          signal?.removeEventListener('abort', cancel);
        });
      const value = await boundedJson(response).catch((error: unknown) => {
        if (error instanceof NativeRecordDetailsError) throw error;
        if (error instanceof NativeRecordContextError) {
          if (error.code === 'NATIVE_RECORD_CONTEXT_CONTEXT_CHANGED')
            return detailsFailure('NATIVE_RECORD_DETAILS_CONTEXT_CHANGED');
          if (error.status !== undefined)
            return detailsFailure(error.code, error.status, error.message);
          return detailsFailure('NATIVE_RECORD_DETAILS_RESPONSE_INVALID');
        }
        throw error;
      });
      if (!exact(value, ['data', 'context']))
        return detailsFailure('NATIVE_RECORD_DETAILS_RESPONSE_INVALID');
      context(value.context, actor);
      return detailData(value.data, { ...input, page });
    },
  };
}
