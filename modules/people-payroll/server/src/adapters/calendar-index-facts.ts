import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { nativePeoplePayrollReadAll } from './native-people-payroll-read';
import {
  nativeCalendarPersonScope,
  type LaneHoldingScope,
} from "./native-lane-6/client";

/**
 * Owner-local calendar-index facts. `read1` (the Company person-scope presence
 * probe) now lives in the native lane-6 axum/sqlx owner; this adapter transports
 * only bounded identities and emits no SQL for it. `read3` plans the native
 * calendar absence witness kind on the caller's open unit.
 */
export function calendarIndexPeoplePayrollFacts(
    db: SqlDatabase,
    scope?: LaneHoldingScope,
) {
    return {
        read1: (facts: {
            value1: string;
            value2: string;
            value3: string;
        }) => nativeCalendarPersonScope(scope, facts.value2, facts.value1, facts.value3)
            .then(present => present ? { present: 1 } : null),
        read3: (facts: {
            value1: string;
            value2: string;
            value3: number;
            value4: string;
            value5: number;
        }) => {
            return nativePeoplePayrollReadAll<Record<string, unknown>>('people_payroll_rd_calendar_absence_witness', [facts.value1, facts.value2, facts.value3, facts.value4, facts.value5, facts.value4], db).then(result=>result.results[0]??null);
        } };
}
