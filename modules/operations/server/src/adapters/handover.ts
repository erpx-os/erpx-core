import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { readDailyPlan } from "@erpx/work-projection-server/public/daily-plan";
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
function application(provided?: SqlDatabase) {
    let database = provided!;
    const repository: HandoverRepository<SqlStatement> = { readHandoverViewVersions(...args) { return HandoverCollaborationFacts(database).readHandoverViewVersions(...args); },
        readHandoverAcknowledgementRecipients(...args) { return HandoverCollaborationFacts(database).readHandoverAcknowledgementRecipients(...args); },
        readHandoverAcknowledgementAcknowledgements(...args) { return HandoverCollaborationFacts(database).readHandoverAcknowledgementAcknowledgements(...args); } };
    return createHandoverApplication({ repository, clock: { now: Date.now }, identifiers: { next: () => crypto.randomUUID() }, prepare: async (holding) => {
            if (!provided)
                database = (await nativeHoldingResources(holding)).write;
        }, production: process.env.NODE_ENV === 'production', batch: effects => database.batch(effects), policyRead: (key, read) => nativePolicyRead(database, key, read), policyNow: nativePolicyNow, readDailyPlan: (...args) => fromNative(() => readDailyPlan(database, ...args)), readablePost: (...args) => fromNative(() => readablePost(database, ...args)), staffPeople: (...args) => fromNative(() => staffPeople(database, ...args)), readablePmsSource: (...args) => fromNative(() => readablePmsSource(database, ...args)), pmsSourceRecipients: (...args) => fromNative(() => pmsSourceRecipients(database, ...args)) });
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

