import { nativePeopleHandoffs } from "@erpx/collaboration-server/public/native/native-people-handoffs";
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/public/native/native-command-assertions';
import { executeWithNativeEffects } from '@erpx/workflow-server/public/native-workflow-evidence';
import { iamMutationGuards } from "@erpx/identity-access-server/public/iam-store";
import { workContextGuards, financialConstraintError } from '@erpx/workflow-server/public/command-guards';
import { flushFinanceDeferredEffects } from "@erpx/finance-server/public/finance-transactions";
import { executeNativeAll, executeNativeFirst, executeNativeRun, nativeStatement } from "@erpx/platform-runtime-server/public/native-plan";
import {checkPurchasedCapability, companyPurchaseReadLocks, primePurchaseBoundary, readPurchasedAccesses, runPurchaseBoundary, purchaseCommandFailure} from "@erpx/commercial-server/public/purchase-boundary-client";
import {talentPackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import { assertionPlan } from '@erpx/workflow-server/public/command-assertions';
import { talentHirePeopleSourceReadLocks } from '@erpx/people-payroll-server/public/hire-purchase-sources';
import { randomUUID } from "node:crypto";
import "server-only";
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativePpLedgerCommit} from './native-people-payroll-commit';
import {nativePpGuard, nativePpLock} from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import {PP_GUARD_HIRE_EMAIL_RECONCILE, PP_GUARD_HIRE_PERSON_VERSION, PP_LOCK_ADVISORY, hireMatches, hirePayGroup, hirePerson} from './pp-read-tail-r67-native';
import {snapshotMoney} from '@erpx/finance-server/public/company-money';
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { isTransactionalSqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { peopleHirePlacementFacts } from '@erpx/organization-server/public/people-hire-placement-facts';
import { hireConsumptionSchema, type Source } from '@erpx/people-payroll-server/domain/people-handoffs';
import { createPeopleHandoffApplication, type PeopleHandoffRepository } from '@erpx/people-payroll-server/application/people-handoffs';
export { hireConsumptionSchema } from '@erpx/people-payroll-server/domain/people-handoffs';
/** Strict People Payroll-local client for the mounted native Talent
 * `command-plan` router (`talent_requisition_http_router`). The Talent owner
 * plans the exact statement for a registered kind; this client executes the
 * returned statement on the caller's already-open unit so hire-handoff reads,
 * guards and the consumption-receipt write observe the caller's serializable
 * transaction. No SQL is authored or accepted here, and missing configuration
 * or any failed request fails closed with no TypeScript fallback. */
type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId: string }>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;
type Planned = { sql: string; values: unknown[] };
type GuardContext = Readonly<{ holdingId?: string; db?: SqlDatabase; key?: string; companyId?: string; now?: number }>;
type NativeTalentGuard = SqlStatement & {
  readonly __nativeGuard: true;
  readonly __nativeWrite: true;
  withContext(context: GuardContext): NativeTalentGuard;
};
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
/** Owner-planned statement for a registered Talent read kind. */
export async function nativeTalentPlan(kind: string, values: readonly unknown[]): Promise<Planned> {
  return plan(kind, values);
}
/** One owner-planned caller-unit statement descriptor. Planning happens at
 * execution time so a retained synchronous repository contract can still hand
 * the descriptor to its native effect runner; no SQL is composed here. */
export function nativeTalentStatement(
  db: SqlDatabase,
  kind: string,
  values: readonly unknown[],
): SqlStatement {
  let context: GuardContext | undefined;
  const bound = [...values];
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const planned = await plan(kind, bound);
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
/** One owner-planned caller-unit guard descriptor. Planning and the unchanged
 * Workflow assertion run at batch time on the caller's own unit, so no guard SQL
 * is composed here and caller locks stay in place. Caller-unit flushes
 * supply `{holdingId, companyId, db, key, now}` through withContext; forward it
 * merged with the creation defaults to the Workflow assertion so it executes on
 * that unit. Without a caller context the inner descriptor is left untouched,
 * preserving the prior fallback exactly. */
export function nativeTalentGuard(
  db: SqlDatabase,
  key: string,
  step: string,
  kind: string,
  values: readonly unknown[],
): NativeTalentGuard {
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
  return descriptor as unknown as NativeTalentGuard;
}
/** One owner-planned caller-unit write descriptor. Planning happens at
 * execution time (through the route's write branch) so a retained synchronous
 * repository contract can still hand the descriptor to its native effect
 * runner on the caller's open unit; no SQL is composed here and row counts
 * stay unchecked exactly as the retired literal's batch semantics. */
export function nativeTalentWriteStatement(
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
function application(provided?:SqlDatabase) {
    let database: SqlDatabase;
    const repository: PeopleHandoffRepository<SqlStatement> = { async readHireSourceRow(...args) { return executeNativeFirst<Source>(database,await nativeTalentPlan('talent_rd_hire_source_row',args)); },
        async readHireHandoffQueueEffect(...args) { const results=(await executeNativeAll<Record<string,unknown>>(database,await nativeTalentPlan('talent_rd_hire_handoff_queue',args))).results; return {results}; },
        async readConsumeHireHandoffReceipt(...args) { return executeNativeFirst<Record<string,unknown>>(database,await nativeTalentPlan('talent_rd_consume_hire_handoff_receipt',args)); },
        readConsumeHireHandoffGroup(payGroupId: string, companyId: string) { return hirePayGroup<{
            id: string;
            currency: string;
            frequency: string;
        }>(database, payGroupId, companyId); },
        readConsumeHireHandoffMatches(companyId: string, email: string) { return hireMatches<{
            id: string;
            version: number;
            status: string;
            merged_into_id: string | null;
        }>(database, companyId, email); },
        readConsumeHireHandoffPerson(reconcilePersonId: string, companyId: string) { return hirePerson<{
            id: string;
            version: number;
            status: string;
            merged_into_id: string | null;
        }>(database, reconcilePersonId, companyId); },
        stageConsumeHireHandoffEffect(value: string) { return nativePpLock(PP_LOCK_ADVISORY, [value]); },
        stageConsumeHireHandoffEffect2(...args) { return nativeTalentStatement(database,"talent_rd_consume_hire_candidate_lock",args); },
        guard9(...args) { return nativeTalentGuard(database,args[0],args[1],"talent_gd_hire_source",args.slice(2)); },
        guard10(...args) { return nativeTalentGuard(database,args[0],args[1],"talent_gd_hire_not_consumed",args.slice(2)); },
        guard11(key: string, value: "hire-email-reconcile", companyId: string, email: string, personId: string) { return nativePpGuard(PP_GUARD_HIRE_EMAIL_RECONCILE, key, value, [companyId, email, personId]); },
        guard12(key: string, value: "hire-group", payGroupId: string, companyId: string, currency: string) { return nativePpGuard("pp_guard_pay_group_currency", key, value, [payGroupId, companyId, currency]); },
        guard13(...args) { return peopleHirePlacementFacts(database).guard13(...args); },
        guard14(key: string, value: "hire-person", id: string, companyId: string, version: number) { return nativePpGuard(PP_GUARD_HIRE_PERSON_VERSION, key, value, [id, companyId, version]); },
        stageConsumeHireHandoffEffect3(personId: string, companyId: string, legal_name: string, email: string, phone: string | null, countryCode: string, userId: string, now: number, now2: number) { return nativePeopleHandoffs(database).person(companyId,[personId,companyId,legal_name,email,phone,countryCode,userId,now,now2]); },
        stageConsumeHireHandoffEffect4(engagementId: string, personId: string, companyId: string, branch_id: string, department_id: string | null, start_date: string, job_title: string, currency: string, payGroupId: string, userId: string, now: number, now2: number) { return nativePeopleHandoffs(database).engagement(companyId,[engagementId,personId,companyId,branch_id,department_id,start_date,job_title,currency,payGroupId,userId,now,now2]); },
        stageConsumeHireHandoffEffect5(compensationId: string, engagementId: string, start_date: string, frequency: string, base_amount_minor: number, currency: string, userId: string, now: number, now2: number, companyId: string) { return nativePeopleHandoffs(database).compensation(companyId,[compensationId,engagementId,start_date,frequency,base_amount_minor,currency,userId,now,now2]); },
        stageConsumeHireHandoffEffect6(...args) { return nativeTalentWriteStatement(database,'talent_write_hire_consumption_receipt',args); } };
    return createPeopleHandoffApplication({ repository, clock: { now: Date.now }, hash: sha256, authorize: requirePermission, prepare: async (holding) => { database = provided??(await holdingResources(holding)).write; }, commands: { replay: (...args) => replayCommand(database, ...args), commit: (...args) => nativePpLedgerCommit(database, ...args) }, money: (actor, input) => snapshotMoney(database, actor, input) });
}
async function invoke<Result>(run: () => Promise<Result>) { try {
    return await run();
}
catch (error) {
    if (error instanceof BusinessRuleError)
        throw new ApiError(error.status, error.code, error.message);
    throw error;
} }
const cap = "recruit.offers" as const, op = "people.hire-handoff.consume";
const comps = new WeakMap<SqlDatabase, { companyId: string; checks: (() => Promise<void>)[] }>();
async function authority(database: SqlDatabase, actor: WorkContext, key: string) {
    const row = await executeNativeFirst<{ allowed: boolean }>(database, await nativeTalentPlan("talent_rd_scope_people_manage", [actor.assignmentId, actor.userId, actor.role, actor.companyId, actor.branchId, actor.departmentId]));
    if (!row?.allowed) throw new ApiError(403, "TALENT_ACCESS_CHANGED", "Choose a current authorized Recruitment work role.");
    await executeWithNativeEffects(database, [...workContextGuards(database, actor, key), ...iamMutationGuards(database, actor, key), await nativeClearCommandAssertions(database, actor.companyId, key)], { db: database, companyId: actor.companyId, key, now: Date.now() });
}
/** People Payroll-local successor of Talent `beginTalentProductSourceRead`
 * for the hire branch only: same assignment-version resolution, same
 * `people.manage` current-authority witness (`authority` above), same enforced
 * `recruit.offers` history gate and same accepted-offer source entry, planned
 * through the native Talent `command-plan` client above. The returned closure
 * re-verifies on each call, exactly as the Talent original. */
export async function beginHireProductSourceRead(actor: WorkContext, handoffId: string) {
    const database = (await holdingResources(actor.holdingId)).write;
    const version = actor.authority?.assignmentVersion ?? actor.iam?.queuedAssignmentVersion ?? (await executeNativeFirst<{ version: number }>(database, await nativeTalentPlan("talent_rd_assignment_version", [actor.assignmentId, actor.userId, actor.companyId, actor.role])))?.version;
    const scope = { companyId: actor.companyId, branchId: actor.branchId, departmentId: actor.departmentId, userId: actor.userId, assignmentId: actor.assignmentId, assignmentVersion: version ?? 0, role: actor.role };
    const verify = async () => {
        await authority(database, actor, `talent-product-source:${randomUUID()}`);
        await checkPurchasedCapability(database, "enforced", { companyId: actor.companyId, capability: "recruit.offers", purpose: "history" });
        const source = scope.branchId || scope.departmentId || !Number.isSafeInteger(scope.assignmentVersion) || scope.assignmentVersion < 1
            ? null
            : await executeNativeFirst(database, await nativeTalentPlan("talent_rd_product_hire_entry", [scope.companyId, handoffId, scope.assignmentId, scope.userId, scope.role, scope.assignmentId, scope.assignmentVersion]));
        if (!source) throw new ApiError(404, "HIRE_HANDOFF_NOT_FOUND", "The current purchased source is unavailable in this Company.");
        const access = (await readPurchasedAccesses(database, "enforced", actor.companyId, ["recruit.offers"]))["recruit.offers"];
        if (!access.history) await checkPurchasedCapability(database, "enforced", { companyId: actor.companyId, capability: "recruit.offers", purpose: "history" });
        return { newWork: access.newWork, settleExisting: access.settleExisting, history: access.history, revision: access.revision };
    };
    await verify();
    return verify;
}
/** Native successor of the retained Talent purchased-history read gate for
 * the hire handoff: disabled admits without authority, otherwise the
 * people.manage authority witness precedes the recruit.offers history check. */
export async function hirePurchasedRead<Result>(actor: WorkContext, run: (database?: SqlDatabase) => Promise<Result>) {
    const mode = await talentPackageEnforcementMode();
    if (mode === "disabled") return run(undefined);
    const database = (await holdingResources(actor.holdingId)).write;
    await authority(database, actor, `talent-read:${randomUUID()}`);
    await checkPurchasedCapability(database, mode, { companyId: actor.companyId, capability: cap, purpose: "history" });
    return run(database);
}
const image = async (database: SqlDatabase, actor: WorkContext, id: string) => (await executeNativeFirst<{ image: string }>(database, await nativeTalentPlan("talent_rd_handoff_source_image", [id, actor.companyId, actor.branchId, actor.branchId, actor.departmentId, actor.departmentId])))?.image ?? null;
async function hireCommand<Result>(actor: WorkContext, handoffId: string, key: string, run: (database?: SqlDatabase) => Promise<Result>) {
    const mode = await talentPackageEnforcementMode();
    if (mode === "disabled") return run(undefined);
    const owner = (await holdingResources(actor.holdingId)).write;
    const execute = async (database: SqlDatabase) => {
        const comp = comps.get(database);
        if (!comp || comp.companyId !== actor.companyId) throw new ApiError(503, "TALENT_COMPOSITION_REQUIRED", "Use the original owned Recruitment transaction.");
        const receipt = await executeNativeFirst<Record<string, unknown>>(database, await nativeTalentPlan("talent_rd_command_receipt", [key, op, actor.userId, actor.companyId]));
        const purchase = { companyId: actor.companyId, capability: cap, purpose: receipt ? "history" as const : "settle-existing" as const }, pkey = `talent-purchase:${randomUUID()}`;
        await authority(database, actor, pkey);
        if (!await image(database, actor, handoffId)) throw new ApiError(404, "HIRE_HANDOFF_NOT_FOUND", "The actual Recruitment source is unavailable in this workspace.");
        await checkPurchasedCapability(database, mode, purchase);
        const boundary = (await primePurchaseBoundary(database, mode, pkey, purchase))!;
        await runPurchaseBoundary(database, boundary.before);
        const result = await run(database), witness = await image(database, actor, handoffId);
        if (!witness) throw new ApiError(409, "TALENT_SOURCE_CHANGED", "The actual Recruitment owner changed.");
        comp.checks.push(async () => {
            await authority(database, actor, pkey);
            const observed = await runPurchaseBoundary(database, [nativeTalentGuard(database, pkey, "talent-owner-source", "talent_gd_handoff_source_image", [handoffId, actor.companyId, actor.branchId, actor.branchId, actor.departmentId, actor.departmentId, witness]), ...boundary.after, await nativeClearCommandAssertions(database, actor.companyId, pkey)]);
            boundary.observe?.(observed);
        });
        return result;
    };
    try {
        if (!isTransactionalSqlDatabase(owner)) throw new ApiError(503, "TRANSACTION_REQUIRED", "Recruitment requires its original Holding transaction.");
        return await owner.transaction(async database => {
            const locks = companyPurchaseReadLocks(database, actor.companyId);
            await database.batch([locks[0], nativeStatement(database, await nativeTalentPlan("talent_rd_owner_source_locks", [])), ...talentHirePeopleSourceReadLocks(database), ...locks.slice(1)]);
            comps.set(database, { companyId: actor.companyId, checks: [] });
            try {
                const result = await execute(database);
                await flushFinanceDeferredEffects(database);
                for (const check of comps.get(database)!.checks) await check();
                return result;
            } finally { comps.delete(database); }
        });
    } catch (error) {
        if ((error as { code?: string }).code === "23514" && String((error as { detail?: string }).detail).includes("talent-owner-source")) {
            const failure = new ApiError(409, "TALENT_SOURCE_CHANGED", "The Recruitment source changed before commit. Refresh before retrying.");
            failure.cause = error;
            throw failure;
        }
        throw purchaseCommandFailure(error) ?? financialConstraintError(error) ?? error;
    }
}
export async function hireHandoffQueue(actor: WorkContext) { return hirePurchasedRead(actor, db => invoke(() => application(db).hireHandoffQueue(actor))); }
export async function consumeHireHandoff(actor: WorkContext, input: z.infer<typeof hireConsumptionSchema>, key: string) { return hireCommand(actor, input.handoffId, key, db => invoke(() => application(db).consumeHireHandoff(actor, input, key))); }
