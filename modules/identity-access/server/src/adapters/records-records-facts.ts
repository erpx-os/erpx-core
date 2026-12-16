import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import "server-only";
import { planIdentityStatement } from './native-control-read-plan';
/** One owner-local fixed projection for the Records search assignment
 * existence read. The native identity assignment reader owns the same
 * authority shape. */
export function RecordsIdentityAccessFacts(database: SqlDatabase) {
    return { readSearchReferencesAssignment(user_id: string, now: number, now2: number) { return planIdentityStatement(database, 'pc_records_assignment_exists', [user_id, now, now2]).first(); } };
}
