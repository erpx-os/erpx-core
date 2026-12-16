import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { executeNativeAll } from "@erpx/platform-runtime-server/public/native-plan";
import { planIdentityControlRead } from "./native-control-read-plan";
export function calendarAvailabilityIdentityAccessFacts(db: SqlDatabase) {
    return { read1: async (facts: {
            value1: string;
            value2: string[];
            value3: number;
        }) => {
            return executeNativeAll<{
                user_id: string;
            }>(db, await planIdentityControlRead("pc_calendar_active_recipients", [facts.value1, facts.value2.join(','), facts.value3, facts.value3]));
        } };
}
