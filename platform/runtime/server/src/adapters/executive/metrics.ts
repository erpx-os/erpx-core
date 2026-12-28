import {workMetricHistoryAccess} from "@erpx/operations-server/public/record-purchases";
import {benefitMetricHistoryAccess} from "@erpx/benefits-server/public/record-purchases";
import {crmMetricHistoryAccess} from "@erpx/crm-server/public/metric-purchases";
import {marketingMetricHistoryAccess} from "@erpx/marketing-server/public/metric-purchases";
import {legalMetricHistoryAccess} from "@erpx/legal-server/public/metric-purchases";
import {talentMetricHistoryAccessFromNative} from "@erpx/talent-server/public/metric-purchases";
import {manufacturingMetricHistoryAccess} from "@erpx/manufacturing-server/public/metric-purchases";
import {assetMetricHistoryAccess} from "@erpx/assets-server/public/metric-purchases";
import { metricSourceSelection, type MetricSourceGroup, type MetricSourcePage } from '@erpx/platform-runtime-server/domain/executive/metric-sources';
import "server-only";
import { type Breakdown, type Filters, type MetricData, type MetricId } from "@erpx/platform-shared-ui/lib/executive/canvas";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { assertProductionModuleEnabled } from "@erpx/pms-server/public/feature-availability";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { runtimeEnv } from "../../public/runtime";
import { companyAuthority } from "@erpx/operations-server/public/staff-policy";
import { specs, metricCatalog as catalog, metricUnavailable as unavailable } from '@erpx/platform-runtime-server/domain/executive/metrics';
import { createExecutiveMetricApplication, type MetricSnapshot } from '@erpx/platform-runtime-server/application/executive/metrics';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { readExecutiveMetricProjection as owner0 } from '@erpx/billing-server/public/executive-metric-projections';
import { readExecutiveMetricProjection as owner1, financeMetricHistoryAccess } from '@erpx/finance-server/public/executive-metric-projections';
import { readExecutiveMetricProjection as owner2 } from '@erpx/commerce-server/public/executive-metric-projections';
import { readExecutiveMetricProjection as owner3 } from '@erpx/procurement-server/public/executive-metric-projections';
import { readExecutiveMetricProjection as owner4 } from '@erpx/people-payroll-server/public/executive-metric-projections';
import { readExecutiveMetricProjection as owner5 } from '@erpx/operations-server/public/executive-metric-projections';
import { readExecutiveMetricProjection as owner6 } from '@erpx/inventory-server/public/executive-metric-projections';
import { readExecutiveMetricProjection as owner7, posMetricHistoryAccess } from '@erpx/pos-server/public/executive-metric-projections';
import { readExecutiveMetricProjection as owner8, pmsMetricHistoryAccess } from '@erpx/pms-server/public/executive-metric-projections';
import { readExecutiveMetricProjection as owner9, projectMetricHistoryAccess } from '@erpx/projects-server/public/executive-metric-projections';
import { readExecutiveMetricProjection as owner10 } from '@erpx/collaboration-server/public/executive-metric-projections';
import { readExecutiveMetricProjection as owner11 } from '@erpx/customer-authority-server/public/executive-metric-projections';
import { nativeSupportRuntime } from "@erpx/support-server/public/command-runtime";
import { nativeSupportReadPlan } from "@erpx/support-server/public/native-support-read";
import { supportTicketSourceIdSets } from "@erpx/support-server/public/ticket-source-read-policy";
import { nativeMetricSources } from './native-reads';
import { readExecutiveMetricProjection as owner13 } from '@erpx/assets-server/public/executive-metric-projections';
import { readExecutiveMetricProjection as owner14 } from '@erpx/maintenance-server/public/executive-metric-projections';
import { readExecutiveMetricProjection as owner15 } from '@erpx/quality-server/public/executive-metric-projections';
import { readExecutiveMetricProjection as owner16 } from '@erpx/crm-server/public/executive-metric-projections';
import { readExecutiveMetricProjection as owner17 } from '@erpx/brand-server/public/executive-metric-projections';
import { readExecutiveMetricProjection as owner18 } from '@erpx/identity-access-server/public/executive-metric-projections';
import { readExecutiveMetricProjection as owner19 } from '@erpx/organization-server/public/executive-metric-projections';
import { readExecutiveMetricProjection as owner20 } from '@erpx/marketing-server/public/executive-metric-projections';
import { readExecutiveMetricProjection as owner21 } from '@erpx/manufacturing-server/public/executive-metric-projections';
import { readExecutiveMetricProjection as owner23 } from '@erpx/ecommerce-server/public/executive-metric-projections';
import { readExecutiveMetricProjection as owner24 } from '@erpx/benefits-server/public/executive-metric-projections';
import { readExecutiveMetricProjection as readLearningExecutiveMetric, learningMetricHistoryAccess } from '@erpx/learning-server/public/executive-metric-projections';
import { headers } from 'next/headers';
import { randomUUID } from 'node:crypto';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import { manufacturingPackageEnforcementMode, talentPackageEnforcementMode } from '@erpx/commercial-server/public/development-package-enforcement';
import { requireManufacturingPurchasedRead } from '@erpx/manufacturing-server/public/purchases';
import { hasModuleAccess } from '@erpx/platform-catalogue/module-access';
import { hasPermission } from '@erpx/identity-access-ui/lib/permissions';
import { nativeFieldExecutiveRequest, type NativeFieldExecutiveQuery } from '@erpx/platform-native-sdk/field-service-parts';
import { nativeHoldingConfiguration } from '@erpx/platform-native-sdk/holding-target';
import type { RawMetricRow } from '@erpx/platform-runtime-server/public/executive/metric-projection-contract';
import type { MetricSourceRow } from '@erpx/platform-runtime-server/domain/executive/metric-sources';
import { readExecutiveMetricProjection as owner28 } from '@erpx/agent-server/public/executive-metric-projections';
import { readExecutiveMetricProjection as owner29 } from '@erpx/legal-server/public/executive-metric-projections';
import { executiveBillingWatermarks } from '@erpx/billing-server/public/executive-metric-watermarks';
import { nativeWorkAll, WP_RD_WORK_CACHE_REVISIONS_FILTERED } from '@erpx/work-projection-server/public/native-work-plan';
/** Metric-source drilldown via the native Executive endpoint (Rust
 * `read_metric_sources`, mounted at `executive/metric-sources`): the former
 * `adapters/executive/metric-sources` facade contract is kept local — coded
 * native failures map back to their legacy ApiError status/message and the
 * page is rebuilt in the exact former shape and field order. */
const legacyMetricSourceErrors: Record<string, { status: number; message: string }> = {
    METRIC_GROUP_NOT_FOUND: { status: 404, message: 'The selected group is no longer in this report.' },
    METRIC_SOURCES_UNAVAILABLE: { status: 422, message: 'Sources are unavailable for this metric.' },
    METRIC_SOURCE_QUERY_INVALID: { status: 500, message: 'The metric source query could not be read.' },
    METRIC_SOURCE_LABEL_INVALID: { status: 500, message: 'The metric grouping could not be read.' },
};
async function readMetricSources(actor: WorkContext, metric: MetricId, owner: string, kind: string, values: unknown[], selection: MetricSourceGroup, raw: RawMetricRow[], description: string, reported?: string, breakdown?: string): Promise<MetricSourcePage> {
    let page: MetricSourcePage;
    try {
        page = await nativeMetricSources(actor, { metric, owner, kind, values, selection, raw, description, reported, breakdown });
    } catch (error) {
        const code = error instanceof Error ? error.message : undefined;
        const legacy = code ? legacyMetricSourceErrors[code] : undefined;
        if (code && legacy) throw new ApiError(legacy.status, code, legacy.message);
        throw error;
    }
    return {
        row: { name: selection.label, reported_total: reported, description },
        rows: page.rows.map(row => ({ id: row.id, facts: row.facts, owner_kind: row.owner_kind, owner_id: row.owner_id, owner_args: row.owner_args })),
        page: page.page,
        hasNext: page.hasNext,
    };
}
const supportMetricCapabilities = { "open-support-tickets": "support.tickets", "overdue-support-sla": "support.sla", "active-support-incidents": "support.incidents" } as const;
/** Support metric history via the native Support runtime purchase gate. */
export async function supportMetricHistoryAccess(db: SqlDatabase, actor: WorkContext) {
    const runtime = nativeSupportRuntime(actor, db);
    const entries = await Promise.all(Object.entries(supportMetricCapabilities).map(async ([id, capability]) => [id, (await runtime.purchase(capability)).history] as const));
    return Object.fromEntries(entries) as Record<keyof typeof supportMetricCapabilities, boolean>;
}
/** Support executive metric rows are planned by the native Support
 * `command-plan` route (`support_rd_exec_*_metric` kinds in
 * `native_support_read_sql.rs`); only scalar scope/source binds cross the
 * wire and the planned statement runs on the caller's open unit. */
export async function readSupportExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    await nativeSupportRuntime(a, sourceDb).requirePurchase(supportMetricCapabilities[id as keyof typeof supportMetricCapabilities]);
    const spec = specs[id], label = breakdown ?? '';
    const ticket = id === "open-support-tickets" || id === "overdue-support-sla";
    const overdue = id === "overdue-support-sla" ? 1 : 0;
    let plan: { values: readonly unknown[]; results: RawMetricRow[] };
    if (ticket) {
        const source = await supportTicketSourceIdSets(a, sourceDb, headers);
        plan = await nativeSupportReadPlan<RawMetricRow>("support_rd_exec_ticket_metric", [label, label, label, overdue, a.companyId, a.branchId, a.branchId, a.departmentId, a.departmentId, a.assignmentId, a.userId, a.role, JSON.stringify(source.posSale), JSON.stringify(source.asset), JSON.stringify(source.pmsRecord), overdue], sourceDb);
    } else {
        plan = await nativeSupportReadPlan<RawMetricRow>("support_rd_exec_incident_metric", [label, label, label, label, a.companyId, a.branchId, a.branchId, a.departmentId, a.departmentId, a.assignmentId, a.userId, a.role], sourceDb);
    }
    const { values, results: raw } = plan;
    return { raw, referenceAtOverride: null, source: (group, reported) => readMetricSources(a, id, "support", ticket ? "support_rd_exec_ticket_metric" : "support_rd_exec_incident_metric", [...values], group, raw, `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported), watermarks: async () => [] };
}
/**
 * Runtime-local successor of the retired Talent metric-projection +
 * `native-talent-exec` transports: metric rows over the mounted native
 * Talent evidence router (`router_for_holdings`). The axum owner runs
 * the enforced/open gate witnesses and the owner variant and returns
 * the rows plus the retired plan identity (`kind` and positional
 * `values`) the drilldown consumer forwards to the native
 * metric-sources endpoint unchanged. No statement is planned or
 * executed here; the drilldown closure keeps the retained
 * history-gate recheck on the caller unit. Missing configuration or
 * any failed configured request fails closed with the retained
 * `NATIVE_TALENT_READ_UNAVAILABLE` code.
 */
type TalentExecHolding = Readonly<{ origin: string; holdingSlug: string; holdingId: string }>;
type TalentExecConfiguration = Readonly<{
    privateBaseUrl: string;
    timeoutMs: number;
    holdings: readonly TalentExecHolding[];
}>;
const talentRecord = (value: unknown): value is Record<string, unknown> =>
    value !== null && typeof value === "object" && !Array.isArray(value);
const talentExecReserved = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const talentExecUnavailable = (): never => {
    throw new ApiError(503, "NATIVE_TALENT_READ_UNAVAILABLE", "The native Talent read service is unavailable.");
};
function talentExecConfiguration(actor: WorkContext): { config: TalentExecConfiguration; host: string } {
    const raw = process.env.ERPX_NATIVE_TALENT_READ_CONFIG;
    if (raw === undefined) return talentExecUnavailable();
    let value: unknown;
    try {
        value = JSON.parse(raw);
    } catch {
        return talentExecUnavailable();
    }
    if (!talentRecord(value) || typeof value.privateBaseUrl !== "string" || typeof value.timeoutMs !== "number" ||
        !Number.isSafeInteger(value.timeoutMs) || value.timeoutMs < 250 || value.timeoutMs > 30_000 ||
        !Array.isArray(value.holdings) || value.holdings.length < 1 || value.holdings.length > 64)
        return talentExecUnavailable();
    let base: URL;
    try {
        base = new URL(value.privateBaseUrl);
    } catch {
        return talentExecUnavailable();
    }
    const port = Number(base.port);
    if (
        base.protocol !== "http:" || !["127.0.0.1", "[::1]"].includes(base.hostname) || !base.port ||
        talentExecReserved.has(port) || (port >= 3200 && port <= 3299) || base.username || base.password ||
        value.privateBaseUrl !== base.origin
    )
        return talentExecUnavailable();
    const holdings: TalentExecHolding[] = [];
    const hosts = new Set<string>();
    for (const item of value.holdings) {
        if (!talentRecord(item) || typeof item.origin !== "string" || typeof item.holdingSlug !== "string" ||
            typeof item.holdingId !== "string")
            return talentExecUnavailable();
        let origin: URL;
        try {
            origin = new URL(item.origin);
        } catch {
            return talentExecUnavailable();
        }
        if (origin.protocol !== "https:" || item.origin !== origin.origin || origin.username || origin.password ||
            !/^[a-z0-9_-]{1,128}$/.test(item.holdingSlug) || hosts.has(origin.host))
            return talentExecUnavailable();
        hosts.add(origin.host);
        holdings.push({ origin: item.origin, holdingSlug: item.holdingSlug, holdingId: item.holdingId });
    }
    const holding = holdings.find(
        (item) => item.holdingSlug === actor.holdingSlug && item.holdingId === actor.holdingId,
    );
    if (!holding) return talentExecUnavailable();
    const host = new URL(holding.origin).host;
    if (!host) return talentExecUnavailable();
    return { config: { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs, holdings }, host };
}
async function talentExecPost(
    actor: WorkContext,
    path: string,
    body: Record<string, unknown>,
): Promise<Record<string, unknown>> {
    const { config, host } = talentExecConfiguration(actor);
    const holding = config.holdings.find(
        (item) => item.holdingSlug === actor.holdingSlug && item.holdingId === actor.holdingId,
    )!;
    const mode = await talentPackageEnforcementMode();
    const flag = (value: boolean) => (value ? "1" : "0");
    const headers: Record<string, string> = {
        host,
        origin: holding.origin,
        "content-type": "application/json",
        accept: "application/json",
        "cache-control": "no-cache",
        "idempotency-key": randomUUID(),
        "x-erpx-context-company": actor.companyId,
        "x-erpx-context-actor": actor.userId,
        "x-erpx-context-assignment": actor.assignmentId,
        "x-erpx-context-role": actor.role,
        "x-erpx-talent-enforcement": mode,
        "x-erpx-talent-module": flag(hasModuleAccess(actor.modules, "talent")),
        "x-erpx-records-read": flag(hasPermission(actor, "records.read")),
        "x-erpx-records-review": flag(hasPermission(actor, "records.review")),
    };
    if (actor.branchId) headers["x-erpx-context-branch"] = actor.branchId;
    if (actor.departmentId) headers["x-erpx-context-department"] = actor.departmentId;
    let response: Response;
    try {
        response = await nativeRequest(
            new URL(path, config.privateBaseUrl),
            { method: "POST", headers, body: JSON.stringify(body) },
            config.timeoutMs,
        );
    } catch {
        return talentExecUnavailable();
    }
    const payload = (await response.json().catch(() => null)) as
        | { data?: unknown; error?: { code?: string; message?: string } }
        | null;
    if (!response.ok)
        throw new ApiError(
            response.status,
            typeof payload?.error?.code === "string" && payload.error.code ? payload.error.code : "NATIVE_TALENT_READ_UNAVAILABLE",
            typeof payload?.error?.message === "string" && payload.error.message ? payload.error.message : "The native Talent read service is unavailable.",
        );
    const data = payload?.data;
    if (!talentRecord(data)) return talentExecUnavailable();
    return data;
}
/** Metric rows plus the retired plan identity (`kind` and positional
 * `values`) the retained drilldown consumer forwards unchanged. */
async function talentMetricRows(
    actor: WorkContext,
    input: Readonly<{ metric: string; breakdown: string; range?: { from: number; toExclusive: number } }>,
): Promise<{ rows: Record<string, unknown>[]; kind: string; values: unknown[] }> {
    const body: Record<string, unknown> = { breakdown: input.breakdown };
    if (input.range) {
        body.from = input.range.from;
        body.toExclusive = input.range.toExclusive;
    }
    const data = await talentExecPost(
        actor,
        `/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/talent/executive-metrics/${encodeURIComponent(input.metric)}`,
        body,
    );
    if (!Array.isArray(data.rows) || !data.rows.every(talentRecord) ||
        typeof data.kind !== "string" || !Array.isArray(data.values))
        return talentExecUnavailable();
    return { rows: data.rows, kind: data.kind, values: data.values };
}
const talentMetrics = { "open-requisitions": "recruit.positions", "application-stage-counts": "recruit.applications" } as const;
async function readTalentExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    if (!(id in talentMetrics)) throw new ApiError(422, "METRIC_UNSUPPORTED", "This Recruitment metric has no owner source.");
    const spec = specs[id];
    const breakdownName = id === "open-requisitions"
        ? breakdown === "status" ? "status" : breakdown === "branch" ? "branch" : breakdown === "department" ? "department" : "default"
        : breakdown === "branch" ? "branch" : breakdown === "department" ? "department" : "default";
    const range = id === "application-stage-counts"
        ? { from: Date.parse(f.from), toExclusive: Date.parse(f.to) + 86400000 }
        : undefined;
    const { rows, kind, values } = await talentMetricRows(a, { metric: id, breakdown: breakdownName, range });
    const raw = rows as unknown as RawMetricRow[];
    const referenceAtOverride: number | null = null;
    return { raw, referenceAtOverride, source: async (group, reported) => { const history = await talentMetricHistoryAccessFromNative(sourceDb, a); if (!history[id as keyof typeof talentMetrics]) throw new ApiError(403, "METRIC_SOURCE_UNAVAILABLE", "Recruitment history and current reviewer authority are required."); return nativeMetricSources(a, { metric: id, owner: "talent", kind: kind, values: values, selection: group, raw: raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported: reported }); }, watermarks: async () => [] };
}
type PlanningExecHolding = Readonly<{ origin: string; host: string; holdingId: string; holdingSlug: string }>;
type PlanningExecConfiguration = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly PlanningExecHolding[] }>;
const planningExecFail = (code = "NATIVE_PLANNING_LANE36_UNAVAILABLE", status = 503, message = "The native Planning scoped read is unavailable."): never => {
    throw new ApiError(status, code, message);
};
function planningExecConfiguration(actor: WorkContext): { config: PlanningExecConfiguration; holding: PlanningExecHolding } {
    const raw = process.env.ERPX_NATIVE_PLANNING_LANE36_CONFIG;
    if (raw === undefined) return planningExecFail("NATIVE_PLANNING_LANE36_CONFIG_REQUIRED");
    let value: unknown;
    try { value = JSON.parse(raw); } catch { return planningExecFail("NATIVE_PLANNING_LANE36_CONFIG_INVALID"); }
    if (!talentRecord(value) || typeof value.privateBaseUrl !== "string" || [...value.privateBaseUrl].length > 512 ||
        typeof value.timeoutMs !== "number" || !Number.isSafeInteger(value.timeoutMs) || value.timeoutMs < 250 || value.timeoutMs > 30_000 ||
        !Array.isArray(value.holdings) || value.holdings.length < 1 || value.holdings.length > 64)
        return planningExecFail("NATIVE_PLANNING_LANE36_CONFIG_INVALID");
    let base: URL;
    try { base = new URL(value.privateBaseUrl); } catch { return planningExecFail("NATIVE_PLANNING_LANE36_CONFIG_INVALID"); }
    const port = Number(base.port);
    if (base.protocol !== "http:" || !["127.0.0.1", "[::1]"].includes(base.hostname) || !base.port ||
        talentExecReserved.has(port) || (port >= 3200 && port <= 3299) || base.username || base.password || base.origin !== value.privateBaseUrl)
        return planningExecFail("NATIVE_PLANNING_LANE36_CONFIG_INVALID");
    const holdings: PlanningExecHolding[] = [];
    const hosts = new Set<string>();
    const ids = new Set<string>();
    for (const item of value.holdings) {
        if (!talentRecord(item) || typeof item.origin !== "string" || [...item.origin].length > 512 ||
            typeof item.host !== "string" || [...item.host].length > 512 || [...item.host].length < 1 ||
            typeof item.holdingId !== "string" || [...item.holdingId].length < 1 || [...item.holdingId].length > 200 ||
            typeof item.holdingSlug !== "string" || !/^[a-z0-9_-]+$/.test(item.holdingSlug) || item.holdingSlug.length > 128)
            return planningExecFail("NATIVE_PLANNING_LANE36_CONFIG_INVALID");
        let origin: URL;
        try { origin = new URL(item.origin); } catch { return planningExecFail("NATIVE_PLANNING_LANE36_CONFIG_INVALID"); }
        if (origin.protocol !== "https:" || origin.origin !== item.origin || origin.username || origin.password ||
            origin.host !== item.host || hosts.has(item.host) || ids.has(item.holdingId))
            return planningExecFail("NATIVE_PLANNING_LANE36_CONFIG_INVALID");
        hosts.add(item.host);
        ids.add(item.holdingId);
        holdings.push({ origin: origin.origin, host: item.host, holdingId: item.holdingId, holdingSlug: item.holdingSlug });
    }
    const holding = holdings.find(item => item.holdingId === actor.holdingId && item.holdingSlug === actor.holdingSlug);
    if (!holding) return planningExecFail("WORK_CONTEXT_CHANGED", 409, "The work context has changed.");
    return { config: { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs, holdings }, holding };
}
function execMetricKind(id: MetricId, breakdown: Breakdown, enforced: boolean): string | null {
    const shape = breakdown === "status" ? "STATUS" : breakdown === "branch" ? "BRANCH" : "MONTH";
    if (id === "planning-shortage-scenarios") return enforced
        ? shape === "STATUS" ? "executive-metrics.planning-shortage-scenarios.enforced.status" : shape === "BRANCH" ? "executive-metrics.planning-shortage-scenarios.enforced.branch" : "executive-metrics.planning-shortage-scenarios.enforced.month"
        : shape === "STATUS" ? "executive-metrics.planning-shortage-scenarios.open.status" : shape === "BRANCH" ? "executive-metrics.planning-shortage-scenarios.open.branch" : "executive-metrics.planning-shortage-scenarios.open.month";
    if (id === "proposed-planning-recommendations") return enforced
        ? shape === "STATUS" ? "executive-metrics.proposed-planning-recommendations.enforced.status" : shape === "BRANCH" ? "executive-metrics.proposed-planning-recommendations.enforced.branch" : "executive-metrics.proposed-planning-recommendations.enforced.month"
        : shape === "STATUS" ? "executive-metrics.proposed-planning-recommendations.open.status" : shape === "BRANCH" ? "executive-metrics.proposed-planning-recommendations.open.branch" : "executive-metrics.proposed-planning-recommendations.open.month";
    if (id === "capacity-feasible-recommendations") return enforced
        ? shape === "STATUS" ? "executive-metrics.capacity-feasible-recommendations.enforced.status" : shape === "BRANCH" ? "executive-metrics.capacity-feasible-recommendations.enforced.branch" : "executive-metrics.capacity-feasible-recommendations.enforced.month"
        : shape === "STATUS" ? "executive-metrics.capacity-feasible-recommendations.open.status" : shape === "BRANCH" ? "executive-metrics.capacity-feasible-recommendations.open.branch" : "executive-metrics.capacity-feasible-recommendations.open.month";
    return null;
}
async function planningMetricRows(actor: WorkContext, input: Readonly<{ metric: string; shape: string; enforced: boolean; from: string; to: string }>): Promise<Record<string, unknown>[]> {
    const { config, holding } = planningExecConfiguration(actor);
    const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/planning/lane-36/executive-metric`, config.privateBaseUrl);
    if (actor.branchId !== null) url.searchParams.set("branch", actor.branchId);
    url.searchParams.set("metric", input.metric);
    url.searchParams.set("shape", input.shape);
    if (input.enforced) {
        url.searchParams.set("enforced", "true");
        if (actor.departmentId !== null) url.searchParams.set("department", actor.departmentId);
        url.searchParams.set("assignment", actor.assignmentId);
        url.searchParams.set("userId", actor.userId);
        url.searchParams.set("role", actor.role);
    }
    url.searchParams.set("from", input.from);
    url.searchParams.set("to", input.to);
    let response: Response;
    try {
        response = await nativeRequest(url, { method: "GET", headers: { host: holding.host, accept: "application/json", "cache-control": "no-cache", "x-erpx-context-company": actor.companyId } }, config.timeoutMs);
    } catch { return planningExecFail(); }
    if (response.headers.get("content-type")?.split(";")[0]?.trim() !== "application/json") return planningExecFail();
    let parsed: unknown;
    try { parsed = JSON.parse(await response.text()); } catch { return planningExecFail("NATIVE_PLANNING_LANE36_RESPONSE_INVALID", 502); }
    if (!talentRecord(parsed)) return planningExecFail("NATIVE_PLANNING_LANE36_RESPONSE_INVALID", 502);
    if (talentRecord(parsed.error)) {
        const code = parsed.error.code;
        const message = parsed.error.message;
        return planningExecFail(
            typeof code === "string" && [...code].length <= 100 ? code : undefined,
            response.status >= 400 && response.status < 500 ? response.status : 503,
            typeof message === "string" && [...message].length <= 300 ? message : undefined,
        );
    }
    if (!response.ok) return planningExecFail();
    if (parsed.kind !== "executive-metric" || parsed.companyId !== actor.companyId || parsed.branchId !== actor.branchId)
        return planningExecFail("NATIVE_PLANNING_LANE36_RESPONSE_INVALID", 502);
    const data = parsed.data;
    if (!Array.isArray(data) || data.length > 500 || !data.every(row => talentRecord(row) && typeof row.label === "string" && [...row.label].length <= 3000 && typeof row.value === "string" && [...row.value].length <= 4096))
        return planningExecFail("NATIVE_PLANNING_LANE36_RESPONSE_INVALID", 502);
    return data;
}
async function readPlanningExecutiveMetricProjection(sourceDb: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    await requireManufacturingPurchasedRead(sourceDb, a, { module: "planning", capabilities: ["planning.basic"] });
    const enforced = await manufacturingPackageEnforcementMode() === "enforced";
    const spec = specs[id];
    const kind = execMetricKind(id, breakdown, enforced);
    if (!kind) throw new ApiError(422, "PLANNING_READ_PLAN_INVALID", "Review the Planning owner read plan.");
    const shape = breakdown === "status" ? "status" : breakdown === "branch" ? "branch" : "month";
    const values: unknown[] = [...(enforced ? [a.departmentId, a.assignmentId, a.userId, a.role] : []), a.companyId, a.branchId, a.branchId, f.from, f.to];
    const rows = await planningMetricRows(a, { metric: id, shape, enforced, from: f.from, to: f.to });
    const raw = rows as unknown as RawMetricRow[];
    return { raw, referenceAtOverride: null, source: async (group, reported) => { await requireManufacturingPurchasedRead(sourceDb, a, { module: "planning", capabilities: ["planning.basic"] }); return nativeMetricSources(a, { metric: id, owner: "planning", kind: kind, values: [...values], selection: group, raw: raw, description: `${spec.dateBasis} · ${f.from} to ${f.to} · ${f.currency}`, reported: reported }); }, watermarks: async () => [] };
}
const readers = { 'billing': owner0, 'finance': owner1, 'commerce': owner2, 'procurement': owner3, 'people_payroll': owner4, 'operations': owner5, 'inventory': owner6, 'pos': owner7, 'pms': owner8, 'projects': owner9, 'collaboration': owner10, 'customer_authority': owner11, 'support': readSupportExecutiveMetricProjection, 'assets': owner13, 'maintenance': owner14, 'quality': owner15, 'crm': owner16, 'brand': owner17, 'identity_access': owner18, 'organization': owner19, 'marketing': owner20, 'manufacturing': owner21, 'planning': readPlanningExecutiveMetricProjection, 'ecommerce': owner23, 'benefits': owner24, 'learning': readLearningExecutiveMetric, 'talent': readTalentExecutiveMetricProjection, 'field_service': readFieldExecutiveMetric, 'agent': owner28, 'legal': owner29 };
const metricOwner: Record<MetricId, keyof typeof readers> = { "legal-records": "legal", "legal-contract-value": "legal", "legal-exposure": "legal", "active-legal-obligations": "legal", "active-legal-holds": "legal", "active-subscriptions": "billing", "overdue-invoices": "billing", "receivables": "finance", "payables": "finance", "invoiced-sales": "finance", "cash-receipts": "finance", "close-blockers": "finance", "sales-orders": "commerce", "sales-fulfillment-rate": "commerce", "sales-cancellations": "commerce", "sales-cancellation-value": "commerce", "purchase-orders": "commerce", "open-po-receipts": "commerce", "invoice-match-exceptions": "procurement", "headcount": "people_payroll", "approved-leave-duration": "people_payroll", "authorized-overtime-duration": "people_payroll", "payroll-summary": "people_payroll", "my-tasks": "operations", "open-operations-exceptions": "operations", "exception-resolution-time": "operations", "operations-escalations": "operations", "collaboration-thread-activity": "collaboration", "inventory": "inventory", "available-stock": "inventory", "inventory-shortages": "inventory", "inventory-movements": "inventory", "pos-sales": "pos", "net-pos-sales": "pos", "pos-payment-mix": "pos", "hotel-rooms": "pms", "hotel-occupancy": "pms", "hotel-adr": "pms", "hotel-revpar": "pms", "hotel-guest-account-balance": "pms", "hotel-night-audit-blockers": "pms", "projects": "projects", "overdue-project-milestones": "projects", "project-dependency-blockers": "projects", "project-actual-hours": "projects", "project-posted-cost": "projects", "routines": "operations", "active-customers": "finance", "recent-customer-activity": "commerce", "duplicate-reviews-pending": "customer_authority", "identity-change-events": "customer_authority", "open-support-tickets": "support", "overdue-support-sla": "support", "active-support-incidents": "support", "active-assets": "assets", "asset-condition-location": "assets", "asset-retirements": "assets", "open-work-orders": "maintenance", "blocked-maintenance": "maintenance", "asset-downtime": "maintenance", "quality-holds": "quality", "quality-releases": "quality", "inspection-pass-rate": "quality", "opportunity-pipeline": "crm", "overdue-followups": "crm", "brand-profiles": "brand", "brand-profile-updates": "brand", "active-assignments": "identity_access", "pending-access-reviews": "identity_access", "active-organization-nodes": "organization", "pending-structure-changes": "organization", "marketing-lead-candidates": "marketing", "marketing-engagement-events": "marketing", "completed-manufacturing-orders": "manufacturing", "manufacturing-orders-with-scrap": "manufacturing", "production-cost": "manufacturing", "planning-shortage-scenarios": "planning", "proposed-planning-recommendations": "planning", "capacity-feasible-recommendations": "planning", "open-ecommerce-carts": "ecommerce", "completed-ecommerce-checkouts": "ecommerce", "ecommerce-return-links": "ecommerce", "ecommerce-fulfillment-links": "ecommerce", "active-benefit-elections": "benefits", "published-benefit-plans": "benefits", "learning-completions": "learning", "overdue-required-learning": "learning", "open-requisitions": "talent", "application-stage-counts": "talent", "open-service-orders": "field_service", "service-billing-releases": "field_service", "field-visit-completion": "field_service", "approved-agent-versions": "agent", "agent-invocation-outcomes": "agent" };
/** Validated native Field report transport (runtime-local successor of the
 * retired field-service `native-executive` port, mirroring the Talent
 * evidence client): bounded config/context echo and DTO shape checks, fail
 * closed. Evidence-limit queries are rejected here; evidence.ts stays the
 * evidence path and metrics never sends them. */
const object=(v:unknown):v is Record<string,unknown>=>!!v&&typeof v==='object'&&!Array.isArray(v);
const text=(v:unknown):v is string=>typeof v==='string'&&v.length>0;
const integer=(v:unknown):v is number=>typeof v==='number'&&Number.isSafeInteger(v);
const count=(v:unknown):v is string=>typeof v==='string'&&/^(0|[1-9][0-9]{0,15})$/.test(v)&&BigInt(v)<=BigInt(Number.MAX_SAFE_INTEGER);
const setEqual=(a:readonly string[],b:unknown)=>Array.isArray(b)&&b.every(text)&&new Set(a).size===new Set(b).size&&a.every(v=>b.includes(v));
function fail(code:string,status=503):never{throw new ApiError(status,code,'The native Field report is unavailable.');}
type Source=MetricSourceRow&{label:string};
type NativeFieldReport={available?:boolean;raw:RawMetricRow[];sources:Source[]};
const originProfile=()=>process.env.NODE_ENV==='development'&&process.env.NEXT_PUBLIC_ERPX_DEV_ORIGIN_PROFILE==='container-localhost'?'contributor' as const:'public' as const;
function createNativeFieldReportReader(raw:string,send:typeof nativeFieldExecutiveRequest=nativeFieldExecutiveRequest){
 let config:ReturnType<typeof nativeHoldingConfiguration>;try{config=nativeHoldingConfiguration(raw,originProfile());}catch{return fail('NATIVE_FIELD_REPORT_CONFIGURATION_INVALID');}
 return async(incoming:Pick<Headers,'get'>,actor:WorkContext,query:NativeFieldExecutiveQuery):Promise<NativeFieldReport>=>{
  const target=config.holdings.find(h=>new URL(h.origin).host===incoming.get('host')&&h.holdingId===actor.holdingId&&h.holdingSlug===actor.holdingSlug);
  if(!target||!actor.authority||!actor.iam)fail('WORK_CONTEXT_CHANGED',409);
  const origin=incoming.get('origin');if(origin&&origin!==target.origin)fail('ORIGIN_FORBIDDEN',403);
  const h=new Headers({host:new URL(target.origin).host,accept:'application/json','cache-control':'no-cache'}),cookie=incoming.get('cookie');
  if(cookie){if(new TextEncoder().encode(cookie).length>8192)fail('NATIVE_FIELD_REPORT_COOKIE_LIMIT');h.set('cookie',cookie);}if(origin)h.set('origin',origin);
  h.set('x-erpx-context-company',actor.companyId);h.set('x-erpx-context-assignment',actor.assignmentId);h.set('x-erpx-context-revision',String(actor.authority.revision));h.set('x-erpx-context-assignment-version',String(actor.authority.assignmentVersion));
  if(actor.scope.kind!=='holding'&&actor.scope.branchSlug)h.set('x-erpx-workspace-branch',actor.scope.branchSlug);if(actor.scope.kind==='department')h.set('x-erpx-workspace-department',actor.scope.departmentSlug);
  let reply:Awaited<ReturnType<typeof send>>;try{reply=await send({baseUrl:config.privateBaseUrl,slug:target.holdingSlug,headers:h,timeoutMs:config.timeoutMs,query});}catch{return fail('NATIVE_FIELD_REPORT_UNAVAILABLE');}
  const b=reply.body;if(reply.status!==200){if(object(b)&&object(b.error)&&text(b.error.code))fail(b.error.code,[401,403,404,409,422].includes(reply.status)?reply.status:503);fail('NATIVE_FIELD_REPORT_UNAVAILABLE');}
  if(!object(b)||!object(b.context)||!object(b.data))fail('NATIVE_FIELD_REPORT_RESPONSE_INVALID',502);
  const c=b.context,expected={holdingId:actor.holdingId,userId:actor.userId,companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId,assignmentId:actor.assignmentId,assignmentVersion:actor.authority.assignmentVersion,revision:actor.authority.revision,role:actor.role};
  if(Object.entries(expected).some(([k,v])=>c[k]!==v)||!setEqual(actor.modules,c.modules)||!setEqual(actor.iam.permissions,c.permissions)||!integer(c.expiresAt)||c.expiresAt<=Date.now())fail('WORK_CONTEXT_CHANGED',409);
  const result:NativeFieldReport={raw:[],sources:[]},data=b.data;
  if(query.accessOnly){
   if(typeof data.available!=='boolean')fail('NATIVE_FIELD_REPORT_RESPONSE_INVALID',502);result.available=data.available;
  }else if(query.evidenceLimit!==undefined){
   fail('NATIVE_FIELD_REPORT_RESPONSE_INVALID',502);
  }else{
   if(!Array.isArray(data.raw)||data.raw.length>1000||!Array.isArray(data.sources)||data.sources.length>1000)fail('NATIVE_FIELD_REPORT_RESPONSE_INVALID',502);
   const labels=new Set<string>();for(const r of data.raw){if(!object(r)||!text(r.label)||r.label.length>3000||labels.has(r.label))fail('NATIVE_FIELD_REPORT_RESPONSE_INVALID',502);labels.add(r.label);if(query.metric==='field-visit-completion'){if(!count(r.numerator)||!count(r.denominator)||BigInt(r.numerator)>BigInt(r.denominator))fail('NATIVE_FIELD_REPORT_RESPONSE_INVALID',502);result.raw.push({label:r.label,numerator:r.numerator,denominator:r.denominator});}else{if(!count(r.value))fail('NATIVE_FIELD_REPORT_RESPONSE_INVALID',502);result.raw.push({label:r.label,value:r.value});}}
   const ids=new Set<string>();for(const r of data.sources){if(!object(r)||!text(r.id)||ids.has(r.id)||!text(r.label)||!labels.has(r.label)||!object(r.facts)||r.facts.id!==r.id||!text(r.facts.status)||!integer(r.facts.version)||r.facts.version<1||!integer(r.facts.created_at)||!integer(r.facts.updated_at)||r.owner_kind!=='field_service'||r.owner_id!==r.id||r.owner_args!==null)fail('NATIVE_FIELD_REPORT_RESPONSE_INVALID',502);ids.add(r.id);result.sources.push({id:r.id,label:r.label,facts:{id:r.id,status:r.facts.status,version:r.facts.version,created_at:r.facts.created_at,updated_at:r.facts.updated_at},owner_kind:'field_service',owner_id:r.id,owner_args:null});}
  }
  return result;
 };
}
async function readNativeFieldReport(actor:WorkContext,query:NativeFieldExecutiveQuery){
 const raw=process.env.ERPX_NATIVE_FIELD_SERVICE_EXECUTIVE_CONFIG??process.env.ERPX_NATIVE_FIELD_SERVICE_SOURCE_RECORD_CONFIG;
 if(!raw)fail('NATIVE_FIELD_REPORT_CONFIGURATION_REQUIRED');
 return createNativeFieldReportReader(raw)(await headers(),actor,query);
}
/** Field reports are read from the mounted native owner. The generic engine only
 * maps the native DTO to its snapshot/source contract; no Field SQL, source
 * policy or access decision lives here. */
async function readFieldExecutiveMetric(_sourceDb: SqlDatabase, actor: WorkContext, id: MetricId, filters: Filters, breakdown: Breakdown): Promise<MetricSnapshot> {
    void _sourceDb;
    if (id !== 'open-service-orders' && id !== 'service-billing-releases' && id !== 'field-visit-completion')
        throw new ApiError(404, 'METRIC_NOT_FOUND', 'This Field metric is unavailable.');
    const query = { metric: id, breakdown, fromAt: Date.parse(filters.from), toAt: Date.parse(filters.to) };
    return {
        raw: (await readNativeFieldReport(actor, query)).raw,
        referenceAtOverride: null,
        watermarks: async () => [],
        source: async (selection, reported) => {
            const current = await readNativeFieldReport(actor, query);
            let selected: ReturnType<typeof metricSourceSelection>;
            try { selected = metricSourceSelection(selection, current.raw); }
            catch (error) { if (error instanceof BusinessRuleError) throw new ApiError(error.status, error.code, error.message); throw error; }
            const labels = new Set(selected.labels);
            // Every row and group was already authorized and ordered in Rust.
            const rows = current.sources.filter(row => selected.other ? !labels.has(row.label) : labels.has(row.label)).filter(row => !selection.recordId || row.id === selection.recordId);
            const start = selection.recordId ? 0 : (selection.page - 1) * 30;
            const selectedRows = rows.slice(start, start + (selection.recordId ? 1 : 31)).map(({label, ...row}) => { void label; return row; });
            return { row: { name: selection.label, reported_total: reported, description: `${specs[id].dateBasis} · ${filters.from} to ${filters.to} · ${filters.currency}` }, rows: selectedRows, page: selection.page, hasNext: selectedRows.length > 30 };
        }
    };
}
/** Field metric history access via the mounted native report, mirroring
 * `readFieldExecutiveMetric` above; replaces the record-purchases port. */
async function fieldServiceMetricHistoryAccess(_db: SqlDatabase, actor: WorkContext) {
    void _db;
    let allowed: boolean;
    try { allowed = (await readNativeFieldReport(actor, { accessOnly: true, metric: 'open-service-orders', breakdown: 'default', fromAt: 0, toAt: 0 })).available === true; }
    catch (error) { if (error instanceof ApiError && error.status === 403 && ['PERMISSION_REQUIRED', 'MODULE_FORBIDDEN'].includes(error.code)) allowed = false; else throw error; }
    return { "open-service-orders": allowed, "service-billing-releases": allowed, "field-visit-completion": allowed };
}
async function read(db: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown): Promise<MetricSnapshot> { const spec = specs[id], sourceDb = spec.holdingOwnerOnly ? (await runtimeEnv()).CONTROL_DB : db, snapshot = await readers[metricOwner[id]](sourceDb, a, id, f, breakdown); return { ...snapshot, watermarks: () => spec.holdingOwnerOnly ? executiveBillingWatermarks(sourceDb, a) : nativeWorkAll<{ table_name: string; revision: string }>(WP_RD_WORK_CACHE_REVISIONS_FILTERED, spec.sourceTables, sourceDb).then(({ results }) => results) }; }
function application(database: SqlDatabase) { return createExecutiveMetricApplication({ clock: { now: Date.now }, digest: sha256, production: () => process.env.NODE_ENV === 'production', companyAuthority: actor => fromNative(() => companyAuthority(database, actor)), enabledModules: async (actor) => (await import('@erpx/pms-server/public/feature-availability')).enabledProductionModules(database, actor.companyId), assertModule: (actor, module) => fromNative(() => assertProductionModuleEnabled(database, actor.companyId, module)), read: (actor, id, filters, breakdown) => fromNative(() => read(database, actor, id, filters, breakdown)) }); }
async function fromNative<T>(run: () => Promise<T> | T): Promise<T> { try {
    return await run();
}
catch (error) {
    if (error instanceof ApiError)
        throw new BusinessRuleError(error.status, error.code, error.message);
    throw error;
} }
async function invoke<T>(run: () => Promise<T> | T): Promise<T> { try {
    return await run();
}
catch (error) {
    if (error instanceof BusinessRuleError)
        throw new ApiError(error.status, error.code, error.message);
    throw error;
} }
export { metricSupportsComparison, metricBreakdowns } from '@erpx/platform-runtime-server/domain/executive/metrics';
export function metricCatalog(actor: WorkContext) { return catalog(actor, process.env.NODE_ENV === 'production'); }
export function metricCatalogFor(db: SqlDatabase, a: WorkContext) { return invoke(async () => {
    const metrics = await application(db).metricCatalogFor(a);
    const owners = ["support", "pos", "pms", "finance", "projects", "learning", "talent", "assets", "maintenance", "manufacturing", "planning", "legal", "crm", "marketing", "benefits", "field_service", "operations"] as const, access: Record<string, Record<string, boolean>> = {};
    for (const owner of owners) if (metrics.some(metric => metricOwner[metric.id] === owner && metric.available))
      access[owner] = await (owner === "operations" ? workMetricHistoryAccess(db,a) : owner === "field_service" ? fieldServiceMetricHistoryAccess(db,a) : owner === "benefits" ? benefitMetricHistoryAccess(db,a) : owner === "crm" ? crmMetricHistoryAccess(db,a) : owner === "marketing" ? marketingMetricHistoryAccess(db,a) : owner === "legal" ? legalMetricHistoryAccess(db,a) : (owner === "manufacturing"||owner === "planning") ? access.manufacturing??access.planning??manufacturingMetricHistoryAccess(db,a) : (owner === "assets"||owner === "maintenance") ? assetMetricHistoryAccess(db,a) : owner === "talent" ? talentMetricHistoryAccessFromNative(db,a) : owner === "learning" ? learningMetricHistoryAccess(a) : owner === "projects" ? projectMetricHistoryAccess(db,a) : owner === "finance" ? financeMetricHistoryAccess(db,a) : owner === "support" ? supportMetricHistoryAccess(db, a) : owner === "pos" ? posMetricHistoryAccess(db, a) : pmsMetricHistoryAccess(db, a));
    return metrics.map(metric => metric.available && access[metricOwner[metric.id]] && !access[metricOwner[metric.id]][metric.id]
        ? { ...metric, available: false, reason: "A started purchase and current source authority are required to read this metric." } : metric);
}); }
export function queryMetric(db: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown?: Breakdown): Promise<MetricData>;
export function queryMetric(db: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown, sourceGroup: MetricSourceGroup): Promise<MetricSourcePage>;
export function queryMetric(db: SqlDatabase, a: WorkContext, id: MetricId, f: Filters, breakdown: Breakdown = 'default', sourceGroup?: MetricSourceGroup) { return invoke(() => application(db).queryMetric(a, id, f, breakdown, sourceGroup)); }
export function metricUnavailable(id: MetricId, reason: string, status: 'unavailable' | 'failed' = 'unavailable', currency = 'THB'): MetricData { return unavailable(id, reason, status, currency, Date.now()); }
