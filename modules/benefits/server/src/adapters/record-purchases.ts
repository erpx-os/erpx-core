import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkItem} from "@erpx/work-projection-ui/lib/work-item";
import {readPurchasedAccess} from "@erpx/commercial-server/public/purchase-command-boundary";
import {peoplePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {benefitPurchaseControls} from "@erpx/benefits-server/adapters/purchases";

/** Repeat after generic Flow enrichment so stale private sources or action
 * flags cannot be reintroduced into a later shared Work presentation. */
export async function filterBenefitWork(_database:SqlDatabase,actor:WorkContext,items:WorkItem[]){
 if(await peoplePackageEnforcementMode()==="disabled"||!items.some(item=>item.type==="benefit_enrollment"))return items;
 // Native work snapshot owns benefit_enrollment presentation; the retained
 // TS flow path must not reintroduce stale private sources, so it strips them.
 return items.filter(item=>item.type!=="benefit_enrollment");
}
export async function benefitMetricHistoryAccess(database:SqlDatabase,actor:WorkContext){
 const mode=await peoplePackageEnforcementMode();if(mode!=="enforced"){if(mode==="shadow")await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:"people.benefits"});return {"active-benefit-elections":true,"published-benefit-plans":true};}
 let allowed=false;try{allowed=Boolean((await benefitPurchaseControls(actor,database))?.history);}catch(error){if(!(error instanceof ApiError&&[403,404].includes(error.status)))throw error;}
 return {"active-benefit-elections":allowed,"published-benefit-plans":allowed};
}

/** The executive-metric scopes are structured actor facts owned by the
 * metric projection itself; no fragment is rendered here for them. */
