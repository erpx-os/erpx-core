import 'server-only';
import { Agent, request as httpRequest } from 'node:http';
import { executeNativeRun } from '@erpx/platform-runtime-server/public/native-plan';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { assertionPlan } from '@erpx/workflow-server/public/command-assertions';

/** Allow-listed settings read kinds resolved by the mounted owner command-plan route. */

/** Allow-listed product-config read kinds resolved by the mounted owner command-plan route. */

/** Allow-listed r26 attachment source-image reads resolved by the mounted owner command-plan route. */

/** Allow-listed r15 owner schema-ready probes resolved by the mounted command-plan route. */

/** Allow-listed legacy attachment owner scope read. */

/** Allow-listed expense-posting prerequisite settings-source read. */

/** Allow-listed supplier-bill attachment receipt-id read. */

/** Allow-listed POS private-image product reads. */

/** Allow-listed Commerce stock guard predicates. */

/** Follow-up closed-renderer and fixed-rowset read kinds. */

/** Allow-listed POS full active-warehouses read. */

/** Allow-listed sales delivery-notification line read. */

/** Allow-listed Commerce posting-prerequisite state witness. */

/** Allow-listed posting/flow receipt replays and the posting-absence guard. */

/** Allow-listed workspace-record Commerce order existence probe. */

/** Allow-listed r16 order/fulfillment/return source reads. */

/** Allow-listed r32 attachment, return, workflow and Sales service sources. */

/** Allow-listed commerce ten-site batch kinds (run-20261209-g5-lead-r2). */

/** Scheduled-fragment contract (retire.commerce.next-read-family-26;
 * PMS `PMS_SCHEDULED_FEATURE_*` precedent): the head/tail texts are the
 * Rust-owned `commerce_rd_scheduled_feature_*` fragments
 * (`COMMERCE_SCHEDULED_FEATURE_*` in `native_commerce_read_sql.rs`),
 * planned once through the owner command-plan route and cached; a rejected
 * plan evicts so the next call retries. The posting-entry gates receive
 * PMS-rendered scheduled fragments and must dispatch them to exactly one
 * Rust planner form: the fixed production scheduled kind, the built kind
 * (release stamp substituted in Rust) or the engineering kind (compact
 * literals reconstructed in Rust). Validation is exact-shape — head
 * prefix, tail suffix, single rollout occurrence, no foreign
 * acceptance/engineering segments — never substring presence, and any
 * other shape fails closed (the caller rejects with 503). No fragment
 * literal lives in TypeScript. */
type ScheduledFragmentContract = Readonly<{
  existsHead: string;
  engPrefix: string;
  engTail: string;
  prodTail: string;
}>;
let scheduledCache: Promise<ScheduledFragmentContract> | undefined;
function scheduledFragmentContract(): Promise<ScheduledFragmentContract> {
  if (!scheduledCache) {
    scheduledCache = Promise.all([
      plan('commerce_rd_scheduled_feature_exists_head', []),
      plan('commerce_rd_scheduled_feature_eng_prefix', []),
      plan('commerce_rd_scheduled_feature_eng_tail', []),
      plan('commerce_rd_scheduled_feature_prod_tail', []),
    ]).then(([existsHead, engPrefix, engTail, prodTail]) => Object.freeze({
      existsHead: existsHead.sql,
      engPrefix: engPrefix.sql,
      engTail: engTail.sql,
      prodTail: prodTail.sql,
    }));
    scheduledCache.catch(() => { scheduledCache = undefined; });
  }
  return scheduledCache;
}

/** Rollout EXISTS head for one posting-entry module scope, filled
 * single-pass from the contract so a placeholder-like company/module value
 * is never re-substituted. Callers pass only fixed scope literals. */
export async function commerceRolloutHead(companyExpression: string, moduleId: string): Promise<string> {
  const contract = await scheduledFragmentContract();
  return contract.existsHead.replace(/\{([a-z]+)\}/g, (_slot, name: string) =>
    name === 'company' ? companyExpression : name === 'module' ? moduleId : _slot);
}
function rolloutOccurrences(fragment: string): number {
  return fragment.split('company_feature_rollouts').length - 1;
}
/** Production unbuilt scheduled form: exact rollout head, exact FALSE
 * acceptance tail, no stamped acceptance and no engineering attestation. */
export async function isCommerceProdScheduledFragment(fragment: string, head: string): Promise<boolean> {
  const contract = await scheduledFragmentContract();
  return fragment.startsWith(head)
    && fragment.endsWith(contract.prodTail)
    && rolloutOccurrences(fragment) === 1
    && !fragment.includes('company_release_acceptances')
    && !fragment.includes('engineering_verification_contexts');
}
/** Built scheduled form: exact rollout head carrying one compiled-artifact
 * stamp (`release-...`), no engineering attestation. Returns the stamp so
 * callers can require both module segments to carry the same stamp; the
 * Rust planner substitutes its own compiled stamp and fails closed unbuilt. */
export function commerceBuiltStamp(fragment: string, head: string): string | undefined {
  if (!fragment.startsWith(head) || rolloutOccurrences(fragment) !== 1 || fragment.includes('engineering_verification_contexts')) return undefined;
  const stamp = fragment.match(/release\.software_version='([^']+)'/)?.[1];
  return stamp?.startsWith('release-') ? stamp : undefined;
}
/** Engineering scheduled form: the accepted-or-engineering wrap over the
 * company-scoped engineering subject, exact prefix and company-scoped
 * tail, attestation segment present. */
export async function isCommerceEngScheduledFragment(fragment: string, companyExpression: string): Promise<boolean> {
  const contract = await scheduledFragmentContract();
  const tail = contract.engTail.replace('{company}', companyExpression);
  return fragment.startsWith(contract.engPrefix)
    && fragment.endsWith(tail)
    && rolloutOccurrences(fragment) <= 1
    && fragment.includes('engineering_verification_contexts');
}

/** Allow-listed warehouse-config read kinds resolved by the mounted owner command-plan route. */

/**
 * Strict owner transport for the mounted native Commerce read routes. This
 * bridge emits no SQL and accepts no SQL from a caller. Reads
 * (`nativeCommerceReadFirst`/`nativeCommerceReadAll`) execute natively: the
 * Rust `read-execute` route resolves the allow-listed kind, binds and runs
 * the statement with sqlx and returns typed JSON rows; the caller's `db`
 * argument is retained for signature compatibility and is not executed on.
 * Guards, caller-unit writes and `nativeCommerceReadPlan` fragment
 * consumers still use the `command-plan` route because they must execute on
 * the caller's already-open unit inside its serializable transaction. Read
 * kinds carry no receipt/audit/outbox ledger. Missing configuration or any
 * failed configured request fails closed with no TypeScript fallback.
 */
type Holding = Readonly<{
  host: string;
  holdingSlug: string;
  origin: string;
  companyId?: string;
}>;
type NativeConfig = Readonly<{
  base: string;
  timeoutMs: number;
  holdings: readonly Holding[];
}>;
function invalidConfig(): never {
  throw new NativeCommerceReadError('COMMERCE_READ_CONFIG_INVALID', 503, 'The native Commerce read transport is misconfigured.');
}
function holdingTarget(value: unknown): Holding {
  if (!isRecord(value)) return invalidConfig();
  const entry = value as Record<string, unknown>;
  let origin: URL;
  try { origin = new URL(String(entry.origin)); } catch { return invalidConfig(); }
  if (
    origin.protocol !== 'https:' ||
    typeof entry.host !== 'string' ||
    entry.host !== origin.host ||
    typeof entry.holdingSlug !== 'string' ||
    !/^[a-z0-9_-]{1,128}$/.test(entry.holdingSlug) ||
    (entry.companyId !== undefined && (typeof entry.companyId !== 'string' || !entry.companyId || entry.companyId.length > 200))
  )
    return invalidConfig();
  return {
    host: entry.host as string,
    holdingSlug: entry.holdingSlug as string,
    origin: origin.origin,
    ...(typeof entry.companyId === 'string' ? { companyId: entry.companyId } : {}),
  };
}
function config(): NativeConfig {
  const raw = process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG;
  if (raw === undefined)
    throw new NativeCommerceReadError('COMMERCE_READ_UNAVAILABLE', 503, 'The native Commerce read service is not configured.');
  let value: {
    privateBaseUrl?: unknown;
    host?: unknown;
    holdingSlug?: unknown;
    origin?: unknown;
    timeoutMs?: unknown;
    holdings?: unknown;
  };
  try {
    value = JSON.parse(raw) as typeof value;
  } catch {
    throw new NativeCommerceReadError('COMMERCE_READ_CONFIG_INVALID', 503, 'The native Commerce read transport is misconfigured.');
  }
  let base: URL;
  try {
    base = new URL(String(value.privateBaseUrl));
  } catch {
    return invalidConfig();
  }
  if (
    base.protocol !== 'http:' ||
    !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    !Number.isInteger(value.timeoutMs) ||
    (value.timeoutMs as number) < 250 ||
    (value.timeoutMs as number) > 30_000
  )
    return invalidConfig();
  let holdings: Holding[];
  if (Array.isArray(value.holdings)) {
    if (value.holdings.length < 1 || value.holdings.length > 64) return invalidConfig();
    holdings = (value.holdings as unknown[]).map(holdingTarget);
  } else {
    holdings = [holdingTarget(value)];
  }
  const targets = new Set<string>();
  for (const entry of holdings) {
    const key = JSON.stringify([entry.host, entry.holdingSlug, entry.companyId ?? '']);
    if (targets.has(key)) return invalidConfig();
    targets.add(key);
  }
  return { base: base.origin, timeoutMs: value.timeoutMs as number, holdings };
}
function holdingFor(cfg: NativeConfig, values: readonly unknown[]): Holding {
  return cfg.holdings.find(entry => entry.companyId !== undefined && values.includes(entry.companyId)) ?? cfg.holdings[0]!;
}

export class NativeCommerceReadError extends Error {
  readonly code: string;
  readonly status: number;
  constructor(code: string, status: number, message: string) {
    super(message);
    this.name = 'NativeCommerceReadError';
    this.code = code;
    this.status = status;
  }
}

const isRecord = (v: unknown): v is Record<string, unknown> =>
  v !== null && typeof v === 'object' && !Array.isArray(v);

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
          try {
            value = text ? JSON.parse(text) : null;
          } catch {
            value = null;
          }
          resolve({ status: incoming.statusCode ?? 502, value });
        });
        incoming.on('error', error => {
          agent.destroy();
          reject(error);
        });
      },
    );
    outgoing.on('error', error => {
      agent.destroy();
      reject(error);
    });
    outgoing.end(body);
  });
}

type Planned = { sql: string; values: unknown[] };

/** Ask the owner to plan one read; only the typed kind and positional values
 * cross the wire. The reply is validated to carry exactly one owner statement. */
async function plan(kind: string, values: readonly unknown[]): Promise<Planned> {
  const cfg = config();
  const selected = holdingFor(cfg, values);
  let response: { status: number; value: unknown };
  try {
    response = await post(
      new URL(`/api/v1/holdings/${encodeURIComponent(selected.holdingSlug)}/commerce/command-plan`, cfg.base),
      {
        host: selected.host,
        origin: selected.origin,
        accept: 'application/json',
        'content-type': 'application/json',
      },
      JSON.stringify({ kind, values }),
      cfg.timeoutMs,
    );
  } catch {
    throw new NativeCommerceReadError('COMMERCE_READ_UNAVAILABLE', 503, 'The native Commerce read service is unavailable.');
  }
  const value: unknown = response.value;
  if (response.status !== 200) {
    const error = isRecord(value) && isRecord(value.error) ? value.error : {};
    throw new NativeCommerceReadError(
      typeof error.code === 'string' ? error.code : 'COMMERCE_READ_FAILED',
      response.status,
      typeof error.message === 'string' ? error.message : 'The owned read could not be planned.',
    );
  }
  const statements = isRecord(value) && isRecord(value.data) ? value.data.statements : undefined;
  if (!Array.isArray(statements) || statements.length !== 1)
    throw new NativeCommerceReadError('COMMERCE_READ_RESPONSE_INVALID', 503, 'The native Commerce plan reply was invalid.');
  const entry = statements[0];
  if (
    !isRecord(entry) ||
    typeof entry.sql !== 'string' ||
    !Array.isArray(entry.values) ||
    entry.values.length > 64
  )
    throw new NativeCommerceReadError('COMMERCE_READ_RESPONSE_INVALID', 503, 'The native Commerce plan reply was invalid.');
  return { sql: entry.sql, values: entry.values as unknown[] };
}

export type NativeCommerceReadActor = Readonly<{
  userId: string;
  companyId?: string;
  assignmentId?: string;
}>;

function validActorId(value: unknown): value is string {
  return typeof value === 'string' && value.length > 0 && [...value].length <= 200 && !/[\u0000-\u001f\u007f]/.test(value);
}

function sessionRequired(): never {
  throw new NativeCommerceReadError('COMMERCE_READ_SESSION_REQUIRED', 401, 'Use a current Commerce work session.');
}

/** Execute one allow-listed owner read natively. Only the typed kind and
 * positional values cross the wire; the reply is validated to carry exactly
 * an array of row objects under `data.results`. No SQL returns to (or is
 * prepared by) TypeScript. */
async function executeRead(kind: string, values: readonly unknown[], actor?: NativeCommerceReadActor): Promise<Record<string, unknown>[]> {
  const cfg = config();
  const selected = holdingFor(cfg, values);
  if (actor !== undefined && (!validActorId(actor?.userId) || !validActorId(actor?.companyId) || !validActorId(actor?.assignmentId)))
    sessionRequired();
  const companyId = actor !== undefined ? actor.companyId : selected.companyId;
  let response: { status: number; value: unknown };
  try {
    response = await post(
      new URL(`/api/v1/holdings/${encodeURIComponent(selected.holdingSlug)}/commerce/read-execute`, cfg.base),
      {
        host: selected.host,
        origin: selected.origin,
        accept: 'application/json',
        'content-type': 'application/json',
        ...(companyId !== undefined ? { 'x-erpx-context-company': companyId } : {}),
        ...(actor !== undefined ? { 'x-erpx-context-user': actor.userId } : {}),
        ...(actor?.assignmentId !== undefined ? { 'x-erpx-context-assignment': actor.assignmentId } : {}),
      },
      JSON.stringify({ kind, values }),
      cfg.timeoutMs,
    );
  } catch {
    throw new NativeCommerceReadError('COMMERCE_READ_UNAVAILABLE', 503, 'The native Commerce read service is unavailable.');
  }
  const value: unknown = response.value;
  if (response.status !== 200) {
    const error = isRecord(value) && isRecord(value.error) ? value.error : {};
    throw new NativeCommerceReadError(
      typeof error.code === 'string' ? error.code : 'COMMERCE_READ_FAILED',
      response.status,
      typeof error.message === 'string' ? error.message : 'The owned read could not be executed.',
    );
  }
  const results = isRecord(value) && isRecord(value.data) ? value.data.results : undefined;
  if (!Array.isArray(results) || !results.every(isRecord))
    throw new NativeCommerceReadError('COMMERCE_READ_RESPONSE_INVALID', 503, 'The native Commerce read reply was invalid.');
  return results as Record<string, unknown>[];
}

/** Natively executed owner read returning all rows. The `db` argument is
 * retained for signature compatibility; execution happens in Rust. */
export async function nativeCommerceReadAll<T>(
  kind: string,
  values: readonly unknown[],
  _db: SqlDatabase,
  actor?: NativeCommerceReadActor,
): Promise<T[]> {
  return (await executeRead(kind, values, actor)) as T[];
}

/** Natively executed owner read returning a single row (retired `.first()`
 * parity: the full first row object, or null when no row matches). */
export async function nativeCommerceReadFirst<T>(
  kind: string,
  values: readonly unknown[],
  _db: SqlDatabase,
  actor?: NativeCommerceReadActor,
): Promise<T | null> {
  const rows = await executeRead(kind, values, actor);
  return (rows[0] as T | undefined) ?? null;
}

/** Owner-planned statement for a caller that already owns its unit (for
 * example a workflow assertion). No SQL is accepted from the caller; only the
 * typed kind and positional values cross the wire. */
export async function nativeCommerceReadPlan(
  kind: string,
  values: readonly unknown[],
): Promise<{ sql: string; values: unknown[] }> {
  return plan(kind, values);
}

type GuardContext = Readonly<{ holdingId?: string; companyId?: string; db?: SqlDatabase; key?: string; now?: number }>;

/** Plan one allow-listed Commerce guard and hand it to the Workflow assertion
 * writer on the caller's open unit. Planning is deferred until the descriptor
 * runs so retained synchronous commerce guard ports keep their shape; no guard
 * SQL is composed in TypeScript. Caller-unit flushes supply
 * `{holdingId, companyId, db, key, now}` through withContext; forward it
 * merged with the creation defaults to the Workflow assertion so it executes
 * on that unit. Without a caller context the inner descriptor is left
 * untouched, preserving the prior fallback exactly. */
export function nativeCommerceGuard(
  db: SqlDatabase,
  key: string,
  step: string,
  kind: string,
  values: readonly unknown[],
): SqlStatement {
  let context: GuardContext | undefined;
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const statement = await plan(kind, values);
    const guard = assertionPlan(context?.db ?? db, context?.key ?? key, step, { sql: statement.sql, values: statement.values });
    if (!context) return guard.run();
    return guard.withContext({
      ...context,
      db: context.db ?? db,
      key: context.key ?? key,
      now: context.now ?? Date.now(),
    }).run();
  };
  const descriptor = {
    __nativeWrite: true,
    kind,
    values,
    withContext(next: GuardContext) {
      context = { ...context, ...next };
      return descriptor;
    },
    bind() {
      return descriptor;
    },
    async planStatement() {
      const statement = await nativeCommerceReadPlan(kind, values);
      const guard = assertionPlan(context?.db ?? db, context?.key ?? key, step, { sql: statement.sql, values: statement.values });
      if (!context) return guard.planStatement();
      return guard.withContext({
        ...context,
        db: context.db ?? db,
        key: context.key ?? key,
        now: context.now ?? Date.now(),
      }).planStatement();
    },
    run() {
      return execute();
    },
    async first<T>() {
      await execute();
      return null as T | null;
    },
    async all<T>() {
      await execute();
      return { results: [] as T[], success: true, meta: { changes: 0, duration: 0 } } as SqlResult<T>;
    },
    async raw<T>() {
      return [] as T[];
    },
  };
  return descriptor as unknown as SqlStatement;
}

/** One owner-planned caller-unit write descriptor (Projects
 * `nativeProjectWriteStatement` precedent). Planning happens at execution
 * time through the command-plan route's write branch so a retained
 * synchronous repository contract can still hand the descriptor to its
 * native effect runner (`executeWithNativeEffects` / `resolveNativeEffects`)
 * on the caller's open unit; no SQL is composed here, no ledger is touched
 * and row counts stay unchecked exactly as the retired literal's batch
 * semantics. */
export function nativeCommerceWriteStatement(
  db: SqlDatabase,
  kind: string,
  values: readonly unknown[],
): SqlStatement {
  if (!/^commerce_write_[a-z0-9_]{1,100}$/.test(kind)) throw new NativeCommerceReadError('COMMERCE_WRITE_INVALID', 503, 'The native Commerce write kind is invalid.');
  let context: { holdingId?: string; companyId?: string; db?: SqlDatabase; key?: string; now?: number } | undefined;
  const bound = [...values];
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const planned = await plan(kind, bound);
    return executeNativeRun<Record<string, unknown>>(context?.db ?? db, planned);
  };
  const descriptor = {
    __nativeWrite: true as const,
    kind,
    withContext(next: { holdingId?: string; companyId?: string; db?: SqlDatabase; key?: string; now?: number }) { context = { ...context, ...next }; return descriptor; },
    bind(...extra: unknown[]) { bound.push(...extra); return descriptor; },
    run() { return execute(); },
    async first<T = Record<string, unknown>>(): Promise<T | null> {
      return ((await execute()).results[0] as T | undefined) ?? null;
    },
    async all<T = Record<string, unknown>>(): Promise<SqlResult<T>> {
      return (await execute()) as unknown as SqlResult<T>;
    },
    async raw<T = unknown[]>(): Promise<T[]> { return [] as T[]; },
  };
  return descriptor as unknown as SqlStatement;
}
