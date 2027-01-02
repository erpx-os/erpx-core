import { recordExecutiveEvidenceAccess } from '@erpx/platform-runtime-ui/public/native/native-executive-evidence';
import "server-only";
import { headers } from "next/headers";
import { Agent, request } from "node:http";
import { Readable } from "node:stream";
import { z } from "zod";
import { nativeHoldingConfiguration } from "@erpx/platform-native-sdk/holding-target";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { requireManufacturingPurchasedRead } from "@erpx/manufacturing-server/public/purchases";
import { assertProductionModuleEnabled } from "@erpx/pms-server/public/feature-availability";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import { nativeRequest } from "@erpx/platform-runtime-server/public/native-http";
import { currentAuthority } from "@erpx/platform-runtime-server/public/executive/access";
import { metricCatalogFor } from "@erpx/platform-runtime-server/public/executive/metrics";
import { createPlanningEvidenceApplication, type PlanningEvidenceRepository } from '@erpx/platform-runtime-server/application/executive/planning-evidence';
import { inputSchema, type EvidenceRow, type PlanningEvidenceMetric } from '@erpx/platform-runtime-server/domain/executive/planning-evidence';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';

type Input = z.infer<typeof inputSchema>;
const evidenceConfig = "ERPX_NATIVE_PLANNING_EVIDENCE_CONFIG";
const laneConfig = "ERPX_NATIVE_PLANNING_LANE36_CONFIG";
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const fail = (code = "NATIVE_PLANNING_EVIDENCE_UNAVAILABLE", status = 503): never => {
    throw new ApiError(status, code, "The native Planning evidence is unavailable.");
};
const laneFail = (code = "NATIVE_PLANNING_LANE36_UNAVAILABLE", status = 503, message = "The native Planning scoped read is unavailable."): never => {
    throw new ApiError(status, code, message);
};
const record = (value: unknown): value is Record<string, unknown> =>
    value !== null && typeof value === "object" && !Array.isArray(value);
const within = (max: number) => (value: string) => [...value].length <= max;
const dateText = z.string().regex(/^\d{4}-\d{2}-\d{2}$/);
const whole = z.string().regex(/^(0|[1-9][0-9]*)$/);
const revision = z.number().int().positive();
const rowSchema = z.object({
    id: z.string().min(1).refine(within(200)),
    scenario_id: z.string().min(1).refine(within(200)),
    recommendation_id: z.string().min(1).refine(within(200)).nullable(),
    branch_id: z.string().min(1).refine(within(200)),
    branch_name: z.string().refine(within(200)).nullable(),
    warehouse_id: z.string().min(1).refine(within(200)),
    warehouse_name: z.string().refine(within(200)).nullable(),
    specification_id: z.string().min(1).refine(within(200)),
    specification_name: z.string().refine(within(200)).nullable(),
    output_product_id: z.string().min(1).refine(within(200)).nullable(),
    output_product_name: z.string().refine(within(200)).nullable(),
    specification_version: revision,
    demand_quantity_milli: whole,
    due_date: dateText,
    capacity_minutes: whole,
    scenario_status: z.string().min(1).refine(within(80)),
    scenario_version: revision,
    scenario_created_at: z.number().int().positive(),
    scenario_updated_at: z.number().int().positive(),
    recommendation_status: z.string().min(1).refine(within(80)).nullable(),
    recommended_quantity_milli: whole.nullable(),
    required_minutes: whole.nullable(),
    feasible_date: dateText.nullable(),
    recommendation_version: revision.nullable(),
    scenario_version_ref: revision.nullable(),
    recommendation_created_at: z.number().int().positive().nullable(),
    recommendation_updated_at: z.number().int().positive().nullable(),
    shortage_count: whole,
    shortage_items_json: z.string().refine(within(1_048_576)),
}).strict();
const rowsSchema = z.object({ rows: z.array(rowSchema).max(51) }).strict();
function profile() {
    return process.env.NODE_ENV === "development"
        && process.env.NEXT_PUBLIC_ERPX_DEV_ORIGIN_PROFILE === "container-localhost"
        ? "contributor" as const
        : "public" as const;
}
type Config = ReturnType<typeof nativeHoldingConfiguration>;
async function send(config: Config, slug: string, sent: Headers, timeoutMs: number, body: string): Promise<{ status: number; body: unknown }> {
    let base: URL;
    try { base = new URL(config.privateBaseUrl); } catch { return fail("NATIVE_PLANNING_EVIDENCE_CONFIGURATION_INVALID"); }
    if (base.origin !== config.privateBaseUrl) return fail("NATIVE_PLANNING_EVIDENCE_CONFIGURATION_INVALID");
    const url = new URL(`/api/v1/holdings/${encodeURIComponent(slug)}/planning/evidence/search`, base);
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), timeoutMs);
    try {
        const response = await new Promise<Response>((resolve, reject) => {
            const agent = new Agent({ keepAlive: false, maxSockets: 1, maxTotalSockets: 1, proxyEnv: {} as import("node:http").ProxyEnv });
            const req = request(url, { method: "POST", headers: Object.fromEntries(sent), agent, signal: controller.signal, maxHeaderSize: 8192 }, incoming => {
                incoming.once("close", () => agent.destroy());
                try {
                    const h = new Headers();
                    for (let index = 0; index < incoming.rawHeaders.length; index += 2)
                        h.append(incoming.rawHeaders[index]!, incoming.rawHeaders[index + 1]!);
                    resolve(new Response(Readable.toWeb(incoming) as unknown as ReadableStream<Uint8Array>, { status: incoming.statusCode ?? 502, headers: h }));
                } catch (error) { incoming.destroy(); agent.destroy(); reject(error); }
            });
            req.once("error", error => { agent.destroy(); reject(error); });
            req.end(body);
        });
        if (response.headers.get("content-type")?.split(";")[0]?.trim() !== "application/json" || !response.body)
            return fail("NATIVE_PLANNING_EVIDENCE_RESPONSE_INVALID", 502);
        const reader = response.body.getReader();
        const chunks: Uint8Array[] = [];
        let size = 0;
        const cancel = () => { void reader.cancel().catch(() => undefined); };
        controller.signal.addEventListener("abort", cancel, { once: true });
        try {
            for (;;) {
                const part = await reader.read();
                if (controller.signal.aborted) return fail();
                if (part.done) break;
                size += part.value.length;
                if (size > 2 * 1024 * 1024) { await reader.cancel(); return fail("NATIVE_PLANNING_EVIDENCE_RESPONSE_LIMIT", 502); }
                chunks.push(part.value);
            }
        } finally { controller.signal.removeEventListener("abort", cancel); reader.releaseLock(); }
        const bytes = new Uint8Array(size);
        let offset = 0;
        for (const chunk of chunks) { bytes.set(chunk, offset); offset += chunk.length; }
        let parsed: unknown;
        try { parsed = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes)); }
        catch { return fail("NATIVE_PLANNING_EVIDENCE_RESPONSE_INVALID", 502); }
        return { status: response.status, body: parsed };
    } finally { clearTimeout(timer); }
}
async function search(actor: WorkContext, input: Input): Promise<EvidenceRow[]> {
    const raw = process.env[evidenceConfig];
    if (!raw) return fail("NATIVE_PLANNING_EVIDENCE_CONFIGURATION_REQUIRED");
    let config: Config;
    try { config = nativeHoldingConfiguration(raw, profile()); }
    catch { return fail("NATIVE_PLANNING_EVIDENCE_CONFIGURATION_INVALID"); }
    const incoming = await headers();
    const target = config.holdings.find(item =>
        new URL(item.origin).host === incoming.get("host")
        && item.holdingId === actor.holdingId
        && item.holdingSlug === actor.holdingSlug);
    if (!target || !actor.authority || !actor.iam) return fail("WORK_CONTEXT_CHANGED", 409);
    const origin = incoming.get("origin");
    if (origin !== null && origin !== target.origin) return fail("ORIGIN_FORBIDDEN", 403);
    const sent = new Headers({
        host: new URL(target.origin).host,
        accept: "application/json",
        "content-type": "application/json",
        "cache-control": "no-cache",
        "x-erpx-context-company": actor.companyId,
        "x-erpx-context-assignment": actor.assignmentId,
        "x-erpx-context-revision": String(actor.authority.revision),
        "x-erpx-context-assignment-version": String(actor.authority.assignmentVersion),
    });
    const cookie = incoming.get("cookie");
    if (cookie) { if ([...cookie].length > 8192) return fail(); sent.set("cookie", cookie); }
    if (origin) sent.set("origin", origin);
    if (actor.scope.kind !== "holding" && actor.scope.branchSlug)
        sent.set("x-erpx-workspace-branch", actor.scope.branchSlug);
    if (actor.scope.kind === "department" && actor.scope.departmentSlug)
        sent.set("x-erpx-workspace-department", actor.scope.departmentSlug);
    const body = JSON.stringify({
        metric: input.metric, from: input.filters.from, to: input.filters.to,
        query: input.query, cursor: input.cursor ?? null, limit: input.limit,
    });
    if ([...body].length > 16 * 1024) return fail("EVIDENCE_INPUT_INVALID", 422);
    let reply: Awaited<ReturnType<typeof send>>;
    try { reply = await send(config, target.holdingSlug, sent, config.timeoutMs, body); }
    catch { return fail(); }
    if (reply.status !== 200) {
        const errorBody = reply.body as { error?: { code?: unknown } } | null;
        if (errorBody && typeof errorBody === "object" && typeof errorBody.error?.code === "string")
            return fail(errorBody.error.code, [401, 403, 404, 409, 422].includes(reply.status) ? reply.status : 503);
        return fail();
    }
    const parsed = rowsSchema.safeParse((reply.body as { data?: unknown } | null)?.data);
    if (!parsed.success) return fail("NATIVE_PLANNING_EVIDENCE_RESPONSE_INVALID", 502);
    const rows = parsed.data.rows as EvidenceRow[];
    if (new Set(rows.map(row => row.id)).size !== rows.length)
        return fail("NATIVE_PLANNING_EVIDENCE_RESPONSE_INVALID", 502);
    return rows;
}
type LaneHolding = Readonly<{ origin: string; host: string; holdingId: string; holdingSlug: string }>;
type LaneConfig = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly LaneHolding[] }>;
function laneConfiguration(actor: WorkContext): { config: LaneConfig; holding: LaneHolding } {
    const raw = process.env[laneConfig];
    if (raw === undefined) return laneFail("NATIVE_PLANNING_LANE36_CONFIG_REQUIRED");
    let value: unknown;
    try { value = JSON.parse(raw); } catch { return laneFail("NATIVE_PLANNING_LANE36_CONFIG_INVALID"); }
    if (!record(value) || typeof value.privateBaseUrl !== "string" || [...value.privateBaseUrl].length > 512 ||
        typeof value.timeoutMs !== "number" || !Number.isSafeInteger(value.timeoutMs) ||
        value.timeoutMs < 250 || value.timeoutMs > 30_000 ||
        !Array.isArray(value.holdings) || value.holdings.length < 1 || value.holdings.length > 64)
        return laneFail("NATIVE_PLANNING_LANE36_CONFIG_INVALID");
    let base: URL;
    try { base = new URL(value.privateBaseUrl); } catch { return laneFail("NATIVE_PLANNING_LANE36_CONFIG_INVALID"); }
    const port = Number(base.port);
    if (base.protocol !== "http:" || !["127.0.0.1", "[::1]"].includes(base.hostname) || !base.port ||
        reservedPorts.has(port) || (port >= 3200 && port <= 3299) ||
        base.username || base.password || base.origin !== value.privateBaseUrl)
        return laneFail("NATIVE_PLANNING_LANE36_CONFIG_INVALID");
    const holdings: LaneHolding[] = [];
    const hosts = new Set<string>();
    const ids = new Set<string>();
    for (const item of value.holdings) {
        if (!record(item) || typeof item.origin !== "string" || [...item.origin].length > 512 ||
            typeof item.host !== "string" || [...item.host].length > 512 ||
            typeof item.holdingId !== "string" || [...item.holdingId].length < 1 || [...item.holdingId].length > 200 ||
            typeof item.holdingSlug !== "string" || !/^[a-z0-9_-]+$/.test(item.holdingSlug) || item.holdingSlug.length > 128)
            return laneFail("NATIVE_PLANNING_LANE36_CONFIG_INVALID");
        let origin: URL;
        try { origin = new URL(item.origin); } catch { return laneFail("NATIVE_PLANNING_LANE36_CONFIG_INVALID"); }
        if (origin.protocol !== "https:" || origin.origin !== item.origin || origin.username || origin.password ||
            origin.host !== item.host || hosts.has(item.host) || ids.has(item.holdingId))
            return laneFail("NATIVE_PLANNING_LANE36_CONFIG_INVALID");
        hosts.add(item.host);
        ids.add(item.holdingId);
        holdings.push({ origin: origin.origin, host: item.host, holdingId: item.holdingId, holdingSlug: item.holdingSlug });
    }
    const holding = holdings.find(item => item.holdingId === actor.holdingId && item.holdingSlug === actor.holdingSlug);
    if (!holding) return laneFail("WORK_CONTEXT_CHANGED", 409, "The work context has changed.");
    return { config: { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs, holdings }, holding };
}
const nullText = (value: unknown): boolean => value === null || typeof value === "string";
const nullInt = (value: unknown): boolean => value === null || Number.isSafeInteger(value);
function validExecutiveRow(data: unknown, actor: WorkContext): boolean {
    return record(data) && data.company_id === actor.companyId &&
        (actor.branchId === null || data.branch_id === actor.branchId) &&
        typeof data.scenario_id === "string" && typeof data.company_id === "string" &&
        typeof data.branch_id === "string" && nullText(data.branch_name) &&
        typeof data.warehouse_id === "string" && nullText(data.warehouse_name) &&
        typeof data.specification_id === "string" && nullText(data.specification_name) &&
        nullText(data.output_product_id) && nullText(data.output_product_name) &&
        Number.isSafeInteger(data.specification_version) &&
        typeof data.demand_quantity_milli === "string" && typeof data.due_date === "string" &&
        typeof data.capacity_minutes === "string" && typeof data.scenario_status === "string" &&
        Number.isSafeInteger(data.scenario_version) &&
        Number.isSafeInteger(data.scenario_created_at) &&
        Number.isSafeInteger(data.scenario_updated_at) &&
        nullText(data.recommendation_id) && nullText(data.recommendation_status) &&
        nullText(data.recommended_quantity_milli) && nullText(data.required_minutes) &&
        nullText(data.feasible_date) && nullInt(data.recommendation_version) &&
        nullInt(data.scenario_version_ref) &&
        nullInt(data.recommendation_created_at) &&
        nullInt(data.recommendation_updated_at) &&
        typeof data.shortage_count === "string" && typeof data.shortage_items_json === "string";
}
async function executiveRow(actor: WorkContext, metric: PlanningEvidenceMetric, recordId: string, from: string, to: string): Promise<EvidenceRow | null> {
    const { config, holding } = laneConfiguration(actor);
    const kind = metric === "planning-shortage-scenarios" ? "executive-shortage" : "executive-recommendation";
    const url = new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/planning/lane-36/${kind}`, config.privateBaseUrl);
    if (actor.branchId !== null) url.searchParams.set("branch", actor.branchId);
    url.searchParams.set("id", recordId);
    url.searchParams.set("from", from);
    url.searchParams.set("to", to);
    if (kind === "executive-recommendation")
        url.searchParams.set("eligibility", metric === "proposed-planning-recommendations" ? "proposed" : "capacity");
    let response: Response;
    try {
        response = await nativeRequest(url, {
            method: "GET",
            headers: { host: holding.host, accept: "application/json", "cache-control": "no-cache", "x-erpx-context-company": actor.companyId },
        }, config.timeoutMs);
    } catch { return laneFail(); }
    if (response.headers.get("content-type")?.split(";")[0]?.trim() !== "application/json") return laneFail();
    let parsed: unknown;
    try { parsed = JSON.parse(await response.text()); } catch { return laneFail("NATIVE_PLANNING_LANE36_RESPONSE_INVALID", 502); }
    if (!record(parsed)) return laneFail("NATIVE_PLANNING_LANE36_RESPONSE_INVALID", 502);
    if (record(parsed.error)) {
        const code = parsed.error.code;
        const message = parsed.error.message;
        return laneFail(
            typeof code === "string" && [...code].length <= 100 ? code : undefined,
            response.status >= 400 && response.status < 500 ? response.status : 503,
            typeof message === "string" && [...message].length <= 300 ? message : undefined,
        );
    }
    if (!response.ok) return laneFail();
    if (parsed.kind !== kind || parsed.companyId !== actor.companyId || parsed.branchId !== actor.branchId)
        return laneFail("NATIVE_PLANNING_LANE36_RESPONSE_INVALID", 502);
    const data = parsed.data;
    if (data === null) return null;
    if (!validExecutiveRow(data, actor)) return laneFail("NATIVE_PLANNING_LANE36_RESPONSE_INVALID", 502);
    return data as unknown as EvidenceRow;
}
async function planningExecutiveEvidenceRow(database: SqlDatabase, actor: WorkContext, metric: PlanningEvidenceMetric, recordId: string, from: string, to: string): Promise<EvidenceRow | null> {
    await requireManufacturingPurchasedRead(database, actor, { target: { kind: metric === "planning-shortage-scenarios" ? "scenario" : "recommendation", id: recordId }, module: "planning" });
    return executiveRow(actor, metric, recordId, from, to);
}
function application(database: SqlDatabase) {
    const repository: PlanningEvidenceRepository = { async searchRows0(actor: WorkContext, input: Input): Promise<EvidenceRow[]> {
            return search(actor, input);
        }, async source0(companyId: string, userId: string, assignmentId: string, providerId: "planning-scenarios-recommendations", metric: "planning-shortage-scenarios" | "proposed-planning-recommendations" | "capacity-feasible-recommendations", action: "search" | "open", value: string, queryHash: string, now: number, value2: string) {
            const rows = JSON.parse(value2) as Array<{ record_id: string; record_version: number | null }>;
            await recordExecutiveEvidenceAccess({
                userId, companyId, assignmentId,
                provider: providerId, metric, action,
                fieldIds: value, queryHash,
                records: rows.map((row) => ({ recordId: row.record_id, recordVersion: Number(row.record_version ?? 0) })),
            });
            return { success: true, meta: { changes: rows.length } };
        } };
    return createPlanningEvidenceApplication({ repository, clock: { now: Date.now }, digest: sha256, planningExecutiveEvidenceRow: (...args) => fromNative(() => planningExecutiveEvidenceRow(database, ...args)), assertProductionModuleEnabled: (...args) => fromNative(() => assertProductionModuleEnabled(database, ...args)), currentAuthority: (...args) => fromNative(() => currentAuthority(database, ...args)), metricCatalogFor: (...args) => fromNative(() => metricCatalogFor(database, ...args)) });
}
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
export async function searchPlanningEvidence(db: SqlDatabase, actor: WorkContext, raw: unknown) { return invoke(() => application(db).searchPlanningEvidence(actor, raw)); }
export async function readPlanningEvidence(db: SqlDatabase, actor: WorkContext, rawMetric: string, recordId: string, rawFilters: unknown) { return invoke(() => application(db).readPlanningEvidence(actor, rawMetric, recordId, rawFilters)); }
export { planningEvidenceMetrics } from '@erpx/platform-runtime-server/domain/executive/planning-evidence';
