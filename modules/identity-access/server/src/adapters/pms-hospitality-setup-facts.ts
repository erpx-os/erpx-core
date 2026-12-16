import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { executeNativeAll } from '@erpx/platform-runtime-server/public/native-plan';
import { planIdentityControlRead } from './native-control-read-plan';
export function pmsHospitalitySetupIdentityAccessFacts(db: SqlDatabase) {
    return {
        roles: async (facts: {
            company: string;
            now1: number;
            now2: number;
            branch: string;
        }) => (await executeNativeAll(db, await planIdentityControlRead('pc_pms_hospitality_roles', [facts.company, facts.now1, facts.now2, facts.branch]))).results
    };
}
