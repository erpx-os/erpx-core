import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {PortalBindingRow} from "@erpx/files-server/public/contracts/attachments-portal";
import {customerPortalPurchaseAllowed} from '@erpx/customer-authority-server/adapters/portal-read-purchases';
import {nativePortalGuard,nativePortalReadFirst} from './native-owner-read';
export function portalAttachmentCustomerAuthorityFacts(db:SqlDatabase){return {
readPortalBinding:async(facts:{external:boolean;values:Array<string|number>})=>{const row=await nativePortalReadFirst<PortalBindingRow>(facts.external?'customer_authority_rd_portal_binding_facts_external':'customer_authority_rd_portal_binding_facts_staff',facts.external?facts.values:facts.values.slice(0,2),db);return row&&await customerPortalPurchaseAllowed(db,row.company_id,'history')?row:null;},
versionGuard:(commandId:string,targetType:string,targetId:string,companyId:string,version:number,index:number)=>targetType==="customer_access_binding"?nativePortalGuard('customer_authority_gd_portal_binding_version',commandId,`attachment-owner-${index}`,[targetId,companyId,version],db):null
};}
