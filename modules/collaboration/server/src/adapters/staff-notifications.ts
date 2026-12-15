import {nativeFieldInboxCandidates} from './native-field-inbox';
import {workSourceReadScope} from "@erpx/operations-server/public/record-purchases";
import {nativeBenefitSourceScopeFragment} from "@erpx/benefits-server/public/record-purchases";
import {scheduledFeaturePredicate} from "@erpx/pms-server/public/feature-availability";
import {workforceSourceReadScope} from "@erpx/people-payroll-server/public/workforce-record-purchases";
import {followupSourceReadScope} from "@erpx/sales-server/public/followup-purchases";
import {crmSourceScopeFragment} from "@erpx/crm-server/public/record-purchases";
import {marketingSourceReadScope} from "@erpx/marketing-server/public/record-purchases";
import {legalSourceReadScope} from "@erpx/legal-server/public/record-purchases";
import {readPurchasedAccesses, readPurchasedAccess} from "@erpx/commercial-server/public/purchase-command-boundary";
import {talentPackageEnforcementMode, manufacturingPackageEnforcementMode, peoplePackageEnforcementMode, commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {nativeRecordsTalentSourceFragment,nativeRecordsManufacturingSourceFragment} from "@erpx/records-server/public/native-records-read";
import { hasModuleAccess } from "@erpx/platform-catalogue/module-access";
import { hasPermission } from "@erpx/platform-contracts/permissions";
import {landedCostSourceReadScope} from "@erpx/inventory-server/public/landed-cost-record-purchases";
import {assetSourceReadScope} from "@erpx/assets-server/public/record-purchases";
import {learningSourceReadScope} from "@erpx/learning-server/public/record-purchases";
import {qualitySourceReadScope} from "@erpx/quality-server/public/record-purchases";
import {projectSourceReadScope} from "@erpx/projects-server/public/record-purchases";
import {transferSourceReadScope} from "@erpx/inventory-server/public/transfer-record-purchases";
import {procurementSourceReadScope} from "@erpx/procurement-server/public/record-purchases";
import {countSourceReadScope,initialPhysicalStockCountDestinations} from "@erpx/inventory-server/public/count-record-purchases";
import {peopleSourceReadScope,payrollSourceReadScope,payrollNotificationTarget} from "@erpx/people-payroll-server/public/record-purchases";
import {commerceSourceReadScope} from "@erpx/commerce-server/public/record-purchases";
import {financeNotificationReadScope} from "@erpx/finance-server/public/document-purchases";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { headers } from 'next/headers';
import { createNativeSupportReader } from '@erpx/support-ui/lib/native-support-read';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { readListPageRows as nativeReadListPageRows } from '@erpx/work-projection-server/public/list-page';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import type { StaffNotification,StaffNotificationCandidate } from '@erpx/collaboration-server/domain/staff-notifications';
import { createStaffNotificationApplication, type StaffNotificationPorts } from '@erpx/collaboration-server/application/staff-notifications';
import { nativeOwnerReadAll } from './native-owner-read';
import { notificationChunkedRead, type NotificationScope } from './notification-chunks';
import { nativeCrmCollaborationLead } from '@erpx/crm-server/public/native-crm-collaboration-lead';
import { nativeHandbookReads } from '@erpx/collaboration-ui/lib/native-handbook-page';
import { nativeQualityHoldDetail } from '../../../../quality/ui/src/public/server';
import { nativeCustomerFollowupDetailRead } from "@erpx/sales-ui/public/native-sales-followups";
import { nativeExpenseDetail } from '@erpx/people-payroll-server/public/native-expense-read';
const talentCaps = ["recruit.positions", "recruit.candidates", "recruit.applications", "recruit.offers"] as const;
/** Mode-preserving staff-surface Talent scope: disabled/shadow answers stay
 * caller-side (shadow keeps the purchased-access telemetry read); enforced
 * delegates the fragment to the Rust plan route. Mirrors the retired
 * Talent staff-surface scope exactly. */
async function talentScope(database: SqlDatabase, actor: WorkContext) {
    const mode = await talentPackageEnforcementMode();
    if (mode !== "enforced") { if (mode === "shadow") await readPurchasedAccesses(database, mode, actor.companyId, talentCaps); return { where: "TRUE", args: [] as (string | number | null)[] }; }
    const permitted = hasModuleAccess(actor.modules, "talent") && hasPermission(actor, "records.read") && hasPermission(actor, "records.review");
    return nativeRecordsTalentSourceFragment(permitted ? 'records_frag_talent_source_staff' : 'records_frag_talent_source_staff_unpermitted', [actor.companyId, actor.branchId, actor.departmentId, actor.assignmentId, actor.userId, actor.role, actor.assignmentId, actor.userId, actor.role], actor.companyId);
}
/** Mode-preserving staff-surface Manufacturing scope: disabled/shadow answers stay
 * caller-side (shadow keeps the purchased-access telemetry read); enforced
 * delegates the fragment to the Rust plan route. Mirrors the retired
 * Manufacturing staff-surface scope exactly (8 enforced binds). */
async function manufacturingScope(database: SqlDatabase, actor: WorkContext) {
    const mode = await manufacturingPackageEnforcementMode();
    if (mode !== "enforced") { if (mode === "shadow") await readPurchasedAccess(database, mode, { companyId: actor.companyId, capability: "manufacturing.execution" }); return { where: "TRUE", args: [] as (string | number | null)[] }; }
    return nativeRecordsManufacturingSourceFragment('records_frag_manufacturing_source_staff', [actor.departmentId, actor.branchId, actor.branchId, actor.assignmentId, actor.userId, actor.role, actor.assignmentId, JSON.stringify(actor.modules)], actor.companyId);
}
/** Fail-closed Field successor (records.ts precedent): the legacy
 * Field HTTP bridge is retired; Field notification rows
 * require the native Records transaction instead of per-row hiding. */
async function requiredFieldServiceDetail(_actor: WorkContext, _id: string): Promise<unknown> {
    void _actor; void _id;
    throw new BusinessRuleError(503, "FIELD_RECORD_SOURCE_NATIVE_UNIT_REQUIRED", "This Field-linked operation requires the native Records transaction.");
}
// The `legacy_rows AS` staff-notification CTE body and its list/page tails are
// rendered by the native Collaboration owner (staff_notification_* kinds in
// notification_statement.rs); this adapter passes only the already-computed
// finance clock and ordered scope predicates plus binds, in the original order.

/** Mode-preserving staff-surface Benefits scope: disabled/shadow answers
 * stay caller-side (shadow keeps the purchased-access telemetry read);
 * enforced delegates the fragment to the Rust owner, which recomputes the
 * current-assignment binds. `permissions` carries the effective
 * records.read / benefits.review facts resolved through the TS catalog
 * checks above, preserving the retired TS scope dispatch. */
async function benefitsScope(database: SqlDatabase, actor: WorkContext) {
    const mode = await peoplePackageEnforcementMode();
    if (mode !== "enforced") { if (mode === "shadow") await readPurchasedAccess(database, mode, { companyId: actor.companyId, capability: "people.benefits" }); return { where: "TRUE", args: [] as (string | number | null)[] }; }
    const permitted = hasModuleAccess(actor.modules, "benefits") && hasPermission(actor, "records.read");
    const review = hasPermission(actor, "benefits.review");
    return nativeBenefitSourceScopeFragment("staff", {
        companyId: actor.companyId, branchId: actor.branchId, departmentId: actor.departmentId,
        assignmentId: actor.assignmentId, userId: actor.userId, role: actor.role,
        permissions: [...(permitted ? ["records.read"] : []), ...(review ? ["benefits.review"] : [])],
        modules: actor.modules,
        authority: actor.authority ? { sessionId: actor.authority.sessionId, revision: actor.authority.revision, assignmentVersion: actor.authority.assignmentVersion } : null,
        queuedAssignmentVersion: actor.iam?.queuedAssignmentVersion ?? null,
        roleRevision: actor.iam?.roleRevision ?? null,
        identityVersion: actor.iam?.identityVersion ?? null,
        emergencyUntil: actor.iam?.emergencyUntil ?? null,
        hrAppointmentVersion: actor.iam?.hrAppointmentVersion ?? null,
        scheduled: scheduledFeaturePredicate('benefit_source.company_id', 'benefits'),
    });
}
/** Mode-preserving CRM scope: disabled/shadow answers stay caller-side
 * (shadow keeps the sales.crm purchased-access telemetry read); enforced
 * delegates the fragment to the CRM owner port. Mirrors the retired
 * retired CRM owner mode gate exactly (19 enforced binds). */
async function crmScope(database: SqlDatabase, actor: WorkContext, surface: "staff" | "inbox") {
    const mode = await commercePackageEnforcementMode();
    if (mode !== "enforced") { if (mode === "shadow") await readPurchasedAccesses(database, mode, actor.companyId, ['sales.crm']); return { where: "TRUE", args: [] as (string | number | null)[] }; }
    return crmSourceScopeFragment(actor, surface);
}
async function inward<T>(action: () => Promise<T>) {
    try {
        return await action();
    }
    catch (error) {
        if (error instanceof ApiError)
            throw new BusinessRuleError(error.status, error.code, error.message);
        throw error;
    }
}
async function exposed<T>(action: () => Promise<T>) {
    try {
        return await action();
    }
    catch (error) {
        if (error instanceof BusinessRuleError)
            throw new ApiError(error.status, error.code, error.message);
        throw error;
    }
}
function nativeStaffProjection(rows:Awaited<ReturnType<typeof nativeFieldInboxCandidates>>){
 const targets=new Map<string,{href:string}>();
 const sql=rows.map(row=>{if(!row.native_field_item?.href)throw new ApiError(502,'NATIVE_FIELD_NOTIFICATION_INVALID','The native notification target is unavailable.');targets.set(row.id,{href:row.native_field_item.href});return{id:row.id,company_id:row.company_id,user_id:row.user_id,record_type:row.source_type,record_id:row.source_id,record_version:row.source_version,message:row.preview,created_at:row.delivered_at,read_at:row.read_at,page_key:String(row.delivered_at)};});
 return{json:JSON.stringify(sql),attach:<T extends StaffNotificationCandidate>(row:T):T=>{const target=targets.get(row.id);return target?{...row,native_target:target}:row;}};
}
function application(db: SqlDatabase,context?:WorkContext,cookie:string|null=null) {
    const ports: StaffNotificationPorts = {nativeFieldNotificationTarget:async(actor,kind,id)=>inward(async()=>{
      const owned=kind==='operations'
       ?await (await import('@erpx/operations-server/public/operations-exceptions')).nativeFieldException(actor,id)
       :await (await import('@erpx/collaboration-server/public/collaboration-work')).nativeFieldCollaborationCommand(actor,{id});
      if(!owned)return undefined;
      return {href:kind==='operations'?`/field-service/operations/${encodeURIComponent(id)}`:'/field-service/collaboration'};
    }),handbookNotificationTarget:async(actor,id)=>inward(async()=>{const reads=await nativeHandbookReads(actor,actor.holdingSlug),access=await reads.handbookAccess(actor),record=await reads.handbookArticle(actor,id,access.editor);return {href:`/handbook/${encodeURIComponent(id)}${access.editor?'?edit=1':''}`,version:record.revision.revision};}),financeNotificationTarget:async(actor,kind,id)=>inward(async()=>{
      if(kind==="invoice"){const {invoice}=await (await import("@erpx/finance-server/public/finance-invoice-read")).getInvoice(actor,id,db);return {href:`/finance/invoices/${encodeURIComponent(id)}`,version:Number(invoice.version)};}
      const {journal}=await (await import("@erpx/finance-server/public/ledger")).journalDetail(actor,id,db);return {href:`/finance/journals/${encodeURIComponent(id)}`,version:Number(journal.version)};
    }),repository: { async notificationRows(companyId: string, userId: string) {
                const basePeople=context?await peopleSourceReadScope(db,context,"staff"):{where:"TRUE",args:[]},scope=context?await financeNotificationReadScope(db,context,"staff"):{clock:"",where:"TRUE",args:[]},commerce=context?await commerceSourceReadScope(db,context,"staff"):{where:"TRUE",args:[]},payroll=context?await payrollSourceReadScope(db,context,"staff"):{where:"TRUE",args:[]},count=context?await countSourceReadScope(db,context,"staff"):{where:"TRUE",args:[]},procurement=context?await procurementSourceReadScope(db,context,"staff"):{where:"TRUE",args:[]},transfer=context?await transferSourceReadScope(db,context,"staff"):{where:"TRUE",args:[]},projects=context?await projectSourceReadScope(db,context,"staff"):{where:"TRUE",args:[]},quality=context?await qualitySourceReadScope(db,context,"staff"):{where:"TRUE",args:[]},learning=context?await learningSourceReadScope(db,context,"staff"):{where:"TRUE",args:[]},assets=context?await assetSourceReadScope(db,context,"staff"):{where:"TRUE",args:[]},landedCost=context?await landedCostSourceReadScope(db,context,"staff"):{where:"TRUE",args:[]},manufacturing=context?await manufacturingScope(db,context):{where:"TRUE",args:[]},talent=context?await talentScope(db,context):{where:"TRUE",args:[]},legal=context?await legalSourceReadScope(db,context,"staff"):{where:"TRUE",args:[]},crm=context?await crmScope(db,context,"staff"):{where:"TRUE",args:[]},marketing=context?await marketingSourceReadScope(db,context,"staff"):{where:"TRUE",args:[]},followups=context?await followupSourceReadScope(db,context,"staff"):{where:"TRUE",args:[]},workforce=context?await workforceSourceReadScope(db,context,"staff"):{where:"TRUE",args:[]},benefits=context?await benefitsScope(db,context):{where:"TRUE",args:[]},work=context?await workSourceReadScope(db,context,"staff"):{where:"TRUE",args:[]};
                const projected=nativeStaffProjection(context?await nativeFieldInboxCandidates(context,{projection:'staff-list',all:true,search:'',limit:100}):[]);
                const scopes:NotificationScope[]=[scope,commerce,payroll,basePeople,count,procurement,transfer,projects,quality,learning,assets,landedCost,manufacturing,talent,legal,crm,marketing,followups,workforce,benefits,work];return {results:(await notificationChunkedRead<StaffNotificationCandidate>(async(predicate,args)=>(await nativeOwnerReadAll<StaffNotificationCandidate>(db,companyId,'staff_notification_list',args,{ctePrefix:scope.clock,runtimePredicate:predicate})).results,scopes,[projected.json,companyId,userId])).map(projected.attach)};
            }, activityLead: (...args) => inward(() => nativeCrmCollaborationLead(...args)) }, page: async (actor, query) => {
            const scope=await financeNotificationReadScope(db,actor,"staff"),basePeople=await peopleSourceReadScope(db,actor,"staff"),commerce=await commerceSourceReadScope(db,actor,"staff"),payroll=await payrollSourceReadScope(db,actor,"staff"),count=await countSourceReadScope(db,actor,"staff"),procurement=await procurementSourceReadScope(db,actor,"staff"),transfer=await transferSourceReadScope(db,actor,"staff"),projects=await projectSourceReadScope(db,actor,"staff"),quality=await qualitySourceReadScope(db,actor,"staff"),learning=await learningSourceReadScope(db,actor,"staff"),assets=await assetSourceReadScope(db,actor,"staff"),landedCost=await landedCostSourceReadScope(db,actor,"staff"),manufacturing=await manufacturingScope(db,actor),talent=await talentScope(db,actor),legal=await legalSourceReadScope(db,actor,"staff"),crm=await crmScope(db,actor,"staff"),marketing=await marketingSourceReadScope(db,actor,"staff"),followups=await followupSourceReadScope(db,actor,"staff"),workforce=await workforceSourceReadScope(db,actor,"staff"),benefits=await benefitsScope(db,actor),work=await workSourceReadScope(db,actor,"staff");
            return nativeReadListPageRows<StaffNotificationCandidate&{page_key:string}>({descending:true,cursor:query.cursor,scope:[actor.companyId,actor.userId,'notifications',query.view??'unread']},async({cursor,descending,limit})=>{
              const projected=nativeStaffProjection(await nativeFieldInboxCandidates(actor,{projection:'staff-page',reverse:!descending,all:query.view==='all',search:'',limit,...(cursor?{before:{at:Number.isSafeInteger(Number(cursor.key))?Number(cursor.key):0,id:cursor.id,key:cursor.key}}:{})}));
              const scopes:NotificationScope[]=[scope,commerce,payroll,basePeople,count,procurement,transfer,projects,quality,learning,assets,landedCost,manufacturing,talent,legal,crm,marketing,followups,workforce,benefits,work];return (await notificationChunkedRead<StaffNotificationCandidate&{page_key:string}>(async(predicate,args)=>(await nativeOwnerReadAll<StaffNotificationCandidate&{page_key:string}>(db,actor.companyId,`staff_notification_page_${query.view==='all'?'all':'unread'}_${!cursor?'first':descending?'cursor_desc':'cursor_asc'}`,args,{ctePrefix:scope.clock,runtimePredicate:predicate})).results,scopes,[projected.json,actor.companyId,actor.userId],[...(cursor?[cursor.key,cursor.id]:[]),limit],descending?'page-desc':'page-asc')).map(projected.attach);
            });
        }, organizationChangeNotificationTarget: async (...args) => inward(() => import('@erpx/organization-server/public/organization-work').then(owner => owner.organizationChangeNotificationTarget(db, ...args))), companyBusinessAcceptanceWork: async (...args) => inward(() => import('@erpx/finance-server/public/company-business-acceptance').then(owner => owner.companyBusinessAcceptanceWork(db, ...args))), customerIdentityDetail: async (...args) => inward(() => import('@erpx/customer-authority-server/public/customer-identity-changes').then(owner => owner.customerIdentityDetail(...args))), customerDuplicateDetail: async (...args) => inward(() => import('@erpx/customer-authority-server/public/customer-duplicates').then(owner => owner.customerDuplicateDetail(...args))), customerAccessBinding: async (...args) => inward(() => import('@erpx/customer-authority-server/public/customer-access').then(owner => owner.customerAccessBinding(...args))), getSupportAlert: async (...args) => inward(() => import('@erpx/support-server/public/support-sla-alerts').then(owner => owner.getSupportAlert(...args))), getSupportIncident: async (...args) => inward(() => import('@erpx/support-server/public/support-incident-read').then(owner => owner.getSupportIncident(...args))), getSupportPolicy: async (...args) => inward(() => import('@erpx/support-server/public/support-sla').then(owner => owner.getSupportPolicy(...args))), getSupportTicket: async (...args) => inward(() => import('@erpx/support-server/public/support').then(owner => owner.getSupportTicket(...args))), operationsExceptionDetail: async (...args) => inward(() => import('@erpx/operations-server/public/operations-exceptions').then(owner => owner.operationsExceptionDetail(...args))), supportSessionDetail: async (actor, id) => inward(async () => { const raw = process.env.ERPX_NATIVE_SUPPORT_READ_CONFIG; if (!raw) throw new ApiError(503, 'NATIVE_SUPPORT_READ_UNAVAILABLE', 'The native Support reader is unavailable.'); return createNativeSupportReader(raw).session(await headers(), actor.holdingSlug, id); }), canReadAccessReviewAlert: async (...args) => inward(() => import('@erpx/identity-access-server/public/iam-access-review-alerts').then(owner => owner.canReadAccessReviewAlert(db, ...args))), payrollCorrectionAlertTarget: async (...args) => inward(async () => {const target=context?await payrollNotificationTarget(db,context,"correction",args[2]):undefined;return target===undefined?(await import('@erpx/people-payroll-server/public/people-payroll')).payrollCorrectionAlertTarget(db,...args):target;}), payrollAdvanceAlertTarget: async (...args) => inward(async () => {const target=context?await payrollNotificationTarget(db,context,"advance",args[2]):undefined;return target===undefined?(await import('@erpx/people-payroll-server/public/people-payroll')).payrollAdvanceAlertTarget(db,...args):target;}), getTask: async (...args) => inward(() => import('@erpx/operations-server/public/staff-task-read').then(owner => owner.getTask(db, ...args))), maintenanceDetail: async (...args) => inward(() => import('@erpx/maintenance-server/adapters/work').then(owner => owner.maintenanceDetail(...args))), preventivePlanDetail: async (...args) => inward(() => import('../../../../maintenance/server/src/adapters/native-preventive-read').then(owner => owner.preventivePlanDetail(...args))), projectHandoffTarget: async (...args) => inward(() => import('@erpx/projects-server/public/project-structure').then(owner => owner.projectHandoffTarget(db, ...args))), fieldServiceDetail: requiredFieldServiceDetail, getOrder: async (...args) => inward(() => import('@erpx/commerce-server/public/commerce').then(owner => owner.getOrder(...args))), collaborationActionDetail: async (...args) => inward(() => import("@erpx/collaboration-server/public/collaboration-work").then(owner => owner.collaborationActionDetail(...args))), learningAssignmentDetail: async (...args) => inward(() => import('@erpx/platform-workplace/lib/native-learning').then(owner => owner.nativeLearningDetailPage(...args))), benefitDetail: async (...args) => inward(() => import('@erpx/benefits-ui/public/native-benefits-workspace-page').then(owner => owner.nativeBenefitDetail(...args))), talentDetail: async (...args) => inward(() => import('@erpx/talent-server/public/native-talent-detail-page').then(owner => owner.nativeTalentDetailPage(...args))), marketingDetail: async (...args) => inward(() => import('@erpx/marketing-server/public/marketing').then(owner => owner.marketingDetail(...args))), productionDetail: async (...args) => inward(() => import('@erpx/manufacturing-server/public/production').then(owner => owner.productionDetail(...args))), getCRMLead: async (...args) => inward(() => import('@erpx/crm-server/public/crm').then(owner => owner.getCRMLead(...args))), getLandedCost: async (...args) => inward(() => import('@erpx/inventory-server/public/inventory-landed-costs').then(owner => owner.getLandedCost(...args))), getCount: async (...args) => inward(() => import('@erpx/inventory-server/public/inventory-counts').then(owner => owner.readScopedCount(db, ...args))), getCustomerFollowup: async (actor: WorkContext, id: string) => inward(async () => (await nativeCustomerFollowupDetailRead(actor, id, await headers())).row), getSupplierBill: async (...args) => inward(() => import('@erpx/procurement-server/public/supplier-bill-matching').then(owner => owner.getSupplierBill(...args))), getRfq: async (...args) => inward(() => import('@erpx/procurement-server/public/procurement-rfqs').then(owner => owner.getRfq(...args))), getSupplierPromiseOrder: async (...args) => inward(() => import('@erpx/procurement-server/public/supplier-promises').then(owner => owner.getSupplierPromiseOrder(...args))), getTransit: async (...args) => inward(() => import('@erpx/inventory-server/public/inventory-transit').then(owner => owner.getTransit(...args))), getQualityHold: async (actor: WorkContext, id: string) => inward(async () => { await nativeQualityHoldDetail(actor, id); return {}; }), getQualityAlert: async (...args) => inward(() => import('@erpx/quality-server/public/quality-alerts').then(owner => owner.getQualityAlert(...args))), getSupplierBatch: async (...args) => inward(() => import('@erpx/procurement-server/public/supplier-payments').then(owner => owner.getSupplierBatch(...args))), getRefund: async (...args) => inward(() => import('@erpx/finance-server/public/refunds').then(owner => owner.getRefund(...args))), access: async (...args) => inward(() => import('@erpx/legal-server/public/legal/access').then(owner => owner.access(db, ...args))), retirementWork: async (...args) => inward(() => import('@erpx/people-payroll-server/public/retirement-clearance').then(owner => owner.retirementWork(db, ...args))), rosterNotificationLink: async (...args) => inward(() => import('@erpx/people-payroll-server/public/people-roster').then(owner => owner.rosterNotificationLink(db, ...args))), rosterData: async (...args) => inward(() => import('@erpx/people-payroll-server/public/people-roster').then(owner => owner.rosterData(db, ...args))), getOvertime: async (...args) => inward(() => import('@erpx/people-payroll-server/public/overtime-read').then(owner => owner.getOvertime(...args))), getLeave: async (...args) => inward(() => import('@erpx/people-payroll-server/public/leave').then(owner => owner.getLeave(...args))), getExpense: async (actor, id) => inward(async () => (await nativeExpenseDetail(actor, id)).expense), getEmployeeRequest: async (actor, id) => inward(async () => { const detail = await (await import('@erpx/records-server/public/native-employee-requests')).nativeEmployeeRequestDetailVariant(actor, id, cookie, { includeEvidence: false }); return { kind: String(detail.request.kind), version: detail.request.version }; }), readablePost: async (...args) => inward(() => import("@erpx/collaboration-server/public/social-source").then(owner => owner.readablePost(db, ...args))) };
    return createStaffNotificationApplication(ports);
}
/** Resolve this already-visible result in one owner batch. Stored notices and
 * ordinary Count destinations keep their original identity and href. */
async function projectInitialCountNotifications(db:SqlDatabase,actor:WorkContext,items:StaffNotification[]){
 const ids=[...new Set(items.filter(item=>item.record_type==='stock_count'&&item.href!==`/services/field-service/settings/initial-stock/${encodeURIComponent(item.record_id)}`).map(item=>item.record_id))];
 if(!ids.length)return items;
 const destinations=await initialPhysicalStockCountDestinations(db,actor,ids);
 return items.map(item=>{const href=item.record_type==='stock_count'&&Object.hasOwn(destinations,item.record_id)?destinations[item.record_id]:undefined;return href?{...item,href,...(item.source?{source:{...item.source,href}}:{})}:item;});
}
export function hasStaffNotificationResolver(type: string) { return application(null as unknown as SqlDatabase).hasStaffNotificationResolver(type); }
export function listStaffNotifications(db: SqlDatabase, actor: WorkContext, cookie: string | null = null) { return exposed(async () => projectInitialCountNotifications(db,actor,await application(db,actor,cookie).listStaffNotifications(actor))); }
export function visibleNotifications(db: SqlDatabase, actor: WorkContext, rows: Omit<StaffNotification, 'href'>[], cookie: string | null = null) { return exposed(() => application(db,actor,cookie).visibleNotifications(actor, rows)); }
export function notificationsPage(db: SqlDatabase, actor: WorkContext, query: {
    view?: string;
    cursor?: string;
}, cookie: string | null = null) { return exposed(async () => {const page=await application(db,actor,cookie).notificationsPage(actor,query);return {...page,items:await projectInitialCountNotifications(db,actor,page.items)};}); }
