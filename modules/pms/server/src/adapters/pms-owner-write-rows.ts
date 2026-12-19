import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { nativePmsOwnerWrite } from "@erpx/pms-ui/public/native-pms";
import type { SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";

type Rows = { results: Record<string, unknown>[] };
type Write = Promise<Rows> & Readonly<{ __pmsOwnerWrite: true; run(): Promise<Rows> }>;
export type WriteEffect = SqlStatement | Write;

export function isWrite(step: WriteEffect): step is Write {
    return '__pmsOwnerWrite' in step && step.__pmsOwnerWrite === true;
}

function isRecord(value: unknown): value is Record<string, unknown> {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
}

async function rowsOf(write: ReturnType<typeof nativePmsOwnerWrite>): Promise<Rows> {
    const result = await write.run();
    if (result.ok !== true)
        throw new ApiError(503, 'NATIVE_PMS_OWNER_WRITE_FAILED', 'The native Hotel write failed.');
    if (result.row === null || result.row === undefined)
        return { results: [] };
    if (!isRecord(result.row))
        throw new ApiError(503, 'NATIVE_PMS_OWNER_WRITE_INVALID', 'The native Hotel write acknowledgement was invalid.');
    return { results: [result.row] };
}

export function ownerWrite(companyId: string): (kind: string, values: unknown[]) => Write {
    return (kind: string, values: unknown[]): Write => {
        const native = nativePmsOwnerWrite(companyId, kind, values);
        let pending: Promise<Rows> | null = null;
        const run = (): Promise<Rows> => (pending ??= rowsOf(native));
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
