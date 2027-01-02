import 'server-only';
import { headers as requestHeaders } from 'next/headers';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import { nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import { nativeSystemNotificationStatement } from './native-system-notification';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';

type Settings = Readonly<{
  privateBaseUrl: string;
  timeoutMs: number;
  holdings: ReadonlyArray<Readonly<{ origin: string; holdingSlug: string; holdingId: string }>>;
}>;

type Statement = Readonly<{ sql: string; values: unknown[] }>;

const RESERVED_PORTS = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

// POS workspace reads are Holding-session reads: the native Holding route
// plans the SELECTs, the Company-keyed system route has no POS planner and
// would fall through to the generic notification INSERT. They must never
// use the outside-request-scope system fallback.
const POS_KINDS = new Set(['pos_registers', 'pos_sale', 'pos_registers_front', 'pos_settings']);

// Outside a request scope the Holding route cannot be reached (no session
// cookie to forward). Only this kind may plan through the loopback
// Company-keyed system route, because its planner is byte-identical to the
// Holding planner: both routes run the same organization-change owner
// statement on a Company unit. Kind-less callers also plan the same generic
// INSERT (same SQL and binds) on both routes. Every other kind fails closed
// outside a request scope instead of silently changing recipients or
// turning a read into an INSERT.
const SYSTEM_FALLBACK_KINDS = new Set(['organization_change']);

const COLLABORATION_READ_KINDS = new Set(['collaboration_card_history', 'collaboration_record_relations', 'collaboration_action_cards', 'collaboration_eligible_people']);

const COLLABORATION_BRANCH_SCOPED_READ_KINDS = new Set(['collaboration_card_history', 'collaboration_action_cards']);

function canonicalHost(value: string | null): string | null {
  if (!value) return null;
  if (!(/^[A-Za-z0-9.-]+(?::[0-9]+)?$/.test(value) || /^\[[0-9A-Fa-f:]+\](?::[0-9]+)?$/.test(value))) return null;
  try {
    return new URL(`https://${value}`).host;
  } catch {
    return null;
  }
}

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_COLLABORATION_CONFIG;
  if (!raw) throw new ApiError(503, 'NATIVE_COLLABORATION_UNAVAILABLE', 'The native Collaboration service is unavailable.');
  const invalid = (): never => {
    throw new ApiError(503, 'NATIVE_COLLABORATION_CONFIGURATION_INVALID', 'Collaboration transport is misconfigured.');
  };
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return invalid();
  }
  if (parsed === null || typeof parsed !== 'object' || Array.isArray(parsed)) return invalid();
  const config = parsed as Record<string, unknown>;
  if (
    typeof config.privateBaseUrl !== 'string' ||
    typeof config.timeoutMs !== 'number' ||
    !Number.isSafeInteger(config.timeoutMs) ||
    config.timeoutMs < 250 ||
    config.timeoutMs > 30_000 ||
    !Array.isArray(config.holdings)
  )
    return invalid();
  let base: URL;
  try {
    base = new URL(config.privateBaseUrl);
  } catch {
    return invalid();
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
    config.privateBaseUrl !== base.origin
  )
    return invalid();
  const holdings: { origin: string; holdingSlug: string; holdingId: string }[] = [];
  const slugs = new Set<string>();
  for (const item of config.holdings) {
    if (item === null || typeof item !== 'object' || Array.isArray(item)) return invalid();
    const holding = item as Record<string, unknown>;
    if (
      typeof holding.origin !== 'string' ||
      !holding.origin ||
      typeof holding.holdingSlug !== 'string' ||
      !holding.holdingSlug ||
      /\s|\/|\?|#/.test(holding.holdingSlug) ||
      typeof holding.holdingId !== 'string' ||
      !holding.holdingId ||
      /\s|\/|\?|#/.test(holding.holdingId)
    )
      return invalid();
    let origin: URL;
    try {
      origin = new URL(holding.origin);
    } catch {
      return invalid();
    }
    // Exact canonical Origin only (no path/query/fragment/trailing slash),
    // and the path slug is the routing key: a duplicate slug would make the
    // Holding authority ambiguous, so configuration fails closed.
    if (origin.protocol !== 'https:' || origin.username || origin.password || holding.origin !== origin.origin) return invalid();
    if (slugs.has(holding.holdingSlug)) return invalid();
    slugs.add(holding.holdingSlug);
    holdings.push({ origin: holding.origin, holdingSlug: holding.holdingSlug, holdingId: holding.holdingId });
  }
  return { privateBaseUrl: config.privateBaseUrl, timeoutMs: config.timeoutMs, holdings };
}

/** Ask the native Collaboration owner for the authoritative notification INSERT.
 * The caller executes it inside its own serializable unit. */
export async function nativeNotificationStatement(
  db: SqlDatabase,
  actor: WorkContext,
  input: {
    companyId: string;
    userId: string;
    recordType: string;
    recordId: string;
    recordVersion: number;
    message: string;
    kind?: string;
    leadId?: string;
    identifier?: string;
    approver_user_id?: string;
    item_id?: string;
    bill_id?: string;
    rfq_id?: string;
    audience?: string;
    event?: string;
    orderId?: string;
    change?: string;
    timestamp?: number;
    post_id?: string;
    source_hash?: string;
    sourceHash?: string;
    ai_draft_id?: string;
    document_table?: string;
    recipient_sql?: string;
    node_id?: string;
    scope_node_id?: string;
    runtime_predicate?: string;
    table_name?: string;
    cte_prefix?: string;
    source_access_sql?: string;
    target_kind?: string;
    target_id?: string;
    /** camelCase aliases for kind-routed reads (the ingress denies unknown fields). */
    targetKind?: string;
    targetId?: string;
  },
  key: string,
  now: number,
): Promise<SqlStatement> {
  const config = configuration();
  // Every kind, customer_portal included, keeps the Holding-scoped browser
  // transport: the retired TS customer-portal caller migrated to the native
  // owner, so no caller may bypass the exact Holding authority here.
  const target = config.holdings.find(
    (holding) => holding.holdingSlug === actor.holdingSlug && holding.holdingId === actor.holdingId,
  );
  if (!target) throw new ApiError(503, 'NATIVE_COLLABORATION_AUTHORITY_INVALID', 'The native Collaboration authority is unavailable.');
  const posKind = input.kind !== undefined && POS_KINDS.has(input.kind);
  if (posKind && input.companyId !== actor.companyId)
    throw new ApiError(503, 'NATIVE_COLLABORATION_AUTHORITY_INVALID', 'The native Collaboration authority is unavailable.');
  const headers = new Headers({
    'content-type': 'application/json',
    'idempotency-key': key,
    'x-erpx-context-company': actor.companyId,
    'x-erpx-context-assignment': actor.assignmentId,
    'x-erpx-context-revision': String(actor.authority?.revision ?? 0),
    'x-erpx-context-assignment-version': String(actor.authority?.assignmentVersion ?? 0),
  });
  let targetHost: string | null = null;
  if (target) {
    targetHost = new URL(target.origin).host;
    headers.set('host', targetHost);
    headers.set('origin', target.origin);
  }
  let scoped = true;
  let incomingHost: string | null = null;
  try {
    const incoming = await requestHeaders();
    incomingHost = incoming.get('host');
    const cookie = incoming.get('cookie');
    if (targetHost !== null && canonicalHost(incomingHost) === targetHost && cookie) headers.set('cookie', cookie);
  } catch (error) {
    if (!(error instanceof Error && error.message.includes('outside a request scope'))) throw error;
    scoped = false;
  }
  // POS workspace reads require the exact Holding session the actor was
  // hydrated from: no session cookie can be forwarded outside a request
  // scope or from another Holding host, and the Company system route has
  // no POS planner. Fail closed before any statement leaves this process.
  if (posKind && (!scoped || canonicalHost(incomingHost) !== targetHost))
    throw new ApiError(503, 'NATIVE_COLLABORATION_AUTHORITY_INVALID', 'The native Collaboration authority is unavailable.');
  // Outside a Next request scope (jobs, direct server calls) there is no
  // session cookie to forward, so the Holding route can only fail 401. The
  // caller has already authorized the actor; only the kinds with a
  // byte-identical Company-route planner (SYSTEM_FALLBACK_KINDS, the
  // collaboration workspace reads, plus the kind-less generic INSERT) may
  // plan through the loopback system route, and only for the actor's own
  // Company. Branch-scoped collaboration reads fall back only for
  // branch-less actors, matching the Holding planner's null binds. All
  // other kinds fail closed.
  const collaborationReadFallback =
    input.kind !== undefined &&
    COLLABORATION_READ_KINDS.has(input.kind) &&
    (!COLLABORATION_BRANCH_SCOPED_READ_KINDS.has(input.kind) || (!actor.branchId && !actor.departmentId));
  const systemFallback =
    !scoped &&
    input.companyId === actor.companyId &&
    (input.kind === undefined || SYSTEM_FALLBACK_KINDS.has(input.kind) || collaborationReadFallback);
  if (!scoped && !systemFallback)
    throw new ApiError(503, 'NATIVE_COLLABORATION_AUTHORITY_INVALID', 'The native Collaboration authority is unavailable.');
  if (systemFallback)
    return nativeSystemNotificationStatement(db, actor.companyId, input as Parameters<typeof nativeSystemNotificationStatement>[2], key, now);
  if (actor.branchId) headers.set('x-erpx-workspace-branch', actor.branchId);
  if (actor.departmentId) headers.set('x-erpx-workspace-department', actor.departmentId);
  const requestBody = JSON.stringify({ ...input, now, idempotencyKey: key });
  let response: Response;
  try {
    response = await nativeRequest(
      new URL(
        `/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/collaboration/notification-statement`,
        config.privateBaseUrl,
      ),
      {
        method: 'POST',
        headers: Object.fromEntries(headers),
        body: requestBody,
        signal: AbortSignal.timeout(config.timeoutMs),
      },
      config.timeoutMs,
    );
  } catch {
    throw new ApiError(503, 'NATIVE_COLLABORATION_UNAVAILABLE', 'The native Collaboration service is unavailable.');
  }
  const body = (await response.json().catch(() => null)) as
    | { data?: Statement; error?: { code?: string; message?: string } }
    | null;
  if (!response.ok || !body?.data)
    throw new ApiError(response.status, body?.error?.code ?? 'NATIVE_COLLABORATION_FAILED', body?.error?.message ?? 'The Collaboration request failed.');
  return nativeStatement(db, { sql: body.data.sql, values: body.data.values });
}
