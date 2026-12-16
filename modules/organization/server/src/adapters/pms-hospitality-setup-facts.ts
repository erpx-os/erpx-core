import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeOrgAll, nativeOrgOne} from './native-organization-owner-write';
export function pmsHospitalitySetupOrganizationFacts(db: SqlDatabase) {
    return {
        branches: (facts: {
            company: string;
            branchId: string | null;
            branchId2: string | null;
        }) => nativeOrgAll<{id:string;name:string}>(db, facts.company, 'org_read_pms_hospitality_branches', [facts.company, facts.branchId, facts.branchId2]),
        companyName: (facts: {
            company: string;
        }) => nativeOrgOne<{display_name:string}>(db, facts.company, 'org_read_node_display_name', [facts.company])
    };
}
