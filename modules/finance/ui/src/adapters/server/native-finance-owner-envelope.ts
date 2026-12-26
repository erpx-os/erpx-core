import 'server-only';
import { sha256 } from '@erpx/platform-runtime-server/public/crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { StaffActor } from '@erpx/operations-server/public/staff-policy-contract';
import { iamMutationGuards } from '@erpx/identity-access-server/public/iam-store';
import {
  createWorkflowCommandGuards,
  workflowActiveContext,
  workflowActiveGrant,
} from '@erpx/identity-access-server/public/workflow-command-authority';
import { assertion } from '@erpx/workflow-server/public/command-assertions';
import { clearWorkflowCommandAssertions } from '@erpx/workflow-server/public/command-assertion-effects';
import { workContextGuards, financialConstraintError } from '@erpx/workflow-server/public/command-guards';
import { prepareOwnerCommandStatements } from '@erpx/workflow-server/public/command-policies';
import { replayCommand } from '@erpx/workflow-server/public/commands';
import { executeWithNativeEffects } from '@erpx/workflow-server/public/native-workflow-evidence';

/**
 * Ledger-preserving native Finance owner-write transport. The kind still
 * selects the owner SQL; the envelope carries the caller's replay identity so
 * the owner writes the same command_receipts/audit/outbox proof as the retired
 * TypeScript executeCommand. No SQL and no fallback exist here.
 */
type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId: string }>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;

export type FinanceReceiptEnvelope = Readonly<{
  operation: string;
  recordId: string;
  requestHash: string;
  result: Record<string, unknown>;
  authority: Record<string, unknown>;
}>;

const CONFIG_KEY = 'ERPX_NATIVE_FINANCE_OWNER_WRITE_CONFIG';
const RESERVED_PORTS = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

const fail = (status?: number): never => {
  throw new ApiError(
    status ?? 503,
    'NATIVE_FINANCE_OWNER_WRITE_UNAVAILABLE',
    'The native Finance owner write is unavailable.',
  );
};

const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);

const identifier = (value: unknown): value is string =>
  typeof value === 'string' && value.length > 0 && new TextEncoder().encode(value).length <= 200;

const byteLength = (value: unknown): number =>
  new TextEncoder().encode(JSON.stringify(value)).length;

function config(): Settings {
  const raw = process.env[CONFIG_KEY];
  if (raw === undefined) return fail();
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return fail();
  }
  if (!record(value) || typeof value.privateBaseUrl !== 'string' || !Array.isArray(value.holdings))
    return fail();
  const timeoutMs = value.timeoutMs;
  if (
    typeof timeoutMs !== 'number' ||
    !Number.isSafeInteger(timeoutMs) ||
    timeoutMs < 250 ||
    timeoutMs > 30000
  )
    return fail();
  let base: URL;
  try {
    base = new URL(value.privateBaseUrl);
  } catch {
    return fail();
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
    value.privateBaseUrl !== base.origin
  )
    return fail();
  const holdings = value.holdings.map((item: unknown): Holding => {
    if (
      !record(item) ||
      typeof item.origin !== 'string' ||
      typeof item.holdingSlug !== 'string' ||
      typeof item.holdingId !== 'string'
    )
      return fail();
    let origin: URL;
    try {
      origin = new URL(item.origin);
    } catch {
      return fail();
    }
    if (
      origin.protocol !== 'https:' ||
      item.origin !== origin.origin ||
      origin.username ||
      origin.password ||
      !identifier(item.holdingId) ||
      !/^[a-z0-9_-]+$/.test(item.holdingSlug)
    )
      return fail();
    return { origin: item.origin, holdingSlug: item.holdingSlug, holdingId: item.holdingId };
  });
  if (holdings.length < 1 || holdings.length > 64) return fail();
  return { privateBaseUrl: value.privateBaseUrl, holdings, timeoutMs };
}

/** Strict bounds mirroring the Rust owner-write envelope parser. */
function envelope(value: FinanceReceiptEnvelope): Record<string, unknown> {
  if (
    !/^[A-Za-z0-9_.-]{1,180}$/.test(value.operation) ||
    typeof value.recordId !== 'string' ||
    value.recordId.length < 1 ||
    value.recordId.length > 200 ||
    /[\x00-\x1f]/.test(value.recordId) ||
    !/^[0-9a-f]{64}$/.test(value.requestHash) ||
    !record(value.result) ||
    byteLength(value.result) > 64 * 1024 ||
    !record(value.authority) ||
    byteLength(value.authority) > 16 * 1024
  )
    return fail();
  return {
    operation: value.operation,
    recordId: value.recordId,
    requestHash: value.requestHash,
    result: value.result,
    authority: value.authority,
  };
}

function sameJson(left: unknown, right: unknown): boolean {
  if (left === right) return true;
  if (Array.isArray(left) && Array.isArray(right))
    return left.length === right.length && left.every((value, index) => sameJson(value, right[index]));
  if (record(left) && record(right)) {
    const keys = Object.keys(left);
    return (
      keys.length === Object.keys(right).length &&
      keys.every((key) => Object.hasOwn(right, key) && sameJson(left[key], right[key]))
    );
  }
  return false;
}

function readStatement(db: SqlDatabase, payload: unknown): SqlStatement {
  if (!record(payload) || !record(payload.data)) return fail();
  const data = payload.data;
  if (
    data.ok !== true ||
    typeof data.kind !== 'string' ||
    !/^[a-z0-9_]{1,96}$/.test(data.kind) ||
    typeof data.rows !== 'number' ||
    !Number.isSafeInteger(data.rows) ||
    data.rows < 0 ||
    !record(data.sequencing) ||
    typeof data.sequencing.sql !== 'string' ||
    data.sequencing.sql.length === 0 ||
    data.sequencing.sql.length > 64 ||
    /\b(INSERT|UPDATE|DELETE|DROP|ALTER|TRUNCATE)\b/i.test(data.sequencing.sql) ||
    !Array.isArray(data.sequencing.values) ||
    data.sequencing.values.length !== 0
  )
    return fail();
  return db.prepare(data.sequencing.sql).bind();
}

/** Execute one admitted owner write carrying the caller's receipt envelope. */
export async function nativeFinanceCommand(
  db: SqlDatabase,
  actor: WorkContext,
  kind: string,
  values: readonly unknown[],
  key: string,
  receipt: FinanceReceiptEnvelope,
  now = Date.now(),
): Promise<{ statement: SqlStatement; result: Record<string, unknown> }> {
  const settings = config();
  const holding = settings.holdings.find((item) => item.holdingId === actor.holdingId);
  if (
    !holding ||
    !/^[a-z0-9_]{1,96}$/.test(kind) ||
    values.length > 8192 ||
    !/^[A-Za-z0-9:_.-]{8,180}$/.test(key) ||
    !Number.isSafeInteger(now)
  )
    return fail();
  const portable = Array.from(values, (value) => (typeof value === 'bigint' ? value.toString() : value));
  const body = JSON.stringify({ kind, values: portable, now, ...envelope(receipt) });
  if (new TextEncoder().encode(body).length > 512 * 1024) return fail();
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/finance/owner-write`,
    settings.privateBaseUrl,
  );
  const headers: Record<string, string> = {
    host: new URL(holding.origin).host,
    origin: holding.origin,
    'content-type': 'application/json',
    'idempotency-key': key,
    'x-erpx-context-company': actor.companyId,
  };
  if (actor.assignmentId) headers['x-erpx-context-assignment'] = actor.assignmentId;
  if (actor.authority) {
    headers['x-erpx-context-revision'] = String(actor.authority.revision);
    headers['x-erpx-context-assignment-version'] = String(actor.authority.assignmentVersion);
  }
  if (actor.branchId) headers['x-erpx-workspace-branch'] = actor.branchId;
  if (actor.departmentId) headers['x-erpx-workspace-department'] = actor.departmentId;
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), settings.timeoutMs);
  let response: Response;
  try {
    response = await nativeRequest(
      url,
      { method: 'POST', headers, body, signal: controller.signal },
      settings.timeoutMs,
    );
  } catch {
    return fail();
  } finally {
    clearTimeout(timer);
  }
  if (response.redirected || response.status !== 200 || !response.body) {
    void response.body?.cancel().catch(() => undefined);
    return fail(response.status);
  }
  if (response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json') {
    void response.body.cancel().catch(() => undefined);
    return fail(response.status);
  }
  let payload: unknown;
  try {
    payload = await response.json();
  } catch {
    return fail();
  }
  const statement = readStatement(db, payload);
  if (!record(payload) || !record(payload.data) || !sameJson(payload.data.result, receipt.result))
    throw new ApiError(503, 'FINANCE_OWNER_WRITE_RECEIPT_INVALID', 'The native Finance receipt did not match the requested command.');
  return { statement, result: receipt.result };
}

const { workflowAssignmentGuard } = createWorkflowCommandGuards(assertion);

const decisionEvidenceKinds = new Set([
  'wf_native_finance_book_adjustment_effects_4',
  'wf_native_finance_business_contract_effects_5',
  'wf_native_finance_business_contract_residual',
  'wf_native_finance_owner_decision_effects_6',
  'wf_native_finance_owner_decision_effects_7',
]);

const isDecisionEvidence = (effect: SqlStatement): boolean => {
  const candidate = effect as SqlStatement & { __nativeWrite?: unknown; kind?: unknown };
  return candidate.__nativeWrite === true && typeof candidate.kind === 'string' && decisionEvidenceKinds.has(candidate.kind);
};

/**
 * Native ledger-only commit for Finance commands whose business writes are
 * already owner-native. Replay, guards and the caller-level effects stay in the
 * same order; the receipt/audit/outbox rows still execute in Rust under the
 * caller Idempotency-Key. The fixed values only satisfy the admitted receipt
 * statement; the ledger identity comes from the envelope.
 */
export async function nativeFinanceCommandCommit<Result>(
  database: SqlDatabase,
  actor: WorkContext | StaffActor,
  key: string,
  operation: string,
  input: unknown,
  recordId: string,
  version: number,
  result: Result,
  effects: SqlStatement[] = [],
  scope?: Pick<WorkContext, 'companyId' | 'branchId' | 'departmentId'>,
): Promise<Result> {
  return nativeFinanceCommit(
    database,
    scope ? { ...(actor as WorkContext), ...scope } : actor as WorkContext,
    key,
    operation,
    input,
    recordId,
    version,
    result,
    'finance_command_receipt',
    [operation, recordId, String(version), actor.userId, String(Date.now()), 'command', 'receipt', key],
    effects,
  );
}

/** Byte-identical to the workflow command application's replay fingerprint. */
async function commandFingerprint(actor: WorkContext, operation: string, recordId: string, input: unknown) {
  return sha256(JSON.stringify({
    actor: actor.userId,
    assignment: actor.assignmentId,
    role: actor.role,
    authority: actor.authority,
    company: actor.companyId,
    branch: actor.branchId,
    department: actor.departmentId,
    operation,
    recordId,
    input,
  }));
}

/**
 * Native commit for the single-write Finance setup families. The owner write
 * and the workflow receipt share one native ledger unit; every caller-unit
 * guard asserted by the retired executeCommand stays on the caller unit. No TS
 * receipt writer and no fallback remain at the call site.
 */
export async function nativeFinanceCommit<Result>(
  database: SqlDatabase,
  actor: WorkContext | StaffActor,
  key: string,
  operation: string,
  input: unknown,
  recordId: string,
  version: number,
  result: Result,
  kind: string,
  values: readonly unknown[],
  effects: SqlStatement[] = [],
): Promise<Result> {
  const ctx = actor as WorkContext;
  if (!/^[a-zA-Z0-9:_.-]{8,180}$/.test(key))
    throw new BusinessRuleError(422, 'COMMAND_KEY_REQUIRED', 'Use a valid Idempotency-Key for this action.');
  const prior = await replayCommand<Result>(database, ctx, key, operation, recordId, input);
  if (prior) return prior;
  const prepared = await prepareOwnerCommandStatements(
    database,
    ctx,
    key,
    operation,
    input,
    recordId,
    version,
    effects,
  );
  const requestHash = await commandFingerprint(ctx, operation, recordId, input);
  const receipt: FinanceReceiptEnvelope = {
    operation,
    recordId,
    requestHash,
    result: result as Record<string, unknown>,
    authority: {
      role: ctx.role,
      assignmentId: ctx.assignmentId,
      iam: ctx.iam,
      ...ctx.authority,
      companyId: ctx.companyId,
      branchId: ctx.branchId,
      departmentId: ctx.departmentId,
    },
  };
  const deferred = prepared.filter(isDecisionEvidence);
  const effectContext = {
    companyId: ctx.companyId,
    userId: ctx.userId,
    assignmentId: ctx.assignmentId,
    db: database,
    key,
    now: Date.now(),
  };
  try {
    const guards = [
      ...workContextGuards(database, ctx, key),
      ...iamMutationGuards(database, ctx, key),
      workflowAssignmentGuard(database, ctx, key),
      ...prepared.filter((effect) => !isDecisionEvidence(effect)),
    ];
    await executeWithNativeEffects(database, guards, effectContext);
  } catch (error) {
    throw financialConstraintError(error) ?? error;
  }
  try {
    const { statement } = await nativeFinanceCommand(
      database,
      ctx,
      kind,
      values,
      key,
      receipt,
      Date.now(),
    );
    await statement.run();
  } catch (error) {
    if (['40001', '40P01'].includes((error as { code?: unknown }).code as string)) throw error;
    try {
      if (ctx.authority) {
        const active = await workflowActiveContext(database, ctx);
        if (
          !active ||
          active.revision !== ctx.authority.revision ||
          active.assignment_id !== ctx.assignmentId ||
          active.assignment_version !== ctx.authority.assignmentVersion
        )
          throw new BusinessRuleError(409, 'WORK_CONTEXT_CHANGED', 'Your work role changed. Reload and review before submitting.');
        if (!(await workflowActiveGrant(database, ctx, Date.now())))
          throw new BusinessRuleError(409, 'WORK_ROLE_UNAVAILABLE', 'Your selected assignment is no longer valid. Choose a work role again.');
      }
      const committed = await replayCommand<Result>(database, ctx, key, operation, recordId, input);
      if (committed) return committed;
    } catch (inspection) {
      if ((inspection as { code?: unknown }).code !== '25P02') throw inspection;
    }
    throw financialConstraintError(error) ?? error;
  }
  if (deferred.length) {
    try {
      await executeWithNativeEffects(database, deferred, effectContext);
    } catch (error) {
      throw financialConstraintError(error) ?? error;
    }
  }
  await clearWorkflowCommandAssertions(database, key).run();
  return result;
}
