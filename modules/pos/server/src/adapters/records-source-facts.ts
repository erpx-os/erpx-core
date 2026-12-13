import { hasPermission } from "@erpx/platform-contracts/permissions";
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { posPackageEnforcementMode } from '@erpx/commercial-server/adapters/development-package-enforcement';
import { nativePosPlan } from './native-owner-write';
import contract from "./owner-projection-fragments.json" with { type: "json" };

/**
 * Minimal source identifiers, with the same current authority as the record
 * reader. The owner SQL lives in the Rust registry
 * (`pos_read_record_source_ids` / `pos_read_record_source_ids_enforced` in
 * `read_tail_r34_reads`); this port only selects the enforced shape from the
 * typed deployment fact and carries the retired bind order. The denied shape
 * carries `denied: true` beside the table-free `WHERE FALSE` sentinel sql its
 * legacy executors still run; structured consumers gate on the flag instead
 * of sniffing the sql text. No mirror or fallback reader remains for the
 * permitted shapes.
 */
export async function readableRecordSourceIds(a: WorkContext) {
    if (!hasPermission(a, "pos.read") || a.departmentId) return { sql: contract.recordSourceIdsDenied, bindings: [] as unknown[], denied: true };
    const enforced = await posPackageEnforcementMode() === 'enforced';
    const bindings: unknown[] = [a.companyId, a.branchId, a.branchId, a.departmentId, a.departmentId, a.assignmentId, a.userId, a.role];
    const plan = await nativePosPlan(a.companyId, enforced ? 'pos_read_record_source_ids_enforced' : 'pos_read_record_source_ids', bindings);
    return { sql: plan.sql, bindings, denied: false };
}
