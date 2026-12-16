import {nativeOrgAll} from './native-organization-owner-write';
import "server-only";
import { type RosterDepartment } from "@erpx/people-payroll-ui/lib/people-roster";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { RosterGap } from '@erpx/people-payroll-server/public/roster-worker-contract';
import { organizationRosterEscalationDepartments } from '@erpx/people-payroll-server/public/organization-authority-people';
export function rosterOrganizationFacts(database: SqlDatabase) {
    return { async readDepartments(fact0: string | null, fact1: string, fact2: string, fact3: string, fact4: string | null, fact5: string | null, fact6: string | null, fact7: boolean, fact8: string | null) {
            return nativeOrgAll<RosterDepartment>(database, fact1, 'roster_read_departments', [fact0, fact1, fact2, fact3, fact4, fact5, fact6, fact7, fact8]);
        },
        async readRosterGaps(fact0: string, fact1: string, fact2: string, fact3: string, fact4: string, fact5: string, fact6: string, fact7: string) {
            return nativeOrgAll<RosterGap>(database, fact1, 'roster_read_gaps', [fact0, fact1, fact2, fact3, fact4, fact5, fact6, fact7]);
        },
        async readEscalateRosterCoverage() {
            return (await organizationRosterEscalationDepartments(database)).results;
        },
        async readNotifyManagers(fact0: string, fact1: string, fact2: string, fact3: string, fact4: number, fact5: number, fact6: string | null, fact7: string) {
            return nativeOrgAll<{ user_id: string }>(database, fact1, 'roster_read_notify_managers', [fact0, fact1, fact2, fact3, fact4, fact5, fact6, fact7]);
        } };
}
