import { nativeInboxStatements, SYSTEM_COMPANY } from './native-inbox-statements';
import {nativeFieldInboxCandidates,nativeFieldInboxState} from './native-field-inbox';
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
import {peopleSourceReadScope,payrollSourceReadScope} from "@erpx/people-payroll-server/public/record-purchases";
import {commerceSourceReadScope} from "@erpx/commerce-server/public/record-purchases";
import {financeNotificationReadScope} from "@erpx/finance-server/public/document-purchases";
import 'server-only';
import type { SqlDatabase, SqlStatement, TransactionalSqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { InboxCategory, InboxEventInput, Candidate, InboxItem } from '@erpx/collaboration-server/domain/inbox';
import { replayCommand } from '@erpx/workflow-server/public/commands';
import { nativeCollaborationCommit } from '@erpx/collaboration-server/adapters/native-command-commit';
import { visibleNotifications } from '@erpx/collaboration-server/public/staff-notifications';
import { createInboxApplication, createInboxNoticeApplication, type InboxFailedScope, type InboxRepository } from '@erpx/collaboration-server/application/inbox';
import { nativeWorkFirst, WP_RD_COLLABORATION_CALENDAR_APPOINTMENT, WP_RD_COLLABORATION_CALENDAR_RECIPIENT } from '@erpx/work-projection-server/public/native-work-plan';
import { collaborationInboxSources as owner1 } from '@erpx/identity-access-server/public/collaboration-inbox-sources';
import { collaborationInboxSources as owner2 } from '@erpx/organization-server/public/collaboration-inbox-sources';
import { collaborationInboxSources as owner3 } from '@erpx/workflow-server/public/collaboration-inbox-sources';
import {nativeOwnerReadAll} from './native-owner-read';
import { notificationChunkedRead, type NotificationScope } from './notification-chunks';
const talentCaps = ["recruit.positions", "recruit.candidates", "recruit.applications", "recruit.offers"] as const;
/** Mode-preserving inbox-surface Talent scope: disabled/shadow answers stay
 * caller-side (shadow keeps the purchased-access telemetry read); enforced
 * delegates the fragment to the Rust plan route. Mirrors the retired
 * Talent inbox-surface scope exactly. */
async function talentScope(database: SqlDatabase, actor: WorkContext) {
    const mode = await talentPackageEnforcementMode();
    if (mode !== "enforced") { if (mode === "shadow") await readPurchasedAccesses(database, mode, actor.companyId, talentCaps); return { where: "TRUE", args: [] as (string | number | null)[] }; }
    const permitted = hasModuleAccess(actor.modules, "talent") && hasPermission(actor, "records.read") && hasPermission(actor, "records.review");
    return nativeRecordsTalentSourceFragment(permitted ? 'records_frag_talent_source_inbox' : 'records_frag_talent_source_inbox_unpermitted', [actor.companyId, actor.branchId, actor.departmentId, actor.assignmentId, actor.userId, actor.role, actor.assignmentId, actor.userId, actor.role], actor.companyId);
}
/** Mode-preserving inbox-surface Manufacturing scope: disabled/shadow answers stay
 * caller-side (shadow keeps the purchased-access telemetry read); enforced
 * delegates the fragment to the Rust plan route. Mirrors the retired
 * Manufacturing inbox-surface scope exactly (8 enforced binds). */
async function manufacturingScope(database: SqlDatabase, actor: WorkContext) {
    const mode = await manufacturingPackageEnforcementMode();
    if (mode !== "enforced") { if (mode === "shadow") await readPurchasedAccess(database, mode, { companyId: actor.companyId, capability: "manufacturing.execution" }); return { where: "TRUE", args: [] as (string | number | null)[] }; }
    return nativeRecordsManufacturingSourceFragment('records_frag_manufacturing_source_inbox', [actor.departmentId, actor.branchId, actor.branchId, actor.assignmentId, actor.userId, actor.role, actor.assignmentId, JSON.stringify(actor.modules)], actor.companyId);
}

/** Mode-preserving inbox-surface Benefits scope: disabled/shadow answers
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
    return nativeBenefitSourceScopeFragment("inbox", {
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
/** Execute an owner-planned write on the caller's open unit. The native
 * statement route returns SQL, never a result; the caller owns the write. */
const exec = async (planned: Promise<SqlStatement>): Promise<unknown> => (await planned).run();
function application(db: SqlDatabase, failedScope?: InboxFailedScope) {
    const repository: InboxRepository = { async publishEvent(id: string, companyId: string, key: string, sourceType: string, sourceId: string, sourceVersion: number, value: string | null, category: InboxCategory, preview: string, now: number) {
            return await exec(nativeInboxStatements(db, companyId).eventInsert([id, companyId, key, sourceType, sourceId, sourceVersion, value, category, preview, now]));
        }, async publishedEvent(companyId: string, key: string) {
            return (await nativeInboxStatements(db, companyId).eventByKey(companyId, key)).first<{
                id: string;
            }>();
        }, async deliverEvent(value: string, id: string, companyId: string, userId: string, now: number) {
            return await exec(nativeInboxStatements(db, companyId).deliveryInsert([value, id, companyId, userId, now]));
        }, async noticeExists(source_id: string, companyId: string) {
            return (await nativeInboxStatements(db, companyId).noticeExists(companyId, source_id)).first();
        }, async candidate(id: string, companyId: string, userId: string) {
            return (await nativeInboxStatements(db, companyId).candidate(companyId, id, userId)).first<Candidate>();
        }, async changeDeliveryState(readAt: number | null, archivedAt: number | null, id: string, companyId: string, userId: string) {
            return await exec(nativeInboxStatements(db, companyId).deliveryState([readAt, archivedAt, id, companyId, userId]));
        }, async changeLegacyState(readAt: number | null, id: string, companyId: string, userId: string) {
            return await exec(nativeInboxStatements(db, companyId).staffNotificationRead([readAt, id, companyId, userId]));
        }, async recentNoticeCount(companyId: string, userId: string, value: number) {
            return (await nativeInboxStatements(db, companyId).recentNoticeCount(companyId, userId, value)).first<{
                n: number;
            }>();
        }, async insertNotice(id: string, companyId: string, userId: string, title: string, body: string, value: string, length: number, now: number) {
            return await exec(nativeInboxStatements(db, companyId).noticeInsert([id, companyId, userId, title, body, value, length, now]));
        }, async targetNotice(id: string, companyId: string, userId: string) {
            return await exec(nativeInboxStatements(db, companyId).noticeTargetInsert([id, companyId, userId]));
        }, async pendingTargets() {
            return (await nativeInboxStatements(db, SYSTEM_COMPANY).pendingTargets()).all<{
                notice_id: string;
                company_id: string;
                user_id: string;
            }>();
        }, async noticeEvent(company_id: string, value: string) {
            return (await nativeInboxStatements(db, company_id).eventByKey(company_id, value)).first<{
                id: string;
            }>();
        }, async deliverNotice(value: string, id: string, company_id: string, user_id: string, now: number) {
            return await exec(nativeInboxStatements(db, company_id).deliveryInsert([value, id, company_id, user_id, now]));
        }, async completeNoticeTarget(now: number, notice_id: string, user_id: string, companyId: string) {
            return await exec(nativeInboxStatements(db, companyId).noticeTargetComplete([now, notice_id, user_id]));
        }, async pendingMetrics() {
            return (await nativeInboxStatements(db, SYSTEM_COMPANY).pendingMetrics()).first<{
                count: number;
                oldest: number | null;
            }>();
        }, async unresolvedMetrics(types: string[]) {
            return (await nativeInboxStatements(db, SYSTEM_COMPANY).unresolvedMetrics(types)).first<{
                count: number;
            }>();
        }, ...{async calendarAppointment(source_id:string,companyId:string){return nativeWorkFirst<{id:string;version:number}>(WP_RD_COLLABORATION_CALENDAR_APPOINTMENT,[source_id,companyId],db);},async calendarRecipient(source_id:string,companyId:string,userId:string,source_id2:string,companyId2:string,userId2:string){return nativeWorkFirst(WP_RD_COLLABORATION_CALENDAR_RECIPIENT,[source_id,companyId,userId,source_id2,companyId2,userId2],db);}}, ...owner1(db), ...owner2(db), ...owner3(db, failedScope
            ? { holdingId: failedScope.holdingId, holdingSlug: failedScope.holdingSlug }
            : undefined) };
    return createInboxApplication<SqlStatement>({ repository, commands: { replay: (...args) => inward(() => replayCommand(db, ...args)), commit: (...args) => inward(() => nativeCollaborationCommit(db, ...args)) }, clock: { now: () => Date.now() }, identifiers: { next: () => crypto.randomUUID() }, visibleNotifications: (...args) => inward(() => visibleNotifications(db, ...args)), async candidates(actor, view, category, search, cursor) {
            const native=await nativeFieldInboxCandidates(actor,{all:view==='all',...(category?{category}:{}),search,...(cursor?{before:cursor}:{}),limit:100});
            // Keep the validated native projection outside the SQL adapter, whose JSONB
            // compatibility contract returns JSON text. PostgreSQL owns ordering only.
            const nativeItems=new Map(native.map(row=>[row.id,row.native_field_item]));
            const scope=await financeNotificationReadScope(db,actor,"inbox"),basePeople=await peopleSourceReadScope(db,actor,"inbox"),commerce=await commerceSourceReadScope(db,actor,"inbox"),payroll=await payrollSourceReadScope(db,actor,"inbox"),count=await countSourceReadScope(db,actor,"inbox"),procurement=await procurementSourceReadScope(db,actor,"inbox"),transfer=await transferSourceReadScope(db,actor,"inbox"),projects=await projectSourceReadScope(db,actor,"inbox"),quality=await qualitySourceReadScope(db,actor,"inbox"),learning=await learningSourceReadScope(db,actor,"inbox"),assets=await assetSourceReadScope(db,actor,"inbox"),landedCost=await landedCostSourceReadScope(db,actor,"inbox"),manufacturing=await manufacturingScope(db,actor),talent=await talentScope(db,actor),legal=await legalSourceReadScope(db,actor,"inbox"),crm=await crmScope(db,actor,"inbox"),marketing=await marketingSourceReadScope(db,actor,"inbox"),followups=await followupSourceReadScope(db,actor,"inbox"),workforce=await workforceSourceReadScope(db,actor,"inbox"),benefits=await benefitsScope(db,actor),work=await workSourceReadScope(db,actor,"inbox");
            // The inbox candidates CTE/union/tail is rendered by the native
            // Collaboration owner (inbox_candidates_* kinds); this adapter
            // passes only the finance clock and ordered scope predicates
            // plus binds, in the original order.
            const scopes:NotificationScope[]=[scope,commerce,payroll,basePeople,count,procurement,transfer,projects,quality,learning,assets,landedCost,manufacturing,talent,legal,crm,marketing,followups,workforce,benefits,work];return { results: (await notificationChunkedRead<Candidate>(async(predicate,args)=>(await nativeOwnerReadAll<Candidate>(db,actor.companyId,`inbox_candidates_${view==='all'?'all':'unread'}${category?'_category':''}${search?'_search':''}${cursor?'_cursor':''}`,args,{ctePrefix:scope.clock,runtimePredicate:predicate})).results,scopes,[JSON.stringify(native),actor.companyId,actor.userId],[...(category ? [category] : []),...(search ? [search] : []),...(cursor ? [cursor.at, cursor.id] : [])],'inbox-desc')).map(row=>nativeItems.has(row.id)?{...row,native_field_item:nativeItems.get(row.id)}:row) };
        } });
}
/** The original candidate resolver runs before this final page projection.
 * Do not perform a destination query from its per-candidate staff resolver. */
async function projectInitialCountInbox(db:SqlDatabase,actor:WorkContext,items:InboxItem[]){
 const ids=[...new Set(items.filter(item=>item.sourceType==='stock_count'&&item.href!==`/services/field-service/settings/initial-stock/${encodeURIComponent(item.sourceId)}`).map(item=>item.sourceId))];
 if(!ids.length)return items;
 const destinations=await initialPhysicalStockCountDestinations(db,actor,ids);
 return items.map(item=>{const href=item.sourceType==='stock_count'&&Object.hasOwn(destinations,item.sourceId)?destinations[item.sourceId]:undefined;return href?{...item,href,...(item.source?{source:{...item.source,href}}:{})}:item;});
}
export function publishInboxEvent(db: SqlDatabase, input: InboxEventInput) { return exposed(() => application(db).publishInboxEvent(input)); }
export function inboxPage(db: SqlDatabase, actor: WorkContext, query: {
    view?: string;
    category?: string;
    search?: string;
    cursor?: string;
    limit?: number;
}) { return exposed(async () => {const page=await application(db).inboxPage(actor,query);return {...page,items:await projectInitialCountInbox(db,actor,page.items)};}); }
/** Native-only summary read. The owner /inbox/summary projection replaces the
 * TS page-loop aggregation; there is no TS read fallback. Missing native
 * transport fails closed (503) inside the owner transport. */
async function nativeInboxDelivery(db:SqlDatabase,actor:WorkContext,id:string){
    const row=await (await nativeInboxStatements(db,actor.companyId).deliveryNativeOwned(actor.companyId,id,actor.userId)).first<{source_type:string;native_owned:number}>();
        return row?.native_owned===1;
}
export function changeInboxState(db: SqlDatabase, actor: WorkContext, id: string, state: {read?:boolean;archived?:boolean},key?:string) {
    return exposed(async()=>{
        if(await nativeInboxDelivery(db,actor,id))return nativeFieldInboxState(actor,id,JSON.stringify(state),key??'');
        return application(db).changeInboxState(actor,id,state);
    });
}
/** The old Staff URL is a transport consumer of the same native command. Other
 * owner notices keep their existing scalar read acknowledgement semantics. */
export function markStaffNotificationRead(db:SqlDatabase,actor:WorkContext,id:string,key:string,now=Date.now()){
    return exposed(async()=>{
        if(await nativeInboxDelivery(db,actor,id))return nativeFieldInboxState(actor,id,'{"read":true}',key);
        return await exec(nativeInboxStatements(db, actor.companyId).staffNotificationRead([now,id,actor.companyId,actor.userId]));
    });
}
function drainInboxNotices(db: SqlDatabase) { return exposed(() => application(db).drainInboxNotices()); }
function inboxOperationalMetrics(db: SqlDatabase, failedScope?: InboxFailedScope, now = Date.now()) {
    return exposed(() => application(db, failedScope).inboxOperationalMetrics(now, failedScope));
}
export function sendNotice(database: TransactionalSqlDatabase, actor: WorkContext, raw: unknown, key: string) { return exposed(() => createInboxNoticeApplication({ execute: (actor, input, key) => database.transaction(db => application(db).sendPreparedNotice(actor, input, key)) }).sendNotice(actor, raw, key)); }
