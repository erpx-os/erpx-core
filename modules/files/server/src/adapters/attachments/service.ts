import {fieldFileWriterOwnerInDatabase,fieldTargetHasNativeFilesInDatabase} from '@erpx/files-server/adapters/field-file-writer-owner';
import {withPublicationContentRead} from '@erpx/files-server/adapters/publication-content-read';
import {messagingAttachmentPurchaseScope,messagingAttachmentSourceReadLocks,messagingAttachmentFailure,type MessagingAttachmentPurchase} from "@erpx/collaboration-server/public/messaging-attachment-purchases";
import {withWorkTaskAttachmentContentRead} from "@erpx/operations-server/public/task-attachment-read";
import {withPortalAttachmentContentRead} from "@erpx/customer-authority-server/public/attachment-read";
import {flushFinanceDeferredEffects} from "@erpx/finance-server/public/finance-transactions";
import {withEcommerceAttachmentContentRead} from "@erpx/ecommerce-server/public/attachment-read";
import {withFinanceTaxSignatureAttachmentContentRead} from "@erpx/finance-server/public/tax-signature-attachment-read";
import {isPeopleAttachmentReadTarget} from '@erpx/people-payroll-server/public/attachment-read-sources';
import {withPeopleAttachmentContentRead} from '@erpx/people-payroll-server/public/attachment-read';
import {isLearningAttachmentReadTarget,withLearningAttachmentContentRead} from '@erpx/learning-server/public/attachment-read';
import {isCRMAttachmentReadTarget,withCRMAttachmentContentRead} from '@erpx/crm-server/public/attachment-read';
import {isMarketingAttachmentReadTarget,withMarketingAttachmentContentRead} from '@erpx/marketing-server/public/attachment-read';
import {isAssetAttachmentReadTarget,withAssetAttachmentContentRead} from '@erpx/assets-server/public/attachment-read';
import {isInventoryAttachmentReadTarget,withInventoryAttachmentContentRead} from '@erpx/inventory-server/public/attachment-read';
import {isManufacturingAttachmentReadTarget,withManufacturingAttachmentContentRead} from '@erpx/manufacturing-server/public/attachment-read';
import {isCommerceAttachmentReadTarget,withCommerceAttachmentContentRead} from '@erpx/commerce-server/public/attachment-read';
import {isProcurementAttachmentReadTarget,withProcurementAttachmentContentRead} from '@erpx/procurement-server/public/attachment-read';
import {isBenefitAttachmentReadTarget,withBenefitAttachmentContentRead} from '@erpx/benefits-server/public/attachment-read';
import {isQualityAttachmentReadTarget,withQualityAttachmentContentRead} from '@erpx/quality-server/public/attachment-read';
import {withLegalCanonicalAttachmentContentRead} from "@erpx/legal-server/public/canonical-attachment-read";
import {hasLegalEvidenceAttachmentReadParent,withLegalEvidenceAttachmentContentRead} from "@erpx/legal-server/public/evidence-attachment-read";
import {isHospitalityAttachmentReadTarget,withHospitalityAttachmentContentRead} from '@erpx/files-server/adapters/hospitality-attachment-read';
import {isEmployeeEvidenceAttachmentType,withEmployeeEvidenceAttachmentContentRead} from '@erpx/files-server/adapters/employee-evidence-read';
import {isFinanceAttachmentReadTarget} from '@erpx/finance-server/public/attachment-read-sources';
import {withFinanceAttachmentContentRead} from '@erpx/finance-server/public/attachment-read';
import {isTalentAttachmentReadTarget} from '@erpx/talent-server/public/attachment-read';
import {isOrganizationAttachmentReadTarget,withOrganizationAttachmentContentRead} from '@erpx/organization-server/public/attachment-read';
import {isIamAttachmentReadTarget,withIamAttachmentContentRead} from '@erpx/identity-access-server/public/attachment-read';
import {isCompanyReleaseAttachmentReadTarget,withCompanyReleaseAttachmentContentRead} from '@erpx/platform-administration-server/public/company-release-attachment-read';
import {isCompanyProvisioningAttachmentReadTarget,withCompanyProvisioningAttachmentContentRead} from '@erpx/manage-erpx-server/public/company-provisioning-attachment-read';
import {isSocialAttachmentReadTarget,withSocialAttachmentContentRead} from '@erpx/collaboration-server/public/social-attachment-read';
import {attachmentReadRoute,attachmentPrivateReadSourceLocks,type AttachmentReadRoute} from "@erpx/files-server/public/private-attachment-reads";
import {ecommerceAttachmentPurchaseScope,ecommerceAttachmentSourceReadLocks,ecommerceAttachmentFailure,type EcommerceAttachmentPurchase} from "@erpx/ecommerce-server/public/attachment-purchases";
import {workTaskAttachmentPurchaseScope,workTaskAttachmentSourceReadLocks,workTaskAttachmentFailure,type WorkTaskAttachmentPurchase} from "@erpx/operations-server/public/task-attachment-purchases";
import {portalAttachmentPurchaseScope,portalAttachmentSourceReadLocks,portalAttachmentFailure,type PortalAttachmentPurchase} from "@erpx/customer-authority-server/public/attachment-purchases";
import {benefitAttachmentPurchaseScope,benefitAttachmentSourceReadLocks,benefitAttachmentFailure,type BenefitAttachmentPurchase} from "@erpx/benefits-server/public/attachment-purchases";
import {workforceAttachmentPurchaseScope,workforceAttachmentSourceReadLocks,workforceAttachmentFailure,type WorkforceAttachmentPurchase} from "@erpx/people-payroll-server/public/workforce-attachment-purchases";
import {crmAttachmentPurchaseScope,crmAttachmentSourceReadLocks,crmAttachmentFailure,type CRMAttachmentPurchase} from "@erpx/crm-server/public/attachment-purchases";
import {marketingAttachmentPurchaseScope,marketingAttachmentSourceReadLocks,marketingAttachmentFailure,type MarketingAttachmentPurchase} from "@erpx/marketing-server/public/attachment-purchases";
import {manufacturingAttachmentPurchaseScope,manufacturingAttachmentSourceReadLocks,manufacturingAttachmentFailure,type ManufacturingAttachmentPurchase} from "@erpx/manufacturing-server/public/attachment-purchases";
import {legalAttachmentPurchaseScope,legalAttachmentSourceReadLocks,legalAttachmentFailure,type LegalAttachmentPurchase} from "@erpx/legal-server/public/attachment-purchases";
import {talentAttachmentPurchaseScope,talentAttachmentSourceReadLocks,talentAttachmentFailure,type TalentAttachmentPurchase} from "@erpx/talent-server/public/attachment-purchases";
import {landedCostAttachmentPurchaseScope,landedCostAttachmentSourceReadLocks,landedCostAttachmentFailure,type LandedCostAttachmentPurchase} from "@erpx/inventory-server/public/landed-cost-attachment-purchases";
import {assetAttachmentPurchaseScope,assetAttachmentSourceReadLocks,assetAttachmentFailure,type AssetAttachmentPurchase} from "@erpx/assets-server/public/attachment-purchases";
import {learningAttachmentPurchaseScope,learningAttachmentSourceReadLocks,learningAttachmentFailure,type LearningAttachmentPurchase} from "@erpx/learning-server/public/attachment-purchases";
import {qualityAttachmentPurchaseScope,qualityAttachmentSourceReadLocks,qualityAttachmentFailure,type QualityAttachmentPurchase} from "@erpx/quality-server/public/attachment-purchases";
import {transferAttachmentPurchaseScope,transferAttachmentFailure,type TransferAttachmentPurchase} from "@erpx/inventory-server/public/transfer-attachment-purchases";
import {peopleAttachmentPurchaseScope,peopleAttachmentSourceReadLocks,type PeopleAttachmentPurchase} from "@erpx/people-payroll-server/public/base-attachment-purchases";
import {procurementAttachmentPurchaseScope,procurementAttachmentFailure,procurementAttachmentSourceReadLocks,type ProcurementAttachmentPurchase} from "@erpx/procurement-server/public/attachment-purchases";
import {financeAttachmentSourceReadLocks} from "@erpx/finance-server/public/attachment-purchases";
import {countAttachmentPurchaseScope,countAttachmentSourceReadLocks,countAttachmentFailure,type CountAttachmentPurchase} from "@erpx/inventory-server/public/count-attachment-purchases";
import {commerceAttachmentPurchaseScope,commerceAttachmentFailure,type CommerceAttachmentPurchase} from "@erpx/commerce-server/public/attachment-purchases";
import {assertExpenseAttachmentPurchases,payrollAttachmentPurchaseScope,type PayrollAttachmentPurchase} from "@erpx/people-payroll-server/public/attachment-purchases";
import {financeAttachmentPurchaseScopes,type FinanceAttachmentPurchase} from "@erpx/finance-server/public/attachment-purchases";
import { hospitalityAttachmentPurchaseScope, attachmentPurchaseBoundary, type HospitalityAttachmentPurchase } from "@erpx/files-server/adapters/attachments/hospitality-purchases";
import { purchaseCommandFailure } from "@erpx/commercial-server/public/purchase-boundary-client";
import { executeWithNativeEffects } from '@erpx/workflow-server/public/native-workflow-evidence';
import "server-only";
import { createHash, randomUUID } from "node:crypto";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { publicScope } from "@erpx/identity-access-server/public/authorization";
import { workspaceBase } from "@erpx/work-projection-ui/lib/workspace";
import { replayCommand } from "@erpx/workflow-server/public/commands";
import { nativeFilesCommandCommit } from "../native-files-commit";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import type { FileStore, SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import { isTransactionalSqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { isOwnedTransactionDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import { attachmentUploadsFrozen, attachmentsV2Enabled, attachmentsV2ReadOnly, requireAttachmentsV2, requireAttachmentsV2Read } from "@erpx/files-server/public/attachments/feature";
import { attachmentPreviewReadiness, detectedAttachmentMediaType, sanitizedAttachmentPreview } from "@erpx/files-server/public/attachments/preview";
import { portalCollaborationAttachmentRecordVersionStep, portalCollaborationAttachmentTargetVersionGuard } from "@erpx/files-server/public/attachments/portal-collaboration-policy";
import { attachmentScannerReadiness, scanAttachmentBytes } from "@erpx/files-server/public/attachments/scanner";
import { sensitiveAttachmentRecordVersionStep, sensitiveAttachmentTargetVersionGuard } from "@erpx/files-server/public/attachments/sensitive-policy";
import { remainingOperationalAttachmentRecordVersionStep, remainingOperationalAttachmentTargetVersionGuard } from "@erpx/files-server/public/attachments/remaining-operational-policy";
import type { AttachmentBindingContract } from "@erpx/files-server/public/attachments/types";
import type { AttachmentComponentKind } from "@erpx/files-server/public/attachments/types";
import { createAttachmentService, type AttachmentServiceUnit } from "@erpx/files-server/application/attachments/service";
import type { HoldingIdentity } from '@erpx/records-server/public/attachment-migration-owner';
import type { AttachmentByteStore } from "@erpx/files-server/domain/file-object";
import { repository as nativeRepository } from "@erpx/files-server/adapters/attachments/service-repository";
import { nativeFilesRead, nativeFinanceAttachmentBinding, nativeWrite, resolveNativeEffects, type NativeContext } from "../native-files-command";
type FilesNativeContext = NativeContext & Readonly<{ userId?: string; assignmentId?: string }>;
function nativeContextOf(actor: WorkContext | undefined, key?: string): FilesNativeContext {
  return actor ? { companyId: actor.companyId, userId: actor.userId, assignmentId: actor.assignmentId, key: key ?? 'files-native', now: Date.now(), holdingId: actor.holdingId, holdingSlug: actor.holdingSlug } : { companyId: '', key: key ?? 'files-native', now: Date.now() };
}
function validGuardId(value: unknown): value is string {
  return typeof value === 'string' && value.length > 0 && value.length <= 200 && !/[\s\x00-\x1f]/.test(value);
}
function offlineActorError() { return new ApiError(503, 'NATIVE_FILES_OFFLINE_ACTOR_UNAVAILABLE', 'The native Files offline actor is unavailable.'); }
import { attachmentServiceOperationsFacts } from "@erpx/operations-server/public/attachments-service-facts";
import { attachmentServicePeoplePayrollFacts } from "@erpx/people-payroll-server/public/attachments-service-facts";
import { attachmentServiceCommerceFacts } from "@erpx/commerce-server/public/attachments-service-facts";
import { attachmentServiceLegalFacts } from "@erpx/legal-server/public/attachments-service-facts";
import { planningScenarioVersionGuard, planningScenarioVersionStep } from "./native-planning-facts";
import { attachmentServiceInventoryFacts } from "@erpx/inventory-server/public/attachments-service-facts";
import { attachmentServiceCollaborationFacts } from "@erpx/collaboration-server/public/attachments-service-facts";
import { attachmentServiceCrmFacts } from "@erpx/crm-server/public/attachments-service-facts";
import { attachmentServiceProjectsFacts } from "@erpx/projects-server/public/attachments-service-facts";
import { attachmentServiceMaintenanceFacts } from "@erpx/maintenance-server/public/attachments-service-facts";
import { attachmentServiceRecordsFacts } from "@erpx/records-server/public/attachments-service-facts";
import { attachmentServiceProcurementFacts } from "@erpx/procurement-server/public/attachments-service-facts";
import { attachmentServiceMarketingFacts } from "@erpx/marketing-server/public/attachments-service-facts";
import { attachmentServiceOrganizationFacts } from "@erpx/organization-server/public/attachments-service-facts";
import { attachmentServiceAssetsFacts } from "@erpx/assets-server/public/attachments-service-facts";
import { attachmentServiceManufacturingFacts } from "@erpx/manufacturing-server/public/attachments-service-facts";
import { attachmentServiceIdentityAccessFacts } from "@erpx/identity-access-server/public/attachments-service-facts";
import { attachmentServiceManageErpxFacts } from "@erpx/manage-erpx-server/public/attachments-service-facts";
function fieldNativeFailure(error:unknown) { return error && typeof error==='object' && 'constraint' in error && error.constraint==='field_file_native_writer' ? new ApiError(503,'FIELD_FILES_NATIVE_REQUIRED','The native Field file service is required.') : undefined; }
const nativeDatabases = new WeakMap<AttachmentServiceUnit<SqlStatement>, SqlDatabase>();
const expenseScopesByUnit = new WeakMap<AttachmentServiceUnit<SqlStatement>, readonly PayrollAttachmentPurchase[]>();
type AttachmentRequestBoundary = {
    entered: boolean;
    sourceLocks(database: SqlDatabase): SqlStatement[];
    assertCurrent(database: SqlDatabase): Promise<void>;
    projectResult?(database: SqlDatabase): Promise<void>;
};
function unit(db: SqlDatabase, inheritedHospitality: readonly HospitalityAttachmentPurchase[] = [], inheritedFinance:readonly FinanceAttachmentPurchase[] = [], inheritedCommerce:readonly CommerceAttachmentPurchase[] = [], inheritedPayroll:readonly PayrollAttachmentPurchase[] = [], inheritedCounts:readonly CountAttachmentPurchase[] = [],inheritedProcurement:readonly ProcurementAttachmentPurchase[] = [],inheritedPeople:readonly PeopleAttachmentPurchase[] = [],inheritedTransfers:readonly TransferAttachmentPurchase[] = [],inheritedQuality:readonly QualityAttachmentPurchase[] = [],inheritedLearning:readonly LearningAttachmentPurchase[] = [],inheritedAssets:readonly AssetAttachmentPurchase[] = [],inheritedLandedCosts:readonly LandedCostAttachmentPurchase[] = [],inheritedTalent:readonly TalentAttachmentPurchase[] = [],inheritedManufacturing:readonly ManufacturingAttachmentPurchase[] = [],inheritedLegal:readonly LegalAttachmentPurchase[] = [],inheritedCRM:readonly CRMAttachmentPurchase[] = [],inheritedMarketing:readonly MarketingAttachmentPurchase[] = [],inheritedWorkforce:readonly WorkforceAttachmentPurchase[] = [],inheritedBenefits:readonly BenefitAttachmentPurchase[] = [],inheritedPortal:readonly PortalAttachmentPurchase[] = [],inheritedWorkTasks:readonly WorkTaskAttachmentPurchase[] = [],inheritedEcommerce:readonly EcommerceAttachmentPurchase[] = [],inheritedMessaging:readonly MessagingAttachmentPurchase[] = [],requestBoundary?:AttachmentRequestBoundary,actor?:WorkContext,idempotencyKey?:string,systemHolding?:Readonly<{holdingId?:string;holdingSlug?:string}>,inheritedCrmSession?:object): AttachmentServiceUnit<SqlStatement> {
    const hospitalityScopes = [...inheritedHospitality];
    const financeScopes=[...inheritedFinance];
    const commerceScopes=[...inheritedCommerce],payrollScopes=[...inheritedPayroll],countScopes=[...inheritedCounts],procurementScopes=[...inheritedProcurement],peopleScopes=[...inheritedPeople],transferScopes=[...inheritedTransfers],qualityScopes=[...inheritedQuality],learningScopes=[...inheritedLearning],assetScopes=[...inheritedAssets],landedCostScopes=[...inheritedLandedCosts],talentScopes=[...inheritedTalent],manufacturingScopes=[...inheritedManufacturing],legalScopes=[...inheritedLegal],crmScopes=[...inheritedCRM],marketingScopes=[...inheritedMarketing],workforceScopes=[...inheritedWorkforce],benefitScopes=[...inheritedBenefits],portalScopes=[...inheritedPortal],workTaskScopes=[...inheritedWorkTasks],ecommerceScopes=[...inheritedEcommerce],messagingScopes=[...inheritedMessaging];
    let crmSession = inheritedCrmSession;
    let currentActor = actor;
    let captured = nativeContextOf(actor, idempotencyKey);
    if (systemHolding) { if (actor || !validGuardId(systemHolding.holdingId) || !validGuardId(systemHolding.holdingSlug)) throw offlineActorError(); captured = { companyId: '', key: captured.key, now: captured.now, holdingId: systemHolding.holdingId, holdingSlug: systemHolding.holdingSlug }; }
    const effectContext = () => {
        const companyId = captured.companyId || [...hospitalityScopes,...financeScopes,...commerceScopes,...payrollScopes,...countScopes,...procurementScopes,...peopleScopes,...transferScopes,...qualityScopes,...learningScopes,...assetScopes,...landedCostScopes,...talentScopes,...manufacturingScopes,...legalScopes,...crmScopes,...marketingScopes,...workforceScopes,...benefitScopes,...portalScopes,...workTaskScopes,...ecommerceScopes,...messagingScopes].find(scope => scope.companyId)?.companyId || '';
        const scopeActor = messagingScopes.find(scope => scope.actor?.userId)?.actor;
        if (!captured.companyId && scopeActor?.companyId && companyId !== scopeActor.companyId) throw offlineActorError();
        return { ...captured, companyId, userId: captured.userId ?? scopeActor?.userId, assignmentId: captured.assignmentId ?? scopeActor?.assignmentId, holdingId: captured.holdingId ?? scopeActor?.holdingId, holdingSlug: captured.holdingSlug ?? scopeActor?.holdingSlug, db };
    };
    const guardContext = () => { const { companyId, userId, assignmentId } = effectContext(); if (!validGuardId(companyId) || !validGuardId(userId) || !validGuardId(assignmentId)) throw offlineActorError(); return { companyId, actor: { userId, assignmentId } }; };
    const cleanupGuardContext = (companyId?: string) => { const ctx = effectContext(); const resolved = companyId || ctx.companyId || undefined; if (resolved && ctx.companyId && resolved !== ctx.companyId) throw offlineActorError(); if (validGuardId(resolved) && validGuardId(ctx.userId) && validGuardId(ctx.assignmentId)) return { companyId: resolved, actor: { userId: ctx.userId, assignmentId: ctx.assignmentId }, options: undefined as { systemActor: boolean } | undefined }; if (!systemHolding || currentActor || ctx.userId || ctx.assignmentId || !validGuardId(ctx.holdingId) || !validGuardId(ctx.holdingSlug) || ctx.holdingId !== systemHolding.holdingId || ctx.holdingSlug !== systemHolding.holdingSlug) throw offlineActorError(); return { companyId: resolved, actor: undefined as { userId: string; assignmentId: string } | undefined, options: { systemActor: true, holdingId: systemHolding.holdingId, holdingSlug: systemHolding.holdingSlug } as { systemActor: boolean; holdingId?: string; holdingSlug?: string } | undefined }; };
    const repository = (database: SqlDatabase) => { const ctx = effectContext(); return nativeRepository(database, { companyId: ctx.companyId || undefined, userId: ctx.userId, assignmentId: ctx.assignmentId, holdingId: ctx.holdingId, holdingSlug: ctx.holdingSlug }); };
    const systemScanFacts = <T extends { holdingId?: string; holdingSlug?: string; systemActor?: boolean }>(facts: T): T => systemHolding && !currentActor && !captured.companyId ? { ...facts, holdingId: facts.holdingId ?? systemHolding.holdingId, holdingSlug: facts.holdingSlug ?? systemHolding.holdingSlug, systemActor: facts.systemActor ?? true } as T : facts;
    const withGuardContext = (statements: readonly SqlStatement[], context: ReturnType<typeof effectContext>) => statements.map(statement => { const guard = statement as SqlStatement & { __nativeGuard?: boolean; withContext?: (next: typeof context) => SqlStatement }; return guard.__nativeGuard === true && typeof guard.withContext === 'function' ? guard.withContext({...context, key: undefined} as typeof context) : statement; });
    const runOwnedAction = async <Result>(tx:SqlDatabase,action:(owned:AttachmentServiceUnit<SqlStatement>)=>Promise<Result>):Promise<Result> => {
            // This per-call boundary belongs only to the complete native request
            // unit. Cleanup is a second original atomic unit and must remain
            // possible after request expiry; it never gains request authority.
            const request = requestBoundary && !requestBoundary.entered ? requestBoundary : undefined;
            if (request) { request.entered = true; await tx.batch([...request.sourceLocks(tx),attachmentPrivateReadSourceLocks(tx)]); }
            await executeWithNativeEffects(tx,await financeAttachmentSourceReadLocks(tx,financeScopes),{...effectContext(),db:tx});await tx.batch(await procurementAttachmentSourceReadLocks(tx,procurementScopes));await executeWithNativeEffects(tx,await peopleAttachmentSourceReadLocks(tx,peopleScopes),{...effectContext(),db:tx});await tx.batch(await countAttachmentSourceReadLocks(tx,countScopes));await tx.batch(await qualityAttachmentSourceReadLocks(tx,qualityScopes));await tx.batch(await learningAttachmentSourceReadLocks(tx,learningScopes));await executeWithNativeEffects(tx,await assetAttachmentSourceReadLocks(tx,assetScopes),{...effectContext(),db:tx});await tx.batch(await landedCostAttachmentSourceReadLocks(tx,landedCostScopes));await tx.batch(await talentAttachmentSourceReadLocks(tx,talentScopes));await tx.batch(await manufacturingAttachmentSourceReadLocks(tx,manufacturingScopes));await tx.batch(await legalAttachmentSourceReadLocks(tx,legalScopes));await executeWithNativeEffects(tx,await crmAttachmentSourceReadLocks(tx,crmScopes),{...effectContext(),db:tx});await executeWithNativeEffects(tx,await marketingAttachmentSourceReadLocks(tx,marketingScopes),{...effectContext(),db:tx});await executeWithNativeEffects(tx,await workforceAttachmentSourceReadLocks(tx,workforceScopes),{...effectContext(),db:tx});await tx.batch(await benefitAttachmentSourceReadLocks(tx,benefitScopes));await tx.batch(await portalAttachmentSourceReadLocks(tx,portalScopes));await tx.batch(await workTaskAttachmentSourceReadLocks(tx,workTaskScopes));await tx.batch(await ecommerceAttachmentSourceReadLocks(tx,ecommerceScopes));await tx.batch(await messagingAttachmentSourceReadLocks(tx,messagingScopes));if (request) await request.assertCurrent(tx);
            const ownedUnit = unit(tx, hospitalityScopes,financeScopes,commerceScopes,payrollScopes,countScopes,procurementScopes,peopleScopes,transferScopes,qualityScopes,learningScopes,assetScopes,landedCostScopes,talentScopes,manufacturingScopes,legalScopes,crmScopes,marketingScopes,workforceScopes,benefitScopes,portalScopes,workTaskScopes,ecommerceScopes,messagingScopes,undefined,currentActor,captured.key,systemHolding,crmSession);
            const result = await action(ownedUnit);
            if (request) { await flushFinanceDeferredEffects(tx); await request.assertCurrent(tx); if(request.projectResult){await request.projectResult(tx);await request.assertCurrent(tx);} }
            const expenseScopes = expenseScopesByUnit.get(ownedUnit) ?? [];
            if (expenseScopes.some(scope => scope.capability === "people.expenses")) { await flushFinanceDeferredEffects(tx); await assertExpenseAttachmentPurchases(tx, expenseScopes); }
            return result;
    };
    const context: AttachmentServiceUnit<SqlStatement> = { ownerVersionGuard: (...args) => { const [commandId, targetType, targetId, actor, version, index] = args, companyId = actor.companyId; const special = portalCollaborationAttachmentTargetVersionGuard(db, commandId, targetType, targetId, companyId, version, index) ?? sensitiveAttachmentTargetVersionGuard(db, commandId, targetType, targetId, companyId, version, index) ?? remainingOperationalAttachmentTargetVersionGuard(db, commandId, targetType, targetId, companyId, version, index); if (special)
            return special; const effect = attachmentServiceOperationsFacts(db).versionGuard(...args) ?? attachmentServicePeoplePayrollFacts(db).versionGuard(...args) ?? attachmentServiceCommerceFacts(db).versionGuard(...args) ?? attachmentServiceLegalFacts(db).versionGuard(...args) ?? planningScenarioVersionGuard(db, ...args) ?? attachmentServiceInventoryFacts(db).versionGuard(...args) ?? attachmentServiceCollaborationFacts(db).versionGuard(...args) ?? attachmentServiceCrmFacts(db).versionGuard(...args) ?? attachmentServiceProjectsFacts(db).versionGuard(...args) ?? attachmentServiceMaintenanceFacts(db).versionGuard(...args) ?? attachmentServiceRecordsFacts(db).versionGuard(...args) ?? attachmentServiceProcurementFacts(db).versionGuard(...args) ?? attachmentServiceMarketingFacts(db).versionGuard(...args) ?? attachmentServiceOrganizationFacts(db).versionGuard(...args) ?? attachmentServiceAssetsFacts(db).versionGuard(...args) ?? attachmentServiceManufacturingFacts(db).versionGuard(...args); if (!effect)
            throw new ApiError(422, "ATTACHMENT_TARGET_UNSUPPORTED", "This file target has no atomic version guard."); return effect; },
        ownerVersionStep: ((targetType,targetId,expectedVersion,now,context?:{actor:WorkContext;commandId:string}) => (async () => { const args = [targetType,targetId,expectedVersion,now] as const; const specials = [portalCollaborationAttachmentRecordVersionStep(db, ...args),sensitiveAttachmentRecordVersionStep(db, ...args),remainingOperationalAttachmentRecordVersionStep(db, ...args, context?.actor.companyId)]; for (const candidate of specials) { const resolved = await candidate as unknown as SqlStatement | null; if (resolved) return resolved as SqlStatement; } const mains = [attachmentServiceOperationsFacts(db).versionStep(...args),attachmentServicePeoplePayrollFacts(db).versionStep(...args),attachmentServiceCommerceFacts(db).versionStep(...args),attachmentServiceLegalFacts(db).versionStep(...args),planningScenarioVersionStep(db, ...args, context?.actor.companyId ?? ''),attachmentServiceInventoryFacts(db).versionStep(...args),attachmentServiceCollaborationFacts(db).versionStep(...args),attachmentServiceCrmFacts(db).versionStep(...args),attachmentServiceProjectsFacts(db).versionStep(...args),attachmentServiceMaintenanceFacts(db).versionStep(...args),attachmentServiceRecordsFacts(db).versionStep(...args),attachmentServiceProcurementFacts(db).versionStep(...args),attachmentServiceMarketingFacts(db).versionStep(...args, context?.actor.companyId ?? ''),attachmentServiceOrganizationFacts(db).versionStep(...args),attachmentServiceAssetsFacts(db).versionStep(...args),attachmentServiceManufacturingFacts(db).versionStep(...args)]; for (const candidate of mains) { const resolved = await candidate as unknown as SqlStatement | null; if (resolved) return resolved as SqlStatement; } throw new ApiError(422, "RECORD_ATTACHMENT_BIND_UNSUPPORTED", "This record does not support standalone document binding."); })() as unknown as SqlStatement),
        nativeWrite: (kind, values) => { const ctx = effectContext(); const systemActor = systemHolding && !currentActor && !ctx.userId && !ctx.assignmentId && !ctx.companyId; return nativeWrite(kind, [...values]).withContext({ db, companyId: ctx.companyId || undefined, userId: ctx.userId, assignmentId: ctx.assignmentId, holdingId: ctx.holdingId, holdingSlug: ctx.holdingSlug, ...(systemActor ? { systemActor: true } : {}) }); },
        legacyScanGuard: facts => repository(db).legacyScanGuard(systemScanFacts(facts)),
        legacyScanMark: facts => repository(db).legacyScanMark(systemScanFacts(facts)),
        readAttachmentSetAlias: facts => repository(db).readAttachmentSetAlias(facts),
        stepAttachmentSetAlias: facts => repository(db).stepAttachmentSetAlias(facts),
        readAttachmentSets1: facts => repository(db).readAttachmentSets1(facts),
        readActiveWorkContexts2: facts => attachmentServiceIdentityAccessFacts(db).readActiveWorkContexts2(facts),
        readAssignments3: facts => attachmentServiceIdentityAccessFacts(db).readAssignments3(facts),
        readLeaveRequests4: facts => attachmentServicePeoplePayrollFacts(db).readLeaveRequests4(facts),
        readAttachmentLinks5: facts => repository(db).readAttachmentLinks5(facts),
        readAttachmentEvents6: facts => repository(db).readAttachmentEvents6(facts),
        readAttachmentSets7: facts => repository(db).readAttachmentSets7(facts),
        lock8: facts => repository(db).lock8(facts),
        readAttachmentSets9: facts => repository(db).readAttachmentSets9(facts),
        readAttachmentEvents10: facts => repository(db).readAttachmentEvents10(facts),
        readAttachmentSets11: facts => repository(db).readAttachmentSets11(facts),
        stepAttachmentSets12: facts => repository(db).stepAttachmentSets12(facts),
        stepAttachmentEvents13: facts => repository(db).stepAttachmentEvents13(facts),
        readAttachmentLinks14: facts => repository(db).readAttachmentLinks14(facts),
        lock15: facts => repository(db).lock15(facts),
        readUploadIntents16: facts => repository(db).readUploadIntents16(facts),
        readAttachmentLinks17: facts => repository(db).readAttachmentLinks17(facts),
        readAttachmentStorageLedger18: facts => repository(db).readAttachmentStorageLedger18(facts),
        readUploadIntents19: facts => repository(db).readUploadIntents19(facts),
        readBetaPolicy20: facts => attachmentServiceManageErpxFacts(db).readBetaPolicy20(facts),
        stepAttachmentLinks21: facts => repository(db).stepAttachmentLinks21(facts),
        stepUploadIntents22: facts => repository(db).stepUploadIntents22(facts),
        stepAttachmentLinks23: facts => repository(db).stepAttachmentLinks23(facts),
        stepAttachmentEvents24: facts => repository(db).stepAttachmentEvents24(facts),
        readUploadIntents25: facts => repository(db).readUploadIntents25(facts),
        readAttachments26: facts => repository(db).readAttachments26(facts),
        lock27: facts => repository(db).lock27(facts),
        readUploadIntents28: facts => repository(db).readUploadIntents28(facts),
        readAttachments29: facts => repository(db).readAttachments29(facts),
        readAttachmentLinks30: facts => repository(db).readAttachmentLinks30(facts),
        readAttachmentLinks31: facts => repository(db).readAttachmentLinks31(facts),
        readAttachmentSets32: facts => repository(db).readAttachmentSets32(facts),
        stepAttachments33: facts => repository(db).stepAttachments33(facts),
        stepUploadIntents34: facts => repository(db).stepUploadIntents34(facts),
        stepAttachmentLinks35: facts => repository(db).stepAttachmentLinks35(facts),
        stepAttachmentScanAttempts36: facts => repository(db).stepAttachmentScanAttempts36(facts),
        stepAttachmentStorageLedger37: facts => repository(db).stepAttachmentStorageLedger37(facts),
        stepAttachmentEvents38: facts => repository(db).stepAttachmentEvents38(facts),
        readAttachmentLinks39: facts => repository(db).readAttachmentLinks39(facts),
        readAttachmentScanAttempts40: facts => repository(db).readAttachmentScanAttempts40(facts),
        writeAttachmentAccessEvents41: facts => repository(db).writeAttachmentAccessEvents41(facts),
        readAttachmentLinks42: facts => repository(db).readAttachmentLinks42(facts),
        writeAttachmentAccessEvents43: facts => repository(db).writeAttachmentAccessEvents43(facts),
        writeAttachmentAccessEvents44: facts => repository(db).writeAttachmentAccessEvents44(facts),
        lock49: facts => repository(db).lock49(facts),
        readAttachmentEvents50: facts => repository(db).readAttachmentEvents50(facts),
        readAttachmentSets51: facts => repository(db).readAttachmentSets51(facts),
        readAttachmentLinks52: facts => repository(db).readAttachmentLinks52(facts),
        stepAttachmentEvents53: facts => repository(db).stepAttachmentEvents53(facts),
        stepAttachmentSets54: facts => repository(db).stepAttachmentSets54(facts),
        readAttachmentLinks55: facts => repository(db).readAttachmentLinks55(facts),
        lock56: facts => repository(db).lock56(facts),
        readAttachmentSets57: facts => repository(db).readAttachmentSets57(facts),
        readAttachmentLinks58: facts => repository(db).readAttachmentLinks58(facts),
        readAttachmentLinks59: facts => repository(db).readAttachmentLinks59(facts),
        readAttachmentLinks60: facts => repository(db).readAttachmentLinks60(facts),
        stepAttachmentLinks61: facts => repository(db).stepAttachmentLinks61(facts),
        stepAttachmentEvents62: facts => repository(db).stepAttachmentEvents62(facts),
        readAttachmentSets63: facts => repository(db).readAttachmentSets63(facts),
        readAttachmentLinks64: facts => repository(db).readAttachmentLinks64(facts),
        readAttachmentEvents65: facts => repository(db).readAttachmentEvents65(facts),
        stepAttachmentLinks66: facts => repository(db).stepAttachmentLinks66(facts),
        stepAttachmentSets67: facts => repository(db).stepAttachmentSets67(facts),
        stepAttachmentEvents68: facts => repository(db).stepAttachmentEvents68(facts),
        stepOrganizationBrandProfiles71: facts => nativeWrite(facts.purposeKey==='primary'?'BRAND_PUB_71P':'BRAND_PUB_71I',[facts.kind,facts.targetId,facts.arg3,facts.arg4,facts.userId,facts.now,facts.publicationId]),
        stepStorefrontAppBrands72: facts => nativeWrite('BRAND_PUB_72',[facts.userId,facts.now,facts.publicationId,facts.targetId]),
        stepOrganizationBrandProfiles73: facts => nativeWrite(facts.purposeKey==='primary'?'BRAND_PUB_73P':'BRAND_PUB_73I',[facts.arg1,facts.targetId,facts.publicationId]),
        stepStorefrontAppBrands74: facts => nativeWrite('BRAND_PUB_74',[facts.targetId,facts.publicationId]),
        readAttachmentLinks75: facts => repository(db).readAttachmentLinks75(facts),
        readAttachmentPublications76: facts => repository(db).readAttachmentPublications76(facts),
        lock77: facts => repository(db).lock77(facts),
        readAttachmentPublications78: facts => repository(db).readAttachmentPublications78(facts),
        readAttachmentPublications79: facts => repository(db).readAttachmentPublications79(facts),
        stepAttachmentPublications80: facts => repository(db).stepAttachmentPublications80(facts),
        stepAttachmentPublicationOrders81: facts => repository(db).stepAttachmentPublicationOrders81(facts),
        stepAttachmentStorageLedger82: facts => repository(db).stepAttachmentStorageLedger82(facts),
        stepAttachmentEvents83: facts => repository(db).stepAttachmentEvents83(facts),
        readAttachmentPublications84: facts => repository(db).readAttachmentPublications84(facts),
        readAttachmentPublications85: facts => repository(db).readAttachmentPublications85(facts),
        readAttachmentPublicationOrders86: facts => repository(db).readAttachmentPublicationOrders86(facts),
        readPublicationRevocation: facts => repository(db).readPublicationRevocation(facts),
        readAttachmentPublications87: facts => repository(db).readAttachmentPublications87(facts),
        readAttachmentPublications88: facts => repository(db).readAttachmentPublications88(facts),
        stepAttachmentPublications89: facts => repository(db).stepAttachmentPublications89(facts),
        stepAttachmentEvents90: facts => repository(db).stepAttachmentEvents90(facts),
        lock92: facts => repository(db).lock92(facts),
        readAttachmentEvents93: facts => repository(db).readAttachmentEvents93(facts),
        readAttachmentPublicationOrders94: facts => repository(db).readAttachmentPublicationOrders94(facts),
        readAttachmentPublications95: facts => repository(db).readAttachmentPublications95(facts),
        stepAttachmentPublications96: facts => repository(db).stepAttachmentPublications96(facts),
        stepAttachmentPublicationOrders97: facts => repository(db).stepAttachmentPublicationOrders97(facts),
        stepAttachmentEvents98: facts => repository(db).stepAttachmentEvents98(facts),
        readAttachmentPublications99: facts => repository(db).readAttachmentPublications99(facts),
        readAttachmentPublications100: facts => repository(db).readAttachmentPublications100(facts),
        stepAttachmentPublications102: facts => repository(db).stepAttachmentPublications102(facts),
        stepAttachmentEvents103: facts => repository(db).stepAttachmentEvents103(facts),
        readAttachmentPublications105: facts => repository(db).readAttachmentPublications105(facts),
        readAttachmentScanAttempts106: facts => repository(db).readAttachmentScanAttempts106(systemScanFacts(facts)),
        readAttachments107: facts => repository(db).readAttachments107(systemScanFacts(facts)),
        stepAttachmentScanAttempts109: facts => repository(db).stepAttachmentScanAttempts109(systemScanFacts(facts)),
        stepAttachments110: facts => repository(db).stepAttachments110(systemScanFacts(facts)),
        stepAttachmentEvents111: facts => repository(db).stepAttachmentEvents111(systemScanFacts(facts)),
        stepAttachmentScanAttempts112: facts => repository(db).stepAttachmentScanAttempts112(systemScanFacts(facts)),
        stepAttachments113: facts => repository(db).stepAttachments113(systemScanFacts(facts)),
        stepUploadIntents114: facts => repository(db).stepUploadIntents114(systemScanFacts(facts)),
        stepAttachmentLinks115: facts => repository(db).stepAttachmentLinks115(systemScanFacts(facts)),
        stepAttachmentEvents116: facts => repository(db).stepAttachmentEvents116(systemScanFacts(facts)),
        stepAttachmentStorageLedger117: facts => repository(db).stepAttachmentStorageLedger117(systemScanFacts(facts)),
        stepAttachmentScanAttempts118: facts => repository(db).stepAttachmentScanAttempts118(systemScanFacts(facts)),
        stepAttachments119: facts => repository(db).stepAttachments119(systemScanFacts(facts)),
        stepAttachmentEvents120: facts => repository(db).stepAttachmentEvents120(systemScanFacts(facts)),
        stepAttachmentScanAttempts121: facts => repository(db).stepAttachmentScanAttempts121(systemScanFacts(facts)),
        readAttachments122: facts => repository(db).readAttachments122(facts),
        readAttachments123: facts => repository(db).readAttachments123(facts),
        readAttachmentLinks124: facts => repository(db).readAttachmentLinks124(facts),
        readLegalFilePreservations125: facts => attachmentServiceLegalFacts(db).readLegalFilePreservations125(facts),
        readAttachmentSets126: facts => repository(db).readAttachmentSets126(facts),
        readLeaveRequests132: facts => attachmentServicePeoplePayrollFacts(db).readLeaveRequests132(facts),
        readAttachments138: facts => repository(db).readAttachments138(facts),
        lock139: facts => repository(db).lock139(facts),
        lock140: () => repository(db).lock140(),
        readAttachments141: facts => repository(db).readAttachments141(facts),
        readAttachments142: facts => repository(db).readAttachments142(facts),
        writeAttachmentStorageLedger143: facts => repository(db).writeAttachmentStorageLedger143(facts),
        writeAttachmentEvents144: facts => repository(db).writeAttachmentEvents144(facts),
        readAttachments145: () => repository(db).readAttachments145(),
        readAttachments148: facts => repository(db).readAttachments148(facts),
        readAttachmentEvents149: facts => repository(db).readAttachmentEvents149(facts),
        readAttachmentStorageLedger150: facts => repository(db).readAttachmentStorageLedger150(facts),
        writeAttachmentEvents151: facts => repository(db).writeAttachmentEvents151(facts),
        writeAttachmentEvents152: facts => repository(db).writeAttachmentEvents152(facts),
        bindingGuard1: facts => repository(db).bindingGuard1(facts),
        bindingGuard2: facts => repository(db).bindingGuard2(facts),
        bindingGuard3: facts => repository(db).bindingGuard3(facts),
        atomic: (action,sessionLockKey) => { const owned=isOwnedTransactionDatabase(db); if(isTransactionalSqlDatabase(db) && !owned)return db.transaction(tx => runOwnedAction(tx,action),sessionLockKey?{sessionLock:{namespace:'attachment-reserve',key:sessionLockKey}}:undefined); if(owned||!sessionLockKey)return action(context); throw new ApiError(503,'ATTACHMENT_RESERVE_TRANSACTION_REQUIRED','A file reservation requires its native transaction.'); },
        legacyWriterGuard: async (kind,id) => {try {const g=guardContext();await nativeFilesRead('RD_FILES_ASSERT_LEGACY_WRITER',[kind,id],db,g.companyId,g.actor);} catch(error) {throw fieldNativeFailure(error) ?? error;}},
        legacyWriterEffect: (kind,id) => nativeWrite('RD_FILES_ASSERT_LEGACY_WRITER',[kind,id]).withContext({db}),
        legacyCleanupAtomic: async (companyId,keys,action) => {
            if(!('withObjectLocks' in db) || typeof db.withObjectLocks!=='function')throw new Error('OBJECT_LOCK_TRANSACTION_REQUIRED');
            return db.withObjectLocks(companyId,keys,(tx:SqlDatabase)=>runOwnedAction(tx,action));
        },
        legacyCleanupSourceAllowed: async sourceId => {const g=cleanupGuardContext();return (await nativeFilesRead<{allowed:boolean}>('RD_FILES_LEGACY_SOURCE_ALLOWED',[sourceId],db,g.companyId,g.actor,g.options))?.allowed === true;},
        legacyCleanupObjectAllowed: async (companyId,key) => {
            const g=cleanupGuardContext(companyId);await nativeFilesRead('RD_FILES_ADVISORY',[`attachment-object:${companyId}:${key}`],db,companyId,g.actor,g.options);
            const result=await nativeFilesRead<{allowed:boolean}>('RD_FILES_LEGACY_OBJECT_ALLOWED',[companyId,key,companyId,key,companyId,key,companyId,key],db,companyId,g.actor,g.options);
            return result?.allowed === true;
        },
        uploadCleanupLock: key => {const g=guardContext();return nativeFilesRead('RD_FILES_ADVISORY',[key],db,g.companyId,g.actor);}, uploadObjectReferenced: (companyId, key, excludedUploadId) => { const g = guardContext(); if (companyId !== g.companyId) throw offlineActorError(); return nativeFilesRead('RD_FILES_UPLOAD_OBJECT_REFERENCED',[companyId,key,key,companyId,key,companyId,excludedUploadId,key],db,companyId,g.actor); }, batch: async effects => { const context = effectContext(); const boundary = await attachmentPurchaseBoundary(db,hospitalityScopes,financeScopes,commerceScopes,payrollScopes,countScopes,procurementScopes,peopleScopes,transferScopes,qualityScopes,learningScopes,assetScopes,landedCostScopes,talentScopes,manufacturingScopes,legalScopes,crmScopes,marketingScopes,workforceScopes,benefitScopes,portalScopes,workTaskScopes,ecommerceScopes,messagingScopes); const resolved = await resolveNativeEffects(effects, context); try { const results = await executeWithNativeEffects(db, [...withGuardContext(boundary?.before ?? [], context), ...resolved.statements, ...withGuardContext(boundary?.after ?? [], context)], {...context, key: undefined}); boundary?.observe?.(results); return results; } catch (error) { throw fieldNativeFailure(error) ?? messagingAttachmentFailure(error) ?? ecommerceAttachmentFailure(error) ?? workTaskAttachmentFailure(error) ?? portalAttachmentFailure(error) ?? benefitAttachmentFailure(error) ?? workforceAttachmentFailure(error) ?? crmAttachmentFailure(error) ?? marketingAttachmentFailure(error) ?? legalAttachmentFailure(error) ?? manufacturingAttachmentFailure(error) ?? talentAttachmentFailure(error) ?? landedCostAttachmentFailure(error) ?? assetAttachmentFailure(error) ?? learningAttachmentFailure(error) ?? qualityAttachmentFailure(error) ?? transferAttachmentFailure(error) ?? procurementAttachmentFailure(error) ?? countAttachmentFailure(error) ?? commerceAttachmentFailure(error) ?? purchaseCommandFailure(error) ?? error; } },
        authorizeTarget: async (...args) => { if(await fieldTargetHasNativeFilesInDatabase(db,args[0],{targetType:args[1].targetType,targetId:args[2]}))throw new ApiError(503,'FIELD_FILES_NATIVE_REQUIRED','The native Field file service is required.'); const {authorizeAttachmentTargetWithSession,createCrmPreflightSession}=await import("@erpx/files-server/adapters/attachments/policy"); const scope = await authorizeAttachmentTargetWithSession(db, args[0], args[1], args[2], args[3], null, crmSession ??= createCrmPreflightSession()); if (args[3] !== "read") { const hospitality = hospitalityAttachmentPurchaseScope(args[0], args[1]); if (hospitality) hospitalityScopes.push(hospitality); financeScopes.push(...await financeAttachmentPurchaseScopes(db,args[0],args[1].targetType,args[2]));const order=await commerceAttachmentPurchaseScope(db,args[0],args[1],args[2]);if(order)commerceScopes.push(order);const payroll=await payrollAttachmentPurchaseScope(db,args[0],args[1].targetType,args[2]);if(payroll)payrollScopes.push(payroll);const count=await countAttachmentPurchaseScope(db,args[0],args[1].targetType,args[2]);if(count)countScopes.push(count);const rfq=await procurementAttachmentPurchaseScope(db,args[0],args[1],args[2]);if(rfq)procurementScopes.push(rfq);const person=await peopleAttachmentPurchaseScope(db,args[0],args[1],args[2]);if(person)peopleScopes.push(person);const transfer=await transferAttachmentPurchaseScope(db,args[0],args[1],args[2]);if(transfer)transferScopes.push(transfer);const quality=await qualityAttachmentPurchaseScope(db,args[0],args[1],args[2]);if(quality)qualityScopes.push(quality);const learning=await learningAttachmentPurchaseScope(db,args[0],args[1].targetType,args[2]);if(learning)learningScopes.push(learning);const asset=await assetAttachmentPurchaseScope(db,args[0],args[1],args[2]);if(asset)assetScopes.push(asset);const landed=await landedCostAttachmentPurchaseScope(db,args[0],args[1].targetType,args[2]);if(landed)landedCostScopes.push(landed);const talent=await talentAttachmentPurchaseScope(db,args[0],args[1],args[2]);if(talent)talentScopes.push(talent);const production=await manufacturingAttachmentPurchaseScope(db,args[0],args[1].targetType,args[2]);if(production)manufacturingScopes.push(production);const legal=await legalAttachmentPurchaseScope(db,args[0],args[1].targetType,args[2]);if(legal)legalScopes.push(legal);const crm=await crmAttachmentPurchaseScope(db,args[0],args[1],args[2]);if(crm)crmScopes.push(crm);const marketing=await marketingAttachmentPurchaseScope(db,args[0],args[1],args[2],args[3]);if(marketing)marketingScopes.push(marketing);const workforce=await workforceAttachmentPurchaseScope(db,args[0],args[1],args[2]);if(workforce)workforceScopes.push(workforce);const benefit=await benefitAttachmentPurchaseScope(db,args[0],args[1],args[2]);if(benefit)benefitScopes.push(benefit);const portal=await portalAttachmentPurchaseScope(db,args[0],args[1],args[2],args[3]);if(portal)portalScopes.push(portal);const workTask=await workTaskAttachmentPurchaseScope(db,args[0],args[1].targetType,args[2],args[3]);if(workTask)workTaskScopes.push(workTask);const ecommerce=await ecommerceAttachmentPurchaseScope(db,args[0],args[1],args[2],args[3]);if(ecommerce)ecommerceScopes.push(ecommerce);const messaging=await messagingAttachmentPurchaseScope(db,args[0],args[1].targetType,args[2],args[3]);if(messaging)messagingScopes.push(messaging); } return scope; },
        replayCommand: (...args) => replayCommand(db, ...args),
        bindFinanceAttachment: (actor, key, targetType, targetId, expectedVersion, linkIds, now) => nativeFinanceAttachmentBinding(actor, key, { targetType, targetId, expectedVersion, linkIds, now }),
        commitCommand: async (...args) => { currentActor = args[0] as WorkContext; captured = nativeContextOf(currentActor, args[1]); const boundary = await attachmentPurchaseBoundary(db,hospitalityScopes,financeScopes,commerceScopes,payrollScopes,countScopes,procurementScopes,peopleScopes,transferScopes,qualityScopes,learningScopes,assetScopes,landedCostScopes,talentScopes,manufacturingScopes,legalScopes,crmScopes,marketingScopes,workforceScopes,benefitScopes,portalScopes,workTaskScopes,ecommerceScopes,messagingScopes); const resolved = await resolveNativeEffects(args[7] ?? [], { ...captured, db }); const guardedBoundary = boundary ? { ...boundary, before: withGuardContext(boundary.before ?? [], effectContext()), after: withGuardContext(boundary.after ?? [], effectContext()) } : boundary; try { return await nativeFilesCommandCommit(db, args[0] as never, args[1], args[2], args[3], args[4], args[5], args[6] as never, resolved.statements, guardedBoundary, args[8] as never); } catch (error) { throw fieldNativeFailure(error) ?? messagingAttachmentFailure(error) ?? ecommerceAttachmentFailure(error) ?? workTaskAttachmentFailure(error) ?? portalAttachmentFailure(error) ?? benefitAttachmentFailure(error) ?? workforceAttachmentFailure(error) ?? crmAttachmentFailure(error) ?? marketingAttachmentFailure(error) ?? legalAttachmentFailure(error) ?? manufacturingAttachmentFailure(error) ?? talentAttachmentFailure(error) ?? landedCostAttachmentFailure(error) ?? assetAttachmentFailure(error) ?? learningAttachmentFailure(error) ?? qualityAttachmentFailure(error) ?? transferAttachmentFailure(error) ?? procurementAttachmentFailure(error) ?? countAttachmentFailure(error) ?? commerceAttachmentFailure(error) ?? purchaseCommandFailure(error) ?? error; } } };
    expenseScopesByUnit.set(context, payrollScopes);
    nativeDatabases.set(context, db);
    return context;
}
function unitFor(db: SqlDatabase, actor?: WorkContext, idempotencyKey?: string, requestBoundary?: AttachmentRequestBoundary, systemHolding?: Readonly<{ holdingId?: string; holdingSlug?: string }>, crmSession?: object): AttachmentServiceUnit<SqlStatement> {
    return unit(db, [], [], [], [], [], [], [], [], [], [], [], [], [], [], [], [], [], [], [], [], [], [], [], requestBoundary, actor, idempotencyKey, systemHolding, crmSession);
}
function systemUnitFor(db: SqlDatabase, holding: Readonly<{ holdingId?: string; holdingSlug?: string }>): AttachmentServiceUnit<SqlStatement> {
    return unitFor(db, undefined, undefined, undefined, holding);
}
function byteStore(files: FileStore): AttachmentByteStore<AttachmentServiceUnit<SqlStatement>> { return { ...files, supportsTransactionDeletion: files.supportsTransactionDeletion, put: (...args) => files.put(...args), get: (...args) => files.get(...args), head: (...args) => files.head(...args), delete: (keys, authorization) => { const database = authorization ? nativeDatabases.get(authorization.unit) : undefined; if (authorization && !database)
        throw new Error("FILES_TRANSACTION_CONTEXT_REQUIRED"); return files.delete(keys, database ? { database } : undefined); } }; }
const service = createAttachmentService<SqlStatement>({ nativeWrite, clock: { now: () => Date.now() }, identifiers: { next: randomUUID }, environment: () => process.env, error: (status, code, message) => new ApiError(status, code, message), hash: value => createHash("sha256").update(value).digest("hex"), digest: sha256, isClientError: error => error instanceof ApiError && error.status < 500, errorCode: error => error instanceof ApiError ? error.code : undefined, errorStatus: error => error instanceof ApiError ? error.status : undefined, reportFailure: event => console.error(JSON.stringify(event)), uploadUrl: (actor, token) => `/api/v1${workspaceBase(publicScope(actor))}/uploads/${token}/content`, features: { attachmentUploadsFrozen, attachmentsV2Enabled, attachmentsV2ReadOnly, requireAttachmentsV2, requireAttachmentsV2Read }, providers: { detectedAttachmentMediaType, attachmentScannerReadiness: environment => attachmentScannerReadiness(environment as NodeJS.ProcessEnv), attachmentPreviewReadiness: environment => attachmentPreviewReadiness(environment as NodeJS.ProcessEnv), scanAttachmentBytes: (bytes, environment) => scanAttachmentBytes(bytes, environment as NodeJS.ProcessEnv), sanitizedAttachmentPreview } });
type AttachmentServiceOptions = {
    compatibilityAdapter?: boolean;
    requestId?: string;
};
export async function listAttachmentSets(db: SqlDatabase, actor: WorkContext, input: {
    targetType: string;
    targetId: string;
    purposeKey?: string;
    componentKind?: AttachmentComponentKind;
    expectedTargetVersion?: number;
}) { if(!isTransactionalSqlDatabase(db))throw new ApiError(503,'ATTACHMENT_READ_TRANSACTION_REQUIRED','Private file metadata requires its native transaction.'); return db.transaction(async tx=>{if(await fieldTargetHasNativeFilesInDatabase(tx,actor,input))throw new ApiError(503,'FIELD_FILES_NATIVE_REQUIRED','The native Field file service is required.');return service.listAttachmentSets(unitFor(tx,actor),actor,input);}); }
export function createAttachmentSet(db: SqlDatabase, actor: WorkContext, input: {
    targetType: string;
    targetId: string;
    componentKind: AttachmentComponentKind;
    componentRef?: string;
    purposeKey: string;
    expectedTargetVersion: number;
}, idempotencyKey: string, options: AttachmentServiceOptions = {}) { return service.createAttachmentSet(unitFor(db, actor, idempotencyKey), actor, input, idempotencyKey, options); }
export async function reserveAttachmentFile(db: SqlDatabase, actor: WorkContext, setId: string, input: {
    filename: string;
    mediaType: string;
    bytes: number;
    caption?: string;
    supersedesLinkId?: string;
}, idempotencyKey: string, options: AttachmentServiceOptions = {}) { if(await fieldFileWriterOwnerInDatabase(db,actor,{kind:'set',id:setId})==='field')throw new ApiError(503,'FIELD_FILES_NATIVE_REQUIRED','The native Field file service is required.'); return service.reserveAttachmentFile(unitFor(db, actor, idempotencyKey), actor, setId, input, idempotencyKey, options); }
export async function completeAttachmentUpload(db: SqlDatabase, files: FileStore, actor: WorkContext, uploadIntentId: string, buffer: ArrayBuffer, options: AttachmentServiceOptions = {}) { if(await fieldFileWriterOwnerInDatabase(db,actor,{kind:'upload',id:uploadIntentId})==='field')throw new ApiError(503,'FIELD_FILES_NATIVE_REQUIRED','The native Field file service is required.'); return service.completeAttachmentUpload(unitFor(db, actor), byteStore(files), actor, uploadIntentId, buffer, options); }
type PortalAttachmentMetadataCommand =
    | {kind:'create';input:{targetType:'customer_access_binding';targetId:string;componentKind:'action';componentRef?:string;purposeKey:'customer_support_evidence';expectedTargetVersion:number};key:string}
    | {kind:'reserve';setId:string;input:{filename:string;mediaType:string;bytes:number;caption?:string};key:string}
    | {kind:'withdraw';linkId:string;reason:string;key:string};
type PortalAttachmentMetadataRead =
    | {kind:'sets';input:{targetType:'customer_access_binding';targetId:string;purposeKey:'customer_support_evidence';componentKind:'action';expectedTargetVersion?:number}}
    | {kind:'status';linkId:string};
/** Closed Portal metadata reads keep their original read policies and DTOs.
 * The final request assertion belongs to this fresh native Holding unit. */
export async function portalAttachmentMetadataReadForRequest(db:SqlDatabase,actor:WorkContext,read:PortalAttachmentMetadataRead,request:Pick<AttachmentRequestBoundary,'sourceLocks'|'assertCurrent'>){
    if(!isTransactionalSqlDatabase(db))throw new ApiError(503,'ATTACHMENT_REQUEST_TRANSACTION_REQUIRED','A file request requires its complete fresh native transaction.');
    return db.transaction(async tx=>{
        await tx.batch([...request.sourceLocks(tx),attachmentPrivateReadSourceLocks(tx)]);
        await request.assertCurrent(tx);
        const result=read.kind==='sets'?await service.listAttachmentSets(unitFor(tx,actor),actor,read.input):await service.attachmentLinkStatus(unitFor(tx,actor),actor,read.linkId);
        await flushFinanceDeferredEffects(tx);await request.assertCurrent(tx);
        return result;
    });
}
/** The two retained Portal staging commands keep their original receipts and
 * transaction. External-customer withdrawal is owned by the native portal
 * route; the retained branch fails closed and never writes through TypeScript. */
export async function portalAttachmentCommandForRequest(db:SqlDatabase,actor:WorkContext,command:PortalAttachmentMetadataCommand,request:Pick<AttachmentRequestBoundary,'sourceLocks'|'assertCurrent'>){
    if(!isTransactionalSqlDatabase(db))throw new ApiError(503,'ATTACHMENT_REQUEST_TRANSACTION_REQUIRED','A file request requires its complete fresh native transaction.');
    if(command.kind==='withdraw')throw new ApiError(503,'NATIVE_ATTACHMENT_WRITER_REQUIRED','The native customer file command is required.');
    const boundary:AttachmentRequestBoundary={...request,entered:false};
    const context=unitFor(db, actor, command.key, boundary);
    if(command.kind==='create')return service.createAttachmentSet(context,actor,command.input,command.key);
    return service.reserveAttachmentFile(context,actor,command.setId,command.input,command.key);
}
/** A request's final assertion runs in the original metadata transaction,
 * so the application's existing object compensation still catches failure.
 * There is no authority token or fallible check after a write has committed. */
export async function completeAttachmentUploadForRequest(db: SqlDatabase, files: FileStore, actor: WorkContext, uploadIntentId: string, buffer: ArrayBuffer, request: Pick<AttachmentRequestBoundary, 'sourceLocks' | 'assertCurrent'>) {
    if (!isTransactionalSqlDatabase(db)) throw new ApiError(503, 'ATTACHMENT_REQUEST_TRANSACTION_REQUIRED', 'A request upload requires its complete fresh native transaction.');
    const boundary: AttachmentRequestBoundary = { ...request, entered: false };
    const context = unitFor(db, actor, undefined, boundary);
    const result = await service.completeAttachmentUpload(context, byteStore(files), actor, uploadIntentId, buffer);
    // The original identical uploaded-byte replay bypasses atomic. Repeat its
    // exact original reader under fresh source leases; require the persisted
    // completed status before re-entering it, so this unit cannot start a new
    // object write or a metadata command outside the application's catch.
    if (!boundary.entered) return db.transaction(async tx => {
        await tx.batch([...boundary.sourceLocks(tx), attachmentPrivateReadSourceLocks(tx)]);
        await boundary.assertCurrent(tx);
        const intent = await nativeRepository(tx, { companyId: actor.companyId, userId: actor.userId, assignmentId: actor.assignmentId, holdingId: actor.holdingId, holdingSlug: actor.holdingSlug }).readUploadIntents28({uploadIntentId,userId:actor.userId,companyId:actor.companyId});
        if (!intent || !['uploaded','ready'].includes(String(intent.status))) throw new ApiError(409,'UPLOAD_CONFLICT','The completed upload changed. Reload before retrying.');
        const replay = await service.completeAttachmentUpload(unitFor(tx, actor), byteStore(files), actor, uploadIntentId, buffer);
        await flushFinanceDeferredEffects(tx); await boundary.assertCurrent(tx);
        return replay;
    });
    return result;
}
export async function attachmentLinkStatus(db: SqlDatabase, actor: WorkContext, linkId: string) { if(!isTransactionalSqlDatabase(db))throw new ApiError(503,'ATTACHMENT_READ_TRANSACTION_REQUIRED','Private file metadata requires its native transaction.'); return db.transaction(async tx=>{if(await fieldFileWriterOwnerInDatabase(tx,actor,{kind:'link',id:linkId})==='field')throw new ApiError(503,'FIELD_FILES_NATIVE_REQUIRED','The native Field file service is required.');return service.attachmentLinkStatus(unitFor(tx,actor),actor,linkId);}); }
export async function portalAttachmentContentForRequest(db: SqlDatabase, files: FileStore, actor: WorkContext, linkId: string, assertRequestAuthority: () => Promise<void>) {
    const selected = await attachmentReadRoute(db, actor.companyId, linkId);
    if (selected?.targetType !== 'customer_access_binding') throw new ApiError(404, 'ATTACHMENT_LINK_NOT_FOUND', 'File link not found.');
    const authorize = async (tx: SqlDatabase, source: Pick<AttachmentReadRoute, 'targetType' | 'targetId' | 'purposeKey' | 'componentKind'>) => {
        const policy = await import('@erpx/files-server/adapters/attachments/policy');
        return policy.authorizeAttachmentTarget(tx, actor, policy.attachmentPolicy(source.targetType, source.purposeKey, source.componentKind), source.targetId, 'read');
    };
    return withPortalAttachmentContentRead(db, actor, linkId, selected, async tx => {if(await fieldFileWriterOwnerInDatabase(tx,actor,{kind:'link',id:linkId})==='field')throw new ApiError(503,'FIELD_FILES_NATIVE_REQUIRED','The native Field file service is required.');return service.attachmentContent(unitFor(tx,actor),byteStore(files),actor,linkId,'preview');}, authorize, assertRequestAuthority);
}
export async function attachmentContent(db: SqlDatabase, files: FileStore, actor: WorkContext, linkId: string, variant: "original" | "preview", options: AttachmentServiceOptions = {}) {
    if(await fieldFileWriterOwnerInDatabase(db,actor,{kind:'link',id:linkId})==='field')throw new ApiError(503,'FIELD_FILES_NATIVE_REQUIRED','The native Field file service is required.');
    const selected=await attachmentReadRoute(db,actor.companyId,linkId,actor);let crmSession:object|undefined;const read=async(tx:SqlDatabase)=>{if(await fieldFileWriterOwnerInDatabase(tx,actor,{kind:'link',id:linkId})==='field')throw new ApiError(503,'FIELD_FILES_NATIVE_REQUIRED','The native Field file service is required.');return service.attachmentContent(unitFor(tx,actor,undefined,undefined,undefined,crmSession),byteStore(files),actor,linkId,variant,options);};
    const authorize=async(tx:SqlDatabase,source:Pick<AttachmentReadRoute,'targetType'|'targetId'|'purposeKey'|'componentKind'>)=>{const policy=await import('@erpx/files-server/adapters/attachments/policy');return crmSession?policy.authorizeAttachmentTargetWithSession(tx,actor,policy.attachmentPolicy(source.targetType,source.purposeKey,source.componentKind),source.targetId,'read',null,crmSession):policy.authorizeAttachmentTarget(tx,actor,policy.attachmentPolicy(source.targetType,source.purposeKey,source.componentKind),source.targetId,'read');};
    if(selected?.targetType==='staff_task')return withWorkTaskAttachmentContentRead(db,actor,linkId,selected,read,async(tx,source)=>authorize(tx,{...source,targetType:'staff_task'}));
    if(selected?.targetType==='customer_access_binding')return withPortalAttachmentContentRead(db,actor,linkId,selected,read,authorize);
    if(selected?.targetType==='ecommerce_listing')return withEcommerceAttachmentContentRead(db,actor,linkId,selected,read,authorize);
    if(selected?.targetType==='finance_tax_identity')return withFinanceTaxSignatureAttachmentContentRead(db,actor,linkId,selected,read,authorize);
    if (selected?.targetType === "messaging_room") {
        throw new ApiError(503, "MESSAGING_FILES_NATIVE_REQUIRED", "Messaging files require their signed native reader.");
    }
    if(selected?.targetType==='legal_item')return withLegalCanonicalAttachmentContentRead(db,actor,linkId,selected,read,authorize);
    if(selected&&hasLegalEvidenceAttachmentReadParent(db))return withLegalEvidenceAttachmentContentRead(db,actor,linkId,selected,read,authorize);
    if (selected?.targetType === "holding_brand" || selected?.targetType === "branch_brand" || selected?.targetType === "company_storefront_brand") {
        throw new ApiError(503, "BRAND_FILES_NATIVE_REQUIRED", "Brand files require their signed native reader.");
    }
    if(selected&&isSocialAttachmentReadTarget(selected.targetType))return withSocialAttachmentContentRead(db,actor,linkId,selected,read,authorize);
    if(selected&&isEmployeeEvidenceAttachmentType(selected.targetType))return withEmployeeEvidenceAttachmentContentRead(db,actor,linkId,selected,read,authorize);
    if (selected?.targetType === "supplier_bill") {
        throw new ApiError(503, "SUPPLIER_BILL_NATIVE_REQUIRED", "Supplier Bill files require their signed native reader.");
    }
    if(selected&&isFinanceAttachmentReadTarget(selected.targetType))return withFinanceAttachmentContentRead(db,actor,linkId,selected,read,authorize);
    if(selected&&isHospitalityAttachmentReadTarget(selected.targetType))return withHospitalityAttachmentContentRead(db,actor,linkId,selected,read,authorize);
    if (selected?.targetType === "support_incident") {
        throw new ApiError(503, "SUPPORT_INCIDENT_FILES_NATIVE_REQUIRED", "Support Incident files require their signed native reader.");
    }
    if (selected?.targetType === "support_ticket") {
        throw new ApiError(503, "SUPPORT_TICKET_FILES_NATIVE_REQUIRED", "Support Ticket files require their signed native reader.");
    }
    if(selected?.targetType==='field_service_visit')throw new ApiError(503,'FIELD_FILES_NATIVE_REQUIRED','The native Field file service is required.');
    if(selected&&isPeopleAttachmentReadTarget(selected.targetType))return withPeopleAttachmentContentRead(db,actor,linkId,selected,read,authorize);
    if(selected&&isLearningAttachmentReadTarget(selected.targetType))return withLearningAttachmentContentRead(db,actor,linkId,selected,read,authorize);
    if(selected&&isCRMAttachmentReadTarget(selected.targetType)){const policy=await import('@erpx/files-server/adapters/attachments/policy');crmSession=policy.createCrmPreflightSession();await policy.authorizeAttachmentTargetWithSession(db,actor,policy.attachmentPolicy(selected.targetType,selected.purposeKey,selected.componentKind),selected.targetId,'read',null,crmSession);return withCRMAttachmentContentRead(db,actor,linkId,selected,read,authorize);}
    if(selected&&isMarketingAttachmentReadTarget(selected.targetType))return withMarketingAttachmentContentRead(db,actor,linkId,selected,read,authorize);
    if(selected&&isAssetAttachmentReadTarget(selected.targetType))return withAssetAttachmentContentRead(db,actor,linkId,selected,read,authorize);
    if(selected&&isInventoryAttachmentReadTarget(selected.targetType))return withInventoryAttachmentContentRead(db,actor,linkId,selected,read,authorize);
    if(selected&&isManufacturingAttachmentReadTarget(selected.targetType))return withManufacturingAttachmentContentRead(db,actor,linkId,selected,read,authorize);
    if(selected&&isCommerceAttachmentReadTarget(selected.targetType))return withCommerceAttachmentContentRead(db,actor,linkId,selected,read,authorize);
    if(selected&&isProcurementAttachmentReadTarget(selected.targetType))return withProcurementAttachmentContentRead(db,actor,linkId,selected,read,authorize);
    if(selected&&isBenefitAttachmentReadTarget(selected.targetType))return withBenefitAttachmentContentRead(db,actor,linkId,selected,read,authorize);
    if(selected&&isQualityAttachmentReadTarget(selected.targetType))return withQualityAttachmentContentRead(db,actor,linkId,selected,read,authorize);
    if(selected&&isTalentAttachmentReadTarget(selected.targetType))throw new ApiError(503,'TALENT_FILES_NATIVE_REQUIRED','Talent files require their signed native reader.');
    if(selected&&isOrganizationAttachmentReadTarget(selected.targetType))return withOrganizationAttachmentContentRead(db,actor,linkId,selected,read,authorize);
    if(selected&&isIamAttachmentReadTarget(selected.targetType))return withIamAttachmentContentRead(db,actor,linkId,selected,read,authorize);
    if(selected&&isCompanyReleaseAttachmentReadTarget(selected.targetType))return withCompanyReleaseAttachmentContentRead(db,actor,linkId,selected,read,authorize);
    if(selected&&isCompanyProvisioningAttachmentReadTarget(selected.targetType))return withCompanyProvisioningAttachmentContentRead(db,actor,linkId,selected,read,authorize);
    // Other canonical owners still compose with their original Holding unit.
    // Their complete parent boundary must finish before a shared read unit can
    // flush deferred Finance or Legal effects.
    return read(db);
}
export function attestAttachmentSetSanitized(db: SqlDatabase, actor: WorkContext, setId: string, input: {
    confirmed: boolean;
    note: string;
}, idempotencyKey: string) { return service.attestAttachmentSetSanitized(unitFor(db, actor, idempotencyKey), actor, setId, input, idempotencyKey); }
export function linkExistingAttachment(db: SqlDatabase, actor: WorkContext, setId: string, input: {
    sourceLinkId: string;
    caption?: string;
}, idempotencyKey: string) { return service.linkExistingAttachment(unitFor(db, actor, idempotencyKey), actor, setId, input, idempotencyKey); }
export function prepareAttachmentBinding(db: SqlDatabase, actor: WorkContext, input: {
    attachmentSetIds: string[];
    bindingContract: AttachmentBindingContract;
    targetId: string;
    expectedTargetVersion: number;
    commandId: string;
    bindingId: string;
}, options: AttachmentServiceOptions = {}) { return service.prepareAttachmentBinding(unitFor(db, actor), actor, input, options); }
export function bindRecordAttachmentSet(db: SqlDatabase, actor: WorkContext, setId: string, expectedTargetVersion: number, commandId: string, options: AttachmentServiceOptions = {}) { return service.bindRecordAttachmentSet(unitFor(db, actor, commandId), actor, setId, expectedTargetVersion, commandId, options); }
export function bindCompatibilityAttachmentSet(db: SqlDatabase, actor: WorkContext, setId: string, expectedTargetVersion: number, commandId: string, options: AttachmentServiceOptions = {}) { return service.bindCompatibilityAttachmentSet(unitFor(db, actor, commandId), actor, setId, expectedTargetVersion, commandId, options); }
export function createAttachmentPublication(db: SqlDatabase, files: FileStore, actor: WorkContext, input: {
    sourceLinkId: string;
    targetType: string;
    targetId: string;
    altText: string;
    ordinal: number;
}, idempotencyKey: string) { return service.createAttachmentPublication(unitFor(db, actor, idempotencyKey), byteStore(files), actor, input, idempotencyKey); }
export function listAttachmentPublications(db: SqlDatabase, actor: WorkContext, targetType: string, targetId: string) { return service.listAttachmentPublications(unitFor(db, actor), actor, targetType, targetId); }
export function revokeAttachmentPublication(db: SqlDatabase, actor: WorkContext, id: string, reason: string, idempotencyKey: string) { return service.revokeAttachmentPublication(unitFor(db, actor, idempotencyKey), actor, id, reason, idempotencyKey); }
export function reorderAttachmentPublications(db: SqlDatabase, actor: WorkContext, input: {
    targetType: string;
    targetId: string;
    expectedVersion: number;
    items: Array<{
        id: string;
        ordinal: number;
    }>;
}, idempotencyKey: string) { return service.reorderAttachmentPublications(unitFor(db, actor, idempotencyKey), actor, input, idempotencyKey); }
export function approveAttachmentPublication(db: SqlDatabase, actor: WorkContext, id: string, idempotencyKey: string) { return service.approveAttachmentPublication(unitFor(db, actor, idempotencyKey), actor, id, idempotencyKey); }
export function publicAttachmentPublication(db: SqlDatabase, files: FileStore, id: string) { return withPublicationContentRead(db,id,database=>service.publicAttachmentPublication(unit(database),byteStore(files),id)); }
export function drainAttachmentScans(db: SqlDatabase, files: FileStore, attachmentId?: string, options: {
    offlineMigration?: boolean;
} & Partial<HoldingIdentity> = {}) { if (options.offlineMigration) { const holding = trustedHoldingScope(options); options = { ...options, holdingId: holding.holdingId, holdingSlug: holding.holdingSlug }; return service.drainAttachmentScans(systemUnitFor(db, holding), byteStore(files), attachmentId, options); } if (options.holdingId || options.holdingSlug) { const holding = trustedHoldingScope(options); options = { ...options, holdingId: holding.holdingId, holdingSlug: holding.holdingSlug }; return service.drainAttachmentScans(systemUnitFor(db, holding), byteStore(files), attachmentId, options); } return service.drainAttachmentScans(unit(db), byteStore(files), attachmentId, options); }
function trustedHoldingEntries() {
    const unavailable = () => new ApiError(503, 'NATIVE_FILES_UNAVAILABLE', 'The native Files service is unavailable.');
    const invalid = () => new ApiError(503, 'NATIVE_FILES_CONFIGURATION_INVALID', 'Files transport is misconfigured.');
    const raw = process.env.ERPX_NATIVE_FILES_CONFIG;
    if (!raw) throw unavailable();
    let value: unknown;
    try { value = JSON.parse(raw); } catch { throw invalid(); }
    if (!value || typeof value !== 'object' || Array.isArray(value)) throw invalid();
    const list = (value as { holdings?: unknown }).holdings;
    if (!Array.isArray(list) || list.length === 0) throw invalid();
    return list.map(item => {
        if (!item || typeof item !== 'object' || Array.isArray(item)) throw invalid();
        const h = item as Record<string, unknown>;
        if (typeof h.origin !== 'string' || !h.origin || !validGuardId(h.holdingSlug) || !validGuardId(h.holdingId) || !validGuardId(h.companyId)) throw invalid();
        if ((h.systemUserId !== undefined || h.systemAssignmentId !== undefined) && (!validGuardId(h.systemUserId) || !validGuardId(h.systemAssignmentId))) throw invalid();
        return { origin: h.origin, holdingSlug: h.holdingSlug, holdingId: h.holdingId, companyId: h.companyId, systemUserId: typeof h.systemUserId === 'string' ? h.systemUserId : undefined, systemAssignmentId: typeof h.systemAssignmentId === 'string' ? h.systemAssignmentId : undefined };
    });
}
function trustedHoldingScope(options: Partial<HoldingIdentity>): { holdingId: string; holdingSlug: string } {
    const unavailable = () => new ApiError(503, 'NATIVE_FILES_UNAVAILABLE', 'The native Files service is unavailable.');
    const invalid = () => new ApiError(503, 'NATIVE_FILES_CONFIGURATION_INVALID', 'Files transport is misconfigured.');
    const entries = trustedHoldingEntries();
    const selectorId = options.holdingId, selectorSlug = options.holdingSlug;
    if (selectorSlug && !selectorId) throw unavailable();
    if (selectorId && !validGuardId(selectorId)) throw unavailable();
    if (selectorSlug && !validGuardId(selectorSlug)) throw unavailable();
    if (selectorId && !selectorSlug && new Set(entries.map(entry => `${entry.holdingId}\0${entry.holdingSlug}\0${entry.origin}`)).size > 1) throw unavailable();
    const matches = selectorId ? entries.filter(entry => entry.holdingId === selectorId && (!selectorSlug || entry.holdingSlug === selectorSlug)) : entries;
    if (matches.length === 0 || new Set(matches.map(entry => `${entry.holdingId}\0${entry.holdingSlug}\0${entry.origin}`)).size !== 1) throw unavailable();
    if (new Set(matches.map(entry => `${entry.systemUserId ?? ''}\0${entry.systemAssignmentId ?? ''}`)).size !== 1) throw invalid();
    const entry = matches[0]!;
    if (!validGuardId(entry.systemUserId) || !validGuardId(entry.systemAssignmentId)) throw offlineActorError();
    return { holdingId: entry.holdingId, holdingSlug: entry.holdingSlug };
}
function trustedScanActor(options: Partial<HoldingIdentity>): WorkContext {
    const unavailable = () => new ApiError(503, 'NATIVE_FILES_UNAVAILABLE', 'The native Files service is unavailable.');
    const invalid = () => new ApiError(503, 'NATIVE_FILES_CONFIGURATION_INVALID', 'Files transport is misconfigured.');
    const entries = trustedHoldingEntries();
    const selectorId = options.holdingId, selectorSlug = options.holdingSlug;
    if (selectorSlug && !selectorId) throw unavailable();
    if (selectorId && !validGuardId(selectorId)) throw unavailable();
    if (selectorSlug && !validGuardId(selectorSlug)) throw unavailable();
    if (selectorId && !selectorSlug && new Set(entries.map(entry => `${entry.holdingId}\0${entry.holdingSlug}\0${entry.origin}`)).size > 1) throw unavailable();
    const matches = selectorId ? entries.filter(entry => entry.holdingId === selectorId && (!selectorSlug || entry.holdingSlug === selectorSlug)) : entries;
    if (matches.length === 0 || new Set(matches.map(entry => `${entry.holdingId}\0${entry.holdingSlug}\0${entry.origin}\0${entry.companyId}`)).size !== 1) throw unavailable();
    if (new Set(matches.map(entry => `${entry.systemUserId ?? ''}\0${entry.systemAssignmentId ?? ''}`)).size !== 1) throw invalid();
    const entry = matches[0]!;
    if (!validGuardId(entry.systemUserId) || !validGuardId(entry.systemAssignmentId)) throw offlineActorError();
    return { companyId: entry.companyId, userId: entry.systemUserId, assignmentId: entry.systemAssignmentId, holdingId: entry.holdingId, holdingSlug: entry.holdingSlug } as WorkContext;
}
export async function scanAttachmentNow(db: SqlDatabase, files: FileStore, attachmentId: string, actor?: WorkContext, options: Partial<HoldingIdentity> = {}) { const effective = actor !== undefined ? actor : trustedScanActor(options); if (!effective || !validGuardId(effective.companyId) || !validGuardId(effective.userId) || !validGuardId(effective.assignmentId)) throw offlineActorError(); const owned=await nativeFilesRead<{owned:boolean}>('RD_FILES_FIELD_ATTACHMENT_OWNED',[attachmentId],db,effective.companyId,{userId:effective.userId,assignmentId:effective.assignmentId},{holdingId:effective.holdingId,holdingSlug:effective.holdingSlug});if(owned?.owned)throw new ApiError(503,'FIELD_FILE_SCAN_NATIVE_REQUIRED','The native Field file scanner is required.');return service.scanAttachmentNow(unitFor(db, effective), byteStore(files), attachmentId); }
export function cleanupAttachmentDrafts(db: SqlDatabase, files: FileStore, options: Partial<HoldingIdentity> = {}) { if (!attachmentsV2Enabled() || attachmentUploadsFrozen()) return service.cleanupAttachmentDrafts(unit(db), byteStore(files)); const holding = trustedHoldingScope(options); return service.cleanupAttachmentDrafts(systemUnitFor(db, holding), byteStore(files)); }
