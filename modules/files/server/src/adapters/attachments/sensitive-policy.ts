import {evaluationAuthority,evaluationAssessment,evaluationDefinition} from '@erpx/people-payroll-server/public/people-evaluation-read';
import "server-only";
import { randomUUID } from "node:crypto";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { nativeRequest } from "@erpx/platform-runtime-server/public/native-http";
import { executeNativeFirst, executeNativeRun } from "@erpx/platform-runtime-server/public/native-plan";
import {canCompleteClearance,canReadClearanceEvidence} from '@erpx/people-payroll-server/public/retirement-clearance-policy';
import type { SqlDatabase, SqlResult, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import type { AttachmentOperation, AttachmentPolicy } from "@erpx/files-server/public/attachments/types";
import { createSensitiveAttachmentPolicy, type SensitiveAttachmentUnit } from "@erpx/files-server/application/attachments/sensitive-policy";
import { SensitiveAttachmentPeoplePayrollFacts } from "@erpx/people-payroll-server/public/attachments-sensitive-facts";
import { SensitiveAttachmentLearningFacts } from "@erpx/learning-server/public/attachments-sensitive-facts";
import { SensitiveAttachmentBenefitsFacts } from "@erpx/benefits-server/public/attachments-sensitive-facts";
import { assertionPlan } from "@erpx/workflow-server/public/command-assertions";

/**
 * Files-owned client for the mounted native Talent command-plan router.
 * The Talent owner plans the exact statement for each registered kind
 * (two sensitive reads, two version guards, two attachment writes);
 * this bridge emits no SQL, accepts no SQL from a caller and runs the
 * returned statement on the caller's already-open unit, mirroring the
 * native Files command client pattern. Missing configuration or any
 * failed configured request fails closed with no fallback.
 */
type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId: string }>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;

const unavailable = (): never => {
  throw new ApiError(503, 'NATIVE_TALENT_READ_UNAVAILABLE', 'The native Talent read service is unavailable.');
};
const record = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_TALENT_READ_CONFIG;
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
        typeof item.holdingId !== 'string') return unavailable();
    let origin: URL;
    try { origin = new URL(item.origin); } catch { return unavailable(); }
    if (origin.protocol !== 'https:' || item.origin !== origin.origin || origin.username || origin.password ||
        !/^[a-z0-9_-]{1,128}$/.test(item.holdingSlug)) return unavailable();
    return { origin: item.origin, holdingSlug: item.holdingSlug, holdingId: item.holdingId };
  });
  if (holdings.length < 1 || holdings.length > 64) return unavailable();
  return { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs, holdings };
}

type Planned = { sql: string; values: unknown[] };

/** Ask the Talent owner to plan one read, guard or write; only the typed
 * kind, positional values and guard/write discriminators cross the wire.
 * The reply is validated to carry exactly one owner statement. */
async function plan(kind: string, values: readonly unknown[], guard = false, write = false): Promise<Planned> {
  const config = configuration();
  const holding = config.holdings[0]!;
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/talent/command-plan`, config.privateBaseUrl);
  let response: Response;
  try {
    response = await nativeRequest(url, {
      method: 'POST',
      headers: {
        host: new URL(holding.origin).host,
        origin: holding.origin,
        'content-type': 'application/json',
        accept: 'application/json',
        'cache-control': 'no-cache',
        'idempotency-key': randomUUID(),
        'x-erpx-context-company': holding.holdingId,
      },
      body: JSON.stringify(write ? { kind, values, write: true } : guard ? { kind, values, guard: true } : { kind, values }),
    }, config.timeoutMs);
  } catch { return unavailable(); }
  if (response.status !== 200) {
    void response.body?.cancel().catch(() => undefined);
    return unavailable();
  }
  const payload = await response.json().catch((): unknown => null);
  const statements = record(payload) ? (payload as { data?: { statements?: unknown } }).data?.statements : undefined;
  if (!Array.isArray(statements) || statements.length !== 1) return unavailable();
  const entry = statements[0];
  if (!record(entry) || typeof entry.sql !== 'string' || !Array.isArray(entry.values) || entry.values.length > 64) return unavailable();
  return { sql: entry.sql, values: entry.values };
}

/** Planned Talent read returning a single row, run on the caller's unit. */
async function talentReadFirst<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<T | null> {
  const statement = await plan(kind, values);
  return executeNativeFirst<T>(db, statement);
}

type GuardContext = Readonly<{ holdingId?: string; db?: SqlDatabase; key?: string; companyId?: string; now?: number }>;

type TalentGuard = SqlStatement & {
  readonly __nativeGuard: true;
  readonly __nativeWrite: true;
  withContext(context: GuardContext): TalentGuard;
};

/** One owner-planned caller-unit guard descriptor. Planning and the
 * unchanged Workflow assertion run at batch time on the caller's own
 * unit, so no guard SQL is composed here. Caller-unit flushes supply
 * `{holdingId, companyId, db, key, now}` through withContext; forward
 * it merged with the creation defaults to the Workflow assertion.
 * Without a caller context the inner descriptor stays untouched. */
function talentGuard(
  db: SqlDatabase,
  key: string,
  step: string,
  kind: string,
  values: readonly unknown[],
): TalentGuard {
  let context: GuardContext | undefined;
  const bound = [...values];
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const planned = await plan(kind, bound, true);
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
    __nativeGuard: true as const,
    __nativeWrite: true as const,
    kind,
    withContext(next: GuardContext) { context = { ...context, ...next }; return descriptor; },
    bind(...extra: unknown[]) { bound.push(...extra); return descriptor; },
    run() { return execute(); },
    async first<T = Record<string, unknown>>(): Promise<T | null> { await execute(); return null; },
    async all<T = Record<string, unknown>>(): Promise<SqlResult<T>> {
      return (await execute()) as unknown as SqlResult<T>;
    },
    async raw<T = unknown[]>(): Promise<T[]> { return [] as T[]; },
  };
  return descriptor as unknown as TalentGuard;
}

/** One owner-planned caller-unit write descriptor. Planning happens at
 * execution time (through the route's write branch) on the caller's
 * open unit; no SQL is composed here and row counts stay unchecked
 * exactly as the retired literal's batch semantics. */
function talentWriteStatement(
  db: SqlDatabase,
  kind: string,
  values: readonly unknown[],
): SqlStatement {
  let context: GuardContext | undefined;
  const bound = [...values];
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const planned = await plan(kind, bound, false, true);
    return executeNativeRun<Record<string, unknown>>(context?.db ?? db, planned);
  };
  const descriptor = {
    __nativeWrite: true as const,
    kind,
    withContext(next: GuardContext) { context = { ...context, ...next }; return descriptor; },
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

function talentSensitiveGuard(db: SqlDatabase, commandId: string, targetType: string, targetId: string, companyId: string, version: number, index: number): SqlStatement | null { if (targetType !== "talent_candidate" && targetType !== "talent_offer") return null; const kind = targetType === "talent_offer" ? "talent_gd_sensitive_offer_version" : "talent_gd_sensitive_candidate_version"; return talentGuard(db, commandId, `sensitive-attachment-owner-${index}`, kind, [targetId, companyId, version]); }
function talentSensitiveStep(db: SqlDatabase, targetType: string, targetId: string, expectedVersion: number, now: number): SqlStatement | null { const kind = targetType === "talent_candidate" ? "talent_write_attachment_version_candidate" : targetType === "talent_offer" ? "talent_write_attachment_version_offer" : null; if (!kind) return null; return talentWriteStatement(db, kind, [now, targetId, expectedVersion]); }
function unit(db: SqlDatabase): SensitiveAttachmentUnit<SqlStatement> { return { evaluationAuthority: (actor, permission) => evaluationAuthority(db, actor, permission), evaluationAssessment: (actor, id) => evaluationAssessment(db, actor, id), evaluationDefinition: (actor, id, kind) => evaluationDefinition(db, actor, id, kind), readHrPeople1: facts => SensitiveAttachmentPeoplePayrollFacts(db).readHrPeople1(facts), readPeopleLifecycleCases1: facts => SensitiveAttachmentPeoplePayrollFacts(db).readPeopleLifecycleCases1(facts), readPeoplePreparationTasks1: facts => SensitiveAttachmentPeoplePayrollFacts(db).readPeoplePreparationTasks1(facts), readHrPayrollRuns1: facts => SensitiveAttachmentPeoplePayrollFacts(db).readHrPayrollRuns1(facts), readHrPayrollAdvances1: facts => SensitiveAttachmentPeoplePayrollFacts(db).readHrPayrollAdvances1(facts), readHrPayrollFinalPayPreparations1: facts => SensitiveAttachmentPeoplePayrollFacts(db).readHrPayrollFinalPayPreparations1(facts), readTalentApplications1: facts => talentReadFirst<{ company_id: string; version: number; owner_branch_id: string | null; owner_department_id: string | null; is_owner: number }>("talent_rd_sensitive_applications", [facts.userId, facts.userId2, facts.userId3, facts.targetId, facts.companyId], db), readTalentOffers1: facts => talentReadFirst<{ company_id: string; version: number; branch_id: string | null; department_id: string | null; owner_id: string; pending_hire_delivery: number }>("talent_rd_sensitive_offer", [facts.targetId, facts.companyId], db), readLearningAssignments1: facts => SensitiveAttachmentLearningFacts(db).readLearningAssignments1(facts), readLearningAssignments2: facts => SensitiveAttachmentLearningFacts(db).readLearningAssignments2(facts), readHrPeople2: facts => SensitiveAttachmentPeoplePayrollFacts(db).readHrPeople2(facts), readBenefitDependents1: facts => SensitiveAttachmentBenefitsFacts(db).readBenefitDependents1(facts), readBenefitElections1: facts => SensitiveAttachmentBenefitsFacts(db).readBenefitElections1(facts), versionGuard: (...args) => SensitiveAttachmentPeoplePayrollFacts(db).versionGuard(...args) ?? talentSensitiveGuard(db, ...args) ?? SensitiveAttachmentLearningFacts(db).versionGuard(...args) ?? SensitiveAttachmentBenefitsFacts(db).versionGuard(...args), versionStep: (...args) => SensitiveAttachmentPeoplePayrollFacts(db).versionStep(...args) ?? talentSensitiveStep(db, ...args) ?? SensitiveAttachmentLearningFacts(db).versionStep(...args) ?? SensitiveAttachmentBenefitsFacts(db).versionStep(...args) }; }
const service = createSensitiveAttachmentPolicy<SqlStatement>({ clock: { now: () => Date.now() }, error: (status, code, message) => new ApiError(status, code, message), canCompleteClearance, canReadClearanceEvidence });
export const sensitiveAttachmentPolicies = service.sensitiveAttachmentPolicies;
export function authorizeSensitiveAttachmentTarget(db: SqlDatabase, actor: WorkContext, policy: AttachmentPolicy, targetId: string, operation: AttachmentOperation) { return service.authorizeSensitiveAttachmentTarget(unit(db), actor, policy, targetId, operation); }
export function sensitiveAttachmentTargetVersionGuard(db: SqlDatabase, commandId: string, targetType: string, targetId: string, companyId: string, version: number, index: number) { return service.sensitiveAttachmentTargetVersionGuard(unit(db), commandId, targetType, targetId, companyId, version, index); }
export function sensitiveAttachmentRecordVersionStep(db: SqlDatabase, targetType: string, targetId: string, expectedVersion: number, now = Date.now()) { return service.sensitiveAttachmentRecordVersionStep(unit(db), targetType, targetId, expectedVersion, now); }

