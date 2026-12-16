import { drainSocialAgent } from "@erpx/collaboration-server/public/social-agent";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { registeredResources, registeredDatabases, resourceSlots, type RegistryEnv } from "@erpx/platform-runtime-ui/lib/holding-registry";
import { drainExpenseAi } from "@erpx/people-payroll-server/public/expense-ai";
import type { BetaEnvironment } from "@erpx/manage-erpx-server/public/beta-config";
export type JobEnv = RegistryEnv & BetaEnvironment & {
    [binding: string]: unknown;
    CONTROL_DB?: SqlDatabase;
};
import { createJobProjectorApplication } from '@erpx/workflow-server/application/job-projector';
import type { EventMessage } from '@erpx/workflow-server/domain/job-projector';
import { commitWorkflowProjection } from '@erpx/work-projection-server/public/workflow-projector';
import { taskProjectionSource } from '@erpx/operations-server/public/workflow-projection-source';
import { peopleProjectionSource } from '@erpx/people-payroll-server/public/workflow-projection-source';
import { workflowCustomerNotificationId } from '@erpx/sales-server/public/workflow-notification-source';
export type { EventMessage } from '@erpx/workflow-server/domain/job-projector';
export async function project(env: JobEnv, message: EventMessage) {
    const known = resourceSlots(env).some(slot => slot.id === message.holdingId);
    if (!known)
        throw Error('INVALID_HOLDING');
    const { read, write } = registeredDatabases(env, message.holdingId);
    return createJobProjectorApplication({ knownHolding: () => known, clock: { now: Date.now }, production: process.env.NODE_ENV === 'production',
        customerNotificationId: id => workflowCustomerNotificationId(write, id), deliverCustomerNotification: async (id) => (await import('@erpx/sales-server/public/sales-customer-notifications')).deliverCustomerNotification(write, env, id),
        legalAi: async () => { await (await import('@erpx/legal-server/public/legal/jobs')).drainLegalAi(write, env); }, socialAgent: async (id) => { await drainSocialAgent(write, env, id, undefined, registeredResources(env, message.holdingId).files, message.holdingId); },
        expenseAi: async (id) => { await drainExpenseAi(write, registeredResources(env, message.holdingId).files, env, id); }, financeAi: async () => { await (await import('@erpx/finance-server/public/finance-ai')).drainFinanceAi(write, env); }, requestAi: async (id) => { await runNativeRequestAiWorker(message.holdingId, id); },
        ownerSource: (kind, id) => kind === 'task' ? taskProjectionSource(message.holdingId, id) : peopleProjectionSource(write, kind, id),
        project: (event, payload, version, work, times) => commitWorkflowProjection(read, event, payload, version, work, times),
    }).project(message);
}

const exec = promisify(execFile);

/**
 * Runs one bounded native Records request-AI drain for the exact Holding and
 * request carried by the workflow event. The worker owns claim/lease,
 * serialization and the terminal commit; a missing native worker is a hard
 * failure, never a TypeScript AI drain fallback.
 */
async function runNativeRequestAiWorker(holdingId: string, requestId: string): Promise<void> {
    const binary = process.env.ERPX_NATIVE_SERVER_BIN, manifest = process.env.ERPX_DATABASE_MANIFEST;
    if (!binary || !manifest) throw Object.assign(new Error("The native request-AI drain worker is not configured."), { code: "NATIVE_REQUEST_AI_WORKER_REQUIRED" });
    let stdout: string;
    try {
        ({ stdout } = await exec(binary, ["request-ai-drain-worker", "--once", "--database-manifest", manifest, "--holding", holdingId, "--request", requestId], { timeout: 120_000, maxBuffer: 2 * 1024 * 1024, env: process.env, windowsHide: true }));
    } catch {
        throw Object.assign(new Error("The native request-AI drain worker did not complete."), { code: "NATIVE_REQUEST_AI_WORKER_FAILED" });
    }
    let outcome: unknown;
    try { outcome = JSON.parse(stdout); }
    catch { throw Object.assign(new Error("The native request-AI drain worker response is invalid."), { code: "NATIVE_REQUEST_AI_WORKER_RESPONSE_INVALID" }); }
    const holdings = outcome && typeof outcome === "object" && !Array.isArray(outcome) ? (outcome as { holdings?: unknown }).holdings : undefined;
    // `locked:false` means another cycle holds the drain lock and is already
    // handling the queue; it is a safe no-op for this event, never a fallback.
    if (!Array.isArray(holdings) || holdings.length !== 1 || !holdings[0] || typeof holdings[0] !== "object" || (holdings[0] as { holdingId?: unknown }).holdingId !== holdingId)
        throw Object.assign(new Error("The native request-AI drain worker target is invalid."), { code: "NATIVE_REQUEST_AI_WORKER_TARGET_MISMATCH" });
}
