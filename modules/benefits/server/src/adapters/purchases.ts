import "server-only";
import {randomUUID} from "node:crypto";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {hasModuleAccess} from "@erpx/platform-catalogue/module-access";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {peoplePackageEnforcementMode,readPurchasedAccess} from "@erpx/commercial-server/public/purchase-command-boundary";
import {requirePeopleCurrentAuthority} from "@erpx/people-payroll-server/public/people-purchases";
import {benefitPeopleSourceLocks} from "@erpx/people-payroll-server/public/benefits-owner-facts";
import {benefitEligibilitySourceLocks} from "@erpx/learning-server/public/benefit-source-facts";
import {selectOneFrom} from "@erpx/benefits-server/adapters/benefits-read-sql";
import {nativeBenefitLock,nativeBenefitReadFirst} from "@erpx/benefits-server/adapters/native-benefit-read";

type BenefitPurchaseControls={newWork:boolean;settleExisting:boolean;history:boolean;revision:string};

const benefitAssignmentModulePredicate="((selected.role LIKE 'custom_%' AND iam_role_allows(selected.role,selected.company_id,'module.benefits')) OR (selected.role NOT LIKE 'custom_%' AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('benefits'::text))))";
export const benefitAssignmentSelectSql=selectOneFrom('assignments selected',` WHERE selected.id=? AND ${benefitAssignmentModulePredicate}`);
async function current(database:SqlDatabase,actor:WorkContext,key:string){
 if(!hasModuleAccess(actor.modules,"benefits"))throw new ApiError(403,"MODULE_FORBIDDEN","Your current role cannot access Benefits.");
 await requirePeopleCurrentAuthority(database,actor,key,"records.read");
 if(!await nativeBenefitReadFirst("benefits_rd_assignment_module",[actor.assignmentId],database))throw new ApiError(403,"BENEFIT_ACCESS_CHANGED","The current assignment no longer includes Benefits.");
}
export function benefitSourceReadLocks(database:SqlDatabase){
 return [nativeBenefitLock(database,"benefits_lk_source_read_share_row_exclusive"),...benefitPeopleSourceLocks(database),...benefitEligibilitySourceLocks(database)];
}
export async function benefitPurchaseControls(actor:WorkContext,provided?:SqlDatabase):Promise<BenefitPurchaseControls|undefined>{
 const mode=await peoplePackageEnforcementMode();if(mode==="disabled")return undefined;
 const database=provided??(await holdingResources(actor.holdingId)).write;
 await current(database,actor,`benefit-read:${randomUUID()}`);
 const access=await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:"people.benefits"});
 return {newWork:access.newWork,settleExisting:access.settleExisting,history:access.history,revision:access.revision};
}

