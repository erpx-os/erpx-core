import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { nativeOwnerWriteRow } from "../../../../work-projection/server/src/adapters/native-owner-write";
import {readablePost} from '@erpx/collaboration-server/public/social-source';
import { staffPeople } from "@erpx/operations-server/public/staff-policy";
import { readablePmsSource, pmsSourceRecipients } from "@erpx/pms-server/public/pms/source";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkSnapshot } from "@erpx/work-projection-server/public/work-items";
import { holdingResources as nativeHoldingResources } from '../../../../../platform/runtime/server/src/public/runtime';
import { policyRead as nativePolicyRead, policyNow as nativePolicyNow } from '@erpx/identity-access-server/public/iam-read-snapshot';
import { ApiError as NativeApiError } from '@erpx/platform-runtime-server/public/http';
import { type HandoverView, type HandoverAcknowledgement } from '@erpx/operations-server/domain/handover';
import { createHandoverApplication, type HandoverRepository } from '@erpx/operations-server/application/handover';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import type { SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { HandoverCollaborationFacts } from '@erpx/collaboration-server/public/operations-handover-facts';
export type { HandoverView } from '@erpx/operations-server/domain/handover';
export { handoverPublishSchema } from '@erpx/operations-server/domain/handover';
export type { HandoverAcknowledgement } from '@erpx/operations-server/domain/handover';
// The work-projection TS daily-plan service is retired; the stored plan is
// read through the native owner-read kind and resolved against the snapshot
// exactly as the retired readDailyPlan did (visible references only).
type StoredPlanItem = { type: string; id: string; variant: string };
async function readDailyPlan(actor: WorkContext, date: string, snapshot: WorkSnapshot) {
    const row = await nativeOwnerWriteRow<{ items_json: string; version: number }>('wp_daily_plan_read', [actor.companyId, actor.userId, date], `wp-daily-plan-read:${actor.companyId}:${actor.userId}:${date}`, { companyId: actor.companyId });
    const stored = row ? JSON.parse(row.items_json) as StoredPlanItem[] : [];
    const visible = new Set(snapshot.items.map(item => JSON.stringify([item.type, item.id, item.actionKind === "override" ? "override" : "record"])));
    return { items: stored.filter(item => visible.has(JSON.stringify([item.type, item.id, item.variant]))) };
}
function application(provided?: SqlDatabase) {
    let database = provided!;
    const repository: HandoverRepository<SqlStatement> = { readHandoverViewVersions(...args) { return HandoverCollaborationFacts(database).readHandoverViewVersions(...args); },
        readHandoverAcknowledgementRecipients(...args) { return HandoverCollaborationFacts(database).readHandoverAcknowledgementRecipients(...args); },
        readHandoverAcknowledgementAcknowledgements(...args) { return HandoverCollaborationFacts(database).readHandoverAcknowledgementAcknowledgements(...args); } };
    return createHandoverApplication({ repository, clock: { now: Date.now }, identifiers: { next: () => crypto.randomUUID() }, prepare: async (holding) => {
            if (!provided)
                database = (await nativeHoldingResources(holding)).write;
        }, production: process.env.NODE_ENV === 'production', batch: effects => database.batch(effects), policyRead: (key, read) => nativePolicyRead(database, key, read), policyNow: nativePolicyNow, readDailyPlan: (...args) => fromNative(() => readDailyPlan(...args)), readablePost: (...args) => fromNative(() => readablePost(database, ...args)), staffPeople: (...args) => fromNative(() => staffPeople(database, ...args)), readablePmsSource: (...args) => fromNative(() => readablePmsSource(database, ...args)), pmsSourceRecipients: (...args) => fromNative(() => pmsSourceRecipients(database, ...args)) });
}
async function fromNative<Result>(run: () => Promise<Result> | Result): Promise<Result> {
    try {
        return await run();
    }
    catch (error) {
        if (error instanceof NativeApiError)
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
            throw new NativeApiError(error.status, error.code, error.message);
        throw error;
    }
}
export async function handoverView(db: SqlDatabase, actor: WorkContext, snapshot: WorkSnapshot, now = Date.now()): Promise<HandoverView> { return invoke(() => application(db).handoverView(actor, snapshot, now)); }
export async function handoverAcknowledgement(db: SqlDatabase, actor: WorkContext, postId: string): Promise<HandoverAcknowledgement> { return invoke(() => application(db).handoverAcknowledgement(actor, postId)); }

