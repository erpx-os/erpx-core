import 'server-only';
import { createHash } from 'node:crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { assertionPlan } from '@erpx/workflow-server/public/command-assertions';
import { executeNativeBatch, nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';

/**
 * Strict owner transport for the native Support `command-plan` read route.
 *
 * The axum owner plans the exact statement for a registered read kind; this
 * bridge emits no SQL, accepts no SQL from a caller, and executes the returned
 * statement on the caller's already-open unit so the read observes uncommitted
 * effects in the caller's serializable transaction. Read kinds carry no
 * receipt/audit/outbox ledger. Missing configuration or any configured failure
 * fails closed with no TypeScript fallback.
 */
type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId: string; companyId: string }>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;

/** Read-kind ids shared with the Rust read registry in `native_support_read_sql.rs`. */
const SUPPORT_RD_TICKET_EVENT_HISTORY = 'support_rd_ticket_event_history';
const SUPPORT_RD_INCIDENT_EVENT_HISTORY = 'support_rd_incident_event_history';
const SUPPORT_RD_SLA_WORKSPACE_TICKETS = 'support_rd_sla_workspace_tickets';
const SUPPORT_RD_SLA_POLICY_WORKSPACE = 'support_rd_sla_policy_workspace';
const SUPPORT_RD_SALES_CUSTOMER_SOURCE_CASES = 'support_rd_sales_customer_source_cases';
const SUPPORT_RD_TICKET_PORTAL_IMAGE_CORE = 'support_rd_ticket_portal_image_core';

/** Lock-kind ids shared with the Rust lock registry in
 * `native_support_lock_sql.rs`. Locks are planned, returned as prepared
 * statements and batched by the caller on its already-open unit. */

/** Registered caller-unit guard conditions. The owner plans the fixed boolean
 * expression; callers hand it to the unchanged Workflow assertion writer on
 * their own open unit. No guard SQL is composed in TypeScript. */
/** Fragment kinds are planned but never executed by this bridge: the caller
 * appends one closed tail shape and executes the composed statement on its own
 * open unit. The server's `tailBindCounts` is authoritative. */
const FRAGMENT_KINDS: ReadonlySet<string> = new Set([
  'support_rd_ticket_portal_valid_bindings',
  'support_rd_ticket_portal_customer_purchase',
]);

/** Fixed arity of every registered kind, mirrored from the Rust read registry.
 * The command-plan route re-validates it; rejecting a mismatch here avoids an
 * unneeded round trip and keeps no SQL fallback on the caller. */
const BIND_COUNTS: Readonly<Record<string, number>> = {
  'support_rd_service_coverage_history': 1,
  'support_rd_service_team_coverage': 5,
  'support_rd_service_team_name': 2,
  'support_rd_ticket_portal_response': 1,
  'support_rd_ticket_portal_acknowledged_at': 2,
  'support_rd_ticket_portal_decision_replay': 6,
  'support_rd_ticket_portal_response_replay': 5,
  'support_rd_ticket_portal_ticket_image': 1,
  'support_rd_ticket_portal_installed': 0,
  [SUPPORT_RD_TICKET_EVENT_HISTORY]: 1,
  [SUPPORT_RD_INCIDENT_EVENT_HISTORY]: 1,
  'support_rd_ticket_incident_links': 1,
  'support_rd_incident_ticket_links': 1,
  'support_rd_incident_ticket_candidates': 4,
  [SUPPORT_RD_SLA_WORKSPACE_TICKETS]: 5,
  'support_rd_sla_policy_approved': 1,
  [SUPPORT_RD_SLA_POLICY_WORKSPACE]: 2,
  'support_rd_portal_bindings_installed': 0,
  'support_rd_support_package_portal_bindings': 2,
  'support_rd_support_package_obligation_facts': 6,
  'support_rd_ticket_source_image': 2,
  'support_rd_attachment_migration_scope': 1,
  'support_rd_service_team_options': 1,
  'support_rd_service_team_option_history': 2,
  'support_rd_service_team_option_handlers': 2,
  'support_rd_service_team_option_coverage': 2,
  'support_rd_calendar_support_tickets': 20,
  'support_rd_calendar_support_incidents': 19,
  'support_rd_exec_ticket_metric': 16,
  'support_rd_exec_incident_metric': 12,
  'support_rd_sales_support_counts': 14,
  'support_rd_sales_open_support_cases': 14,
  [SUPPORT_RD_SALES_CUSTOMER_SOURCE_CASES]: 12,
  'support_rd_evidence_items': 1,
  'support_rd_sla_alerts': 6,
  'support_rd_ticket_recipients': 6,
  'support_rd_customer_contact_notes': 2,
  'support_rd_service_team_members_named': 2,
  'support_rd_work_team_coverage': 8,
  'support_rd_service_scope_company': 2,
  'support_rd_service_scope_branch': 2,
  'support_rd_service_scope_department': 3,
  'support_rd_service_member': 4,
  'support_rd_company_member': 2,
  'support_rd_service_team_snapshot': 4,
  'support_rd_service_team_option_nodes': 6,
  'support_rd_ticket_by_id': 9,
  'support_rd_incident_by_id': 10,
  'support_rd_ticket_work': 8,
  'support_rd_incident_work': 9,
  'support_rd_incident_workspace': 8,
  'support_rd_sales_ticket_workspace': 5,
  'support_rd_exec_incident_evidence_search': 15,
  'support_rd_exec_ticket_evidence_search_open': 18,
  'support_rd_exec_ticket_evidence_search_overdue': 18,
  'support_rd_exec_ticket_evidence_read_open': 12,
  'support_rd_exec_ticket_evidence_read_overdue': 12,
  'support_rd_evidence_eligibility': 2,
  'support_rd_ticket_portal_image_full': 1,
  [SUPPORT_RD_TICKET_PORTAL_IMAGE_CORE]: 1,
  'support_rd_ticket_portal_binding': 1,
  'support_rd_ticket_portal_customer_binding': 4,
  'support_rd_ticket_portal_customer_binding_prod': 4,
  'support_rd_ticket_portal_customer_binding_eng': 5,
  'support_rd_ticket_portal_workspace': 9,
  'support_rd_ticket_source_pos_ids': 8,
  'support_rd_ticket_source_pos_ids_enforced': 8,
  'support_rd_ticket_source_pms_ids': 13,
  'support_rd_ticket_source_pms_ids_enforced': 13,
};

/** Fixed arity of every registered caller-unit lock kind, mirrored from the
 * Rust lock registry. The lock-plan route re-validates it. */
const LOCK_BIND_COUNTS: Readonly<Record<string, number>> = {
  'support_lock_ticket_portal_unit': 0,
  'support_lock_ticket_portal_company': 1,
  'support_lock_ticket_portal_sources': 0,
  'support_lock_support_package_command': 0,
  'support_lock_support_package_obligation': 0,
  'support_lock_support_package_portal': 0,
  'support_lock_portal_preview_source': 0,
  'support_lock_ticket_source_row': 2,
};

/** Fixed arity of every registered caller-unit guard condition, mirrored from
 * the Rust guard registry. */
const GUARD_BIND_COUNTS: Readonly<Record<string, number>> = {
  'support_gd_service_team_authority': 5,
  'support_gd_evidence_manager': 8,
  'support_gd_evidence_owner': 8,
  'support_gd_ticket_version_access': 6,
  'support_gd_attachment_incident_version': 3,
};

const unavailable = (): never => {
  throw new ApiError(503, 'SUPPORT_NATIVE_READ_UNAVAILABLE', 'The native Support read service is unavailable.');
};
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const identifier = (v: unknown): v is string => typeof v === 'string' && v.length > 0 && new TextEncoder().encode(v).length <= 200;
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_SUPPORT_PLAN_CONFIG;
  if (!raw) return unavailable();
  let value: unknown;
  try { value = JSON.parse(raw); } catch { return unavailable(); }
  if (!record(value) || typeof value.privateBaseUrl !== 'string' || !Array.isArray(value.holdings)) return unavailable();
  if (typeof value.timeoutMs !== 'number' || !Number.isSafeInteger(value.timeoutMs) || value.timeoutMs < 250 || value.timeoutMs > 30_000) return unavailable();
  let base: URL;
  try { base = new URL(value.privateBaseUrl); } catch { return unavailable(); }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port ||
    reservedPorts.has(port) || (port >= 3200 && port <= 3299) || base.username || base.password ||
    value.privateBaseUrl !== base.origin
  ) return unavailable();
  const holdings = value.holdings.map((item: unknown) => {
    if (!record(item) || typeof item.origin !== 'string' || typeof item.holdingSlug !== 'string' ||
        typeof item.holdingId !== 'string' || typeof item.companyId !== 'string') return unavailable();
    let origin: URL;
    try { origin = new URL(item.origin); } catch { return unavailable(); }
    if (origin.protocol !== 'https:' || item.origin !== origin.origin || origin.username || origin.password ||
        !identifier(item.companyId) || !/^[a-z0-9_-]+$/.test(item.holdingSlug)) return unavailable();
    return { origin: item.origin, holdingSlug: item.holdingSlug, holdingId: item.holdingId, companyId: item.companyId };
  });
  if (holdings.length < 1 || holdings.length > 64) return unavailable();
  return { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs, holdings };
}

type PlannedSupportRead = { sql: string; values: readonly unknown[] };

async function plan(
  kind: string,
  values: readonly unknown[],
  fragment: boolean,
  guard = false,
  route: 'command-plan' | 'lock-plan' = 'command-plan',
): Promise<{ plan: PlannedSupportRead; tailBindCounts?: readonly number[] }> {
  if (route === 'lock-plan') {
    const binds = LOCK_BIND_COUNTS[kind];
    if (!kind.startsWith('support_lock_') || binds === undefined || values.length !== binds) {
      throw new ApiError(422, 'SUPPORT_NATIVE_LOCK_BINDS_INVALID', 'The native Support lock bind set does not match its registered kind.');
    }
  } else if (fragment) {
    if (!FRAGMENT_KINDS.has(kind) || values.length !== 0) {
      throw new ApiError(422, 'SUPPORT_NATIVE_READ_BINDS_INVALID', 'The native Support fragment bind set does not match its registered kind.');
    }
  } else if (guard) {
    const binds = GUARD_BIND_COUNTS[kind];
    if (binds === undefined || values.length !== binds) {
      throw new ApiError(422, 'SUPPORT_NATIVE_READ_BINDS_INVALID', 'The native Support guard bind set does not match its registered kind.');
    }
  } else {
    const binds = BIND_COUNTS[kind];
    if (binds === undefined || values.length !== binds) {
      throw new ApiError(422, 'SUPPORT_NATIVE_READ_BINDS_INVALID', 'The native Support read bind set does not match its registered kind.');
    }
  }
  const config = configuration();
  const holding = config.holdings[0]!;
  const key = (route === 'lock-plan' ? 'sup-lock-' : 'sup-read-') + createHash('sha256').update(kind).update('\u0000').update(JSON.stringify(values)).digest('hex').slice(0, 32);
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/support/${route}`, config.privateBaseUrl);
  let response: Response;
  try {
    response = await fetch(url, {
      method: 'POST',
      headers: {
        host: new URL(holding.origin).host,
        origin: holding.origin,
        'content-type': 'application/json',
        accept: 'application/json',
        'cache-control': 'no-cache',
        'idempotency-key': key,
        'x-erpx-context-company': holding.companyId,
      },
      body: JSON.stringify({ kind, values, now: Date.now() }),
      cache: 'no-store',
      redirect: 'error',
      signal: AbortSignal.timeout(config.timeoutMs),
    });
  } catch { return unavailable(); }
  if (response.status !== 200) {
    void response.body?.cancel().catch(() => undefined);
    const payload = await response.json().catch((): unknown => null);
    const err = record(payload) ? (payload as { error?: { code?: string; message?: string } }).error : undefined;
    if (response.status >= 400 && response.status < 500) {
      throw new ApiError(response.status, err?.code ?? 'SUPPORT_NATIVE_READ_FAILED', err?.message ?? 'The native Support read was rejected.');
    }
    return unavailable();
  }
  const payload = await response.json().catch((): unknown => null);
  const statements = record(payload) ? (payload as { data?: { statements?: unknown } }).data?.statements : undefined;
  if (!Array.isArray(statements) || statements.length !== 1) return unavailable();
  const statement = statements[0];
  if (!record(statement) || typeof statement.sql !== 'string' || !Array.isArray(statement.values)) return unavailable();
  if (guard) {
    if (statement.guard !== true) return unavailable();
    return { plan: { sql: statement.sql, values: statement.values } };
  }
  if (fragment) {
    const tails = statement.tailBindCounts;
    if (
      statement.fragment !== true || statement.values.length !== 0 || !Array.isArray(tails) ||
      tails.length < 1 || tails.length > 3 ||
      tails.some(value => !Number.isSafeInteger(value) || (value as number) < 0 || (value as number) > 64)
    ) return unavailable();
    return { plan: { sql: statement.sql, values: [] }, tailBindCounts: tails as number[] };
  }
  return { plan: { sql: statement.sql, values: statement.values } };
}

async function planAndRun<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<{ plan: PlannedSupportRead; result: SqlResult<T> }> {
  const { plan: planned } = await plan(kind, values, false);
  const results = await executeNativeBatch<T>(db, [planned]);
  return {
    plan: planned,
    result: results[0] ?? { results: [], success: true, meta: { changes: 0, duration: 0 } },
  };
}

/** Plan an owner read fragment without executing it. The caller must append
 * exactly one of the server-pinned tail shapes and run the composed statement
 * on its own open unit; no SQL crosses from the caller. */
export async function nativeSupportReadFragment(kind: string, tailBinds: number): Promise<string> {
  if (!FRAGMENT_KINDS.has(kind) || !Number.isSafeInteger(tailBinds) || tailBinds < 0 || tailBinds > 64) {
    throw new ApiError(422, 'SUPPORT_NATIVE_READ_TAIL_INVALID', 'The native Support read tail shape is invalid.');
  }
  const { plan: planned, tailBindCounts } = await plan(kind, [], true);
  if (!tailBindCounts?.includes(tailBinds)) {
    throw new ApiError(422, 'SUPPORT_NATIVE_READ_TAIL_INVALID', 'The native Support read tail shape is not registered.');
  }
  return planned.sql;
}

/** Plan an owner read in Rust and run it on the caller's open unit. Pure read:
 * the kind selects the SQL; only routing-scoped values cross the wire. */
export async function nativeSupportReadAll<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<SqlResult<T>> {
  return (await planAndRun<T>(kind, values, db)).result;
}

/** Single-row form of the strict native read. The kind selects the SQL; only
 * routing-scoped values cross the wire and no SQL fallback remains. */
export async function nativeSupportReadFirst<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<T | null> {
  return (await planAndRun<T>(kind, values, db)).result.results[0] ?? null;
}

/** Plan a fixed caller-unit lock in Rust and prepare it for the caller's open
 * unit. The caller batches the returned statements, preserving lock order. */
export async function nativeSupportLock(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<SqlStatement[]> {
  const { plan: planned } = await plan(kind, values, false, false, 'lock-plan');
  return [nativeStatement(db, planned)];
}

/** Plan one owner guard condition and hand it to the unchanged Workflow
 * assertion path on the caller's open unit. The condition is selected by the
 * Rust allow-list; this bridge accepts no SQL from a caller and keeps no
 * TypeScript guard mirror. */
export async function nativeSupportGuard(
  kind: string,
  key: string,
  step: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<SqlStatement> {
  const { plan: planned } = await plan(kind, values, false, true);
  return assertionPlan(db, key, step, planned);
}

/** Synchronous caller-unit guard descriptor for command builders that must
 * return fixed statement arrays. The owner guard is planned on first execution
 * on the caller's open unit; no SQL is composed in TypeScript. Caller-unit
 * flushes supply `{holdingId, companyId, db, key, now}` through withContext;
 * forward it merged with the creation defaults to the Workflow assertion so
 * it executes on that unit. Without a caller context the inner descriptor is
 * left untouched, preserving the prior fallback exactly. */
export function nativeSupportGuardEffect(
  kind: string,
  key: string,
  step: string,
  values: readonly unknown[],
  db: SqlDatabase,
): SqlStatement {
  let context: { holdingId?: string; companyId?: string; db?: SqlDatabase; key?: string; now?: number } | undefined;
  const bound = [...values];
  const execute = async (): Promise<SqlResult> => {
    const { plan: planned } = await plan(kind, bound, false, true);
    const guard = assertionPlan(context?.db ?? db, context?.key ?? key, step, planned);
    if (!context) return guard.run();
    return guard.withContext({
      ...context,
      db: context.db ?? db,
      key: context.key ?? key,
      now: context.now ?? Date.now(),
    }).run();
  };
  const descriptor = {
    __nativeWrite: true as const,
    kind,
    values: bound,
    bind(...extra: unknown[]) { bound.push(...extra); return descriptor; },
    withContext(next: { holdingId?: string; companyId?: string; db?: SqlDatabase; key?: string; now?: number }) { context = { ...context, ...next }; return descriptor; },
    run() { return execute(); },
    async first() { await execute(); return null; },
    async all() { return execute() as unknown as SqlResult; },
    async raw() { return [] as unknown[]; },
  };
  return descriptor as unknown as SqlStatement;
}

/** Fetch an owner-planned guard condition without binding a caller key. The
 * caller composes the unchanged Workflow assertion synchronously on its own
 * unit, so a snapshot factory can return fixed statement arrays. */
export async function nativeSupportGuardPlan(
  kind: string,
  values: readonly unknown[],
): Promise<{ sql: string; values: readonly unknown[] }> {
  const { plan: planned } = await plan(kind, values, false, true);
  return planned;
}

/** Same strict native plan, but also returns the owner-planned SQL for the
 * bounded executive metric source drill-down, which derives its source query
 * from the exact statement. The SQL still originates only in the native
 * registry; no SQL is accepted from the caller. */
export async function nativeSupportReadPlan<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<{ sql: string; values: readonly unknown[]; results: T[] }> {
  const { plan, result } = await planAndRun<T>(kind, values, db);
  return { sql: plan.sql, values: plan.values, results: result.results };
}

const MAX_EVENT_ROWS = 5000;
const eventRow = (value: unknown): Record<string, unknown> => {
  if (
    !record(value) || typeof value.id !== 'string' || !value.id ||
    typeof value.version !== 'number' || !Number.isSafeInteger(value.version) || value.version < 1 ||
    typeof value.action !== 'string' || !value.action
  ) return unavailable();
  return value;
};

/**
 * Strict fail-closed transport for the mounted native Support event-history
 * GET routes. The axum owner executes the `support_ticket_events` /
 * `support_incident_events` SELECT and returns the complete immutable row
 * projection. This bridge carries no SQL, accepts no SQL from a caller and
 * never falls back to the plan/execute bridge or a TypeScript reader: missing
 * or invalid configuration, an unregistered Holding/caller, a bad selector, a
 * transport failure or a malformed reply fails closed with 503.
 */
export async function nativeSupportEventHistory<T = Record<string, unknown>>(
  actor: WorkContext,
  kind: 'ticket' | 'incident',
  id: string,
): Promise<T[]> {
  const config = configuration();
  const holding = config.holdings.find(
    h => h.holdingSlug === actor.holdingSlug && h.holdingId === actor.holdingId,
  );
  if (!holding || typeof id !== 'string' || !id || id.length > 200 || /[\u0000-\u001f\u007f]/.test(id)) {
    throw new ApiError(422, 'SUPPORT_EVENT_HISTORY_SELECTOR_INVALID', 'Choose one bounded Support record.');
  }
  const owner = kind === 'ticket' ? 'tickets' : 'incidents';
  const path = `/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/support/${owner}/${encodeURIComponent(id)}/events`;
  const url = new URL(path, config.privateBaseUrl);
  let response: Response;
  try {
    response = await fetch(url, {
      method: 'GET',
      headers: {
        host: new URL(holding.origin).host,
        origin: holding.origin,
        accept: 'application/json',
        'cache-control': 'no-cache',
        'x-erpx-context-company': holding.companyId,
        'x-erpx-context-holding': holding.holdingId,
      },
      cache: 'no-store',
      redirect: 'error',
      signal: AbortSignal.timeout(config.timeoutMs),
    });
  } catch { return unavailable(); }
  if (response.status >= 400 && response.status < 500) {
    void response.body?.cancel().catch(() => undefined);
    const payload = await response.json().catch((): unknown => null);
    const err = record(payload) ? (payload as { error?: { code?: string; message?: string } }).error : undefined;
    throw new ApiError(
      response.status,
      err?.code ?? 'SUPPORT_NATIVE_HISTORY_FAILED',
      err?.message ?? 'The native Support history read was rejected.',
    );
  }
  if (
    response.status !== 200 ||
    response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json'
  ) {
    void response.body?.cancel().catch(() => undefined);
    return unavailable();
  }
  const payload: unknown = await response.json().catch((): unknown => null);
  if (!record(payload) || !Array.isArray(payload.data) || payload.data.length > MAX_EVENT_ROWS) {
    return unavailable();
  }
  return payload.data.map(value => eventRow(value) as T);
}
