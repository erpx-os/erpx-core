import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeMarketingReadFirst} from "./native-marketing-read";
export function policyMarketingFacts(db:SqlDatabase){return {readMarketingCampaign:(facts:{targetId:string;companyId:string;})=>{return nativeMarketingReadFirst<{ company_id: string; version: number; }>("marketing-attachment-fact-campaign",{recordId:facts.targetId,companyId:facts.companyId},db);}};}
