import 'server-only';
import { Agent, request as httpRequest } from 'node:http';
import { createHash } from 'node:crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { isTransactionalSqlDatabase, type SqlDatabase, type SqlResult, type SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { executeNativeBatch, executeNativePlan, nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import { isOwnedTransactionDatabase } from '@erpx/platform-runtime-server/public/runtime/postgres';

/**
 * Strict owner transport for the ONE native Files axum command router.
 *
 * The axum owner EXECUTES each write in its own serializable Holding unit and
 * returns the full command payload. This bridge never emits SQL, never accepts
 * SQL from a caller, and fails closed with no TypeScript fallback.
 */
type Settings = Readonly<{
  privateBaseUrl: string;
  timeoutMs: number;
  holdings: ReadonlyArray<Readonly<{ origin: string; holdingSlug: string; holdingId: string; companyId: string; systemUserId?: string; systemAssignmentId?: string }>>;
}>;

type NativeResult = Readonly<{ rows: number; row?: unknown; rowsAffected?: number; batch?: unknown; all?: unknown[] }>;
export type NativeContext = Readonly<{
  companyId?: string;
  userId?: string;
  assignmentId?: string;
  key?: string;
  now?: number;
  holdingId?: string;
  holdingSlug?: string;
  systemActor?: boolean;
  /** Caller unit: when present, commands are planned and executed locally. */
  db?: import('@erpx/platform-runtime-server/public/runtime/types').SqlDatabase;
}>;

const RESERVED = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function validActorId(value: unknown): value is string {
  return typeof value === 'string' && value.length > 0 && value.length <= 200 && !/[\s\x00-\x1f]/.test(value);
}

function resolveActor(context: NativeContext | undefined, holding: Settings['holdings'][number]) {
  if (context?.userId || context?.assignmentId) {
    if (!validActorId(context.userId) || !validActorId(context.assignmentId))
      throw new ApiError(503, 'NATIVE_FILES_OFFLINE_ACTOR_UNAVAILABLE', 'The native Files offline actor is unavailable.');
    return { userId: context.userId, assignmentId: context.assignmentId };
  }
  if (!context?.systemActor) return undefined;
  if (!validActorId(holding.systemUserId) || !validActorId(holding.systemAssignmentId))
    throw new ApiError(503, 'NATIVE_FILES_OFFLINE_ACTOR_UNAVAILABLE', 'The native Files offline actor is unavailable.');
  return { userId: holding.systemUserId, assignmentId: holding.systemAssignmentId };
}

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_FILES_CONFIG;
  if (!raw) throw new ApiError(503, 'NATIVE_FILES_UNAVAILABLE', 'The native Files service is unavailable.');
  let value: unknown;
  try { value = JSON.parse(raw); } catch { throw new ApiError(503, 'NATIVE_FILES_CONFIGURATION_INVALID', 'Files transport is misconfigured.'); }
  if (!value || typeof value !== 'object' || Array.isArray(value)) throw new ApiError(503, 'NATIVE_FILES_CONFIGURATION_INVALID', 'Files transport is misconfigured.');
  const candidate = value as Record<string, unknown>;
  let base: URL;
  try { base = new URL(String(candidate.privateBaseUrl)); } catch { throw new ApiError(503, 'NATIVE_FILES_CONFIGURATION_INVALID', 'Files transport is misconfigured.'); }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port ||
    RESERVED.has(port) || (port >= 3200 && port <= 3299) || base.username || base.password ||
    String(candidate.privateBaseUrl) !== base.origin ||
    !Number.isInteger(candidate.timeoutMs) || Number(candidate.timeoutMs) < 250 || Number(candidate.timeoutMs) > 30_000 ||
    !Array.isArray(candidate.holdings) || candidate.holdings.length === 0
  ) throw new ApiError(503, 'NATIVE_FILES_CONFIGURATION_INVALID', 'Files transport is misconfigured.');
  const holdings = candidate.holdings.map((item: unknown) => {
    if (!item || typeof item !== 'object' || Array.isArray(item)) throw new ApiError(503, 'NATIVE_FILES_CONFIGURATION_INVALID', 'Files transport is misconfigured.');
    const h = item as Record<string, unknown>;
    if (typeof h.origin !== 'string' || !/^https:\/\/[^/?#@:]+$/.test(h.origin) ||
        typeof h.holdingSlug !== 'string' || !/^[a-z0-9_-]{1,128}$/.test(h.holdingSlug) ||
        typeof h.holdingId !== 'string' || !h.holdingId ||
        typeof h.companyId !== 'string' || !h.companyId)
      throw new ApiError(503, 'NATIVE_FILES_CONFIGURATION_INVALID', 'Files transport is misconfigured.');
    if ((h.systemUserId !== undefined || h.systemAssignmentId !== undefined) &&
        (!validActorId(h.systemUserId) || !validActorId(h.systemAssignmentId)))
      throw new ApiError(503, 'NATIVE_FILES_CONFIGURATION_INVALID', 'Files transport is misconfigured.');
    return { origin: h.origin, holdingSlug: h.holdingSlug, holdingId: h.holdingId, companyId: h.companyId,
      ...(typeof h.systemUserId === 'string' ? { systemUserId: h.systemUserId, systemAssignmentId: h.systemAssignmentId as string } : {}) };
  });
  const pairs = new Map<string, string>();
  for (const h of holdings) {
    const trio = `${h.holdingId}\0${h.holdingSlug}\0${h.origin}`;
    const pair = `${h.systemUserId ?? ''}\0${h.systemAssignmentId ?? ''}`;
    const known = pairs.get(trio);
    if (known !== undefined && known !== pair) throw new ApiError(503, 'NATIVE_FILES_CONFIGURATION_INVALID', 'Files transport is misconfigured.');
    pairs.set(trio, pair);
  }
  return { privateBaseUrl: base.origin, timeoutMs: Number(candidate.timeoutMs), holdings };
}

function selectHolding(
  holdings: Settings['holdings'],
  selectors: Readonly<{ holdingId?: string; holdingSlug?: string; companyId?: string }>,
  reject: () => ApiError,
): Settings['holdings'][number] | undefined {
  const { holdingId, holdingSlug, companyId } = selectors;
  if (!holdingId && !holdingSlug && !companyId) return undefined;
  const trio = (h: Settings['holdings'][number]) => `${h.holdingId}\0${h.holdingSlug}\0${h.origin}`;
  if (!holdingId && !holdingSlug) {
    const matches = holdings.filter(h => h.companyId === companyId);
    if (matches.length === 0 || new Set(matches.map(trio)).size !== 1) throw reject();
    return matches[0]!;
  }
  const byHolding = holdings.filter(h =>
    (!holdingId || h.holdingId === holdingId) &&
    (!holdingSlug || h.holdingSlug === holdingSlug));
  const targets = new Set(byHolding.map(trio));
  if (byHolding.length === 0 || targets.size !== 1) throw reject();
  if (companyId) {
    const enrolled = new Set(holdings.filter(h => h.companyId === companyId).map(trio));
    if (!enrolled.has([...targets][0]!)) throw reject();
  }
  return byHolding[0]!;
}

function effective(kind: string, values: unknown[], context?: NativeContext) {
  const config = configuration();
  const selected = selectHolding(config.holdings, context ?? {}, () => new ApiError(503, 'NATIVE_FILES_UNAVAILABLE', 'The native Files holding is unknown.'));
  if (!selected) {
    const targets = new Set(config.holdings.map(h => `${h.holdingId}\0${h.holdingSlug}\0${h.origin}`));
    if (targets.size !== 1) throw new ApiError(503, 'NATIVE_FILES_UNAVAILABLE', 'The native Files holding is unknown.');
  }
  const holding = selected ?? config.holdings[0]!;
  const digest = createHash('sha256').update(JSON.stringify([kind, values])).digest('hex').slice(0, 32);
  const key = !context?.key
    ? `files-${digest}`
    : context.key.length <= 147
      ? `${context.key}-${digest}`
      : `files-${createHash('sha256').update(JSON.stringify([context.key, kind, values])).digest('hex').slice(0, 32)}`;
  return {
    config,
    holding,
    companyId: context?.companyId || holding.companyId,
    key,
    now: context?.now || Date.now(),
  };
}

/** POST with an explicit Host header; fetch forbids overriding Host. */
function post(
  url: URL,
  headers: Record<string, string>,
  body: string,
  timeoutMs: number,
): Promise<{ status: number; value: unknown }> {
  return new Promise((resolve, reject) => {
    const agent = new Agent({
      keepAlive: false,
      maxSockets: 1,
      maxTotalSockets: 1,
      proxyEnv: {} as import('node:http').ProxyEnv,
    });
    const outgoing = httpRequest(
      url,
      {
        method: 'POST',
        agent,
        headers: { ...headers, 'content-length': String(Buffer.byteLength(body)) },
        signal: AbortSignal.timeout(timeoutMs),
        maxHeaderSize: 8192,
      },
      incoming => {
        const chunks: Buffer[] = [];
        incoming.on('data', chunk => chunks.push(Buffer.from(chunk)));
        incoming.on('end', () => {
          agent.destroy();
          const text = Buffer.concat(chunks).toString('utf8');
          let value: unknown = null;
          try { value = text ? JSON.parse(text) : null; } catch { value = null; }
          resolve({ status: incoming.statusCode ?? 502, value });
        });
        incoming.on('error', error => { agent.destroy(); reject(error); });
      },
    );
    outgoing.on('error', error => { agent.destroy(); reject(error); });
    outgoing.end(body);
  });
}

/** Fetch owner SQL from the Files plan route without executing it. */
async function fetchPlan(
  config: { privateBaseUrl: string; timeoutMs: number },
  holding: { origin: string; holdingSlug: string },
  companyId: string,
  key: string,
  now: number,
  kind: string,
  values: unknown[],
  operation?: string,
  actor?: Readonly<{ userId?: string; assignmentId?: string }>,
  callerUnit?: boolean,
): Promise<{ statements: { sql: string; values: unknown[] }[] } | { rows: unknown[] }> {
  let response: { status: number; value: unknown };
  try {
    response = await post(
      new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/files/command-plan`, config.privateBaseUrl),
      {
        host: new URL(holding.origin).host,
        origin: holding.origin,
        'idempotency-key': key,
        'x-erpx-context-company': companyId,
        ...(actor?.userId ? { 'x-erpx-context-user': actor.userId } : {}),
        ...(actor?.assignmentId ? { 'x-erpx-context-assignment': actor.assignmentId } : {}),
        ...(callerUnit ? { 'x-erpx-files-plan-mode': 'statements' } : {}),
      },
      JSON.stringify({ kind, values, now, companyId, ...(operation ? { operation } : {}) }),
      config.timeoutMs,
    );
  } catch { throw new ApiError(503, 'NATIVE_FILES_UNAVAILABLE', 'The native Files service is unavailable.'); }
  const payload = response.value as
    | { data?: { statements?: { sql?: unknown; values?: unknown }[]; rows?: unknown[] }; error?: { code?: string; message?: string } }
    | null;
  if (response.status === 200 && Array.isArray(payload?.data?.rows)) return { rows: payload.data.rows };
  if (response.status !== 200 || !Array.isArray(payload?.data?.statements))
    throw new ApiError(response.status, payload?.error?.code ?? 'NATIVE_FILES_FAILED', payload?.error?.message ?? 'The native Files request failed.');
  return {
    statements: payload.data.statements.map(statement => {
      if (typeof statement.sql !== 'string' || !Array.isArray(statement.values))
        throw new ApiError(503, 'NATIVE_FILES_RESPONSE_INVALID', 'The native Files plan was invalid.');
      return { sql: statement.sql, values: statement.values };
    }),
  };
}

function callerUnit(db: import('@erpx/platform-runtime-server/public/runtime/types').SqlDatabase): boolean {
  return isOwnedTransactionDatabase(db) || !isTransactionalSqlDatabase(db);
}

/** Plan owner SQL in Rust and execute it on the caller's open unit. */
async function dispatchPlan(
  config: { privateBaseUrl: string; timeoutMs: number },
  holding: { origin: string; holdingSlug: string },
  companyId: string,
  key: string,
  now: number,
  kind: string,
  values: unknown[],
  db: import('@erpx/platform-runtime-server/public/runtime/types').SqlDatabase,
  operation?: string,
  actor?: Readonly<{ userId?: string; assignmentId?: string }>,
  callerUnit?: boolean,
): Promise<NativeResult> {
  const planned = await fetchPlan(config, holding, companyId, key, now, kind, values, operation, actor, callerUnit);
  if (callerUnit && 'rows' in planned) throw new ApiError(503, 'NATIVE_FILES_PLAN_MODE_REQUIRED', 'The native Files caller-unit plan returned rows instead of statements.');
  if ('rows' in planned) return { rows: planned.rows.length, row: planned.rows[0], all: planned.rows };
  const results = await executeNativeBatch(db, planned.statements);
  const owner = planned.statements.length > 1 && planned.statements[0]!.sql.trimStart().toLowerCase().startsWith('insert into command_assertions') ? 1 : 0;
  return {
    rows: Number(results[owner]?.meta?.changes ?? 0),
    row: results[owner]?.results?.[0],
    all: results.flatMap(result => (result.results ?? []) as unknown[]),
  };
}

/**
 * Execute an owner-owned read plan on the caller's already-open unit.
 *
 * No SQL is emitted here: the native Files owner plans the exact statement for
 * the read kind and this transport only executes it with routing-scoped values.
 * Read kinds carry no receipt/audit/outbox write ledger. Missing native
 * configuration or any configured failure fails closed with no TS fallback.
 */
export async function nativeFilesRead<T>(
  kind: string,
  values: unknown[],
  db: import('@erpx/platform-runtime-server/public/runtime/types').SqlDatabase,
  companyId?: string,
  actor?: Readonly<{ userId?: string; assignmentId?: string }>,
  options?: Readonly<{ systemActor?: boolean; holdingId?: string; holdingSlug?: string }>,
): Promise<T | null> {
  const { config, holding, companyId: resolved } = effective(kind, values, { companyId, userId: actor?.userId, assignmentId: actor?.assignmentId, db, holdingId: options?.holdingId, holdingSlug: options?.holdingSlug, systemActor: options?.systemActor });
  const key = `files-read-${createHash('sha256').update(JSON.stringify([kind, values, resolved])).digest('hex').slice(0, 32)}`;
  const outcome = await dispatchPlan(config, holding, resolved, key, Date.now(), kind, values, db, undefined, resolveActor({ userId: actor?.userId, assignmentId: actor?.assignmentId, systemActor: options?.systemActor }, holding), callerUnit(db));
  return (outcome.row as T) ?? null;
}

/**
 * Execute an owner-owned array read plan on the caller's already-open unit and
 * return every row in the caller's `SqlResult` shape. Used by reads whose
 * retained consumer reads `.results` (for example a variable-cardinality `IN`
 * list carried as a single JSON-array bind). SQL stays in the Rust owner; a
 * missing or failing native transport fails closed with no TypeScript fallback.
 */
export async function nativeFilesReadAll<T>(
  kind: string,
  values: unknown[],
  db: import('@erpx/platform-runtime-server/public/runtime/types').SqlDatabase,
  companyId?: string,
  actor?: Readonly<{ userId?: string; assignmentId?: string }>,
  options?: Readonly<{ systemActor?: boolean; holdingId?: string; holdingSlug?: string }>,
): Promise<SqlResult<T>> {
  const { config, holding, companyId: resolved } = effective(kind, values, { companyId, userId: actor?.userId, assignmentId: actor?.assignmentId, db, holdingId: options?.holdingId, holdingSlug: options?.holdingSlug, systemActor: options?.systemActor });
  const key = `files-read-${createHash('sha256').update(JSON.stringify([kind, values, resolved])).digest('hex').slice(0, 32)}`;
  const outcome = await dispatchPlan(config, holding, resolved, key, Date.now(), kind, values, db, undefined, resolveActor({ userId: actor?.userId, assignmentId: actor?.assignmentId, systemActor: options?.systemActor }, holding), callerUnit(db));
  return { results: (outcome.all ?? []) as T[], success: true, meta: { changes: 0, duration: 0 } };
}

async function dispatch(kind: string, values: unknown[], context?: NativeContext, operation?: string, explicitKey?: string): Promise<NativeResult> {
  const base = effective(kind, values, context);
  const { config, holding, companyId, now } = base;
  const key = explicitKey ?? base.key;
  if (!/^[a-zA-Z0-9:_-]{1,180}$/.test(key)) throw new ApiError(503, 'NATIVE_FILES_COMMAND_INVALID', 'The native Files command key is invalid.');
  const actor = resolveActor(context, holding);
  if (context?.db) return dispatchPlan(config, holding, companyId, key, now, kind, values, context.db, operation, actor, callerUnit(context.db));
  if (operation) throw new ApiError(503, 'NATIVE_FILES_UNAVAILABLE', 'The native Files guard requires the caller unit.');
  const headers: Record<string, string> = {
    'host': new URL(holding.origin).host,
    'origin': holding.origin,
    'idempotency-key': key,
    'x-erpx-context-company': companyId,
    ...(actor?.userId ? { 'x-erpx-context-user': actor.userId } : {}),
    ...(actor?.assignmentId ? { 'x-erpx-context-assignment': actor.assignmentId } : {}),
  };
  const body = JSON.stringify({ kind, values, now, companyId });
  let response: { status: number; value: unknown };
  try {
    response = await post(
      new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/files/commands`, config.privateBaseUrl),
      headers,
      body,
      config.timeoutMs,
    );
  } catch { throw new ApiError(503, 'NATIVE_FILES_UNAVAILABLE', 'The native Files service is unavailable.'); }
  const payload = response.value as
    | { data?: NativeResult; error?: { code?: string; message?: string } }
    | null;
  if (response.status !== 200 || !payload?.data || typeof payload.data.rows !== 'number')
    throw new ApiError(response.status, payload?.error?.code ?? 'NATIVE_FILES_FAILED', payload?.error?.message ?? 'The native Files request failed.');
  const data = payload.data;
  if (data.rows < 0 || (data.row !== undefined && (typeof data.row !== 'object' || data.row === null))
    || (data.batch !== undefined && !Array.isArray(data.batch)))
    throw new ApiError(503, 'NATIVE_FILES_RESPONSE_INVALID', 'The native Files response was invalid.');
  return data;
}

/** Workflow-compatible receipt envelope carried by one native Files write. */
type NativeFilesReceipt = Readonly<{
  operation: string;
  recordId: string;
  requestHash: string;
  result: unknown;
  authority: Record<string, unknown>;
}>;

/**
 * Post the ledger-only Files command with the caller's workflow receipt. The
 * actor headers carry user/assignment into the Rust ledger; no TypeScript
 * fallback exists and a missing or malformed transport fails closed.
 */
export async function filesNativeCommandReceipt(
  actor: WorkContext,
  kind: string,
  values: unknown[],
  key: string,
  now: number,
  receipt: NativeFilesReceipt,
  database?: SqlDatabase,
): Promise<NativeResult> {
  const config = configuration();
  const holding = selectHolding(config.holdings, actor, () => new ApiError(503, 'NATIVE_FILES_COMMAND_INVALID', 'The native Files command key is invalid.'));
  if (!holding || !validActorId(actor.userId) || !validActorId(actor.assignmentId) || typeof kind !== 'string' || !kind || kind.length > 120 ||
      !/^[a-zA-Z0-9:_.-]{8,180}$/.test(key))
    throw new ApiError(503, 'NATIVE_FILES_COMMAND_INVALID', 'The native Files command key is invalid.');
  if (
    !/^[A-Za-z0-9_.-]{1,180}$/.test(receipt.operation) ||
    typeof receipt.recordId !== 'string' || receipt.recordId.length < 1 || receipt.recordId.length > 200 ||
    /[\x00-\x1f]/.test(receipt.recordId) ||
    !/^[0-9a-f]{64}$/.test(receipt.requestHash) ||
    !receipt.authority || typeof receipt.authority !== 'object' || Array.isArray(receipt.authority) ||
    Buffer.byteLength(JSON.stringify(receipt.result), 'utf8') > 64 * 1024 ||
    Buffer.byteLength(JSON.stringify(receipt.authority), 'utf8') > 16 * 1024
  ) throw new ApiError(503, 'NATIVE_FILES_COMMAND_INVALID', 'The native Files receipt is invalid.');
  const headers: Record<string, string> = {
    host: new URL(holding.origin).host,
    origin: holding.origin,
    'idempotency-key': key,
    'x-erpx-context-company': actor.companyId,
    'x-erpx-context-user': actor.userId,
    'x-erpx-context-assignment': actor.assignmentId,
  };
  if (actor.branchId) headers['x-erpx-workspace-branch'] = actor.branchId;
  if (actor.departmentId) headers['x-erpx-workspace-department'] = actor.departmentId;
  const body = JSON.stringify({
    kind, values, now, companyId: actor.companyId,
    operation: receipt.operation,
    recordId: receipt.recordId,
    requestHash: receipt.requestHash,
    result: receipt.result,
    authority: receipt.authority,
  });
  if (Buffer.byteLength(body, 'utf8') > 256 * 1024)
    throw new ApiError(503, 'NATIVE_FILES_COMMAND_INVALID', 'The native Files command is too large.');
  let response: { status: number; value: unknown };
  try {
    response = await post(
      new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/files/${database ? 'command-plan' : 'commands'}`, config.privateBaseUrl),
      headers,
      body,
      config.timeoutMs,
    );
  } catch { throw new ApiError(503, 'NATIVE_FILES_UNAVAILABLE', 'The native Files service is unavailable.'); }
  if (database) {
    const planned = response.value as
      | { data?: { statements?: { sql?: unknown; values?: unknown }[] }; error?: { code?: string; message?: string } }
      | null;
    if (response.status !== 200 || !Array.isArray(planned?.data?.statements))
      throw new ApiError(response.status, planned?.error?.code ?? 'NATIVE_FILES_FAILED', planned?.error?.message ?? 'The native Files plan failed.');
    const statements = planned.data.statements.map(statement => {
      if (typeof statement.sql !== 'string' || !Array.isArray(statement.values))
        throw new ApiError(503, 'NATIVE_FILES_RESPONSE_INVALID', 'The native Files plan was invalid.');
      return { sql: statement.sql, values: statement.values };
    });
    await executeNativePlan(database, statements);
    return { rows: 0 };
  }
  const payload = response.value as
    | { data?: NativeResult; error?: { code?: string; message?: string } }
    | null;
  if (response.status !== 200 || !payload?.data || typeof payload.data.rows !== 'number')
    throw new ApiError(response.status, payload?.error?.code ?? 'NATIVE_FILES_FAILED', payload?.error?.message ?? 'The native Files request failed.');
  const data = payload.data;
  if (data.rows < 0 || (data.row !== undefined && (typeof data.row !== 'object' || data.row === null))
    || (data.batch !== undefined && !Array.isArray(data.batch)))
    throw new ApiError(503, 'NATIVE_FILES_RESPONSE_INVALID', 'The native Files response was invalid.');
  return data;
}

type NativeFinanceAttachmentBindingInput = Readonly<{
  targetType: string;
  targetId: string;
  expectedVersion: number;
  linkIds: readonly string[];
  now: number;
}>;

type NativeFinanceAttachmentBindingResult = Readonly<{
  setId: string;
  linkIds: string[];
  targetType: string;
  targetId: string;
  version: number;
  changed: boolean;
  replay: boolean;
  commandId: string;
}>;

/**
 * The ONE whole-command Finance attachment binding. Guard, Files set/link bind
 * and the Finance version step execute in a single serializable Rust unit on
 * the mounted route; this transport carries typed facts only, never SQL, and
 * uses the caller's one Idempotency-Key as the command identity. A missing or
 * malformed reply fails closed with no TypeScript fallback.
 */
export async function nativeFinanceAttachmentBinding(
  actor: WorkContext,
  key: string,
  input: NativeFinanceAttachmentBindingInput,
): Promise<NativeFinanceAttachmentBindingResult> {
  const config = configuration();
  const holding = selectHolding(config.holdings, actor, () => new ApiError(503, 'NATIVE_FILES_COMMAND_INVALID', 'The native Finance attachment binding key is invalid.'));
  if (!holding || !/^[a-zA-Z0-9:_.-]{8,180}$/.test(key))
    throw new ApiError(503, 'NATIVE_FILES_COMMAND_INVALID', 'The native Finance attachment binding key is invalid.');
  const rawPermissions = actor.iam?.permissions;
  const rawCount = Array.isArray(rawPermissions) ? rawPermissions.length : 0;
  const permissions = (Array.isArray(rawPermissions) ? rawPermissions : []).filter(
    p => typeof p === 'string' && p.length >= 1 && p.length <= 128 && /^[A-Za-z0-9._-]+$/.test(p),
  );
  const permissionsValid =
    rawCount >= 1 && rawCount <= 512 &&
    permissions.length >= 1 && permissions.length <= 512 &&
    permissions.join(',').length <= 8192;
  if (
    !/^[a-z0-9_]{1,96}$/.test(input.targetType) ||
    !/^[A-Za-z0-9:._-]{1,400}$/.test(input.targetId) ||
    !Number.isSafeInteger(input.expectedVersion) || input.expectedVersion <= 0 ||
    !Number.isSafeInteger(input.now) || input.now <= 0 ||
    !Array.isArray(input.linkIds) || input.linkIds.length < 1 || input.linkIds.length > 100 ||
    !input.linkIds.every(id => typeof id === 'string' && /^[A-Za-z0-9:._-]{1,400}$/.test(id)) ||
    !validActorId(actor.userId) || !validActorId(actor.assignmentId) || !actor.role || !actor.assignmentScope ||
    !permissionsValid
  )
    throw new ApiError(503, 'NATIVE_FILES_COMMAND_INVALID', 'The native Finance attachment binding is invalid.');
  const headers: Record<string, string> = {
    host: new URL(holding.origin).host,
    origin: holding.origin,
    'idempotency-key': key,
    'x-erpx-context-company': actor.companyId,
    'x-erpx-context-user': actor.userId,
    'x-erpx-context-assignment': actor.assignmentId,
    'x-erpx-context-role': actor.role,
    'x-erpx-context-scope-kind': actor.assignmentScope,
    'x-erpx-context-permissions': permissions.join(','),
  };
  const body = JSON.stringify({
    targetType: input.targetType,
    targetId: input.targetId,
    expectedVersion: input.expectedVersion,
    linkIds: input.linkIds,
    userId: actor.userId,
    assignmentId: actor.assignmentId,
    role: actor.role,
    scopeKind: actor.assignmentScope,
    now: input.now,
  });
  let response: { status: number; value: unknown };
  try {
    response = await post(
      new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/files/finance-attachment-binding`, config.privateBaseUrl),
      headers,
      body,
      config.timeoutMs,
    );
  } catch {
    throw new ApiError(503, 'NATIVE_FILES_UNAVAILABLE', 'The native Files service is unavailable.');
  }
  const payload = response.value as {
    ok?: unknown;
    data?: Record<string, unknown>;
    error?: { code?: string; message?: string };
  } | null;
  const data = response.status === 200 ? payload?.data : undefined;
  if (
    !data || payload?.ok !== true ||
    typeof data.setId !== 'string' || !data.setId ||
    !Array.isArray(data.linkIds) || !data.linkIds.every(id => typeof id === 'string') ||
    typeof data.targetType !== 'string' || typeof data.targetId !== 'string' ||
    !Number.isSafeInteger(data.version) || (data.version as number) <= 0 ||
    typeof data.changed !== 'boolean' || typeof data.replay !== 'boolean' ||
    data.commandId !== key ||
    Object.keys(data).some(field => ['sql', 'statements', 'sequencing', 'plan'].includes(field))
  )
    throw new ApiError(
      response.status,
      payload?.error?.code ?? 'NATIVE_FILES_RESPONSE_INVALID',
      payload?.error?.message ?? 'The native Finance attachment binding reply was invalid.',
    );
  return {
    setId: data.setId as string,
    linkIds: data.linkIds as string[],
    targetType: data.targetType as string,
    targetId: data.targetId as string,
    version: data.version as number,
    changed: data.changed as boolean,
    replay: data.replay as boolean,
    commandId: data.commandId as string,
  };
}

function result<T>(rows: number, row?: unknown): SqlResult<T> {
  return { results: row === undefined ? [] : [row as T], success: true, meta: { changes: rows, duration: 0 } };
}

/**
 * Synchronous, SqlStatement-shaped native-write descriptor. It satisfies the
 * retained synchronous SocialHomeRepository<SqlStatement> interface and caller
 * batches, but carries NO SQL — only a typed owner kind and positional values.
 * The shared native-effects resolver recognizes `__nativeWrite` and executes
 * run() through the one axum Files command in the batch's Company context.
 */
type NativeWrite = SqlStatement & {
  readonly __nativeWrite: true;
  readonly kind: string;
  readonly values: unknown[];
  operation?: string;
  key?: string;
  context?: NativeContext;
  withContext(context: NativeContext): NativeWrite;
  planStatement(): Promise<SqlStatement>;
};

export function nativeWrite(kind: string, values: unknown[]): NativeWrite {
  const descriptor: NativeWrite = {
    __nativeWrite: true,
    kind,
    values,
    context: undefined,
    withContext(context) { descriptor.context = { ...descriptor.context, ...context }; return descriptor; },
    async planStatement() {
      const db = descriptor.context?.db;
      if (!db) throw new ApiError(503, 'NATIVE_FILES_UNAVAILABLE', 'The native Files plan requires the caller unit.');
      const base = effective(kind, descriptor.values, descriptor.context);
      const key = descriptor.key ?? base.key;
      if (!/^[a-zA-Z0-9:_-]{1,180}$/.test(key)) throw new ApiError(503, 'NATIVE_FILES_COMMAND_INVALID', 'The native Files command key is invalid.');
      const planned = await fetchPlan(base.config, base.holding, base.companyId, key, base.now, kind, descriptor.values, descriptor.operation, resolveActor(descriptor.context, base.holding), callerUnit(db));
      if (!('statements' in planned) || planned.statements.length !== 1) throw new ApiError(503, 'NATIVE_FILES_PLAN_INVALID', 'The native Files plan cannot run as one batched statement.');
      return nativeStatement(db, planned.statements[0]!);
    },
    bind(...extra) {
      (descriptor as unknown as { values: unknown[] }).values = [...descriptor.values, ...extra];
      return descriptor;
    },
    async run<T>() {
      const outcome = await dispatch(kind, descriptor.values, descriptor.context, descriptor.operation, descriptor.key);
      return result<T>(outcome.rowsAffected ?? outcome.rows, outcome.row);
    },
    async first<T>() {
      const outcome = await dispatch(kind, descriptor.values, descriptor.context, descriptor.operation, descriptor.key);
      return (outcome.row as T) ?? null;
    },
    async all<T>() {
      const outcome = await dispatch(kind, descriptor.values, descriptor.context, descriptor.operation, descriptor.key);
      if (Array.isArray(outcome.batch))
        return { results: outcome.batch as T[], success: true, meta: { changes: outcome.rows, duration: 0 } };
      return result<T>(outcome.rowsAffected ?? outcome.rows, outcome.row);
    },
    async raw<T>() { return [] as T[]; },
  };
  return descriptor;
}

/** Owner-planned caller-unit assertion. The Files plan route returns the fixed
 * command_assertions write for a registered guard kind; this descriptor
 * executes it on the caller's open unit so the guard observes uncommitted rows. */
export function nativeFilesGuard(kind: string, key: string, step: string, values: readonly unknown[]): NativeWrite {
  const descriptor = nativeWrite(kind, [...values]) as NativeWrite & { operation?: string; key?: string };
  descriptor.operation = step;
  descriptor.key = key;
  return descriptor;
}

function isNativeWrite(value: unknown): value is NativeWrite {
  return !!value && typeof value === 'object' && (value as NativeWrite).__nativeWrite === true;
}

/** Execute native descriptors with the current command context; keep real statements. */
export async function resolveNativeEffects<T>(
  effects: T[],
  context: NativeContext,
): Promise<{ statements: Exclude<T, NativeWrite>[]; native: SqlResult[] }> {
  const statements: Exclude<T, NativeWrite>[] = [];
  const native: SqlResult[] = [];
  for (const effect of effects) {
    const guardFlag = effect as unknown as { __nativeGuard?: unknown; withContext?: unknown };
    const isGuard = !isNativeWrite(effect) && guardFlag?.__nativeGuard === true && typeof guardFlag?.withContext === 'function';
    if (isNativeWrite(effect) || isGuard) {
      const stamp = (effect as unknown as NativeWrite).context ?? {};
      const merged: Record<string, unknown> = { ...context };
      for (const [field, value] of Object.entries(stamp)) if (value !== undefined) merged[field] = value;
      if ((stamp.holdingId !== undefined || stamp.holdingSlug !== undefined) && stamp.companyId === undefined) delete merged.companyId;
      if (stamp.systemActor === true && stamp.userId === undefined && stamp.assignmentId === undefined) { delete merged.userId; delete merged.assignmentId; }
      else if ((stamp.userId === undefined) !== (stamp.assignmentId === undefined)) {
        if (stamp.userId === undefined) delete merged.userId; else delete merged.assignmentId;
      }
      if (isGuard) merged.key = undefined;
      const outcome = await (effect as unknown as NativeWrite).withContext(merged as NativeContext).run();
      native.push(outcome as SqlResult);
    } else statements.push(effect as Exclude<T, NativeWrite>);
  }
  return { statements, native };
}
