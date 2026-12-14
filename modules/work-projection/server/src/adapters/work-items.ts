import { cachedWorkSnapshot } from "./work-cache";
import { measureReads } from "@erpx/platform-runtime-server/public/runtime/read-metrics";
import { withPolicyReadSnapshot } from "@erpx/identity-access-server/public/iam-read-snapshot";
import { enrichFlowWork } from "@erpx/workflow-server/public/flow-work";
import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { getDomainWork } from "@erpx/work-projection-server/adapters/domain-work";
import { getWork } from "@erpx/work-projection-server/public/work";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { createWorkSnapshot, type WorkSnapshotPorts } from "../application/work-items";
import { mergeWorkItems, type WorkSnapshot } from "@erpx/work-projection-server/domain/work-items";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { headers } from "next/headers";
import type { WorkItem } from "@erpx/work-projection-ui/lib/work-item";
export { mergeWorkItems };
export type { WorkSnapshot };
type NativeCrmWorkConfiguration = Readonly<{ privateBaseUrl: string; timeoutMs: number }>;
const nativeCrmWorkReservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
function nativeCrmWorkConfiguration(): NativeCrmWorkConfiguration {
    const raw = process.env.ERPX_NATIVE_CRM_WORK_CONFIG;
    if (raw === undefined) throw new ApiError(503, "NATIVE_CRM_WORK_UNAVAILABLE", "The native CRM work service is unavailable.");
    let value: NativeCrmWorkConfiguration;
    try { value = JSON.parse(raw) as NativeCrmWorkConfiguration; } catch { throw new ApiError(503, "NATIVE_CRM_WORK_CONFIGURATION_INVALID", "CRM work transport is misconfigured."); }
    let base: URL;
    try { base = new URL(value.privateBaseUrl); } catch { throw new ApiError(503, "NATIVE_CRM_WORK_CONFIGURATION_INVALID", "CRM work transport is misconfigured."); }
    const port = Number(base.port);
    if (base.protocol !== "http:" || !["127.0.0.1", "[::1]"].includes(base.hostname) || !base.port || nativeCrmWorkReservedPorts.has(port) || (port >= 3200 && port <= 3299) || base.username || base.password || value.privateBaseUrl !== base.origin || !Number.isInteger(value.timeoutMs) || value.timeoutMs < 250 || value.timeoutMs > 30_000)
        throw new ApiError(503, "NATIVE_CRM_WORK_CONFIGURATION_INVALID", "CRM work transport is misconfigured.");
    return value;
}
const crmWorkRecord = (value: unknown): value is Record<string, unknown> => value !== null && typeof value === "object" && !Array.isArray(value);
const crmWorkText = (value: unknown, max = 4096): value is string => typeof value === "string" && new TextEncoder().encode(value).length <= max;
const crmWorkIdentifier = (value: unknown): value is string => crmWorkText(value, 200) && value.length > 0;
const crmWorkInteger = (value: unknown, min = 0): value is number => typeof value === "number" && Number.isSafeInteger(value) && value >= min;
const CRM_WORK_KEYS = ["id", "type", "title", "detail", "href", "status", "updatedAt", "queue", "responsibleQueue", "nextAction", "dueAt", "blocker", "relationships"] as const;
function crmWorkItem(value: unknown): value is WorkItem {
    if (!crmWorkRecord(value)) return false;
    if (Object.keys(value).some(key => !(CRM_WORK_KEYS as readonly string[]).includes(key) && key !== "canAct" && key !== "actionKind")) return false;
    return CRM_WORK_KEYS.every(key => Object.hasOwn(value, key)) &&
        crmWorkIdentifier(value.id) &&
        (value.type === "crm_lead" || value.type === "crm_activity") &&
        crmWorkText(value.title) && value.title.length > 0 &&
        crmWorkText(value.detail, 8192) &&
        crmWorkText(value.href) && value.href.length > 0 &&
        crmWorkText(value.status, 120) && value.status.length > 0 &&
        crmWorkInteger(value.updatedAt) &&
        ["todo", "waiting", "completed"].includes(String(value.queue)) &&
        crmWorkText(value.responsibleQueue) && value.responsibleQueue.length > 0 &&
        crmWorkText(value.nextAction) && value.nextAction.length > 0 &&
        crmWorkInteger(value.dueAt, Number.MIN_SAFE_INTEGER) &&
        (value.blocker === null || crmWorkText(value.blocker)) &&
        Array.isArray(value.relationships) && value.relationships.length <= 8 &&
        value.relationships.every(relationship => ["requested", "assigned", "approval", "team"].includes(String(relationship))) &&
        (value.canAct === undefined || typeof value.canAct === "boolean") &&
        (value.actionKind === undefined || ["work", "approval", "override"].includes(String(value.actionKind)));
}
function crmWorkItems(value: unknown): WorkItem[] {
    if (!Array.isArray(value) || value.length > 5000 || !value.every(crmWorkItem))
        throw new ApiError(503, "NATIVE_CRM_WORK_RESPONSE_INVALID", "The native CRM work reply is invalid.");
    return value;
}
/** Next throws synchronously outside a request scope, so `.catch` alone
 * never runs; read inside try/catch and treat absence as no headers. */
async function incomingHeaders(): Promise<Awaited<ReturnType<typeof headers>> | null> {
  try { return await headers(); } catch { return null; }
}
async function nativeCrmWork(actor: WorkContext): Promise<WorkItem[]> {
    const config = nativeCrmWorkConfiguration();
    if (!actor.holdingSlug) throw new ApiError(503, "NATIVE_CRM_WORK_UNAVAILABLE", "The native CRM work service is unavailable.");
    const incoming = (await incomingHeaders()) ?? new Headers();
    const host = incoming.get("host");
    if (!host) throw new ApiError(503, "NATIVE_CRM_WORK_UNAVAILABLE", "The native CRM work service is unavailable.");
    const sent = new Headers({ host, accept: "application/json", "cache-control": "no-cache" });
    const cookie = incoming.get("cookie");
    if (cookie) sent.set("cookie", cookie);
    sent.set("x-erpx-context-company", actor.companyId);
    sent.set("x-erpx-context-assignment", actor.assignmentId);
    if (actor.authority) {
        sent.set("x-erpx-context-revision", String(actor.authority.revision));
        sent.set("x-erpx-context-assignment-version", String(actor.authority.assignmentVersion));
    }
    if (actor.scope.kind !== "holding" && actor.scope.branchSlug) sent.set("x-erpx-workspace-branch", actor.scope.branchSlug);
    if (actor.scope.kind === "department") sent.set("x-erpx-workspace-department", actor.scope.departmentSlug);
    let response: Response;
    try {
        response = await fetch(`${config.privateBaseUrl}/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/crm/work`, { method: "GET", headers: sent, cache: "no-store", signal: AbortSignal.timeout(config.timeoutMs) });
    } catch { throw new ApiError(503, "NATIVE_CRM_WORK_UNAVAILABLE", "The native CRM work service is unavailable."); }
    const payload: unknown = await response.clone().json().catch(() => null);
    if (!response.ok) {
        const error = crmWorkRecord(payload) && crmWorkRecord(payload.error) ? payload.error : undefined;
        throw new ApiError(response.status, typeof error?.code === "string" && error.code ? error.code : "NATIVE_CRM_WORK_FAILED", typeof error?.message === "string" && error.message ? error.message : "The CRM work request failed.");
    }
    return crmWorkItems(payload);
}
function workSnapshotPorts(write: SqlDatabase): WorkSnapshotPorts {
    return {
        source: async (name, actor) => {
            switch (name) {
                case "financeExpansionWork": return (await import("@erpx/finance-server/public/finance-expansion-work")).financeExpansionWork(actor);
                case "legalWork": return (await import("@erpx/legal-server/public/legal/integrations")).legalWork(write, actor);
                case "organizationChangeWork": return (await import("@erpx/organization-server/public/organization-work")).organizationChangeWork(write, actor);
                case "companyBusinessAcceptanceWork": return (await import("@erpx/finance-server/public/company-business-acceptance")).companyBusinessAcceptanceWork(write, actor);
                case "posWork": return (await import("@erpx/pos-server/public/pos")).posWork(actor);
                case "crmWork": return nativeCrmWork(actor);
                case "supportAlertWork": return (await import("@erpx/support-server/public/support-sla-alerts")).supportAlertWork(actor);
                case "incidentWork": return (await import("@erpx/support-server/public/support-incidents")).incidentWork(actor);
                case "supportPolicyWork": return (await import("@erpx/support-server/public/support-sla")).supportPolicyWork(actor);
                case "supportWork": return (await import("@erpx/support-server/public/support")).supportWork(actor);
                case "maintenanceWork": return (await import("@erpx/maintenance-server/adapters/work")).maintenanceWork(actor);
                case "preventivePlanWork": return (await import("../../../../maintenance/server/src/adapters/native-preventive-read")).preventivePlanWork(actor);
                case "projectHandoffWork": return (await import("@erpx/projects-server/public/project-structure")).projectHandoffWork(actor);
                case "fieldServiceWork": return []; // Rust work_snapshot owns Field work; no TS fallback (see retired-source note below).
                case "collaborationActionWork": return (await import("@erpx/collaboration-server/public/collaboration-work")).collaborationActionWork(actor);
                case "learningWork": return (await import("@erpx/learning-server/public/learning")).nativeLearningWork(actor);
                case "benefitWork": return []; // Rust work_snapshot owns Benefit work; no TS fallback (see retired-source note below).
                case "talentWork": return []; // Rust work_snapshot owns Talent work; no TS fallback (see retired-source note below).
                case "marketingWork": return (await import("@erpx/marketing-server/public/marketing")).marketingWork(actor);
                case "manufacturingWork": return (await import("@erpx/manufacturing-server/public/production")).manufacturingWork(actor);
                case "customerAccessWork": return (await import("@erpx/customer-authority-server/public/customer-access")).customerAccessWork(actor);
                case "customerDuplicateWork": return (await import("@erpx/customer-authority-server/public/customer-duplicates")).customerDuplicateWork(actor);
                case "customerIdentityWork": return (await import("@erpx/customer-authority-server/public/customer-identity-changes")).customerIdentityWork(actor);
                case "customerFollowupWork": return (await import("@erpx/sales-server/public/customer-followup-work")).customerFollowupWork(write, actor);
                case "supplierBillWork": return (await import("@erpx/procurement-server/public/supplier-bill-matching")).supplierBillWork(actor);
                case "landedCostWork": return (await import("@erpx/inventory-server/public/inventory-landed-costs")).landedCostWork(actor);
                case "rfqWork": return (await import("@erpx/procurement-server/public/procurement-rfqs")).rfqWork(actor);
                case "supplierPromiseWork": return (await import("@erpx/procurement-server/public/supplier-promises")).supplierPromiseWork(actor);
                case "transitWork": return (await import("@erpx/inventory-server/public/inventory-transit")).transitWork(actor);
                case "qualityWork": return (await import("../../../../quality/ui/src/public/server")).nativeQualityWork(actor).then(result=>result.items);
                case "qualityAlertWork": return (await import("@erpx/quality-server/public/quality-alerts")).qualityAlertWork(actor);
                case "supplierBatchWork": return (await import("@erpx/procurement-server/public/supplier-payments")).supplierBatchWork(actor);
                case "refundWork": return (await import("@erpx/finance-server/public/refunds")).refundWork(actor);
                case "overtimeWork": return (await import("@erpx/people-payroll-server/public/overtime")).overtimeWork(actor);
                case "pmsWork": return (await import("../../../../pms/server/src/public/pms")).pmsWork(actor);
                case "employeeRequestWork": return (await import("@erpx/records-server/public/employee-requests")).employeeRequestWork(write, actor);
                case "departmentOverrideWork": return (await import("@erpx/organization-server/public/department-decisions")).departmentOverrideWork(actor);
                case "retirementWork": return (await import("@erpx/people-payroll-server/public/retirement-clearance")).retirementWork(write, actor);
                case "peopleLifecycleWork": return (await import("@erpx/people-payroll-server/public/people-lifecycle")).peopleLifecycleWork(write, actor);
                case "fieldFinancialWork": {
                    try {
                        const native=await (await import("@erpx/finance-server/public/native-field-work")).nativeFieldFinancialWork(actor);
                        if(!native)throw new ApiError(503,"NATIVE_FINANCIAL_WORK_UNAVAILABLE","The native Field financial Work source is unavailable.");
                        return native;
                    }catch(error){if(error instanceof ApiError&&error.status===403)return [];throw error;}
                }
                case "otherFlowWork": return (await import("@erpx/workflow-server/public/flow-work")).otherFlowWork(actor);
            }
            // Retired owner reads have no TypeScript source. The native
            // snapshot reports them as unavailable rather than falling back
            // to a retained reader.
            return [];
        }, domain: (actor, source) => getDomainWork(actor, source), leave: actor => getWork(actor.holdingId, actor), enrich: (actor, items) => enrichFlowWork(actor, items), enabledModules: async (actor) => (await import("@erpx/pms-server/public/feature-availability")).enabledProductionModules(write, actor.companyId), production: () => process.env.NODE_ENV === 'production', monotonic: () => performance.now(), performanceLog: () => process.env.ERPX_PERF_LOG === '1', errorStatus: error => error instanceof ApiError ? error.status : undefined, info: value => console.info(value), warn: (...values) => console.warn(...values), cached: (actor, load) => process.env.ERPX_NATIVE_FIELD_SERVICE_WORK_CONFIG !== undefined || process.env.ERPX_NATIVE_FINANCE_SERVICE_INVOICE_CONFIG !== undefined || actor.modules.includes('field_service') ? load() : cachedWorkSnapshot(actor, write, load)
    };
}
export async function readWorkSnapshot(actor: WorkContext): Promise<WorkSnapshot> { const { write } = await holdingResources(actor.holdingId); return createWorkSnapshot(workSnapshotPorts(write)).readWorkSnapshot(actor); }
export async function workSnapshot(actor: WorkContext): Promise<WorkSnapshot> { const { write } = await holdingResources(actor.holdingId); const load=async () => { const measured = await measureReads(() => withPolicyReadSnapshot(() => createWorkSnapshot(workSnapshotPorts(write)).readWorkSnapshot(actor))); if (process.env.ERPX_PERF_LOG === '1') console.info(JSON.stringify({ event: "work_snapshot", ...measured.metrics, items: measured.result.items.length })); return measured.result; }; return process.env.ERPX_NATIVE_FIELD_SERVICE_WORK_CONFIG === undefined && process.env.ERPX_NATIVE_FINANCE_SERVICE_INVOICE_CONFIG === undefined && !actor.modules.includes('field_service') ? cachedWorkSnapshot(actor,write,load) : load(); }
/* Native Work snapshot/unread availability is owned by the Rust work_snapshot routes; unused TS availability wrappers retired. */
