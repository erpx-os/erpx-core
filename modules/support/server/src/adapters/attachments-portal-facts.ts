import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeSupportGuardEffect} from "@erpx/support-server/adapters/native-support-read";
export function portalAttachmentSupportFacts(db:SqlDatabase){return {
versionGuard:(commandId:string,targetType:string,targetId:string,companyId:string,version:number,index:number)=>targetType==="support_incident"?nativeSupportGuardEffect('support_gd_attachment_incident_version',commandId,`attachment-owner-${index}`,[targetId,companyId,version],db):null
};}
