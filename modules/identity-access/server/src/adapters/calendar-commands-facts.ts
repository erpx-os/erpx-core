import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { executeNativeAll } from "@erpx/platform-runtime-server/public/native-plan";
import { planIdentityStatement, planIdentityControlRead } from "./native-control-read-plan";
export function calendarCommandsIdentityAccessFacts(db: SqlDatabase) {
    return { read6: (facts: {
            value1: string;
            value2: string;
            value3: number;
        }) => planIdentityStatement(db, 'pc_calendar_command_authority', [facts.value1, facts.value2, facts.value3]).first<Record<string, unknown>>(),
        read10: (facts: {
            value1: string | null;
            value2: string;
            value3: string;
        }) => planIdentityStatement(db, 'pc_calendar_same_person', [facts.value1, facts.value2, facts.value3]).first<Record<string, unknown>>(),
        read28: async (facts: {
            value1: string;
            value2: string[];
            value3: number;
        }) => executeNativeAll<{
            user_id: string;
        }>(db, await planIdentityControlRead("pc_calendar_active_recipients", [facts.value1, facts.value2.join(','), facts.value3, facts.value3])) };
}
