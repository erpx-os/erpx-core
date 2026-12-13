import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {readPurchasedAccess} from "@erpx/commercial-server/public/purchase-command-boundary";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeInventoryReadAll} from './native-inventory-read';
export function calendarTransitInventoryFacts(db: SqlDatabase,actor?:WorkContext) { return { read1: async (facts: {
        value1: string;
        value2: string | null;
        value3: string;
        value4: string;
        value5: string;
        value6: "mine" | "team";
        value7: string;
        value8: string | null;
        value9: string;
        value10: number;
    }) => {
 const mode=await commercePackageEnforcementMode();
 if(mode!=="disabled"&&!actor)throw new Error("TRANSIT_CALENDAR_ACTOR_REQUIRED");
 if(mode==="shadow"&&actor)await readPurchasedAccess(db,mode,{companyId:actor.companyId,capability:"supply.transfers"});
 const enforced=mode==="enforced"&&actor;
 const kind=enforced?'inventory_rd_calendar_transit_enforced':'inventory_rd_calendar_transit_plain';
 return (await nativeInventoryReadAll<{
        id: string;
        number: string;
        due_date: string;
        status: string;
        version: number;
        target_branch_id: string;
    }>(kind,[...(enforced?[actor.companyId,actor.branchId]:[]),facts.value1, facts.value2, facts.value2, facts.value2, facts.value3, facts.value3, facts.value4, facts.value5, facts.value6, facts.value7, facts.value7, facts.value7, facts.value8, facts.value8, facts.value9, facts.value9,...(enforced?[actor.assignmentId,actor.userId,actor.role]:[]), facts.value10],db)).results; } }; }
