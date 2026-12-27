import 'server-only';
import { randomUUID } from 'node:crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import { nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import type { SqlValueRow } from '@erpx/platform-runtime-server/public/runtime/sql';
import { assertionPlan } from '@erpx/workflow-server/public/command-assertions';

/**
 * Native POS owner-write transport for the owner-wide retirement slice, also
 * serving the retired owner read literals.
 *
 * The SQL for every retired write and for the retired read-only approval-queue
 * kinds lives in the Rust owner registry
 * (`erpx-server-pos::adapters::owner_writes`). This bridge asks the one axum
 * owner router for the authoritative statement by typed `kind`, then binds
 * it on the caller's existing SqlDatabase. The caller executes it inside the
 * same transaction that carries the POS receipt/audit/outbox effects: full
 * parity with the retired `run(db, sql, ...)` / `all(db, sql, ...)` helpers,
 * with no TypeScript SQL, no mirror and no fallback writer/reader. An
 * unconfigured or failing native service fails closed; it never writes or
 * reads locally. Read kinds return rows only (enforced by a Rust unit test);
 * permission checks stay in the TypeScript application and transport never
 * substitutes for the check.
 */
type Reconciliation = Readonly<{ systemUserId: string; systemAssignmentId: string; kinds: readonly string[] }>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; testReconciliation?: Reconciliation }>;

const reconciliationScopes: Readonly<Record<string, string>> = {
  pos_read_attachment_backfill_images: 'system',
  attach_stagebackfillspecializedattachmentseffect13_5: 'system',
};
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function validActorId(value: unknown): value is string {
  return typeof value === 'string' && value.length > 0 && value.length <= 200 && /^[A-Za-z0-9\-_.:]+$/.test(value);
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

function reconciliation(value: unknown): Reconciliation {
  if (!isRecord(value) || Object.keys(value).length !== 3 || !Object.hasOwn(value, 'systemUserId') || !Object.hasOwn(value, 'systemAssignmentId') || !Object.hasOwn(value, 'kinds'))
    throw new Error('invalid');
  const { systemUserId, systemAssignmentId, kinds } = value;
  if (
    !validActorId(systemUserId) ||
    !validActorId(systemAssignmentId) ||
    (systemUserId === 'system:attachment-reconciliation' && systemAssignmentId === 'system:attachment-reconciliation') ||
    !Array.isArray(kinds) ||
    kinds.length === 0
  )
    throw new Error('invalid');
  const seen = new Set<string>();
  for (const kind of kinds) {
    if (typeof kind !== 'string' || !Object.hasOwn(reconciliationScopes, kind) || seen.has(kind)) throw new Error('invalid');
    seen.add(kind);
  }
  return { systemUserId, systemAssignmentId, kinds: [...seen] };
}
function disposableReconciliationEnvironment(): boolean {
  const shared = process.env.NODE_ENV === 'development'
    && process.env.ERPX_ENVIRONMENT === 'local'
    && process.env.ERPX_ATTACHMENTS_V2 === 'false'
    && process.env.ERPX_ATTACHMENT_UPLOAD_FREEZE === 'true'
    && Boolean(process.env.ERPX_DATABASE_MANIFEST)
    && Boolean(process.env.ERPX_DATA_DIR)
    && Boolean(process.env.ERPX_REPOSITORY_ROOT);
  if (!shared) return false;
  if (process.env.ERPX_PROCESS_ROLE === 'app' && process.env.ERPX_PUBLIC_ORIGIN === 'http://localhost:3100') return true;
  const run = process.env.ERPX_BROWSER_SIMULATION_RUN_ID ?? '';
  const port = process.env.ERPX_BROWSER_SIMULATION_PORT ?? '';
  return (process.env.ERPX_PROCESS_ROLE === undefined || process.env.ERPX_PROCESS_ROLE === 'app')
    && /^[a-f0-9]{12}$/.test(run)
    && (port === '3102' || port === '3104')
    && process.env.ERPX_PUBLIC_ORIGIN === `http://127.0.0.1:${port}`
    && (process.env.ERPX_DATA_DIR ?? '').endsWith(`/.runtime/browser/${run}`);
}
type Statement = Readonly<{ sql: string; values: unknown[] }>;
type StatementResponse = { data?: Statement; error?: { code?: string; message?: string } };
type ErrorResponse = { error?: { code?: string; message?: string } };
type NativeContext = {
  holdingId?: string;
  db?: SqlDatabase;
  companyId?: string;
  key?: string;
  now?: number;
};

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
  if (!raw)
    throw new ApiError(503, 'NATIVE_POS_OWNER_UNAVAILABLE', 'The native POS owner service is unavailable.');
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!isRecord(parsed) || Object.keys(parsed).some((key) => key !== 'privateBaseUrl' && key !== 'timeoutMs' && key !== 'testReconciliation'))
      throw new Error('invalid');
    const base = new URL(String(parsed.privateBaseUrl ?? ''));
    const port = Number(base.port);
    if (
      base.protocol !== 'http:' ||
      !['127.0.0.1', '::1', '[::1]', 'localhost'].includes(base.hostname) ||
      !base.port ||
      base.username ||
      base.password ||
      parsed.privateBaseUrl !== base.origin ||
      reservedPorts.has(port) ||
      (port >= 3200 && port <= 3299) ||
      typeof parsed.timeoutMs !== 'number' ||
      !Number.isSafeInteger(parsed.timeoutMs) ||
      parsed.timeoutMs < 250 ||
      parsed.timeoutMs > 30_000
    )
      throw new Error('invalid');
    const optedIn = Object.hasOwn(parsed, 'testReconciliation') ? reconciliation(parsed.testReconciliation) : undefined;
    if (optedIn && !disposableReconciliationEnvironment()) throw new Error('invalid');
    return {
      privateBaseUrl: base.origin,
      timeoutMs: parsed.timeoutMs,
      ...(optedIn ? { testReconciliation: optedIn } : {}),
    };
  } catch {
    throw new ApiError(503, 'NATIVE_POS_OWNER_CONFIGURATION_INVALID', 'Native POS owner transport is misconfigured.');
  }
}

function systemActorHeaders(config: Settings, scope: string, kind: string): Record<string, string> {
  const optedIn = config.testReconciliation;
  if (!optedIn || !Object.hasOwn(reconciliationScopes, kind) || reconciliationScopes[kind] !== scope || !optedIn.kinds.includes(kind)) return {};
  return { 'x-erpx-context-user': optedIn.systemUserId, 'x-erpx-context-assignment': optedIn.systemAssignmentId };
}

/** Fetch the authoritative owner SQL/values for a typed kind. The SQL is
 * executed only by the caller's statement/guard/effect port, never here. */
export async function nativePosPlan(company: string, kind: string, values: unknown[]): Promise<Statement> {
  const config = configuration();
  // Company-free POS drains (companyId null) still need a transport scope. The
  // owner statement registry ignores the Company: recon kinds use `system`,
  // ordinary kinds use `pos-system`, neither inventing a real Company.
  const scope = company || (Object.hasOwn(reconciliationScopes, kind) ? 'system' : 'pos-system');
  let response: Response;
  try {
    response = await nativeRequest(
      new URL(`/api/v1/companies/${encodeURIComponent(scope)}/pos/owner-write`, config.privateBaseUrl),
      {
        method: 'POST',
        headers: {
          'content-type': 'application/json',
          'idempotency-key': randomUUID(),
          'x-erpx-context-company': scope,
          ...systemActorHeaders(config, scope, kind),
        },
        body: JSON.stringify({ company: scope, kind, values }),
      },
      config.timeoutMs,
    );
  } catch {
    throw new ApiError(503, 'NATIVE_POS_OWNER_UNAVAILABLE', 'The native POS owner service is unavailable.');
  }
  let payload: StatementResponse | null = null;
  try { payload = (await response.json()) as StatementResponse; } catch { /* bounded failure below */ }
  if (!response.ok || !payload?.data) {
    throw new ApiError(response.status, payload?.error?.code ?? 'NATIVE_POS_OWNER_FAILED', payload?.error?.message ?? 'The POS owner write failed.');
  }
  if (typeof payload.data.sql !== 'string' || !Array.isArray(payload.data.values))
    throw new ApiError(503, 'NATIVE_POS_OWNER_RESPONSE_INVALID', 'The native POS owner write was invalid.');
  return { sql: payload.data.sql, values: payload.data.values };
}

async function statement(db: SqlDatabase, company: string, kind: string, values: unknown[]): Promise<SqlStatement> {
  return nativeStatement(db, await nativePosPlan(company, kind, values));
}

/** Execute an owner write on the caller's unit (retired `run` parity). */
export async function nativePosRun(db: SqlDatabase, company: string, kind: string, values: unknown[]) {
  return (await statement(db, company, kind, values)).run();
}

/** Execute a `... RETURNING` owner write on the caller's unit (retired `one` parity). */
export async function nativePosOne<T = Record<string, unknown>>(db: SqlDatabase, company: string, kind: string, values: unknown[]): Promise<T | null> {
  return (await statement(db, company, kind, values)).first<T>();
}

/** Execute a read-only owner statement on the caller's unit (retired `all` parity). */
export async function nativePosAll(db: SqlDatabase, company: string, kind: string, values: unknown[]): Promise<SqlValueRow[]> {
  return (await (await statement(db, company, kind, values)).all<SqlValueRow>()).results;
}

/** Return a bound owner statement for callers that batch multiple effects. */
export async function nativePosStatement(db: SqlDatabase, company: string, kind: string, values: unknown[]) {
  return statement(db, company, kind, values);
}

/** Return a bound owner lock statement. The caller batches it in the original
 * lock order; the lease text is selected by the Rust owner registry. */
export async function nativePosLock(
  db: SqlDatabase,
  company: string,
  kind: string,
  values: unknown[] = [],
): Promise<SqlStatement> {
  return statement(db, company, kind, values);
}

/**
 * Owner-planned deferred effect for callers that build statements
 * synchronously. The caller supplies the open unit through `withContext`
 * (merged); the SQL is fetched by typed kind at run time and executed on
 * that unit, so no TypeScript SQL, mirror or fallback exists.
 */
export function nativePosEffect(kind: string, values: unknown[]): SqlStatement {
  const bound = [...values];
  const context: NativeContext = {};
  const run = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const database = context.db;
    if (!database)
      throw new ApiError(503, 'NATIVE_POS_OWNER_UNIT_REQUIRED', 'The POS owner effect requires its caller unit.');
    return (await statement(database, context.companyId ?? '', kind, bound)).run();
  };
  const descriptor = {
    __nativeWrite: true as const,
    withContext(next: NativeContext) { Object.assign(context, next); return descriptor; },
    bind(...extra: unknown[]) { bound.push(...extra); return descriptor; },
    async run() { return run(); },
    async first<T = Record<string, unknown>>(): Promise<T | null> {
      const result = await run();
      return (result.results[0] as T | undefined) ?? null;
    },
    async all<T = Record<string, unknown>>(): Promise<SqlResult<T>> {
      return (await run()) as unknown as SqlResult<T>;
    },
    async raw<T = unknown[]>(): Promise<T[]> { return [] as T[]; },
  };
  return descriptor as unknown as SqlStatement;
}

/**
 * Owner-planned command assertion. The guard SQL is fetched by typed kind and
 * wrapped by the unchanged Workflow `assertionPlan` writer on the caller's
 * command key, so the retired `assertion(...)` call shape is preserved without
 * a TypeScript SQL literal. Caller-unit flushes supply
 * `{holdingId, companyId, db, key, now}` through withContext (merged); the
 * merged context is forwarded to the Workflow assertion with creation
 * defaults filled, exactly as this descriptor always did — planning stays on
 * the creation Company, as before.
 */
export function nativePosGuard(
  db: SqlDatabase,
  company: string,
  kind: string,
  key: string,
  step: string,
  values: unknown[],
): SqlStatement {
  const bound = [...values];
  const context: NativeContext = {};
  const run = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const database = context.db ?? db;
    const planned = await nativePosPlan(company, kind, bound);
    return assertionPlan(database, context.key ?? key, step, planned)
      .withContext({
        ...context,
        db: database,
        companyId: context.companyId ?? company,
        key: context.key ?? key,
        now: context.now ?? Date.now(),
      })
      .run();
  };
  const descriptor = {
    __nativeWrite: true as const,
    withContext(next: NativeContext) { Object.assign(context, next); return descriptor; },
    bind(...extra: unknown[]) { bound.push(...extra); return descriptor; },
    async run() { return run(); },
    async first<T = Record<string, unknown>>(): Promise<T | null> {
      const result = await run();
      return (result.results[0] as T | undefined) ?? null;
    },
    async all<T = Record<string, unknown>>(): Promise<SqlResult<T>> {
      return (await run()) as unknown as SqlResult<T>;
    },
    async raw<T = unknown[]>(): Promise<T[]> { return [] as T[]; },
  };
  return descriptor as unknown as SqlStatement;
}

/**
 * Synchronous native-write descriptor for repository effects that are built
 * synchronously and later resolved into a batch. Carries a typed owner kind
 * and positional values only — never SQL, a mirror or a TypeScript fallback.
 * The shared native-effects resolver recognizes `__nativeWrite` and executes
 * `run()` through this axum owner command in the batch's Company context.
 */
type PosNativeWrite = {
  readonly __nativeWrite: true;
  readonly kind: string;
  readonly values: unknown[];
  context?: { companyId: string; key: string; now: number };
  withContext(context: { companyId: string; key: string; now: number }): PosNativeWrite;
  run(): Promise<{ rows: number; row?: unknown; rowsAffected?: number }>;
  first<T = unknown>(): Promise<T | undefined>;
  all<T = unknown>(): Promise<T[]>;
};

export function nativePosWrite(kind: string, values: unknown[]): PosNativeWrite {
  const descriptor: PosNativeWrite = {
    __nativeWrite: true,
    kind,
    values,
    withContext(context) { descriptor.context = context; return descriptor; },
    async run() {
      const config = configuration();
      const supplied = descriptor.context;
      // Migration batches may supply an empty Company; the owner unit is still
      // the caller's Holding write database, so a stable system Company label
      // is sufficient for the private route's Company-keyed backend lookup.
      const context = {
        companyId: supplied?.companyId || (Object.hasOwn(reconciliationScopes, kind) ? 'system' : 'pos-system'),
        key: supplied?.key || 'pos-owner-' + randomUUID(),
        now: supplied?.now || Date.now(),
      };
      let response: Response;
      try {
        response = await fetch(
          `${config.privateBaseUrl}/api/v1/companies/${encodeURIComponent(context.companyId)}/pos/owner-write`,
          {
            method: 'POST',
            headers: {
              'content-type': 'application/json',
              'idempotency-key': context.key,
              'x-erpx-context-company': context.companyId,
              ...systemActorHeaders(config, context.companyId, kind),
            },
            body: JSON.stringify({ company: context.companyId, kind, values, now: context.now }),
            cache: 'no-store',
            signal: AbortSignal.timeout(config.timeoutMs),
          },
        );
      } catch {
        throw new ApiError(503, 'NATIVE_POS_OWNER_UNAVAILABLE', 'The native POS owner service is unavailable.');
      }
      let payload: ErrorResponse | null = null;
      try { payload = (await response.json()) as ErrorResponse; } catch { /* bounded failure below */ }
      if (!response.ok)
        throw new ApiError(response.status, payload?.error?.code ?? 'NATIVE_POS_OWNER_FAILED', payload?.error?.message ?? 'The POS owner write failed.');
      return { rows: 1, rowsAffected: 1 };
    },
    async first<T = unknown>() {
      return (await descriptor.run()).row as T | undefined;
    },
    async all<T = unknown>() {
      const result = await descriptor.run();
      return Array.from({ length: result.rowsAffected ?? result.rows }, () => ({} as T));
    },
  };
  return descriptor;
}
