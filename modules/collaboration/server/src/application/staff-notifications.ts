import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { sourceRecordLabel } from "@erpx/records-ui/lib/source-record";
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { staffNotificationSourceTypes, type StaffNotification,type StaffNotificationCandidate } from '@erpx/collaboration-server/domain/staff-notifications';
import type { ListPage } from '@erpx/work-projection-server/public/list-page';
type Tail<A extends unknown[]> = A extends [
    unknown,
    ...infer Rest
] ? Rest : never;
export interface StaffNotificationPorts {
    handbookNotificationTarget(actor:WorkContext,id:string):Promise<{href:string;version:number}>;
    financeNotificationTarget(actor:WorkContext,kind:"invoice"|"journal",id:string):Promise<{href:string;version:number}>;
    repository: {
        notificationRows(companyId: string, userId: string): Promise<{
            results: StaffNotificationCandidate[];
        }>;
        activityLead(actor: WorkContext, record_id: string): Promise<{
            lead_id: string;
        } | null>;
    };
    page(actor: WorkContext, query: {
        view?: string;
        cursor?: string;
    }): Promise<ListPage<Omit<StaffNotification, 'href'> & {
        page_key: string;
    }>>;
    organizationChangeNotificationTarget(...args: Tail<Parameters<typeof import("@erpx/organization-server/public/organization-work").organizationChangeNotificationTarget>>): ReturnType<typeof import("@erpx/organization-server/public/organization-work").organizationChangeNotificationTarget>;
    companyBusinessAcceptanceWork(...args: Tail<Parameters<typeof import("@erpx/finance-server/public/company-business-acceptance").companyBusinessAcceptanceWork>>): ReturnType<typeof import("@erpx/finance-server/public/company-business-acceptance").companyBusinessAcceptanceWork>;
    customerIdentityDetail(...args: Parameters<typeof import("@erpx/customer-authority-server/public/customer-identity-changes").customerIdentityDetail>): ReturnType<typeof import("@erpx/customer-authority-server/public/customer-identity-changes").customerIdentityDetail>;
    customerDuplicateDetail(...args: Parameters<typeof import("@erpx/customer-authority-server/public/customer-duplicates").customerDuplicateDetail>): ReturnType<typeof import("@erpx/customer-authority-server/public/customer-duplicates").customerDuplicateDetail>;
    customerAccessBinding(...args: Parameters<typeof import("@erpx/customer-authority-server/public/customer-access").customerAccessBinding>): ReturnType<typeof import("@erpx/customer-authority-server/public/customer-access").customerAccessBinding>;
    getSupportAlert(...args: Parameters<typeof import("@erpx/support-server/public/support-sla-alerts").getSupportAlert>): ReturnType<typeof import("@erpx/support-server/public/support-sla-alerts").getSupportAlert>;
    getSupportIncident(...args: Parameters<typeof import("@erpx/support-server/public/support-incident-read").getSupportIncident>): ReturnType<typeof import("@erpx/support-server/public/support-incident-read").getSupportIncident>;
    getSupportPolicy(...args: Parameters<typeof import("@erpx/support-server/public/support-sla").getSupportPolicy>): ReturnType<typeof import("@erpx/support-server/public/support-sla").getSupportPolicy>;
    getSupportTicket(...args: Parameters<typeof import("@erpx/support-server/public/support").getSupportTicket>): ReturnType<typeof import("@erpx/support-server/public/support").getSupportTicket>;
    nativeFieldNotificationTarget?(actor:WorkContext,kind:"operations"|"collaboration",id:string):Promise<{href:string}|undefined>;
    operationsExceptionDetail(...args: Parameters<typeof import("@erpx/operations-server/public/operations-exceptions").operationsExceptionDetail>): ReturnType<typeof import("@erpx/operations-server/public/operations-exceptions").operationsExceptionDetail>;
    supportSessionDetail(actor: WorkContext, id: string): Promise<unknown>;
    canReadAccessReviewAlert(...args: Tail<Parameters<typeof import("@erpx/identity-access-server/public/iam-access-review-alerts").canReadAccessReviewAlert>>): ReturnType<typeof import("@erpx/identity-access-server/public/iam-access-review-alerts").canReadAccessReviewAlert>;
    payrollCorrectionAlertTarget(...args: Tail<Parameters<typeof import("@erpx/people-payroll-server/public/people-payroll").payrollCorrectionAlertTarget>>): ReturnType<typeof import("@erpx/people-payroll-server/public/people-payroll").payrollCorrectionAlertTarget>;
    payrollAdvanceAlertTarget(...args: Tail<Parameters<typeof import("@erpx/people-payroll-server/public/people-payroll").payrollAdvanceAlertTarget>>): ReturnType<typeof import("@erpx/people-payroll-server/public/people-payroll").payrollAdvanceAlertTarget>;
    getTask(...args: Tail<Parameters<typeof import("@erpx/operations-server/public/staff-task-read").getTask>>): ReturnType<typeof import("@erpx/operations-server/public/staff-task-read").getTask>;
    maintenanceDetail(...args: Parameters<typeof import("@erpx/maintenance-server/adapters/work").maintenanceDetail>): ReturnType<typeof import("@erpx/maintenance-server/adapters/work").maintenanceDetail>;
    preventivePlanDetail(...args: Parameters<typeof import("../../../../maintenance/server/src/adapters/native-preventive-read").preventivePlanDetail>): ReturnType<typeof import("../../../../maintenance/server/src/adapters/native-preventive-read").preventivePlanDetail>;
    projectHandoffTarget(...args: Tail<Parameters<typeof import("@erpx/projects-server/public/project-structure").projectHandoffTarget>>): ReturnType<typeof import("@erpx/projects-server/public/project-structure").projectHandoffTarget>;
    fieldServiceDetail(actor:WorkContext,id:string):Promise<unknown>;
    getOrder(...args: Parameters<typeof import("@erpx/commerce-server/public/commerce").getOrder>): ReturnType<typeof import("@erpx/commerce-server/public/commerce").getOrder>;
    collaborationActionDetail(...args: Parameters<typeof import("@erpx/collaboration-server/public/collaboration-work").collaborationActionDetail>): ReturnType<typeof import("@erpx/collaboration-server/public/collaboration-work").collaborationActionDetail>;
    learningAssignmentDetail(...args: Parameters<typeof import("@erpx/platform-workplace/lib/native-learning").nativeLearningDetailPage>): ReturnType<typeof import("@erpx/platform-workplace/lib/native-learning").nativeLearningDetailPage>;
    benefitDetail(...args: Parameters<typeof import("@erpx/benefits-ui/public/native-benefits-workspace-page").nativeBenefitDetail>): ReturnType<typeof import("@erpx/benefits-ui/public/native-benefits-workspace-page").nativeBenefitDetail>;
    talentDetail(...args: Parameters<typeof import("@erpx/talent-server/public/native-talent-detail-page").nativeTalentDetailPage>): ReturnType<typeof import("@erpx/talent-server/public/native-talent-detail-page").nativeTalentDetailPage>;
    marketingDetail(...args: Parameters<typeof import("@erpx/marketing-server/public/marketing").marketingDetail>): ReturnType<typeof import("@erpx/marketing-server/public/marketing").marketingDetail>;
    productionDetail(...args: Parameters<typeof import("@erpx/manufacturing-server/public/production").productionDetail>): ReturnType<typeof import("@erpx/manufacturing-server/public/production").productionDetail>;
    getCRMLead(...args: Parameters<typeof import("@erpx/crm-server/public/crm").getCRMLead>): ReturnType<typeof import("@erpx/crm-server/public/crm").getCRMLead>;
    getLandedCost(...args: Parameters<typeof import("@erpx/inventory-server/public/inventory-landed-costs").getLandedCost>): ReturnType<typeof import("@erpx/inventory-server/public/inventory-landed-costs").getLandedCost>;
    getCount(actor:WorkContext,id:string):Promise<unknown>;
    getCustomerFollowup(...args: Parameters<typeof import("@erpx/sales-server/public/customer-followups").getCustomerFollowup>): ReturnType<typeof import("@erpx/sales-server/public/customer-followups").getCustomerFollowup>;
    getSupplierBill(...args: Parameters<typeof import("@erpx/procurement-server/public/supplier-bill-matching").getSupplierBill>): ReturnType<typeof import("@erpx/procurement-server/public/supplier-bill-matching").getSupplierBill>;
    getRfq(...args: Parameters<typeof import("@erpx/procurement-server/public/procurement-rfqs").getRfq>): ReturnType<typeof import("@erpx/procurement-server/public/procurement-rfqs").getRfq>;
    getSupplierPromiseOrder(...args: Parameters<typeof import("@erpx/procurement-server/public/supplier-promises").getSupplierPromiseOrder>): ReturnType<typeof import("@erpx/procurement-server/public/supplier-promises").getSupplierPromiseOrder>;
    getTransit(...args: Parameters<typeof import("@erpx/inventory-server/public/inventory-transit").getTransit>): ReturnType<typeof import("@erpx/inventory-server/public/inventory-transit").getTransit>;
    getQualityHold(...args: Parameters<typeof import("@erpx/quality-server/public/quality").getQualityHold>): ReturnType<typeof import("@erpx/quality-server/public/quality").getQualityHold>;
    getQualityAlert(...args: Parameters<typeof import("@erpx/quality-server/public/quality-alerts").getQualityAlert>): ReturnType<typeof import("@erpx/quality-server/public/quality-alerts").getQualityAlert>;
    getSupplierBatch(...args: Parameters<typeof import("@erpx/procurement-server/public/supplier-payments").getSupplierBatch>): ReturnType<typeof import("@erpx/procurement-server/public/supplier-payments").getSupplierBatch>;
    getRefund(...args: Parameters<typeof import("@erpx/finance-server/public/refunds").getRefund>): ReturnType<typeof import("@erpx/finance-server/public/refunds").getRefund>;
    access(...args: Tail<Parameters<typeof import("@erpx/legal-server/public/legal/access").access>>): ReturnType<typeof import("@erpx/legal-server/public/legal/access").access>;
    retirementWork(...args: Tail<Parameters<typeof import("@erpx/people-payroll-server/public/retirement-clearance").retirementWork>>): ReturnType<typeof import("@erpx/people-payroll-server/public/retirement-clearance").retirementWork>;
    rosterNotificationLink(...args: Tail<Parameters<typeof import("@erpx/people-payroll-server/public/people-roster").rosterNotificationLink>>): ReturnType<typeof import("@erpx/people-payroll-server/public/people-roster").rosterNotificationLink>;
    rosterData(...args: Tail<Parameters<typeof import("@erpx/people-payroll-server/public/people-roster").rosterData>>): ReturnType<typeof import("@erpx/people-payroll-server/public/people-roster").rosterData>;
    getOvertime(...args: Parameters<typeof import("@erpx/people-payroll-server/public/overtime-read").getOvertime>): ReturnType<typeof import("@erpx/people-payroll-server/public/overtime-read").getOvertime>;
    getLeave(...args: Parameters<typeof import("@erpx/people-payroll-server/public/leave-read").getLeave>): ReturnType<typeof import("@erpx/people-payroll-server/public/leave-read").getLeave>;
    getExpense(...args: Parameters<typeof import("@erpx/people-payroll-server/public/expense-read").getExpense>): ReturnType<typeof import("@erpx/people-payroll-server/public/expense-read").getExpense>;
    getEmployeeRequest(actor: WorkContext, id: string): Promise<{kind: string; version: number}>;
    readablePost(...args: Tail<Parameters<typeof import("@erpx/collaboration-server/public/social-source").readablePost>>): ReturnType<typeof import("@erpx/collaboration-server/public/social-source").readablePost>;
}
export function createStaffNotificationApplication(ports: StaffNotificationPorts) {
    const r = ports.repository;
    function hasStaffNotificationResolver(type: string) { return (staffNotificationSourceTypes as readonly string[]).includes(type); }
    async function listStaffNotifications(actor: WorkContext) {
        const rows = (await r.notificationRows(actor.companyId, actor.userId)).results;
        return visibleNotifications(actor, rows);
    }
    async function visibleNotifications(actor: WorkContext, rows: StaffNotificationCandidate[]) {
        // A denied source disappears from this projection; it must not interrupt
        // the whole Inbox page. Owner readers still enforce the current authority.
        actor = { ...actor, pageRequest: undefined };
        let retirement: ReturnType<StaffNotificationPorts["retirementWork"]> | undefined;
        const visible: StaffNotification[] = [];
        for (const row of rows) {
            if(row.native_target){const {native_target,...notification}=row;visible.push({...notification,href:native_target.href});continue;}
            try {
                if(row.record_type==='handbook'||row.record_type==='handbook_article'){
                    const target=await ports.handbookNotificationTarget(actor,row.record_id);visible.push({...row,href:target.href,source:{kind:'handbook_article',id:row.record_id,version:target.version,href:target.href,label:sourceRecordLabel('handbook_article')}});continue;
                }
                if(row.record_type==="invoice"||row.record_type==="journal"){
                    const target=await ports.financeNotificationTarget(actor,row.record_type,row.record_id);
                    visible.push({...row,href:target.href,source:{kind:row.record_type,id:row.record_id,version:target.version,href:target.href,label:sourceRecordLabel(row.record_type)}});continue;
                }
                if (row.record_type === "organization_change") {
                    const href = await ports.organizationChangeNotificationTarget(actor, row.record_id);
                    if (href)
                        visible.push({ ...row, href });
                    continue;
                }
                if (row.record_type === "company_business_acceptance") {
                    const item = (await ports.companyBusinessAcceptanceWork(actor)).find(work => work.id === row.record_id);
                    if (item)
                        visible.push({ ...row, href: item.href });
                    continue;
                }
                if (row.record_type === "customer_identity") {
                    await ports.customerIdentityDetail(actor, row.record_id);
                    visible.push({ ...row, href: `/customer-identity/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "customer_duplicate") {
                    await ports.customerDuplicateDetail(actor, row.record_id);
                    visible.push({ ...row, href: `/customer-duplicates/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "customer_access") {
                    await ports.customerAccessBinding(actor, row.record_id);
                    visible.push({ ...row, href: `/customer-access/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "support_sla_alert") {
                    await ports.getSupportAlert(actor, row.record_id);
                    visible.push({ ...row, href: "/support/sla" });
                    continue;
                }
                if (row.record_type === "support_incident") {
                    await ports.getSupportIncident(actor, row.record_id);
                    visible.push({ ...row, href: `/support/incidents/${row.record_id}` });
                    continue;
                }
                if (row.record_type === "support_policy") {
                    await ports.getSupportPolicy(actor, row.record_id);
                    visible.push({ ...row, href: "/support/sla" });
                    continue;
                }
                if (row.record_type === "support_ticket") {
                    await ports.getSupportTicket(actor, row.record_id);
                    visible.push({ ...row, href: `/support/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "operational_exception") {
                    const native=await ports.nativeFieldNotificationTarget?.(actor,"operations",row.record_id);
                    if(native){visible.push({...row,href:native.href});continue;}
                    await ports.operationsExceptionDetail(actor, row.record_id);
                    visible.push({ ...row, href: `/operations/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "support_session") {
                    await ports.supportSessionDetail(actor, row.record_id);
                    visible.push({ ...row, href: `/support/sessions/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "iam_access_review") {
                    if (await ports.canReadAccessReviewAlert(actor.companyId, actor.userId, row.record_id))
                        visible.push({ ...row, href: `/people/settings?section=reviews#${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "payroll_correction") {
                    const runId = await ports.payrollCorrectionAlertTarget(actor.companyId, actor.userId, row.record_id);
                    if (runId)
                        visible.push({ ...row, href: `/people/payroll/runs/${encodeURIComponent(runId)}#correction-${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "payroll_advance") {
                    const advanceId = await ports.payrollAdvanceAlertTarget(actor.companyId, actor.userId, row.record_id);
                    if (advanceId)
                        visible.push({ ...row, href: `/people/payroll/advances#payroll-advance-${encodeURIComponent(advanceId)}` });
                    continue;
                }
                if (row.record_type === "staff_task_alert") {
                    await ports.getTask(actor, row.record_id);
                    visible.push({ ...row, href: `/staff-tasks/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "maintenance_work") {
                    await ports.maintenanceDetail(actor, row.record_id);
                    visible.push({ ...row, href: `/maintenance/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "maintenance_plan") {
                    await ports.preventivePlanDetail(actor, row.record_id);
                    visible.push({ ...row, href: `/maintenance/plans/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "project_handoff") {
                    visible.push({ ...row, href: await ports.projectHandoffTarget(actor, row.record_id) });
                    continue;
                }
                if (row.record_type === "field_service_order") {
                    await ports.fieldServiceDetail(actor, row.record_id);
                    visible.push({ ...row, href: `/field-service/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "commerce_order") {
                    await ports.getOrder(actor, row.record_id);
                    visible.push({ ...row, href: `/commerce/orders/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "collaboration_action") {
                    const native=await ports.nativeFieldNotificationTarget?.(actor,"collaboration",row.record_id);
                    if(native){visible.push({...row,href:native.href});continue;}
                    await ports.collaborationActionDetail(actor, row.record_id);
                    visible.push({ ...row, href: "/collaboration" });
                    continue;
                }
                if (row.record_type === "learning_assignment") {
                    await ports.learningAssignmentDetail(actor, row.record_id);
                    visible.push({ ...row, href: `/learning/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "benefit_election") {
                    await ports.benefitDetail(actor, row.record_id);
                    visible.push({ ...row, href: `/benefits/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "talent_application") {
                    await ports.talentDetail(actor, row.record_id);
                    visible.push({ ...row, href: `/talent/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "marketing_candidate") {
                    await ports.marketingDetail(actor, row.record_id);
                    visible.push({ ...row, href: `/marketing/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "manufacturing_order") {
                    await ports.productionDetail(actor, row.record_id);
                    visible.push({ ...row, href: `/manufacturing/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "crm_lead") {
                    await ports.getCRMLead(actor, row.record_id);
                    visible.push({ ...row, href: `/crm/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "crm_activity") {
                    const record = await r.activityLead(actor, row.record_id);
                    if (record) {
                        await ports.getCRMLead(actor, record.lead_id);
                        visible.push({ ...row, href: `/crm/${encodeURIComponent(record.lead_id)}#crm-activities` });
                    }
                    continue;
                }
                if (row.record_type === "landed_cost") {
                    const record = await ports.getLandedCost(actor, row.record_id);
                    visible.push({ ...row, href: `/commerce/orders/${encodeURIComponent(String(record.order_id))}#landed-costs` });
                    continue;
                }
                if (row.record_type === "stock_count") {
                    await ports.getCount(actor, row.record_id);
                    visible.push({ ...row, href: `/stock-counts/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "customer_followup") {
                    await ports.getCustomerFollowup(actor, row.record_id);
                    visible.push({ ...row, href: `/customer-followups/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "supplier_bill") {
                    await ports.getSupplierBill(actor, row.record_id);
                    visible.push({ ...row, href: `/supplier-bills/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "procurement_rfq") {
                    await ports.getRfq(actor, row.record_id);
                    visible.push({ ...row, href: `/procurement-rfqs/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "supplier_promise") {
                    await ports.getSupplierPromiseOrder(actor, row.record_id);
                    visible.push({ ...row, href: `/commerce/orders/${encodeURIComponent(row.record_id)}#supplier-promises` });
                    continue;
                }
                if (row.record_type === "inventory_transit") {
                    await ports.getTransit(actor, row.record_id);
                    visible.push({ ...row, href: `/stock-transit/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "quality_hold") {
                    await ports.getQualityHold(actor, row.record_id);
                    visible.push({ ...row, href: `/quality/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "quality_alert") {
                    const alert = await ports.getQualityAlert(actor, row.record_id);
                    const href = `/quality/${encodeURIComponent(alert.hold_id)}`;
                    visible.push({ ...row, href, source: { kind: "quality_hold", id: alert.hold_id, href, label: sourceRecordLabel("quality_hold") } });
                    continue;
                }
                if (row.record_type === "supplier_batch") {
                    await ports.getSupplierBatch(actor, row.record_id);
                    visible.push({ ...row, href: `/finance/supplier-batches/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "refund") {
                    await ports.getRefund(actor, row.record_id);
                    visible.push({ ...row, href: `/finance/refunds/${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "legal") {
                    await ports.access(actor, row.record_id);
                    visible.push({ ...row, href: `/legal?record=${encodeURIComponent(row.record_id)}` });
                    continue;
                }
                if (row.record_type === "retirement_clearance") {
                    const task = (await (retirement ??= ports.retirementWork(actor))).find(t => t.id === row.record_id);
                    if (task)
                        visible.push({ ...row, href: task.href });
                    continue;
                }
                if (["roster_week", "roster_request"].includes(row.record_type)) {
                    visible.push({ ...row, href: await ports.rosterNotificationLink(actor, row.record_type, row.record_id) });
                    continue;
                }
                if (row.record_type === "roster_coverage") {
                    const match = row.record_id.match(/^(.*):(\d{4}-\d{2}-\d{2}):([^:]+)$/);
                    if (match) {
                        const data = await ports.rosterData(actor, { department: match[1], week: match[2] });
                        if (data.canManage && data.coverageGaps.some(g => g.week_start === match[2] && g.person_id === match[3]))
                            visible.push({ ...row, href: `/people/roster?department=${encodeURIComponent(match[1])}&week=${match[2]}` });
                    }
                    continue;
                }
                if (row.record_type === "overtime") {
                    await ports.getOvertime(actor, row.record_id);
                    visible.push({ ...row, href: `/overtime/${row.record_id}` });
                    continue;
                }
                let sourceKind = row.record_type, sourceVersion: number | undefined;
                if (["leave", "leave_cancellation"].includes(row.record_type)) {
                    const record = await ports.getLeave(actor.holdingId, row.record_id, actor);
                    sourceKind = "leave";
                    sourceVersion = record.version;
                }
                else if (row.record_type === "expense") {
                    const record = await ports.getExpense(actor, row.record_id);
                    sourceVersion = Number(record.version);
                }
                else if (row.record_type === "request") {
                    const record = await ports.getEmployeeRequest(actor, row.record_id);
                    sourceKind = `${record.kind}_request`;
                    sourceVersion = record.version;
                }
                else if (row.record_type === "task") {
                    const record = await ports.getTask(actor, row.record_id);
                    sourceKind = "staff_task";
                    sourceVersion = record.version;
                }
                else if (row.record_type === "post") {
                    const record = await ports.readablePost(actor, row.record_id);
                    sourceVersion = record.version;
                }
                else
                    continue;
                const href = row.record_type === "request" ? `/requests/${row.record_id}` : row.record_type === "post" ? `/posts/${row.record_id}` :
                    ["leave", "leave_cancellation"].includes(row.record_type)
                        ? `/tasks/people_payroll/${row.record_id}`
                        : row.record_type === "expense"
                            ? `/expenses/${row.record_id}`
                            : `/staff-tasks/${row.record_id}`;
                visible.push({ ...row, href, source: { kind: sourceKind, id: row.record_id, version: sourceVersion, href, label: sourceRecordLabel(sourceKind) } });
            }
            catch (error) {
                if (!(error instanceof BusinessRuleError) || ![403, 404].includes(error.status))
                    throw error;
            }
        }
        return visible.map(row => ({ ...row, source: row.source ?? { kind: row.record_type === "task" ? "staff_task" : row.record_type, id: row.record_id, href: row.href,
                label: sourceRecordLabel(row.record_type === "task" ? "staff_task" : row.record_type) } }));
    }
    async function notificationsPage(actor: WorkContext, query: {
        view?: string;
        cursor?: string;
    }) {
        const page = await ports.page(actor, query);
        return { ...page, items: await visibleNotifications(actor, page.items) };
    }
    return { hasStaffNotificationResolver, listStaffNotifications, visibleNotifications, notificationsPage };
}
