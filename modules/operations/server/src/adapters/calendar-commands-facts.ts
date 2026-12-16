import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { nativeOperationsReadAll } from "./native-operations-read";
export function calendarCommandsOperationsFacts(db: SqlDatabase) {
    return { read2: (facts: {
            value1: string;
            value2: number;
            value3: string;
        }) => nativeOperationsReadAll<{
            person_id: string;
            user_id: string;
            department_id: string | null;
            branch_id: string | null;
        }>('operations_rd_calendar_active_staff_person', [facts.value1, facts.value2, facts.value2, facts.value3], db).then(result => result.results) };
}
