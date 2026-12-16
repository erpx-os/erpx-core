import "server-only";
import { z } from "zod";
import { createHash } from "node:crypto";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase, TransactionalSqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { replayCommand } from "@erpx/workflow-server/public/commands";
import { nativePmsExecuteCommand } from "../native-pms-command-ledger";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { loadPms } from "../../public/pms";
import { createPmsImport, type Batch, type PmsImportUnit, type PmsImportRepository } from "@erpx/pms-server/application/import";
import { pmsImportFinanceFacts } from "@erpx/finance-server/public/pms-import-facts";
import { nativePmsConfiguration, nativePmsImportCommand, NativePmsError } from "@erpx/pms-ui/public/native-pms";
import { importBatches } from "../native-lane-20/import-batch-client";
import { nativePmsLockFirst } from "../native-pms-read";

/**
 * Cutover-import write authority is native. The retained write facts are
 * dispatched to the pms axum command router (typed CommandKind, exact Host and
 * Origin derived from the registered Holding, Idempotency-Key); this adapter
 * keeps only owner reads and the Finance opening facts. There is no TypeScript
 * SQL fallback: a missing native configuration fails closed.
 *
 * Apply is a single native `applied` command: the native owner stamps the
 * opening entries, persists the simulated record delta, writes the
 * party/payment/balance/document rows per link, bumps the property and
 * transitions the batch in its own unit. This adapter therefore has no
 * TypeScript persist or per-link write path left to double-apply against it.
 * The standalone balance/document/property kinds remain available in the
 * native client allowlist and the Rust route for transitional direct-fact
 * callers; no TypeScript unit caller remains for them.
 */
function nativeWrite(actor: WorkContext, command: string, facts: Record<string, unknown>, key: string) {
    const raw = process.env.ERPX_NATIVE_PMS_CONFIG;
    if (raw === undefined)
        throw new NativePmsError("NATIVE_PMS_UNAVAILABLE", 503, "The native Hotel import service is unavailable.");
    const origin = nativePmsConfiguration(raw).holdings.find(holding => holding.holdingSlug === actor.holdingSlug)?.origin;
    if (!origin)
        throw new NativePmsError("NATIVE_PMS_AUTHORITY_INVALID", 403, "This Holding is not registered for native import writes.");
    const request = new Request(origin, { headers: { host: new URL(origin).host, origin } });
    return nativePmsImportCommand(request, actor, actor.holdingSlug, command, facts, key);
}

const appliedImport = z.object({
    id: z.string(),
    state: z.literal("applied"),
    version: z.number().int(),
    propertyId: z.string(),
    propertyVersion: z.number().int(),
});

function unit(db: SqlDatabase, actor: WorkContext, key = ""): PmsImportUnit<Promise<unknown>> {
    const finance = pmsImportFinanceFacts(db);
    const write = (command: string, facts: Record<string, unknown>) =>
        nativeWrite(actor, command, facts, key);
    return {
        // The bounded Company/Property batch list is owned by native lane 20.
        // No SQL is issued here; a foreign Property yields the original empty
        // result and any native failure fails closed in the client.
        batches: async (facts: {
            companyId: string;
            propertyId: string;
        }) => ({
            results: ((await importBatches(db, actor, facts.companyId, facts.propertyId)) ?? []) as Batch[],
        }),
        preview: (facts: {
            batchId: string;
            companyId: string;
            propertyId: string;
            cutoverDate: string;
            expectedVersion: number;
            fact5: string;
            fact6: string;
            userId: string;
            now: number;
            now2: number;
        }) => write("preview", {
            batchId: facts.batchId,
            companyId: facts.companyId,
            propertyId: facts.propertyId,
            cutoverDate: facts.cutoverDate,
            expectedVersion: facts.expectedVersion,
            definitionJson: facts.fact5,
            reportJson: facts.fact6,
            userId: facts.userId,
            now: facts.now,
            now2: facts.now2,
        }),
        batch: (facts: {
            batchId: string;
            companyId: string;
        }) => nativePmsLockFirst<Batch>('pms_lock_import_batch', [facts.batchId, facts.companyId], db),
        customer: facts => finance.customer(facts),
        openingJournal: facts => finance.openingJournal(facts),
        openingInvoice: facts => finance.openingInvoice(facts),
        receivableSchedules: facts => finance.receivableSchedules(facts),
        accountBalance: facts => finance.accountBalance(facts),
        approve: (facts: {
            userId: string;
            openingJournalId: string | null;
            fact2: number;
            id: string;
        }) => write("approve", {
            userId: facts.userId,
            openingJournalId: facts.openingJournalId,
            now: facts.fact2,
            id: facts.id,
        }),
        // The one apply write path: the native applied command owns the
        // entry stamp, the record-delta persistence, every per-link
        // party/payment/balance/document row, the property bump and the
        // batch transition, and returns the retained
        // {id,state:"applied",version,propertyId,propertyVersion} result.
        // `expectedVersion` binds the native approval check to the version
        // the caller applied against.
        appliedNative: async (facts: {
            now: number;
            id: string;
            expectedVersion: number;
        }) => {
            const result = appliedImport.safeParse(await write("applied", { now: facts.now, id: facts.id, expectedVersion: facts.expectedVersion }));
            if (!result.success || result.data.id !== facts.id)
                throw new NativePmsError("NATIVE_PMS_RESPONSE_INVALID");
            return result.data;
        },
        snapshot: (actor, id, lock) => loadPms(db, actor, id, lock),
        replay: (...args) => replayCommand(db, ...args),
        execute: (...args) => nativePmsExecuteCommand(db, ...args)
    };
}
function repository(db: TransactionalSqlDatabase, actor: WorkContext, key = ""): PmsImportRepository<Promise<unknown>> {
    return { ...unit(db, actor, key), transaction: work => db.transaction(tx => work(unit(tx, actor, key))) };
}
const application = createPmsImport<Promise<unknown>>({ clock: { now: () => Date.now() }, hash: value => createHash("sha256").update(value).digest("hex"), require: requirePermission, error: (status, code, message) => new ApiError(status, code, message), isBusinessError: (error): error is ApiError => error instanceof ApiError });
export function pmsImportBatches(db: SqlDatabase, actor: WorkContext, propertyId: string) { return application.pmsImportBatches(unit(db, actor), actor, propertyId); }
export function previewPmsImport(db: TransactionalSqlDatabase, actor: WorkContext, raw: unknown, key: string) { return application.previewPmsImport(repository(db, actor, key), actor, raw, key); }
export function approvePmsImport(db: TransactionalSqlDatabase, actor: WorkContext, raw: unknown, key: string) { return application.approvePmsImport(repository(db, actor, key), actor, raw, key); }
export function applyPmsImport(db: TransactionalSqlDatabase, actor: WorkContext, raw: unknown, key: string) { return application.applyPmsImport(repository(db, actor, key), actor, raw, key); }
