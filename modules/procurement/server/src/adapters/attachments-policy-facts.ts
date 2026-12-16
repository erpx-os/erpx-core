import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeProcurementReadFirst} from './native-procurement-read';
type Descriptor={targetId:string;companyId:string;targetType:string;};
type OwnerRow={company_id:string;branch_id:string|null;department_id:string|null;version:number;};
export function policyProcurementFacts(db:SqlDatabase){return {readDescriptor:(facts:Descriptor)=>{
 if(facts.targetType!=="procurement_rfq")return Promise.resolve(null);
 return nativeProcurementReadFirst<OwnerRow>('procurement_rd_attachment_policy_rfq_descriptor',[facts.targetId,facts.companyId],db);
}};}
