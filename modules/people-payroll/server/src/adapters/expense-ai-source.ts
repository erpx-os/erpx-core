import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import {checkPurchasedCapability, readPurchasedAccess} from "@erpx/commercial-server/public/purchase-command-boundary";
import {peoplePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import type {CapabilityPurpose} from "@erpx/commercial-server/public/rules/packages";
import { expenseNativeEffects as workflowExpenseEffects } from "@erpx/workflow-server/public/expense-native-effects";
import { createExpenseAiAllowed, createExpenseAiSource, createExpenseAiClaim, type AiClaim, type ExpenseAiActor } from "@erpx/people-payroll-server/application/expense-ai-source";
import { iamMutationGuards } from "@erpx/identity-access-server/public/iam-store";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {nativePpGuard} from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import {PP_GUARD_EXPENSE_AI_EXISTS,PP_GUARD_EXPENSE_AI_EVIDENCE_V1,PP_GUARD_EXPENSE_AI_EVIDENCE_V2_BOUND,PP_GUARD_EXPENSE_AI_EVIDENCE_V2_DRAFT} from './pp-read-tail-r69-native';
import {approvalView} from '@erpx/workflow-server/public/approval-planning';
import { expenseRoleUsers } from "@erpx/people-payroll-server/adapters/expense-routing";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import {
  attachmentsV2Readable,
  attachmentsV2ReadOnly,
} from "@erpx/files-server/public/attachments/feature";
export type { AiClaim, EvidenceDocument, EvidencePage } from "@erpx/people-payroll-server/application/expense-ai-source";
function nativeExpenseAiClaim(db: SqlDatabase) {
  return createExpenseAiClaim({
    error: violation => new ApiError(violation.status, violation.code, violation.message),
    claim: async (companyId, id) => (await nativePeoplePayrollReadAll<AiClaim>('people_payroll_rd_expense_ai_claim',[id,companyId],db)).results[0],
  });
}
export async function aiClaim(db: SqlDatabase, companyId: string, id: string) {
  await checkPurchasedCapability(db,await peoplePackageEnforcementMode(),{companyId,capability:"people.expenses",purpose:"history"});
  return nativeExpenseAiClaim(db)(companyId, id);
}
function nativeExpenseAiAllowed(db: SqlDatabase) {
  return createExpenseAiAllowed({
    async currentActor(actor) {
      const authorizationKey = crypto.randomUUID();
      try { await executeWithNativeEffects(db, [...iamMutationGuards(db, actor, authorizationKey), workflowExpenseEffects(db).clearAssertions({commandId:authorizationKey})], {db,companyId:actor.companyId,key:authorizationKey,now:Date.now()}); } catch { return false; }
      return Boolean((await nativePeoplePayrollReadAll<Record<string,unknown>>('people_payroll_rd_expense_ai_actor',[actor.companyId,actor.assignmentId,actor.userId,actor.role,actor.authority?.assignmentVersion ?? null,actor.authority?.assignmentVersion ?? null,Date.now(),Date.now()],db)).results[0]);
    },
    async canDecide(actor, claim) { return (await approvalView(db, "expense", claim.id, actor)).canDecide; },
    async draftPayment(actor, claim, paymentId) { return Boolean((await nativePeoplePayrollReadAll<Record<string,unknown>>('people_payroll_rd_expense_ai_draft_payment',[paymentId,claim.id,actor.companyId],db)).results[0]); },
    async approvedPeople(actor, claim) { return (await nativePeoplePayrollReadAll<{ approver_user_id: string }>('people_payroll_rd_expense_ai_approvers',[claim.id,actor.companyId,claim.id],db)).results.map(row => row.approver_user_id); },
    treasury: claim => expenseRoleUsers(db, claim, "treasury"),
  });
}
export async function expenseAiAllowed(db: SqlDatabase, actor: ExpenseAiActor, claim: AiClaim, paymentId: string | null,purpose:CapabilityPurpose="new-work") {
  const mode=await peoplePackageEnforcementMode();if(mode!=="disabled"){const access=await readPurchasedAccess(db,mode,{companyId:actor.companyId,capability:"people.expenses"});if(!(purpose==="new-work"?access.newWork:purpose==="settle-existing"?access.settleExisting:access.history))return false;}
  return nativeExpenseAiAllowed(db)(actor, claim, paymentId);
}
function expenseEvidenceVariant() {
  if (!attachmentsV2Readable()) return { readKind: 'people_payroll_rd_expense_ai_evidence_v1', guardKind: PP_GUARD_EXPENSE_AI_EVIDENCE_V1 } as const;
  return attachmentsV2ReadOnly()
    ? { readKind: 'people_payroll_rd_expense_ai_evidence_v2_bound', guardKind: PP_GUARD_EXPENSE_AI_EVIDENCE_V2_BOUND } as const
    : { readKind: 'people_payroll_rd_expense_ai_evidence_v2_draft', guardKind: PP_GUARD_EXPENSE_AI_EVIDENCE_V2_DRAFT } as const;
}
export async function expenseAiSource(
  db: SqlDatabase,
  companyId: string,
  id: string,
  paymentId: string | null = null,
) {
  let evidenceVariant = expenseEvidenceVariant(), evidenceArgs: (string | null)[] = [];
  const { raw, ...source } = await createExpenseAiSource({
    error: violation => new ApiError(violation.status, violation.code, violation.message),
    claim: (companyId, id) => aiClaim(db, companyId, id),
    manifest(companyId, id, paymentId) {
      const variant = expenseEvidenceVariant(); evidenceVariant = variant; evidenceArgs = [id, paymentId, ...(attachmentsV2Readable() ? [companyId] : [])];
      return { async read() { return (await nativePeoplePayrollReadAll<{ manifest: string }>(variant.readKind, evidenceArgs, db)).results[0]!.manifest; } };
    },
    payment: async (companyId, id, paymentId) => (await nativePeoplePayrollReadAll<Record<string, string | number | null>>('people_payroll_rd_expense_ai_payment',[paymentId,id,companyId],db)).results[0],
    digest: sha256,
  })(companyId, id, paymentId);
  const { claim, payment } = source;
  return {
    ...source,
    guards: (key: string) => [
      nativePpGuard(PP_GUARD_EXPENSE_AI_EXISTS, key, "ai-claim-source", [id, companyId, claim.workflow_stage, claim.version]),
      ...(payment
        ? [
            nativePpGuard("pp_guard_expense_payment_draft_status", key, "ai-payment-source", [paymentId, Number(payment.version)]),
          ]
        : []),
      nativePpGuard(evidenceVariant.guardKind, key, "ai-evidence-source", [...evidenceArgs, raw]),
    ],
  };
}
