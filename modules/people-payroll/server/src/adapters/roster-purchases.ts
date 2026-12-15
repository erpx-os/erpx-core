import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import "server-only";
import {commandReceiptPrior} from './pp-read-tail-r53-native';
import {PP_LOCK_ROSTER_ASSIGNMENT_AUTHORITY, PP_TX_CONSTRAINTS_IMMEDIATE} from './pp-read-tail-r69-native';
import {ppLockFirst, ppLockRows} from './pp-read-tail-r67-native';
import { randomUUID } from "node:crypto";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { iamMutationGuards } from "@erpx/identity-access-server/public/iam-store";
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { isTransactionalSqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {checkPurchasedCapability, companyPurchaseReadLocks, holdingPurchaseReadLocks, primePurchaseBoundary, runPurchaseBoundary, purchaseCommandFailure, readPurchasedAccess} from "@erpx/commercial-server/public/purchase-boundary-client";
import {peoplePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import type { CapabilityPurpose } from "@erpx/commercial-server/public/rules/packages";
import type { RosterCommand, RosterData } from "@erpx/people-payroll-server/domain/roster";
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";

/** Existing requests and cancellations discharge already-created obligations.
 * Publishing, assigning and creating requests continue to require active work. */
export function rosterPurchasePurpose(input: RosterCommand): CapabilityPurpose {
  return input.action === "shift.cancel" || input.action === "request.decide" ? "settle-existing" : "new-work";
}

async function requireCurrentRosterAuthority(database: SqlDatabase, actor: WorkContext, key: string) {
  const now = Date.now();
  const assignment = await ppLockFirst(PP_LOCK_ROSTER_ASSIGNMENT_AUTHORITY, [actor.assignmentId, actor.userId, actor.role, actor.companyId, now, now, actor.branchId, actor.branchId], database, actor.companyId);
  if (!assignment) throw new ApiError(403, "ROSTER_ACCESS_CHANGED", "Choose a current roster assignment.");
  await executeWithNativeEffects(database, [...workContextGuards(database, actor, key), ...iamMutationGuards(database, actor, key), clearWorkflowCommandAssertions(database, key)], {db:database,companyId:actor.companyId,key,now:Date.now()});
}

export async function rosterPurchasedAccess(database: SqlDatabase, actor: WorkContext): Promise<NonNullable<RosterData["purchase"]> | undefined> {
  const mode = await peoplePackageEnforcementMode();
  if (mode === "disabled") return undefined;
  await checkPurchasedCapability(database, mode, {companyId: actor.companyId, capability: "people.workforce", purpose: "history"});
  await requireCurrentRosterAuthority(database, actor, `roster-read:${randomUUID()}`);
  const access = await readPurchasedAccess(database, mode, {companyId: actor.companyId, capability: "people.workforce"});
  return {newWork: access.newWork, settleExisting: access.settleExisting, history: access.history, revision: access.revision};
}

/** Shared projections can omit unavailable Roster rows while retaining other
 * Calendar sources. The original acting authority is still checked live. */
export async function rosterSourceAccess(database: SqlDatabase, actor: WorkContext): Promise<NonNullable<RosterData["purchase"]> | undefined> {
  const mode = await peoplePackageEnforcementMode();
  if (mode === "disabled") return undefined;
  await requireCurrentRosterAuthority(database, actor, `roster-source:${randomUUID()}`);
  const access = await readPurchasedAccess(database, mode, {companyId: actor.companyId, capability: "people.workforce"});
  return {newWork: access.newWork, settleExisting: access.settleExisting, history: access.history, revision: access.revision};
}

/** Called by both the Roster owner and Calendar's existing shift-reschedule
 * transaction. Receipt/audit/outbox, notifications and final deferred effects
 * remain in the same original Holding transaction. */
export async function withRosterPurchasedTransaction<Result>(owner: SqlDatabase, actor: WorkContext,
  command: {key: string; operation: string; purpose: CapabilityPurpose}, run: (transaction: SqlDatabase) => Promise<Result>): Promise<Result> {
  if (!isTransactionalSqlDatabase(owner)) throw new ApiError(503, "ROSTER_TRANSACTION_REQUIRED", "Roster changes require PostgreSQL transactions.");
  const mode = await peoplePackageEnforcementMode();
  if (mode === "disabled") return owner.transaction(run);
  try {
    return await owner.transaction(async transaction => {
      await transaction.batch(companyPurchaseReadLocks(transaction, actor.companyId));
      const replay = await commandReceiptPrior(transaction, command.key, command.operation, actor.userId, actor.companyId);
      const scope = {companyId: actor.companyId, capability: "people.workforce", purpose: replay ? "history" as const : command.purpose};
      await checkPurchasedCapability(transaction, mode, scope);
      const key = `roster-purchase:${randomUUID()}`, boundary = (await primePurchaseBoundary(transaction, mode, key, scope))!;
      await runPurchaseBoundary(transaction, boundary.before);
      await requireCurrentRosterAuthority(transaction, actor, key);
      const result = await run(transaction);
      await ppLockRows(PP_TX_CONSTRAINTS_IMMEDIATE, [], transaction, actor.companyId);
      await requireCurrentRosterAuthority(transaction, actor, key);
      const observations = await runPurchaseBoundary(transaction, [...boundary.after, clearWorkflowCommandAssertions(transaction, key)]);
      boundary.observe?.(observations);
      return result;
    });
  } catch (error) { throw purchaseCommandFailure(error) ?? error; }
}

/** Coverage monitoring retains its independent scheduled authority. Company
 * purchase fences precede the owner source snapshot; inactive or unpurchased
 * Companies cannot generate new notices, while draining work stays monitored. */
export async function withRosterCoveragePurchasedTransaction<Result>(owner: SqlDatabase,
  run: (transaction: SqlDatabase, permitsCompany: (companyId: string) => Promise<boolean>) => Promise<Result>): Promise<Result> {
  const mode = await peoplePackageEnforcementMode();
  if (mode === "disabled") return run(owner, async () => true);
  if (!isTransactionalSqlDatabase(owner)) throw new ApiError(503, "ROSTER_TRANSACTION_REQUIRED", "Roster coverage requires PostgreSQL transactions.");
  try {
    return await owner.transaction(async transaction => {
      await transaction.batch(holdingPurchaseReadLocks(transaction));
      const decisions = new Map<string, boolean>();
      const boundaries: {key: string; boundary: NonNullable<Awaited<ReturnType<typeof primePurchaseBoundary>>>}[] = [];
      const result = await run(transaction, async companyId => {
        if (decisions.has(companyId)) return decisions.get(companyId)!;
        const scope = {companyId, capability: "people.workforce", purpose: "settle-existing" as const};
        const access = await readPurchasedAccess(transaction, mode, scope);
        decisions.set(companyId, access.settleExisting);
        if (access.settleExisting) {
          const key = `roster-coverage:${randomUUID()}`, boundary = (await primePurchaseBoundary(transaction, mode, key, scope))!;
          await runPurchaseBoundary(transaction, boundary.before);
          boundaries.push({key, boundary});
        }
        return access.settleExisting;
      });
      await ppLockRows(PP_TX_CONSTRAINTS_IMMEDIATE, [], transaction);
      const observations = await runPurchaseBoundary(transaction, boundaries.flatMap(({key, boundary}) => [...boundary.after, clearWorkflowCommandAssertions(transaction, key)]));
      boundaries[0]?.boundary.observe?.(observations);
      return result;
    });
  } catch (error) { throw purchaseCommandFailure(error) ?? error; }
}
