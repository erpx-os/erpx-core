import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {readPurchasedAccess} from "@erpx/commercial-server/public/purchase-command-boundary";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeQualityPlanAll} from "./native-quality-read";
export function calendarQualityQualityFacts(db: SqlDatabase,actor?:WorkContext) { return { read1: async (facts: {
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
 const mode=await commercePackageEnforcementMode();if(mode!=="disabled"&&!actor)throw new Error("QUALITY_CALENDAR_ACTOR_REQUIRED");
 if(mode==="shadow"&&actor)await readPurchasedAccess(db,mode,{companyId:actor.companyId,capability:"supply.quality"});
 const enforced=mode==="enforced"&&actor;
 const kind=enforced?"quality_rd_calendar_quality_facts_enforced":"quality_rd_calendar_quality_facts_open";
 return (await nativeQualityPlanAll<{
        id: string;
        due_date: string;
        status: string;
        version: number;
        branch_id: string;
        product_name: string;
    }>(kind,[facts.value1, facts.value2, facts.value2, facts.value3, facts.value4, facts.value5, facts.value6, facts.value7, facts.value7, facts.value8, facts.value8, facts.value9, facts.value9,...(enforced?[actor.assignmentId,actor.userId,actor.role]:[]), facts.value10],db)).results; } }; }
