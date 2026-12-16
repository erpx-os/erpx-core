import { workflowRecordPage } from '@erpx/workflow-server/adapters/document-sources';
import type {SqlStatement, SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import 'server-only';
import { type FlowKind } from "@erpx/platform-shared-ui/lib/flow";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { companyAuthority } from "@erpx/operations-server/public/staff-policy";
import { requireFlowAccess } from "@erpx/workflow-server/adapters/flow-access";
import {resolveFlow} from '@erpx/workflow-server/adapters/flow-routing';
import { holdingResources as nativeHoldingResources } from '../../../../../platform/runtime/server/src/public/runtime';
import { policyRead as nativePolicyRead, policyNow as nativePolicyNow } from '@erpx/identity-access-server/public/iam-read-snapshot';

import { ApiError as NativeApiError } from '@erpx/platform-runtime-server/public/http';
import { createRoutingAttentionApplication, type RoutingAttentionRepository } from '@erpx/workflow-server/application/routing-attention';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
function application(provided?: SqlDatabase, cookie: string | null = null) { let database = provided!; const repository: RoutingAttentionRepository = { readRoutingAttentionRows(companyId: string, after: string, query: {
        kind: FlowKind;
        after: string;
        limit: number;
    }) { return workflowRecordPage(database, query.kind, companyId, after); } }; return createRoutingAttentionApplication<SqlStatement>({repository, clock: { now: Date.now }, identifiers: { next: () => crypto.randomUUID() }, prepare: async (holding) => { if (!provided)
        database = (await nativeHoldingResources(holding)).write; }, production: process.env.NODE_ENV === 'production', batch: effects => database.batch(effects), policyRead: (key, read) => nativePolicyRead(database, key, read), policyNow: nativePolicyNow, companyAuthority: (...args) => fromNative(() => companyAuthority(database, ...args)), requireFlowAccess: (...args) => fromNative(async () => { await requireFlowAccess(args[0], args[1], args[2], database, cookie); }), resolveFlow: (...args) => fromNative(() => resolveFlow(database, ...args))}); }
async function fromNative<Result>(run: () => Promise<Result> | Result): Promise<Result> { try {
    return await run();
}
catch (error) {
    if (error instanceof NativeApiError)
        throw new BusinessRuleError(error.status, error.code, error.message);
    throw error;
} }
async function invoke<Result>(run: () => Promise<Result>) { try {
    return await run();
}
catch (error) {
    if (error instanceof BusinessRuleError)
        throw new NativeApiError(error.status, error.code, error.message);
    throw error;
} }
export async function requireRoutingManager(actor: WorkContext, cookie: string | null = null) { const db = (await nativeHoldingResources(actor.holdingId)).write; await invoke(() => application(db, cookie).requireRoutingManager(actor)); return db; }
export async function routingAttention(actor: WorkContext, input: unknown, cookie: string | null = null) { return invoke(() => application(undefined, cookie).routingAttention(actor, input)); }
