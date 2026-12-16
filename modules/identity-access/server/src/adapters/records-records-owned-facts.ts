import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import "server-only";
import {planIdentityStatement} from './native-control-read-plan';
export function RecordsIdentityAccessOwnedFacts(control: SqlDatabase) {
    return { readSearchReferencesPeople(value: string) {
            return planIdentityStatement(control, 'pc_principal_search_people', [value]).all<{
                user_id: string;
                display_name: string;
            }>();
        } };
}
