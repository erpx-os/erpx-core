import 'server-only';
import type { z } from 'zod';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { holdingResources } from '../../../../../platform/runtime/server/src/public/runtime';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { requirePermission } from '@erpx/identity-access-server/public/iam-permissions';
import { readablePmsSource, pmsSourceLink } from '@erpx/pms-server/public/pms/source';
import {getTask,taskSourceReadGuard} from '@erpx/operations-server/public/staff-task-read';
import {readablePost,sourceGuard} from '@erpx/collaboration-server/public/social-source';
import{createNativeSupportTicketRead}from '@erpx/support-server/public/support-ticket-read';
import { nativeRecordsActorContext, nativeRecordsGuard, nativeRecordsReadFirst } from './native-records-read';
// The owner read callbacks preserve recursive source references on the same DB.
const{getSupportTicket,supportTicketSourceGuards}=createNativeSupportTicketRead({read:readSourceRecord,visible:visibleSourceRecord,guards:sourceRecordGuards});
import { createSourceRecordApplication } from '@erpx/records-server/application/source-record-policy';
import { sourceRecordInput, type AuthorizedSourceRecord } from '@erpx/records-server/domain/source-record-policy';
export { sourceRecordInput, type AuthorizedSourceRecord } from '@erpx/records-server/domain/source-record-policy';
import { ownedRecordSource as commerceSource } from '@erpx/commerce-server/public/records-source-facts';
import {readPurchasedAccess} from '@erpx/commercial-server/public/purchase-boundary-client';
import {posPackageEnforcementMode} from '@erpx/commercial-server/public/development-package-enforcement';
import { nativePosRecordSourceSaleGuard, nativePosRecordSourceSaleLock, nativePosRecordSourceSaleReadStatement } from '@erpx/pos-server/public/native-pos-core-statement';
import { headers } from 'next/headers';
import { createHash } from 'node:crypto';
import type { SourceRow } from '@erpx/records-server/public/source-record-contract';
/** Native Maintenance record_source bridge. The owning Rust port
 * (`erpx_server_maintenance::public::record_source`) reads the plan/work row
 * inside the caller's serializable unit; this transport carries only the scoped
 * read to that native owner. No owner SQL or fallback remains in TypeScript. */
type MaintenanceSourceKind = 'maintenance_plan' | 'maintenance_work';
type MaintenanceNativeSettings = {
    privateBaseUrl: string;
    timeoutMs: number;
    holdings: { origin: string; holdingSlug: string; holdingId: string }[];
};
const maintFail = (status: number, code: string): never => {
    throw new ApiError(status, code, 'The native Maintenance source record is unavailable.');
};
const maintObject = (value: unknown): value is Record<string, unknown> =>
    !!value && typeof value === 'object' && !Array.isArray(value);
const maintText = (value: unknown): value is string => typeof value === 'string' && value.length > 0;
function maintConfig(raw: string): MaintenanceNativeSettings {
    let value: unknown;
    try { value = JSON.parse(raw); } catch { return maintFail(503, 'NATIVE_MAINTENANCE_SOURCE_RECORD_CONFIG_INVALID'); }
    if (!maintObject(value) || typeof value.privateBaseUrl !== 'string' ||
        !Number.isSafeInteger(value.timeoutMs) || (value.timeoutMs as number) < 250 || (value.timeoutMs as number) > 30000 ||
        !Array.isArray(value.holdings) || value.holdings.length < 1 || value.holdings.length > 64)
        return maintFail(503, 'NATIVE_MAINTENANCE_SOURCE_RECORD_CONFIG_INVALID');
    let base: URL;
    try { base = new URL(value.privateBaseUrl); } catch { return maintFail(503, 'NATIVE_MAINTENANCE_SOURCE_RECORD_CONFIG_INVALID'); }
    if (base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port ||
        base.username || base.password || value.privateBaseUrl !== base.origin)
        return maintFail(503, 'NATIVE_MAINTENANCE_SOURCE_RECORD_CONFIG_INVALID');
    for (const holding of value.holdings) {
        if (!maintObject(holding) || typeof holding.origin !== 'string' ||
            typeof holding.holdingSlug !== 'string' || !maintText(holding.holdingId))
            return maintFail(503, 'NATIVE_MAINTENANCE_SOURCE_RECORD_CONFIG_INVALID');
        try {
            const origin = new URL(holding.origin);
            if (origin.protocol !== 'https:' || holding.origin !== origin.origin || origin.port)
                return maintFail(503, 'NATIVE_MAINTENANCE_SOURCE_RECORD_CONFIG_INVALID');
        } catch { return maintFail(503, 'NATIVE_MAINTENANCE_SOURCE_RECORD_CONFIG_INVALID'); }
    }
    return value as MaintenanceNativeSettings;
}
async function nativeMaintenanceSourceRecord(actor: WorkContext, kind: MaintenanceSourceKind, id: string, version?: number): Promise<SourceRow | undefined> {
    const raw = process.env.ERPX_NATIVE_MAINTENANCE_CONFIG;
    if (raw === undefined) return undefined;
    const settings = maintConfig(raw);
    const target = settings.holdings.find(h => h.holdingSlug === actor.holdingSlug && h.holdingId === actor.holdingId);
    if (!target || !actor.authority || !actor.iam) return maintFail(409, 'WORK_CONTEXT_CHANGED');
    let incoming: Awaited<ReturnType<typeof headers>>;
    try { incoming = await headers(); } catch { return maintFail(503, 'NATIVE_MAINTENANCE_SOURCE_RECORD_UNAVAILABLE'); }
    const host = incoming.get('host');
    if (!host || new URL(target.origin).host !== host) return maintFail(409, 'WORK_CONTEXT_CHANGED');
    const h = new Headers({ host, accept: 'application/json', 'cache-control': 'no-cache' });
    const cookie = incoming.get('cookie');
    if (cookie) {
        if (new TextEncoder().encode(cookie).length > 8192) return maintFail(503, 'NATIVE_MAINTENANCE_SOURCE_RECORD_COOKIE_LIMIT');
        h.set('cookie', cookie);
    }
    h.set('x-erpx-context-company', actor.companyId);
    h.set('x-erpx-context-assignment', actor.assignmentId);
    h.set('x-erpx-context-revision', String(actor.authority.revision));
    h.set('x-erpx-context-assignment-version', String(actor.authority.assignmentVersion));
    if (actor.scope.kind !== 'holding' && actor.scope.branchSlug) h.set('x-erpx-workspace-branch', actor.scope.branchSlug);
    if (actor.scope.kind === 'department') h.set('x-erpx-workspace-department', actor.scope.departmentSlug);
    const url = new URL(`/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/${kind === 'maintenance_plan' ? 'maintenance/plans' : 'maintenance'}`, settings.privateBaseUrl);
    url.searchParams.set('id', id);
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), settings.timeoutMs);
    let response: Response;
    try { response = await fetch(url, { method: 'GET', headers: h, signal: controller.signal, redirect: 'error', cache: 'no-store' }); }
    catch { return maintFail(503, 'NATIVE_MAINTENANCE_SOURCE_RECORD_UNAVAILABLE'); }
    finally { clearTimeout(timer); }
    if (response.status === 403 || response.status === 404) {
        void response.body?.cancel().catch(() => undefined);
        return maintFail(response.status, 'SOURCE_RECORD_NOT_FOUND');
    }
    if (!response.ok || response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json') {
        void response.body?.cancel().catch(() => undefined);
        return maintFail(503, 'NATIVE_MAINTENANCE_SOURCE_RECORD_UNAVAILABLE');
    }
    let parsed: unknown;
    try { parsed = await response.json(); } catch { return maintFail(503, 'NATIVE_MAINTENANCE_SOURCE_RECORD_RESPONSE_INVALID'); }
    if (!maintObject(parsed) || !maintObject(parsed.data) || !maintObject(parsed.context))
        return maintFail(503, 'NATIVE_MAINTENANCE_SOURCE_RECORD_RESPONSE_INVALID');
    const context = parsed.context;
    if (context.companyId !== actor.companyId || context.assignmentId !== actor.assignmentId ||
        context.revision !== actor.authority.revision || context.assignmentVersion !== actor.authority.assignmentVersion ||
        !Array.isArray(context.permissions) ||
        !actor.iam.permissions.every(permission => (context.permissions as unknown[]).includes(permission)))
        return maintFail(409, 'WORK_CONTEXT_CHANGED');
    const row = kind === 'maintenance_plan' ? parsed.data.plan : parsed.data.work;
    if (!maintObject(row) || !maintText(row.id) || !maintText(row.company_id) ||
        typeof row.version !== 'number' || !Number.isSafeInteger(row.version) ||
        typeof row.title !== 'string' || typeof row.status !== 'string')
        return maintFail(503, 'NATIVE_MAINTENANCE_SOURCE_RECORD_RESPONSE_INVALID');
    if (row.id !== id || row.company_id !== actor.companyId) return maintFail(404, 'SOURCE_RECORD_NOT_FOUND');
    if (version !== undefined && row.version !== version) return maintFail(409, 'SOURCE_RECORD_CHANGED');
    const branchId = row.branch_id, departmentId = row.department_id;
    if (!(branchId === null || typeof branchId === 'string') || !(departmentId === null || typeof departmentId === 'string'))
        return maintFail(503, 'NATIVE_MAINTENANCE_SOURCE_RECORD_RESPONSE_INVALID');
    return { id: row.id, company_id: row.company_id, branch_id: branchId, department_id: departmentId,
        version: row.version, title: row.title, status: row.status };
}
/** Native Assets record-source bridge. The owning Rust port
 * (`erpx_server_assets::public::record_source`) reads the asset row inside the
 * caller's serializable unit and rechecks its SHA-256 image digest; this
 * transport carries only a scoped detail read to that native owner. No owner
 * SQL or fallback remains in TypeScript. */
type AssetNativeSettings = {
    privateBaseUrl: string;
    timeoutMs: number;
    holdings: { origin: string; holdingSlug: string; holdingId: string }[];
};
const assetFail = (status: number, code: string): never => {
    throw new ApiError(status, code, 'The native Assets source record is unavailable.');
};
const assetObject = (value: unknown): value is Record<string, unknown> =>
    !!value && typeof value === 'object' && !Array.isArray(value);
const assetText = (value: unknown): value is string => typeof value === 'string' && value.length > 0;
function assetConfig(raw: string): AssetNativeSettings {
    let value: unknown;
    try { value = JSON.parse(raw); } catch { return assetFail(503, 'NATIVE_ASSET_SOURCE_RECORD_CONFIG_INVALID'); }
    if (!assetObject(value) || typeof value.privateBaseUrl !== 'string' ||
        !Number.isSafeInteger(value.timeoutMs) || (value.timeoutMs as number) < 250 || (value.timeoutMs as number) > 30000 ||
        !Array.isArray(value.holdings) || value.holdings.length < 1 || value.holdings.length > 64)
        return assetFail(503, 'NATIVE_ASSET_SOURCE_RECORD_CONFIG_INVALID');
    let base: URL;
    try { base = new URL(value.privateBaseUrl); } catch { return assetFail(503, 'NATIVE_ASSET_SOURCE_RECORD_CONFIG_INVALID'); }
    if (base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port ||
        base.username || base.password || value.privateBaseUrl !== base.origin)
        return assetFail(503, 'NATIVE_ASSET_SOURCE_RECORD_CONFIG_INVALID');
    for (const holding of value.holdings) {
        if (!assetObject(holding) || typeof holding.origin !== 'string' ||
            typeof holding.holdingSlug !== 'string' || !assetText(holding.holdingId))
            return assetFail(503, 'NATIVE_ASSET_SOURCE_RECORD_CONFIG_INVALID');
        try {
            const origin = new URL(holding.origin);
            if (origin.protocol !== 'https:' || holding.origin !== origin.origin || origin.port)
                return assetFail(503, 'NATIVE_ASSET_SOURCE_RECORD_CONFIG_INVALID');
        } catch { return assetFail(503, 'NATIVE_ASSET_SOURCE_RECORD_CONFIG_INVALID'); }
    }
    return value as AssetNativeSettings;
}
/** Digest over the selected source facts. The recheck below reads the owning
 * row again and refuses a source whose facts changed between the two reads. */
const assetSourceDigest = (row: SourceRow): string => createHash('sha256')
    .update(JSON.stringify([row.id, row.company_id, row.branch_id, row.department_id, row.version, row.title, row.status]))
    .digest('hex');
async function assetDetailHeaders(actor: WorkContext, target: AssetNativeSettings['holdings'][number], incoming: Headers): Promise<Headers> {
    const host = incoming.get('host');
    if (!host || new URL(target.origin).host !== host) return assetFail(409, 'WORK_CONTEXT_CHANGED');
    if (!actor.authority || !actor.iam) return assetFail(409, 'WORK_CONTEXT_CHANGED');
    const h = new Headers({ host, accept: 'application/json', 'cache-control': 'no-cache' });
    const cookie = incoming.get('cookie');
    if (cookie) {
        if (new TextEncoder().encode(cookie).length > 8192) return assetFail(503, 'NATIVE_ASSET_SOURCE_RECORD_COOKIE_LIMIT');
        h.set('cookie', cookie);
    }
    h.set('x-erpx-context-company', actor.companyId);
    h.set('x-erpx-context-assignment', actor.assignmentId);
    h.set('x-erpx-context-revision', String(actor.authority.revision));
    h.set('x-erpx-context-assignment-version', String(actor.authority.assignmentVersion));
    if (actor.scope.kind !== 'holding' && actor.scope.branchSlug) h.set('x-erpx-workspace-branch', actor.scope.branchSlug);
    if (actor.scope.kind === 'department') h.set('x-erpx-workspace-department', actor.scope.departmentSlug);
    return h;
}
async function readAssetDetail(settings: AssetNativeSettings, actor: WorkContext, incoming: Headers, id: string): Promise<SourceRow | undefined> {
    const target = settings.holdings.find(h => h.holdingSlug === actor.holdingSlug && h.holdingId === actor.holdingId);
    if (!target) return undefined;
    const h = await assetDetailHeaders(actor, target, incoming);
    const url = new URL(`/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/assets`, settings.privateBaseUrl);
    url.searchParams.set('id', id);
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), settings.timeoutMs);
    let response: Response;
    try { response = await fetch(url, { method: 'GET', headers: h, signal: controller.signal, redirect: 'error', cache: 'no-store' }); }
    catch { return assetFail(503, 'NATIVE_ASSET_SOURCE_RECORD_UNAVAILABLE'); }
    finally { clearTimeout(timer); }
    if (response.status === 403 || response.status === 404) {
        void response.body?.cancel().catch(() => undefined);
        return assetFail(response.status, 'SOURCE_RECORD_NOT_FOUND');
    }
    if (!response.ok || response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json') {
        void response.body?.cancel().catch(() => undefined);
        return assetFail(503, 'NATIVE_ASSET_SOURCE_RECORD_UNAVAILABLE');
    }
    let parsed: unknown;
    try { parsed = await response.json(); } catch { return assetFail(503, 'NATIVE_ASSET_SOURCE_RECORD_RESPONSE_INVALID'); }
    if (!assetObject(parsed) || !assetObject(parsed.data) || !assetObject(parsed.context))
        return assetFail(503, 'NATIVE_ASSET_SOURCE_RECORD_RESPONSE_INVALID');
    const context = parsed.context;
    if (!actor.iam || context.companyId !== actor.companyId || context.assignmentId !== actor.assignmentId ||
        context.revision !== actor.authority?.revision || context.assignmentVersion !== actor.authority?.assignmentVersion ||
        !Array.isArray(context.permissions) ||
        !actor.iam.permissions.every(permission => (context.permissions as unknown[]).includes(permission)))
        return assetFail(409, 'WORK_CONTEXT_CHANGED');
    const row = parsed.data.asset;
    if (!assetObject(row) || !assetText(row.id) || !assetText(row.company_id) ||
        typeof row.version !== 'number' || !Number.isSafeInteger(row.version) ||
        typeof row.name !== 'string' || typeof row.lifecycle_status !== 'string')
        return assetFail(503, 'NATIVE_ASSET_SOURCE_RECORD_RESPONSE_INVALID');
    if (row.id !== id || row.company_id !== actor.companyId) return assetFail(404, 'SOURCE_RECORD_NOT_FOUND');
    const branchId = row.branch_id, departmentId = row.department_id;
    if (!(branchId === null || typeof branchId === 'string') || !(departmentId === null || typeof departmentId === 'string'))
        return assetFail(503, 'NATIVE_ASSET_SOURCE_RECORD_RESPONSE_INVALID');
    return { id: row.id, company_id: row.company_id, branch_id: branchId, department_id: departmentId,
        version: row.version, title: row.name, status: row.lifecycle_status };
}
async function nativeAssetSourceRecord(actor: WorkContext, id: string, version?: number): Promise<SourceRow | undefined> {
    const raw = process.env.ERPX_NATIVE_ASSETS_CONFIG;
    if (raw === undefined) return undefined;
    const settings = assetConfig(raw);
    let incoming: Awaited<ReturnType<typeof headers>>;
    try { incoming = await headers(); } catch { return assetFail(503, 'NATIVE_ASSET_SOURCE_RECORD_UNAVAILABLE'); }
    const first = await readAssetDetail(settings, actor, incoming, id);
    if (first === undefined) return undefined;
    // Recheck the source facts through a second native read: a changed digest
    // fails closed rather than handing a stale source to a downstream command.
    const recheck = await readAssetDetail(settings, actor, incoming, id);
    if (recheck === undefined || assetSourceDigest(recheck) !== assetSourceDigest(first))
        return assetFail(409, 'SOURCE_RECORD_CHANGED');
    if (version !== undefined && recheck.version !== version) return assetFail(409, 'SOURCE_RECORD_CHANGED');
    return recheck;
}
/** Native Field source-record bridge. The owning Rust port
 * (`erpx_field_service_server::public::source_record`) reads the order row
 * inside the caller's serializable unit and checks the requested version;
 * this transport carries only the scoped read to that native owner. No owner
 * SQL or fallback remains in TypeScript. */
type FieldNativeSettings = {
    privateBaseUrl: string;
    timeoutMs: number;
    holdings: { origin: string; holdingSlug: string; holdingId: string }[];
};
const fieldFail = (status: number, code: string): never => {
    throw new ApiError(status, code, 'The native Field source record is unavailable.');
};
const fieldObject = (value: unknown): value is Record<string, unknown> =>
    !!value && typeof value === 'object' && !Array.isArray(value);
const fieldText = (value: unknown): value is string => typeof value === 'string' && value.length > 0;
function fieldConfig(raw: string): FieldNativeSettings {
    let value: unknown;
    try { value = JSON.parse(raw); } catch { return fieldFail(503, 'NATIVE_FIELD_SOURCE_RECORD_CONFIG_INVALID'); }
    if (!fieldObject(value) || typeof value.privateBaseUrl !== 'string' ||
        !Number.isSafeInteger(value.timeoutMs) || (value.timeoutMs as number) < 250 || (value.timeoutMs as number) > 30000 ||
        !Array.isArray(value.holdings) || value.holdings.length < 1 || value.holdings.length > 64)
        return fieldFail(503, 'NATIVE_FIELD_SOURCE_RECORD_CONFIG_INVALID');
    let base: URL;
    try { base = new URL(value.privateBaseUrl); } catch { return fieldFail(503, 'NATIVE_FIELD_SOURCE_RECORD_CONFIG_INVALID'); }
    if (base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port ||
        base.username || base.password || value.privateBaseUrl !== base.origin)
        return fieldFail(503, 'NATIVE_FIELD_SOURCE_RECORD_CONFIG_INVALID');
    for (const holding of value.holdings) {
        if (!fieldObject(holding) || typeof holding.origin !== 'string' ||
            typeof holding.holdingSlug !== 'string' || !fieldText(holding.holdingId))
            return fieldFail(503, 'NATIVE_FIELD_SOURCE_RECORD_CONFIG_INVALID');
        try {
            const origin = new URL(holding.origin);
            if (origin.protocol !== 'https:' || holding.origin !== origin.origin || origin.port)
                return fieldFail(503, 'NATIVE_FIELD_SOURCE_RECORD_CONFIG_INVALID');
        } catch { return fieldFail(503, 'NATIVE_FIELD_SOURCE_RECORD_CONFIG_INVALID'); }
    }
    return value as FieldNativeSettings;
}
export async function nativeFieldSourceRecord(actor: WorkContext, id: string, version?: number): Promise<SourceRow | undefined> {
    const raw = process.env.ERPX_NATIVE_FIELD_SERVICE_SOURCE_RECORD_CONFIG;
    if (raw === undefined) return undefined;
    const settings = fieldConfig(raw);
    const target = settings.holdings.find(h => h.holdingSlug === actor.holdingSlug && h.holdingId === actor.holdingId);
    if (!target || !actor.authority || !actor.iam) return fieldFail(409, 'WORK_CONTEXT_CHANGED');
    let incoming: Awaited<ReturnType<typeof headers>>;
    try { incoming = await headers(); } catch { return fieldFail(503, 'NATIVE_FIELD_SOURCE_RECORD_UNAVAILABLE'); }
    const host = incoming.get('host');
    if (!host || new URL(target.origin).host !== host) return fieldFail(409, 'WORK_CONTEXT_CHANGED');
    const h = new Headers({ host, accept: 'application/json', 'cache-control': 'no-cache' });
    const cookie = incoming.get('cookie');
    if (cookie) {
        if (new TextEncoder().encode(cookie).length > 8192) return fieldFail(503, 'NATIVE_FIELD_SOURCE_RECORD_COOKIE_LIMIT');
        h.set('cookie', cookie);
    }
    h.set('x-erpx-context-company', actor.companyId);
    h.set('x-erpx-context-assignment', actor.assignmentId);
    h.set('x-erpx-context-revision', String(actor.authority.revision));
    h.set('x-erpx-context-assignment-version', String(actor.authority.assignmentVersion));
    if (actor.scope.kind !== 'holding' && actor.scope.branchSlug) h.set('x-erpx-workspace-branch', actor.scope.branchSlug);
    if (actor.scope.kind === 'department') h.set('x-erpx-workspace-department', actor.scope.departmentSlug);
    const url = new URL(`/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/field-service/orders/${encodeURIComponent(id)}/source-record`, settings.privateBaseUrl);
    if (version !== undefined) url.searchParams.set('version', String(version));
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), settings.timeoutMs);
    let response: Response;
    try { response = await fetch(url, { method: 'GET', headers: h, signal: controller.signal, redirect: 'error', cache: 'no-store' }); }
    catch { return fieldFail(503, 'NATIVE_FIELD_SOURCE_RECORD_UNAVAILABLE'); }
    finally { clearTimeout(timer); }
    if (response.status === 403 || response.status === 404) {
        void response.body?.cancel().catch(() => undefined);
        return fieldFail(response.status, 'SOURCE_RECORD_NOT_FOUND');
    }
    if (response.status === 409) {
        let conflict: unknown;
        try { conflict = await response.json(); } catch { conflict = undefined; }
        if (fieldObject(conflict) && fieldObject(conflict.error) && conflict.error.code === 'SOURCE_RECORD_CHANGED')
            return fieldFail(409, 'SOURCE_RECORD_CHANGED');
        return fieldFail(503, 'NATIVE_FIELD_SOURCE_RECORD_UNAVAILABLE');
    }
    if (!response.ok || response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json') {
        void response.body?.cancel().catch(() => undefined);
        return fieldFail(503, 'NATIVE_FIELD_SOURCE_RECORD_UNAVAILABLE');
    }
    let parsed: unknown;
    try { parsed = await response.json(); } catch { return fieldFail(503, 'NATIVE_FIELD_SOURCE_RECORD_RESPONSE_INVALID'); }
    if (!fieldObject(parsed) || !fieldObject(parsed.data) || !fieldObject(parsed.context))
        return fieldFail(503, 'NATIVE_FIELD_SOURCE_RECORD_RESPONSE_INVALID');
    const context = parsed.context;
    if (context.companyId !== actor.companyId || context.assignmentId !== actor.assignmentId ||
        context.revision !== actor.authority.revision || context.assignmentVersion !== actor.authority.assignmentVersion ||
        !Array.isArray(context.permissions) ||
        !actor.iam.permissions.every(permission => (context.permissions as unknown[]).includes(permission)))
        return fieldFail(409, 'WORK_CONTEXT_CHANGED');
    const row = parsed.data;
    if (!fieldText(row.id) || !fieldText(row.companyId) ||
        typeof row.version !== 'number' || !Number.isSafeInteger(row.version) ||
        typeof row.title !== 'string' || typeof row.status !== 'string')
        return fieldFail(503, 'NATIVE_FIELD_SOURCE_RECORD_RESPONSE_INVALID');
    if (row.id !== id || row.companyId !== actor.companyId) return fieldFail(404, 'SOURCE_RECORD_NOT_FOUND');
    if (version !== undefined && row.version !== version) return fieldFail(409, 'SOURCE_RECORD_CHANGED');
    const branchId = row.branchId, departmentId = row.departmentId;
    if (!(branchId === null || typeof branchId === 'string') || !(departmentId === null || typeof departmentId === 'string'))
        return fieldFail(503, 'NATIVE_FIELD_SOURCE_RECORD_RESPONSE_INVALID');
    return { id: row.id, company_id: row.companyId, branch_id: branchId, department_id: departmentId,
        version: row.version, title: row.title, status: row.status };
}
// The pms_record guard condition (the PMS-owned source union plus readable
// predicate, rendered to one fixed condition at this call site) now resolves
// through the native Records guard kind and the unchanged Workflow assertion
// path on the caller's open unit; binds stay in the retired order.
// The POS sale source below delegates in-file to the native POS owner
// statements (sale read, row lease and version guard on the caller's unit)
// with the purchase-history check staying caller-side via the commercial
// boundary. Mirrors the retired POS `ownedRecordSource` wrapper exactly.
function application(provided?: SqlDatabase, requestedVersion?: number): ReturnType<typeof createSourceRecordApplication<SqlStatement>> {
    let database = provided!;
    return createSourceRecordApplication<SqlStatement>({ clock: { now: Date.now }, prepare: async (holding) => { database = provided ?? (await holdingResources(holding)).write; }, authorize: (a, permission) => fromNativeSync(() => requirePermission(a, permission)), taskGrant: async (a, now) => !!await nativeRecordsReadFirst('records_rd_source_policy_assignment_grant', [a.assignmentId, a.companyId, a.userId, a.role, now, now], a.companyId, database, undefined, nativeRecordsActorContext(a)), task: (a, id) => fromNative(() => getTask(database, a, id)), pms: (a, id) => fromNative(() => readablePmsSource(database, a, id)), pmsLink: pmsSourceLink, support: (a, id) => fromNative(() => getSupportTicket(a, id, database)), source: (a, kind, id) => {
            switch (kind) {
                case 'commerce_order': return commerceSource(database).read(a, kind, id);
                case 'field_service_order': return fromNative(async () => {
                    if (provided) throw new BusinessRuleError(503, 'FIELD_RECORD_SOURCE_NATIVE_UNIT_REQUIRED', 'This Field-linked operation requires the native Records transaction.');
                    const record = await nativeFieldSourceRecord(a, id, requestedVersion);
                    if (record === undefined) throw new BusinessRuleError(503, 'FIELD_RECORD_SOURCE_NATIVE_UNAVAILABLE', 'The native Field source is unavailable.');
                    return record;
                });
                case 'pos_sale': return (async () => { if (!(await readPurchasedAccess(database, await posPackageEnforcementMode(), { companyId: a.companyId, capability: 'pos.sales' })).history) return null; return nativePosRecordSourceSaleReadStatement<SourceRow>(database, a.companyId, { id, company: a.companyId, branch: a.branchId, branch2: a.branchId, department: a.departmentId, department2: a.departmentId, assignmentId: a.assignmentId, userId: a.userId, role: a.role }); })();
                case 'asset': return fromNative(async () => {
                    if (provided) throw new BusinessRuleError(503, 'ASSET_RECORD_SOURCE_NATIVE_UNIT_REQUIRED', 'This Asset-linked operation requires the native Records transaction.');
                    const record = await nativeAssetSourceRecord(a, id, requestedVersion);
                    if (record === undefined) throw new BusinessRuleError(503, 'ASSET_RECORD_SOURCE_NATIVE_UNAVAILABLE', 'The native Asset source is unavailable.');
                    return record;
                });
                case 'maintenance_plan':
                case 'maintenance_work': return fromNative(async () => {
                    if (provided) throw new BusinessRuleError(503, 'MAINTENANCE_RECORD_SOURCE_NATIVE_UNIT_REQUIRED', 'This Maintenance-linked operation requires the native Records transaction.');
                    const record = await nativeMaintenanceSourceRecord(a, kind, id, requestedVersion);
                    if (record === undefined) throw new BusinessRuleError(503, 'MAINTENANCE_RECORD_SOURCE_NATIVE_UNAVAILABLE', 'The native Maintenance source is unavailable.');
                    return record;
                });
            }
        }, taskGuard: (a, id, version, key, step) => taskSourceReadGuard(database, a, id, version, key, step), postGuard: async (a, id, key, step) => sourceGuard(database, key, await fromNative(() => readablePost(database, a, id)), a.userId, step), pmsGuard: (a, key, source, step) => nativeRecordsGuard(database, a.companyId, 'records_guard_source_policy_pms_record', key, step, [source.id, a.companyId, source.version, a.userId, a.assignmentId]), supportGuards: (a, key, source, step) => fromNative(() => supportTicketSourceGuards(database, a, key, source.id, source.version, step)), sourceGuards: (a, key, source, step) => {
            switch (source.kind) {
                case 'commerce_order': return commerceSource(database).guards(a, key, { ...source, kind: source.kind }, step);
                case 'field_service_order': throw new BusinessRuleError(503, 'FIELD_RECORD_SOURCE_NATIVE_UNIT_REQUIRED', 'This Field-linked operation requires the native Records transaction.');
                case 'pos_sale': return (async () => [await nativePosRecordSourceSaleLock(database, a.companyId, source.id), nativePosRecordSourceSaleGuard(database, a.companyId, key, step, { id: source.id, company: a.companyId, version: source.version, branch: a.branchId, branch2: a.branchId, department: a.departmentId, department2: a.departmentId, assignmentId: a.assignmentId, userId: a.userId, role: a.role })])();
                case 'asset': throw new BusinessRuleError(503, 'ASSET_RECORD_SOURCE_NATIVE_UNIT_REQUIRED', 'This Asset-linked operation requires the native Records transaction.');
                case 'maintenance_plan':
                case 'maintenance_work': throw new BusinessRuleError(503, 'MAINTENANCE_RECORD_SOURCE_NATIVE_UNIT_REQUIRED', 'This Maintenance-linked operation requires the native Records transaction.');
                default: throw new ApiError(422, 'SOURCE_RECORD_INVALID', 'Unsupported source record.');
            }
        } });
}
function fromNativeSync<Result>(run: () => Result) {
    try {
        return run();
    }
    catch (error) {
        if (error instanceof ApiError)
            throw new BusinessRuleError(error.status, error.code, error.message);
        throw error;
    }
}
async function fromNative<Result>(run: () => Promise<Result>) {
    try {
        return await run();
    }
    catch (error) {
        if (error instanceof ApiError)
            throw new BusinessRuleError(error.status, error.code, error.message);
        throw error;
    }
}
async function invoke<Result>(run: () => Promise<Result>) {
    try {
        return await run();
    }
    catch (error) {
        if (error instanceof BusinessRuleError)
            throw new ApiError(error.status, error.code, error.message);
        throw error;
    }
}
export async function readSourceRecord(a: WorkContext, raw: z.infer<typeof sourceRecordInput>, db?: SqlDatabase): Promise<AuthorizedSourceRecord> { return invoke(() => application(db,raw.version).readSourceRecord(a, raw)); }
export async function visibleSourceRecord(a: WorkContext, input: z.infer<typeof sourceRecordInput>, db?: SqlDatabase): Promise<AuthorizedSourceRecord | null> { return invoke(() => application(db,input.version).visibleSourceRecord(a, input)); }
export async function sourceRecordGuards(db: SqlDatabase, a: WorkContext, key: string, source: AuthorizedSourceRecord, step = 'source-record'): Promise<SqlStatement[]> { return invoke(() => application(db).sourceRecordGuards(a, key, source, step)); }
