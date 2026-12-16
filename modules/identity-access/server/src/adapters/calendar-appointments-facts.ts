import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { executeNativeAll } from '@erpx/platform-runtime-server/public/native-plan';
import { planIdentityControlRead } from './native-control-read-plan';
export function calendarAppointmentsIdentityAccessFacts(db: SqlDatabase) {
    return { read9: async (facts: {
            value1: string[];
        }) => {
            return executeNativeAll<{
                id: string;
                name: string;
            }>(db, await planIdentityControlRead('pc_user_id_name_json', [JSON.stringify(facts.value1)]));
        } };
}
