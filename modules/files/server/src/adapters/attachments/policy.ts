import{createNativeSupportTicketRead}from '@erpx/support-server/public/support-ticket-read';
import{supportEvidenceGuard}from '@erpx/support-server/public/support-evidence';
import{readSourceRecord,visibleSourceRecord,sourceRecordGuards}from '@erpx/records-server/public/source-record-policy';
const sources={read:readSourceRecord,visible:visibleSourceRecord,guards:sourceRecordGuards};
const supportTicketRead=createNativeSupportTicketRead(sources);
import {authorizeMessagingAttachmentPurchase} from "@erpx/collaboration-server/public/messaging-attachment-purchases";
import {authorizeEcommerceAttachmentPurchase} from "@erpx/ecommerce-server/public/attachment-purchases";
import {authorizeWorkTaskAttachmentPurchase} from "@erpx/operations-server/public/task-attachment-purchases";
import {authorizePortalAttachmentPurchase} from "@erpx/customer-authority-server/public/attachment-purchases";
import {authorizeBenefitAttachmentPurchase} from "@erpx/benefits-server/public/attachment-purchases";
import {authorizeWorkforceAttachmentPurchase} from "@erpx/people-payroll-server/public/workforce-attachment-purchases";
import {authorizeCRMAttachmentPurchase} from "@erpx/crm-server/public/attachment-purchases";
import {authorizeMarketingAttachmentPurchase} from "@erpx/marketing-server/public/attachment-purchases";
import {authorizeManufacturingAttachmentPurchase} from "@erpx/manufacturing-server/public/attachment-purchases";
import {authorizeLegalAttachmentPurchase} from "@erpx/legal-server/public/attachment-purchases";
import {authorizeTalentAttachmentPurchase} from "@erpx/talent-server/public/attachment-purchases";
import {authorizeLandedCostAttachmentPurchase} from "@erpx/inventory-server/public/landed-cost-attachment-purchases";
import {authorizeInventoryLotAttachmentRead} from '@erpx/inventory-server/public/lot-attachment-purchases';
import {authorizeCommerceProductAttachmentRead} from '@erpx/commerce-server/public/product-attachment-purchases';
import {authorizeAssetAttachmentPurchase} from "@erpx/assets-server/public/attachment-purchases";
import {authorizeLearningAttachmentPurchase} from "@erpx/learning-server/public/attachment-purchases";
import {authorizeQualityAttachmentPurchase} from "@erpx/quality-server/public/attachment-purchases";
import {authorizeTransferAttachmentPurchase} from "@erpx/inventory-server/public/transfer-attachment-purchases";
import {authorizePeopleAttachmentPurchase} from "@erpx/people-payroll-server/public/base-attachment-purchases";
import {authorizeProcurementAttachmentPurchase} from "@erpx/procurement-server/public/attachment-purchases";
import {authorizeFinanceAttachmentPurchase} from "@erpx/finance-server/public/attachment-purchases";
import {authorizeCommerceAttachmentPurchase} from "@erpx/commerce-server/public/attachment-purchases";
import {authorizePayrollAttachmentPurchase} from "@erpx/people-payroll-server/public/attachment-purchases";
import {authorizeCountAttachmentPurchase} from "@erpx/inventory-server/public/count-attachment-purchases";
import { authorizeHospitalityAttachmentPurchase } from "@erpx/files-server/adapters/attachments/hospitality-purchases";
import "server-only";
import {nativeEmployeeRequestDetailVariant} from '@erpx/records-server/public/native-employee-requests';
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { AttachmentComponentKind, AttachmentOperation, AttachmentPolicy } from "@erpx/files-server/public/attachments/types";
import { authorizePortalCollaborationAttachmentTarget } from "@erpx/files-server/public/attachments/portal-collaboration-policy";
import { authorizeSensitiveAttachmentTarget } from "@erpx/files-server/public/attachments/sensitive-policy";
import { authorizeFinanceOperationsAttachmentTarget } from "@erpx/files-server/public/attachments/finance-operations-policy";
import { authorizeRemainingOperationalAttachmentTarget } from "@erpx/files-server/public/attachments/remaining-operational-policy";
import { createAttachmentPolicy, type AttachmentPolicyUnit } from "@erpx/files-server/application/attachments/policy";
import { policyProjectsFacts } from "@erpx/projects-server/public/attachments-policy-facts";
import { policyFinanceFacts } from "@erpx/finance-server/public/attachments-policy-facts";
import { policyCommerceFacts } from "@erpx/commerce-server/public/attachments-policy-facts";
import { policyProcurementFacts } from "@erpx/procurement-server/public/attachments-policy-facts";
import { planningScenarioDescriptor } from "./native-planning-facts";
import { policyMaintenanceFacts } from "@erpx/maintenance-server/public/attachments-policy-facts";
import { policyAssetsFacts } from "@erpx/assets-server/public/attachments-policy-facts";
import { policyManufacturingFacts } from "@erpx/manufacturing-server/public/attachments-policy-facts";
import { policyInventoryFacts } from "@erpx/inventory-server/public/attachments-policy-facts";
import { nativeCrmAttachmentAccountPolicy, nativeCrmAttachmentOpportunityPolicy } from '@erpx/crm-server/public/native-crm-attachment-policy';
import { nativeCrmReadFirst } from '@erpx/crm-server/public/native-crm-read';
import { isOwnedTransactionDatabase } from '@erpx/platform-runtime-server/public/runtime/postgres';
import { hasPermission, permissionCatalog } from "@erpx/platform-contracts/permissions";
import { modulesForRole } from "@erpx/identity-access-ui/lib/business-roles";
import { policyMarketingFacts } from "@erpx/marketing-server/public/attachments-policy-facts";
import { policyPosFacts } from "@erpx/pos-server/public/attachments-policy-facts";
import { policyIdentityAccessFacts } from "@erpx/identity-access-server/public/attachments-policy-facts";
import { policyOrganizationFacts } from "@erpx/organization-server/public/attachments-policy-facts";
const crmGrants = new WeakMap<object, Set<string>>();
export function createCrmPreflightSession(): object { const session = {}; crmGrants.set(session, new Set<string>()); return session; }
const crmRec = (v: unknown): Record<string, unknown> => v !== null && typeof v === "object" && !Array.isArray(v) ? v as Record<string, unknown> : {};
const crmBind = (actor: WorkContext, policy: AttachmentPolicy, targetId: string, operation: AttachmentOperation): string => {
    const scope = crmRec(actor.scope), authority = crmRec(actor.authority), iam = crmRec(actor.iam);
    const list = (v: unknown): unknown => Array.isArray(v) ? [...v].map(String).sort() : null;
    return JSON.stringify([actor.holdingId, actor.holdingSlug, actor.companyId, actor.userId, actor.assignmentId, actor.role, actor.assignmentScope, actor.inherited, scope.kind ?? null, scope.companyId ?? null, scope.holdingId ?? null, scope.holdingSlug ?? null, scope.branchId ?? null, scope.departmentId ?? null, scope.branchSlug ?? null, scope.departmentSlug ?? null, actor.branchId, actor.departmentId, list(actor.modules), permissionCatalog.filter((p) => hasPermission(actor, p.id)).map((p) => p.id).sort(), list(crmRec(actor).permissions), list(iam.permissions), authority.sessionId ?? null, authority.revision ?? null, authority.assignmentVersion ?? null, iam.identityVersion ?? null, iam.roleRevision ?? null, iam.queuedAssignmentVersion ?? null, iam.hrAppointmentVersion ?? null, iam.emergencyUntil ?? null, policy.targetType, policy.purposeKey, policy.version, [...policy.componentKinds], targetId, operation]);
};
function unit(db: SqlDatabase, cookie: string | null, actor: WorkContext, crmTx: { policy: AttachmentPolicy; targetId: string; binding: string } | null = null, operation: AttachmentOperation = "read"): AttachmentPolicyUnit {
    const idOk = (v: unknown): v is string => typeof v === "string" && v.length > 0 && new TextEncoder().encode(v).length <= 200;
    const optOk = (v: unknown): v is string | null => v === null || idOk(v);
    const ctlOk = (v: string): boolean => !/[\u0000-\u001f\u007f]/.test(v);
    const invalid = (): never => { throw new ApiError(422, "CRM_ATTACHMENT_POLICY_REQUEST_INVALID", "Use one bounded CRM attachment-policy read."); };
    const acctOk = (f: {targetId:string;companyId:string;branchId:string|null;userId:string;departmentId:string|null}) => idOk(f.targetId) && ctlOk(f.targetId) && idOk(f.companyId) && ctlOk(f.companyId) && f.companyId === actor.companyId && idOk(f.userId) && ctlOk(f.userId) && f.userId === actor.userId && optOk(f.branchId) && (f.branchId === null || ctlOk(f.branchId)) && optOk(f.departmentId) && (f.departmentId === null || ctlOk(f.departmentId));
    const oppOk = (f: {targetId:string;companyId:string;branchId:string|null;departmentId:string|null}) => idOk(f.targetId) && ctlOk(f.targetId) && idOk(f.companyId) && ctlOk(f.companyId) && f.companyId === actor.companyId && optOk(f.branchId) && (f.branchId === null || ctlOk(f.branchId)) && optOk(f.departmentId) && (f.departmentId === null || ctlOk(f.departmentId));
    const liveCrmOk = async (): Promise<boolean> => {
        try {
            const row = await policyIdentityAccessFacts(db).readCurrentAssignment({ assignmentId: actor.assignmentId, companyId: actor.companyId, userId: actor.userId, role: actor.role, now: Date.now(), branchId: actor.branchId, departmentId: actor.departmentId });
            if (!row) return false;
            const current = new Set(JSON.parse(row.permissions) as string[]);
            const permissions = permissionCatalog.filter((p) => current.has(p.id) && hasPermission(actor, p.id)).map((p) => p.id);
            const assigned = JSON.parse(row.modules_json) as string[];
            const rolePermissions = JSON.parse(row.role_permissions) as string[];
            const currentModules = actor.role.startsWith('custom_') ? rolePermissions.filter((p) => p.startsWith('module.')).map((p) => p.split(".")[1]) : modulesForRole(actor.role, assigned);
            return actor.modules.filter((m) => currentModules.includes(m)).includes("crm") && permissions.includes(operation === "read" ? "commerce.read" : "commerce.sales");
        } catch { return false; }
    };
    const readAcct = async (f: {targetId:string;companyId:string;branchId:string|null;userId:string;departmentId:string|null}) => { if (!acctOk(f)) return invalid(); if (!crmTx || crmTx.policy.targetType !== "crm_account" || crmBind(actor, crmTx.policy, crmTx.targetId, operation) !== crmTx.binding || f.targetId !== crmTx.targetId || f.branchId !== actor.branchId || f.departmentId !== actor.departmentId || !(await liveCrmOk())) return nativeCrmAttachmentAccountPolicy(actor, f); return nativeCrmReadFirst<{company_id:string;version:number}>("crm_rd_attachment_account_policy", [f.targetId, f.companyId, f.branchId, f.userId, f.branchId, f.departmentId, f.departmentId], db); };
    const readOpp = async (f: {targetId:string;companyId:string;branchId:string|null;departmentId:string|null}) => { if (!oppOk(f)) return invalid(); if (!crmTx || crmTx.policy.targetType !== "crm_opportunity" || crmBind(actor, crmTx.policy, crmTx.targetId, operation) !== crmTx.binding || f.targetId !== crmTx.targetId || f.branchId !== actor.branchId || f.departmentId !== actor.departmentId || !(await liveCrmOk())) return nativeCrmAttachmentOpportunityPolicy(actor, f); return nativeCrmReadFirst<{company_id:string;branch_id:string;department_id:string|null;owner_id:string;version:number;owner_eligible:number}>("crm_rd_attachment_opportunity_policy", [f.targetId, f.companyId, f.branchId, f.branchId, f.departmentId, f.departmentId], db); };
    return { readDescriptor: async (facts) => { switch (facts.targetType) {
            case "procurement_rfq": return policyProcurementFacts(db).readDescriptor(facts);
            case "purchase_order": return policyCommerceFacts(db,actor).readDescriptor(facts);
            case "supplier_bill": return policyFinanceFacts(db).readDescriptor(facts);
            case "landed_cost": return policyInventoryFacts(db).readDescriptor(facts);
            case "stock_count": return policyInventoryFacts(db).readDescriptor(facts);
            case "inventory_stock_count": return policyInventoryFacts(db).readDescriptor(facts);
            case "stock_transfer": return policyInventoryFacts(db).readDescriptor(facts);
            case "inventory_transfer": return policyInventoryFacts(db).readDescriptor(facts);
            case "inventory_transit": return policyInventoryFacts(db).readDescriptor(facts);
            case "product": return policyCommerceFacts(db,actor).readDescriptor(facts);
            case "inventory_lot": return policyInventoryFacts(db).readDescriptor(facts);
            case "commerce_order": return policyCommerceFacts(db,actor).readDescriptor(facts);
            case "commerce_order_delivery": return policyCommerceFacts(db,actor).readDescriptor(facts);
            case "commerce_return": return policyCommerceFacts(db,actor).readDescriptor(facts);
            case "asset": return policyAssetsFacts(db).readDescriptor(facts);
            case "maintenance_work": return policyMaintenanceFacts(db).readDescriptor(facts);
            case "production_run": return policyManufacturingFacts(db).readDescriptor(facts);
            case "planning_scenario": return planningScenarioDescriptor(db, facts);
            case "project": return policyProjectsFacts(db).readDescriptor(facts);
            default: return null;
        } },
        readCrmAccount: facts => crmTx ? readAcct(facts) : nativeCrmAttachmentAccountPolicy(actor, facts),
        readCrmOpportunity: facts => crmTx ? readOpp(facts) : nativeCrmAttachmentOpportunityPolicy(actor, facts),
        readMarketingCampaign: facts => policyMarketingFacts(db).readMarketingCampaign(facts),
        readPosProduct: facts => policyPosFacts(db).readPosProduct(facts),
        readCurrentAssignment: facts => policyIdentityAccessFacts(db).readCurrentAssignment(facts),
        readSalesDelivery: facts => policyCommerceFacts(db,actor).readSalesDelivery(facts),
        readPurchaseReceipt: facts => policyCommerceFacts(db,actor).readPurchaseReceipt(facts),
        readFulfillment: facts => policyCommerceFacts(db,actor).readFulfillment(facts),
        readPurchaseOrder: facts => policyCommerceFacts(db,actor).readPurchaseOrder(facts),
        readTransit: facts => policyInventoryFacts(db).readTransit(facts),
        readProduct: facts => policyCommerceFacts(db,actor).readProduct(facts),
        readProject: facts => policyProjectsFacts(db).readProject(facts),
        readBranchBrand: facts => policyOrganizationFacts(db).readBranchBrand(facts),
        authorizePortalCollaborationAttachmentTarget: (...args) => authorizePortalCollaborationAttachmentTarget(db, ...args),
        authorizeSensitiveAttachmentTarget: (...args) => authorizeSensitiveAttachmentTarget(db, ...args),
        authorizeFinanceOperationsAttachmentTarget: (...args) => authorizeFinanceOperationsAttachmentTarget(db, ...args),
        authorizeRemainingOperationalAttachmentTarget: (...args) => authorizeRemainingOperationalAttachmentTarget(db, ...args),
        messagingRoom: async (actor, id) => await (await import("@erpx/collaboration-server/public/messaging-read")).messagingRoom(db, actor, id) as unknown as Record<string, unknown>,
        legalAccess: async (actor, id, permission) => await (await import("@erpx/legal-server/public/legal/access")).access(db, actor, id, permission) as unknown as Record<string, unknown>,
        leaveAccess: async (actor, input) => { const service = await import("@erpx/people-payroll-server/public/leave-evidence"); if (!service.assertLeaveAttachmentAccess)
            throw new ApiError(503, "LEAVE_ATTACHMENT_ADAPTER_UNAVAILABLE", "Leave evidence access is not ready."); return service.assertLeaveAttachmentAccess(db, actor, input); },
        supportTicket: async (actor, id) => await supportTicketRead.getSupportTicket(actor, id, db),
        supportEvidenceGuard: async (actor, id, version, key) => await supportEvidenceGuard(db, actor, id, version, key),
        employeeRequest: async (actor, id) => (await nativeEmployeeRequestDetailVariant(actor, id, cookie, { includeEvidence: false })).request as unknown as Record<string, unknown>,
        employeeRequestUpload: async (actor, id, purpose) => {
          const detail = await nativeEmployeeRequestDetailVariant(actor, id, cookie, { includeEvidence: false, uploadPolicy: true });
          const policy = detail.uploadPolicy;
          if (!policy) throw new ApiError(503, 'RECORDS_NATIVE_REQUEST_RESPONSE_INVALID', 'The native employee-request upload policy is unavailable.');
          if (purpose && !policy.allowedPurposes.includes(purpose as typeof policy.allowedPurposes[number]))
            throw new ApiError(422, 'EVIDENCE_PURPOSE_INVALID', `Use ${policy.allowedPurpose.replaceAll("_", " ")} for this stage.`);
          return detail.request;
        },
        expenseOwner: async (actor, id) => { const service = await import("@erpx/people-payroll-server/public/expense-read"), row = await service.getExpense(actor, id, db); return { row, canEdit: service.canEditExpense(actor, row) }; },
        expensePayment: async (actor, id, editable) => await (await import("@erpx/people-payroll-server/public/expense-payment-read")).paymentDraft(actor, id, editable, db),
        invoicePaymentOwner: async (actor, id, editable) => await (await import("@erpx/finance-server/public/invoice-payment-evidence")).invoicePaymentOwner(db, actor, id, editable),
        taskOwner: async (actor, id) => { const service = await import("@erpx/operations-server/public/staff-task-read"), row = await (await import("@erpx/operations-server/public/staff-task-read")).getTask(db, actor, id); return { row, canAttach: service.canAttachTask(actor, row) }; },
        socialUploadOwner: async (actor, id, editable) => await (await import("@erpx/collaboration-server/public/social-home-read")).socialUploadOwner(db, actor, id, editable),
        requireBrandManagement: async (actor, type, id) => await (await import("@erpx/brand-server/public/native-brand-management")).requireBrandManagement(db, actor, type, id) };
}
const service = createAttachmentPolicy({ clock: { now: () => Date.now() }, error: (status, code, message) => new ApiError(status, code, message) });
export const attachmentPolicyRegistry = service.attachmentPolicyRegistry;
export function attachmentRetentionSnapshot(policy: AttachmentPolicy) { return service.attachmentRetentionSnapshot(policy); }
export function attachmentPolicy(targetType: string, purposeKey: string, componentKind: AttachmentComponentKind) { return service.attachmentPolicy(targetType, purposeKey, componentKind); }
export function authorizePosProductImageTarget(db: SqlDatabase, actor: WorkContext, targetId: string, operation: AttachmentOperation, cookie: string | null = null) { return service.authorizePosProductImageTarget(unit(db, cookie, actor), actor, targetId, operation); }
export async function authorizeAttachmentTargetWithSession(db: SqlDatabase, actor: WorkContext, policy: AttachmentPolicy, targetId: string, operation: AttachmentOperation, cookie: string | null = null, session?: object) { if(policy.targetType==='field_service_visit')throw new ApiError(503,'FIELD_FILES_NATIVE_REQUIRED','The native Field file service is required.'); const isCrm = policy.targetType === "crm_account" || policy.targetType === "crm_opportunity"; const bindStr = isCrm && session ? crmBind(actor, policy, targetId, operation) : null; const grantOk = bindStr !== null && session !== undefined && crmGrants.get(session)?.has(bindStr) === true && isOwnedTransactionDatabase(db); const scope = await service.authorizeAttachmentTarget(unit(db, cookie, actor, grantOk && bindStr ? { policy, targetId, binding: bindStr } : null, operation), actor, policy, targetId, operation); if (isCrm && session && bindStr && !grantOk && !isOwnedTransactionDatabase(db)) crmGrants.get(session)?.add(bindStr); await authorizeInventoryLotAttachmentRead(db,actor,policy.targetType,operation); await authorizeCommerceProductAttachmentRead(db,actor,policy.targetType,operation); await authorizeHospitalityAttachmentPurchase(db, actor, policy, operation); if(["supplier_bill","invoice_payment"].includes(policy.targetType))await authorizeFinanceAttachmentPurchase(db,actor,policy.targetType,targetId,operation);await authorizeCommerceAttachmentPurchase(db,actor,policy,targetId,operation);await authorizePayrollAttachmentPurchase(db,actor,policy.targetType,operation);await authorizeCountAttachmentPurchase(db,actor,policy.targetType,targetId,operation);await authorizeProcurementAttachmentPurchase(db,actor,policy,targetId,operation);await authorizePeopleAttachmentPurchase(db,actor,policy.targetType,operation);await authorizeTransferAttachmentPurchase(db,actor,policy,targetId,operation);await authorizeQualityAttachmentPurchase(db,actor,policy,targetId,operation);await authorizeLearningAttachmentPurchase(db,actor,policy.targetType,targetId,operation);await authorizeAssetAttachmentPurchase(db,actor,policy,targetId,operation);await authorizeLandedCostAttachmentPurchase(db,actor,policy.targetType,targetId,operation);await authorizeTalentAttachmentPurchase(db,actor,policy,targetId,operation);await authorizeManufacturingAttachmentPurchase(db,actor,policy.targetType,targetId,operation);await authorizeLegalAttachmentPurchase(db,actor,policy.targetType,targetId,operation);await authorizeCRMAttachmentPurchase(db,actor,policy,targetId,operation);await authorizeMarketingAttachmentPurchase(db,actor,policy,targetId,operation);await authorizeWorkforceAttachmentPurchase(db,actor,policy,targetId,operation);await authorizeBenefitAttachmentPurchase(db,actor,policy,targetId,operation);await authorizePortalAttachmentPurchase(db,actor,policy,targetId,operation);await authorizeWorkTaskAttachmentPurchase(db,actor,policy.targetType,targetId,operation);await authorizeEcommerceAttachmentPurchase(db,actor,policy,targetId,operation);await authorizeMessagingAttachmentPurchase(db,actor,policy.targetType,targetId,operation); return scope; }
export async function authorizeAttachmentTarget(db: SqlDatabase, actor: WorkContext, policy: AttachmentPolicy, targetId: string, operation: AttachmentOperation, cookie: string | null = null) { return authorizeAttachmentTargetWithSession(db, actor, policy, targetId, operation, cookie, undefined); }
export function assertAttachmentMedia(policy: AttachmentPolicy, mediaType: string, bytes: number) { return service.assertAttachmentMedia(policy, mediaType, bytes); }
