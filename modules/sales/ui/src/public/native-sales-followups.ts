import 'server-only';
import { Agent, request } from 'node:http';
import { Readable } from 'node:stream';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { FollowupPurchaseControls } from '../lib/followup-purchases';

export type NativeFollowupPageContext = {
  userId: string;
  holdingId: string;
  holdingSlug: string;
  companyId: string;
  branchId: string | null;
  departmentId: string | null;
  assignmentId: string;
  role: string;
  assignmentScope: string;
  authority?: { revision: number; assignmentVersion: number };
  modules: readonly string[];
  iam?: { permissions: readonly string[] };
};

export type NativeFollowupConfiguration = Readonly<{
  privateBaseUrl: string;
  holdings: readonly Readonly<{ origin: string; holdingSlug: string; holdingId: string }>[];
  timeoutMs: number;
}>;

type Row = Record<string, unknown>;
type Context = Row & { modules: string[]; permissions: string[] };

export type NativeFollowupReceipt = Readonly<{
  id: string;
  version: number;
  status: 'open' | 'completed' | 'cancelled';
}>;

export type NativeFollowupTransport = (
  method: 'POST' | 'GET',
  url: URL,
  headers: Headers,
  body: Uint8Array,
  signal: AbortSignal,
) => Promise<Response>;

/** Exact workspace view the native GET returns inside `{data}` (no context
 * envelope on reads; see route.ts `nativeCustomerFollowupWorkspace`). */
export type NativeFollowupWorkspace = Readonly<{
  order: Record<string, string | number | null> | null;
  items: readonly Record<string, unknown>[];
  recipients: { id: string; name: string }[];
  canCreate: boolean;
  canManage: boolean;
  userId: string;
  purchase?: FollowupPurchaseControls;
}>;

/** Exact detail view the native GET by id returns inside `{data}`. */
export type NativeFollowupDetail = Readonly<{
  row: Record<string, string | number | null>;
  history: readonly Record<string, unknown>[];
  recipients: { id: string; name: string }[];
  canComplete: boolean;
  canManage: boolean;
  purchase?: FollowupPurchaseControls;
}>;

export class NativeFollowupError extends Error {
  readonly code: string;
  readonly status?: number;
  constructor(code: string, status?: number, message?: string) {
    super(message ?? 'The native Sales follow-up request could not be completed.');
    this.name = 'NativeFollowupError';
    this.code = code;
    this.status = status;
  }
}

const failure = (code: string, status?: number, message?: string): never => {
  throw new NativeFollowupError(code, status, message);
};
const record = (value: unknown): value is Row =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const exact = (value: unknown, keys: readonly string[]): value is Row =>
  record(value) &&
  Object.keys(value).length === keys.length &&
  keys.every((key) => Object.hasOwn(value, key));
const text = (value: unknown, max = 4096): value is string =>
  typeof value === 'string' && new TextEncoder().encode(value).length <= max;
const identifier = (value: unknown): value is string =>
  text(value, 200) &&
  value.length > 0 &&
  !/[\u0000-\u001f\u007f/\\?#]/.test(value);
const integer = (value: unknown, min = 0): value is number =>
  typeof value === 'number' && Number.isSafeInteger(value) && value >= min;
const texts = (value: unknown, max = 256): value is string[] =>
  Array.isArray(value) && value.length <= max && value.every((item) => text(item, 256));
const sameSet = (left: readonly string[], right: readonly string[]) => {
  const a = new Set(left);
  const b = new Set(right);
  return a.size === b.size && [...a].every((value) => b.has(value));
};
const date = (value: unknown): value is string => {
  if (typeof value !== 'string' || !/^\d{4}-\d{2}-\d{2}$/.test(value)) return false;
  const parsed = new Date(`${value}T00:00:00Z`);
  return !Number.isNaN(parsed.valueOf()) && parsed.toISOString().slice(0, 10) === value;
};
const boundedText = (value: unknown): value is string =>
  typeof value === 'string' &&
  value.trim() === value &&
  value.trim().length >= 3 &&
  value.trim().length <= 2000;

/** Strict create body: one source-linked contact with an eligible owner. */
export function customerFollowupCreateInput(raw: unknown): {
  orderId: string;
  expectedVersion: number;
  ownerId: string;
  dueDate: string;
  nextAction: string;
} {
  if (
    !record(raw) ||
    Object.keys(raw).length !== 5 ||
    !['orderId', 'expectedVersion', 'ownerId', 'dueDate', 'nextAction'].every((key) =>
      Object.hasOwn(raw, key),
    ) ||
    !identifier(raw.orderId) ||
    raw.expectedVersion !== 1 ||
    !identifier(raw.ownerId) ||
    !date(raw.dueDate) ||
    !boundedText(raw.nextAction)
  )
    return failure('CUSTOMER_FOLLOWUP_REQUEST_INVALID', 422);
  return {
    orderId: raw.orderId,
    expectedVersion: 1,
    ownerId: raw.ownerId,
    dueDate: raw.dueDate,
    nextAction: raw.nextAction,
  };
}

/** Strict change body: reassign carries owner/due, outcome actions carry reason.
 * The browser body carries the follow-up id beside the change keys; the id is
 * extracted here (the caller places it in the path) and the remaining keys are
 * validated exactly: 3 keys, or 5 for reassign. */
export function customerFollowupChangeInput(raw: unknown): {
  action: 'reassign' | 'complete' | 'cancel';
  expectedVersion: number;
  ownerId?: string;
  dueDate?: string;
  reason: string;
} {
  let body: unknown = raw;
  if (record(raw) && Object.hasOwn(raw, 'id')) {
    if (!identifier(raw.id)) return failure('CUSTOMER_FOLLOWUP_REQUEST_INVALID', 422);
    const rest: Row = { ...raw };
    delete rest.id;
    body = rest;
  }
  if (
    !record(body) ||
    !['reassign', 'complete', 'cancel'].includes(String(body.action)) ||
    !integer(body.expectedVersion, 1) ||
    !boundedText(body.reason)
  )
    return failure('CUSTOMER_FOLLOWUP_REQUEST_INVALID', 422);
  if (body.action === 'reassign') {
    if (
      Object.keys(body).length !== 5 ||
      !identifier(body.ownerId) ||
      !date(body.dueDate)
    )
      return failure('CUSTOMER_FOLLOWUP_REQUEST_INVALID', 422);
    return {
      action: 'reassign',
      expectedVersion: body.expectedVersion,
      ownerId: body.ownerId,
      dueDate: body.dueDate,
      reason: body.reason,
    };
  }
  if (Object.keys(body).length !== 3 || Object.hasOwn(body, 'ownerId') || Object.hasOwn(body, 'dueDate'))
    return failure('CUSTOMER_FOLLOWUP_REQUEST_INVALID', 422);
  return {
    action: body.action as 'complete' | 'cancel',
    expectedVersion: body.expectedVersion,
    reason: body.reason,
  };
}

function context(value: unknown, actor: NativeFollowupPageContext): Context {
  if (
    !exact(value, [
      'userId', 'holdingId', 'companyId', 'branchId', 'departmentId', 'branchSlug',
      'departmentSlug', 'assignmentId', 'assignmentVersion', 'revision', 'role',
      'assignmentScopeKind', 'modules', 'permissions', 'expiresAt',
    ])
  )
    return failure('NATIVE_SALES_FOLLOWUPS_RESPONSE_INVALID');
  const parsed = value as Context;
  if (
    parsed.userId !== actor.userId ||
    parsed.holdingId !== actor.holdingId ||
    parsed.companyId !== actor.companyId ||
    parsed.branchId !== actor.branchId ||
    parsed.departmentId !== actor.departmentId ||
    parsed.assignmentId !== actor.assignmentId ||
    parsed.assignmentVersion !== actor.authority?.assignmentVersion ||
    parsed.revision !== actor.authority?.revision ||
    parsed.role !== actor.role ||
    parsed.assignmentScopeKind !== actor.assignmentScope ||
    !integer(parsed.expiresAt, 1) ||
    !texts(parsed.modules) ||
    !sameSet(actor.modules, parsed.modules) ||
    !texts(parsed.permissions) ||
    !sameSet(actor.iam?.permissions ?? [], parsed.permissions)
  )
    return failure('NATIVE_SALES_FOLLOWUPS_CONTEXT_CHANGED', 409);
  return parsed;
}

function receipt(value: unknown): NativeFollowupReceipt {
  if (
    !exact(value, ['id', 'version', 'status']) ||
    !identifier(value.id) ||
    !integer(value.version, 1) ||
    !['open', 'completed', 'cancelled'].includes(String(value.status))
  )
    return failure('NATIVE_SALES_FOLLOWUPS_RESPONSE_INVALID');
  return value as NativeFollowupReceipt;
}

function purchaseControls(value: unknown): value is FollowupPurchaseControls {
  return (
    record(value) &&
    typeof value.newWork === 'boolean' &&
    typeof value.settleExisting === 'boolean' &&
    typeof value.history === 'boolean' &&
    typeof value.revision === 'string'
  );
}

const recipientRows = (value: unknown): value is { id: string; name: string }[] =>
  Array.isArray(value) &&
  value.every(
    (item: unknown) => record(item) && text(item.id, 200) && text(item.name, 4096),
  );

/** Strict workspace view: key subset + required keys + types mirroring the
 * route.ts forwarder and the Rust `valid_workspace`; a userId drift is a
 * context change (409), every other shape violation is response-invalid. */
function workspaceView(
  value: unknown,
  actor: NativeFollowupPageContext,
): NativeFollowupWorkspace {
  if (
    !record(value) ||
    Object.keys(value).some(
      (key) =>
        !['order', 'items', 'recipients', 'canCreate', 'canManage', 'userId', 'purchase'].includes(key),
    ) ||
    ['order', 'items', 'recipients', 'canCreate', 'canManage', 'userId'].some(
      (key) => !Object.hasOwn(value, key),
    ) ||
    !(value.order === null || record(value.order)) ||
    !Array.isArray(value.items) ||
    !value.items.every(record) ||
    !recipientRows(value.recipients) ||
    typeof value.canCreate !== 'boolean' ||
    typeof value.canManage !== 'boolean' ||
    !identifier(value.userId) ||
    (Object.hasOwn(value, 'purchase') && !purchaseControls(value.purchase))
  )
    return failure('NATIVE_SALES_FOLLOWUPS_RESPONSE_INVALID');
  if (value.userId !== actor.userId)
    return failure('NATIVE_SALES_FOLLOWUPS_CONTEXT_CHANGED', 409);
  return value as NativeFollowupWorkspace;
}

/** Strict detail view: key subset + required keys + types mirroring the
 * retired TS detail projection; every shape violation is response-invalid. */
function detailView(value: unknown): NativeFollowupDetail {
  if (
    !record(value) ||
    Object.keys(value).some(
      (key) =>
        !['row', 'history', 'recipients', 'canComplete', 'canManage', 'purchase'].includes(key),
    ) ||
    ['row', 'history', 'recipients', 'canComplete', 'canManage'].some(
      (key) => !Object.hasOwn(value, key),
    ) ||
    !record(value.row) ||
    !Array.isArray(value.history) ||
    !value.history.every(record) ||
    !recipientRows(value.recipients) ||
    typeof value.canComplete !== 'boolean' ||
    typeof value.canManage !== 'boolean' ||
    (Object.hasOwn(value, 'purchase') && !purchaseControls(value.purchase))
  )
    return failure('NATIVE_SALES_FOLLOWUPS_RESPONSE_INVALID');
  return value as NativeFollowupDetail;
}

const reserved = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configuration(raw: NativeFollowupConfiguration) {
  let base: URL;
  try {
    base = new URL(raw.privateBaseUrl);
  } catch {
    return failure('NATIVE_SALES_FOLLOWUPS_CONFIGURATION_INVALID');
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
    raw.timeoutMs > 30000 ||
    raw.holdings.length < 1 ||
    raw.holdings.length > 64
  )
    return failure('NATIVE_SALES_FOLLOWUPS_CONFIGURATION_INVALID');
  const holdings = new Map<string, { holdingId: string; holdingSlug: string }>();
  for (const holding of raw.holdings) {
    let origin: URL;
    try {
      origin = new URL(holding.origin);
    } catch {
      return failure('NATIVE_SALES_FOLLOWUPS_CONFIGURATION_INVALID');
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
      return failure('NATIVE_SALES_FOLLOWUPS_CONFIGURATION_INVALID');
    holdings.set(origin.host, { holdingId: holding.holdingId, holdingSlug: holding.holdingSlug });
  }
  return { base, holdings, timeout: raw.timeoutMs };
}

function transportCall(
  transport: NativeFollowupTransport,
  config: ReturnType<typeof configuration>,
  incoming: Pick<Headers, 'get'>,
  actor: NativeFollowupPageContext,
  path: string,
  input: unknown,
  key: string,
  signal?: AbortSignal,
): Promise<Response> {
  const host = incoming.get('host');
  const holding = host ? config.holdings.get(host) : undefined;
  if (!holding || holding.holdingSlug !== actor.holdingSlug || holding.holdingId !== actor.holdingId)
    return Promise.reject(new NativeFollowupError('NATIVE_SALES_FOLLOWUPS_AUTHORITY_INVALID'));
  if (!actor.authority || !actor.iam || !texts(actor.modules) || !texts(actor.iam.permissions))
    return Promise.reject(new NativeFollowupError('NATIVE_SALES_FOLLOWUPS_CONTEXT_CHANGED'));
  if (typeof key !== 'string' || key.length < 8 || key.length > 200 || !/^[A-Za-z0-9:_.-]+$/.test(key))
    return Promise.reject(new NativeFollowupError('CUSTOMER_FOLLOWUP_REQUEST_INVALID'));
  let body: string;
  try {
    body = JSON.stringify(input);
    if (body === undefined) throw new Error('missing body');
  } catch {
    return Promise.reject(new NativeFollowupError('CUSTOMER_FOLLOWUP_REQUEST_INVALID'));
  }
  if (new TextEncoder().encode(body).length > 16 * 1024)
    return Promise.reject(new NativeFollowupError('CUSTOMER_FOLLOWUP_REQUEST_INVALID'));

  const headers = new Headers({
    host: host!,
    accept: 'application/json',
    'content-type': 'application/json',
    'cache-control': 'no-cache',
    'idempotency-key': key,
    'x-erpx-context-company': actor.companyId,
    'x-erpx-context-assignment': actor.assignmentId,
    'x-erpx-context-revision': String(actor.authority.revision),
    'x-erpx-context-assignment-version': String(actor.authority.assignmentVersion),
  });
  const cookie = incoming.get('cookie');
  if (cookie) {
    if (new TextEncoder().encode(cookie).length > 8192)
      return Promise.reject(new NativeFollowupError('NATIVE_SALES_FOLLOWUPS_COOKIE_LIMIT'));
    headers.set('cookie', cookie);
  }
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/customer-followups${path}`,
    config.base,
  );
  const payload = new TextEncoder().encode(body);
  const controller = new AbortController();
  const cancel = () => controller.abort();
  signal?.addEventListener('abort', cancel, { once: true });
  if (signal?.aborted) controller.abort();
  const timer = setTimeout(cancel, config.timeout);
  return transport('POST', url, headers, payload, controller.signal).finally(() => {
    clearTimeout(timer);
    signal?.removeEventListener('abort', cancel);
  });
}

/** GET workspace call mirroring the route.ts forwarder headers exactly: no
 * body, no content-type, no idempotency-key; company/user context plus the
 * optional workspace branch/department, origin and bounded cookie passthrough.
 * The native backend re-derives authority in its transaction, so no revision
 * or permissions are transported on reads. */
function readCall(
  transport: NativeFollowupTransport,
  config: ReturnType<typeof configuration>,
  incoming: Pick<Headers, 'get'>,
  actor: NativeFollowupPageContext,
  orderId: string | undefined,
  path: string,
  signal?: AbortSignal,
): Promise<Response> {
  const host = incoming.get('host');
  const holding = host ? config.holdings.get(host) : undefined;
  if (!holding || holding.holdingSlug !== actor.holdingSlug || holding.holdingId !== actor.holdingId)
    return Promise.reject(new NativeFollowupError('NATIVE_SALES_FOLLOWUPS_AUTHORITY_INVALID'));
  const headers = new Headers({
    host: host!,
    accept: 'application/json',
    'cache-control': 'no-cache',
    'x-erpx-context-company': actor.companyId,
    'x-erpx-context-user': actor.userId,
  });
  if (actor.branchId) headers.set('x-erpx-workspace-branch', actor.branchId);
  if (actor.departmentId) headers.set('x-erpx-workspace-department', actor.departmentId);
  const origin = incoming.get('origin');
  if (origin !== null) headers.set('origin', origin);
  const cookie = incoming.get('cookie');
  if (cookie) {
    if (new TextEncoder().encode(cookie).length > 8192)
      return Promise.reject(new NativeFollowupError('NATIVE_SALES_FOLLOWUPS_COOKIE_LIMIT'));
    headers.set('cookie', cookie);
  }
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/customer-followups${path}`,
    config.base,
  );
  if (orderId !== undefined) url.searchParams.set('orderId', orderId);
  const controller = new AbortController();
  const cancel = () => controller.abort();
  signal?.addEventListener('abort', cancel, { once: true });
  if (signal?.aborted) controller.abort();
  const timer = setTimeout(cancel, config.timeout);
  return transport('GET', url, headers, new Uint8Array(), controller.signal).finally(() => {
    clearTimeout(timer);
    signal?.removeEventListener('abort', cancel);
  });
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
        return failure('NATIVE_SALES_FOLLOWUPS_RESPONSE_LIMIT');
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

async function boundedJson(response: Response, limit = 64 * 1024): Promise<unknown> {
  if (response.redirected) {
    void response.body?.cancel().catch(() => undefined);
    return failure('NATIVE_SALES_FOLLOWUPS_UNAVAILABLE', response.status);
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
    return failure(code ?? 'NATIVE_SALES_FOLLOWUPS_UNAVAILABLE', response.status, message);
  }
  if (contentType !== 'application/json') {
    void response.body?.cancel().catch(() => undefined);
    return failure('NATIVE_SALES_FOLLOWUPS_RESPONSE_INVALID');
  }
  const data = await boundedBytes(response, limit);
  try {
    return JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(data));
  } catch {
    return failure('NATIVE_SALES_FOLLOWUPS_RESPONSE_INVALID');
  }
}

function pageContext(actor: WorkContext): NativeFollowupPageContext {
  return {
    userId: actor.userId,
    holdingId: actor.holdingId,
    holdingSlug: actor.holdingSlug,
    companyId: actor.companyId,
    branchId: actor.branchId,
    departmentId: actor.departmentId,
    assignmentId: actor.assignmentId,
    role: actor.role,
    assignmentScope: actor.assignmentScope,
    authority: actor.authority,
    modules: actor.modules,
    iam: actor.iam,
  };
}

export function createNativeFollowupClient(
  raw: NativeFollowupConfiguration,
  transport: NativeFollowupTransport,
) {
  const config = configuration(raw);
  async function send(
    incoming: Pick<Headers, 'get'>,
    actor: NativeFollowupPageContext,
    path: string,
    input: unknown,
    key: string,
    signal?: AbortSignal,
  ): Promise<NativeFollowupReceipt> {
    const response = await transportCall(
      transport,
      config,
      incoming,
      actor,
      path,
      input,
      key,
      signal,
    ).catch((error: unknown) => {
      if (error instanceof NativeFollowupError) throw error;
      return failure('NATIVE_SALES_FOLLOWUPS_UNAVAILABLE');
    });
    const value = await boundedJson(response);
    if (!exact(value, ['data', 'context']))
      return failure('NATIVE_SALES_FOLLOWUPS_RESPONSE_INVALID');
    context(value.context, actor);
    return receipt(value.data);
  }
  return {
    create(
      incoming: Pick<Headers, 'get'>,
      actor: NativeFollowupPageContext,
      input: unknown,
      key: string,
      signal?: AbortSignal,
    ) {
      return send(incoming, actor, '', customerFollowupCreateInput(input), key, signal);
    },
    change(
      incoming: Pick<Headers, 'get'>,
      actor: NativeFollowupPageContext,
      id: string,
      input: unknown,
      key: string,
      signal?: AbortSignal,
    ) {
      if (!identifier(id)) return Promise.reject(new NativeFollowupError('CUSTOMER_FOLLOWUP_REQUEST_INVALID'));
      if (record(input) && Object.hasOwn(input, 'id') && input.id !== id)
        return Promise.reject(new NativeFollowupError('CUSTOMER_FOLLOWUP_REQUEST_INVALID'));
      return send(
        incoming,
        actor,
        `/${encodeURIComponent(id)}`,
        customerFollowupChangeInput(input),
        key,
        signal,
      );
    },
    async workspace(
      incoming: Pick<Headers, 'get'>,
      actor: NativeFollowupPageContext,
      orderId?: string,
      signal?: AbortSignal,
    ): Promise<NativeFollowupWorkspace> {
      if (orderId !== undefined && !identifier(orderId))
        return Promise.reject(new NativeFollowupError('CUSTOMER_FOLLOWUP_REQUEST_INVALID'));
      const response = await readCall(
        transport,
        config,
        incoming,
        actor,
        orderId,
        '',
        signal,
      ).catch((error: unknown) => {
        if (error instanceof NativeFollowupError) throw error;
        return failure('NATIVE_SALES_FOLLOWUPS_UNAVAILABLE');
      });
      // Reads carry no context envelope; the forwarder bound is 2 MiB.
      const value = await boundedJson(response, 2 * 1024 * 1024);
      if (!exact(value, ['data']))
        return failure('NATIVE_SALES_FOLLOWUPS_RESPONSE_INVALID');
      return workspaceView(value.data, actor);
    },
    async detail(
      incoming: Pick<Headers, 'get'>,
      actor: NativeFollowupPageContext,
      id: string,
      signal?: AbortSignal,
    ): Promise<NativeFollowupDetail> {
      if (!identifier(id))
        return Promise.reject(new NativeFollowupError('CUSTOMER_FOLLOWUP_REQUEST_INVALID'));
      const response = await readCall(
        transport,
        config,
        incoming,
        actor,
        undefined,
        `/${encodeURIComponent(id)}`,
        signal,
      ).catch((error: unknown) => {
        if (error instanceof NativeFollowupError) throw error;
        return failure('NATIVE_SALES_FOLLOWUPS_UNAVAILABLE');
      });
      // Reads carry no context envelope; the forwarder bound is 2 MiB.
      const value = await boundedJson(response, 2 * 1024 * 1024);
      if (!exact(value, ['data']))
        return failure('NATIVE_SALES_FOLLOWUPS_RESPONSE_INVALID');
      return detailView(value.data);
    },
  };
}

/** Native create ingress; unset configuration fails closed with no TS fallback. */
export async function nativeCreateCustomerFollowup(
  actor: WorkContext,
  input: unknown,
  key: string,
  incoming: Pick<Headers, 'get'>,
  signal?: AbortSignal,
): Promise<NativeFollowupReceipt> {
  return run((client) => client.create(incoming, pageContext(actor), input, key, signal));
}

/** Native detail read ingress; unset configuration fails closed with no TS fallback. */
export async function nativeCustomerFollowupDetailRead(
  actor: WorkContext,
  id: string,
  incoming: Pick<Headers, 'get'>,
  signal?: AbortSignal,
): Promise<NativeFollowupDetail> {
  return run((client) => client.detail(incoming, pageContext(actor), id, signal));
}

/** Native workspace read ingress; unset configuration fails closed with no TS fallback. */
export async function nativeCustomerFollowupWorkspaceRead(
  actor: WorkContext,
  orderId: string | undefined,
  incoming: Pick<Headers, 'get'>,
  signal?: AbortSignal,
): Promise<NativeFollowupWorkspace> {
  return run((client) => client.workspace(incoming, pageContext(actor), orderId, signal));
}

/** Native change ingress; unset configuration fails closed with no TS fallback. */
export async function nativeChangeCustomerFollowup(
  actor: WorkContext,
  id: string,
  input: unknown,
  key: string,
  incoming: Pick<Headers, 'get'>,
  signal?: AbortSignal,
): Promise<NativeFollowupReceipt> {
  return run((client) =>
    client.change(incoming, pageContext(actor), id, input, key, signal),
  );
}

async function run<T>(
  call: (client: ReturnType<typeof createNativeFollowupClient>) => Promise<T>,
): Promise<T> {
  const raw = process.env.ERPX_NATIVE_SALES_FOLLOWUPS_CONFIG;
  if (raw === undefined)
    throw new ApiError(
      503,
      'NATIVE_SALES_FOLLOWUPS_UNAVAILABLE',
      'The native Sales follow-up service is unavailable.',
    );
  try {
    let parsed: unknown;
    try {
      parsed = JSON.parse(raw);
    } catch {
      return failure('NATIVE_SALES_FOLLOWUPS_CONFIGURATION_INVALID');
    }
    if (
      !record(parsed) ||
      !text(parsed.privateBaseUrl) ||
      !integer(parsed.timeoutMs) ||
      !Array.isArray(parsed.holdings) ||
      !parsed.holdings.every(
        (holding: unknown) =>
          record(holding) &&
          text(holding.origin) &&
          text(holding.holdingSlug) &&
          text(holding.holdingId),
      )
    )
      return failure('NATIVE_SALES_FOLLOWUPS_CONFIGURATION_INVALID');
    return await call(
      createNativeFollowupClient(
        parsed as unknown as NativeFollowupConfiguration,
        directHttp,
      ),
    );
  } catch (error) {
    const mapped = nativeFollowupFailure(error);
    if (mapped) throw new ApiError(mapped.status, mapped.code, mapped.message);
    throw error;
  }
}

export function nativeFollowupFailure(
  error: unknown,
): { status: number; code: string; message: string } | undefined {
  if (!(error instanceof NativeFollowupError)) return undefined;
  if (error.code === 'NATIVE_SALES_FOLLOWUPS_CONTEXT_CHANGED')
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
      code: error.code === 'NATIVE_SALES_FOLLOWUPS_UNAVAILABLE' ? 'FORBIDDEN' : error.code,
      message: error.message,
    };
  if (error.status === 404)
    return {
      status: 404,
      code: 'NOT_FOUND',
      message: 'Customer follow-ups are not available in this scope.',
    };
  if (error.status === 409 || error.status === 422)
    return { status: error.status, code: error.code, message: error.message };
  if (
    error.code === 'CUSTOMER_FOLLOWUP_REQUEST_INVALID'
  )
    return { status: 422, code: error.code, message: 'Review the customer follow-up request.' };
  if (
    error.status === 503 ||
    (error.status ?? 0) >= 500 ||
    [
      'NATIVE_SALES_FOLLOWUPS_CONFIGURATION_INVALID',
      'NATIVE_SALES_FOLLOWUPS_AUTHORITY_INVALID',
      'NATIVE_SALES_FOLLOWUPS_COOKIE_LIMIT',
      'NATIVE_SALES_FOLLOWUPS_RESPONSE_INVALID',
      'NATIVE_SALES_FOLLOWUPS_RESPONSE_LIMIT',
      'NATIVE_SALES_FOLLOWUPS_UNAVAILABLE',
    ].includes(error.code)
  )
    return {
      status: 503,
      code: 'NATIVE_SALES_FOLLOWUPS_UNAVAILABLE',
      message: 'The native Sales follow-up service is unavailable.',
    };
  return undefined;
}

function directHttp(
  method: 'POST' | 'GET',
  url: URL,
  headers: Headers,
  body: Uint8Array,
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
        headers:
          body.byteLength > 0
            ? { ...Object.fromEntries(headers), 'content-length': String(body.byteLength) }
            : Object.fromEntries(headers),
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
    outgoing.end(body.byteLength > 0 ? Buffer.from(body) : undefined);
  });
}
