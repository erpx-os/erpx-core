import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {procurementSourcePredicate} from "@erpx/procurement-server/adapters/record-purchases";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {nativeProcurementReadAll} from "./native-procurement-read";
import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
export function calendarSupplierPromisesProcurementFacts(db: SqlDatabase,actor?:WorkContext) { return { read1: async (facts: {
        value1: string;
        value2: string | null;
        value3: string | null;
        value4: string;
        value5: string;
        value6: string;
        value7: "mine" | "team";
        value8: string;
        value9: string | null;
        value10: string;
        value11: number;
    }) => { const scope=await procurementSourcePredicate(db,actor,"o"),mode=await commercePackageEnforcementMode(),kind=mode==="disabled"?'procurement_rd_calendar_supplier_promises_disabled':scope.args.length===0?'procurement_rd_calendar_supplier_promises_denied':mode==="enforced"?'procurement_rd_calendar_supplier_promises_enforced':'procurement_rd_calendar_supplier_promises_shadow';return nativeProcurementReadAll<{
        id: string;
        order_id: string;
        number: string;
        promised_date: string;
        remaining_milli: number;
        description: string;
        version: number;
        branch_id: string;
        department_id: string | null;
    }>(kind,[facts.value1, facts.value2, facts.value2, facts.value3, facts.value3, facts.value4, facts.value5, facts.value6, facts.value7, facts.value8, facts.value8, facts.value9, facts.value9, facts.value10, facts.value10, facts.value10,...scope.args, facts.value11],db).then(result => result.results); } }; }
