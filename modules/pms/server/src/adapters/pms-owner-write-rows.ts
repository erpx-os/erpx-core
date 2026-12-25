import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { executeNativeRun } from "@erpx/platform-runtime-server/public/native-plan";
import { nativePmsOwnerWrite, type NativePmsWorkerIdentity } from "@erpx/pms-ui/public/native-pms";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";

type Rows = { results: Record<string, unknown>[] };
type Write = Promise<Rows> & Readonly<{ __pmsOwnerWrite: true; run(): Promise<Rows> }>;
export type WriteEffect = SqlStatement | Write;

type PlannedWriteResult = Readonly<{
  statement?: Readonly<{ sql: string; values: readonly unknown[] }>;
}>;

export function isWrite(step: WriteEffect): step is Write {
    return '__pmsOwnerWrite' in step && step.__pmsOwnerWrite === true;
}

function isRecord(value: unknown): value is Record<string, unknown> {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
}

async function rowsOf(write: ReturnType<typeof nativePmsOwnerWrite>, db?: SqlDatabase): Promise<Rows> {
    const result = await write.run() as Awaited<ReturnType<typeof nativePmsOwnerWrite>> & PlannedWriteResult;
    if (result.ok !== true)
        throw new ApiError(503, 'NATIVE_PMS_OWNER_WRITE_FAILED', 'The native Hotel write failed.');
    if (result.statement) {
        if (!db)
            throw new ApiError(503, 'PMS_NATIVE_WRITE_PLAN_DATABASE_REQUIRED', 'The native Hotel write plan requires the caller transaction.');
        if (typeof result.statement.sql !== 'string' || !result.statement.sql || !Array.isArray(result.statement.values))
            throw new ApiError(503, 'NATIVE_PMS_OWNER_WRITE_INVALID', 'The native Hotel write acknowledgement was invalid.');
        await executeNativeRun(db, result.statement);
        return { results: [] };
    }
    if (result.row === null || result.row === undefined)
        return { results: [] };
    if (!isRecord(result.row))
        throw new ApiError(503, 'NATIVE_PMS_OWNER_WRITE_INVALID', 'The native Hotel write acknowledgement was invalid.');
    return { results: [result.row] };
}

export function ownerWrite(companyId: string, worker?: NativePmsWorkerIdentity, db?: SqlDatabase): (kind: string, values: unknown[], callWorker?: NativePmsWorkerIdentity) => Write {
    return (kind: string, values: unknown[], callWorker?: NativePmsWorkerIdentity): Write => {
        const native = nativePmsOwnerWrite(companyId, kind, values, undefined, undefined, undefined, callWorker ?? worker);
        let pending: Promise<Rows> | null = null;
        const run = (): Promise<Rows> => (pending ??= rowsOf(native, db));
        return {
            __pmsOwnerWrite: true,
            run,
            then: (onfulfilled, onrejected) => run().then(onfulfilled, onrejected),
            catch: onrejected => run().catch(onrejected),
            finally: onfinally => run().finally(onfinally),
            [Symbol.toStringTag]: 'Write',
        };
    };
}
