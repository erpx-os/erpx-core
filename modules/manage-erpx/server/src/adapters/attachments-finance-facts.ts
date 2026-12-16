import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {Row} from "@erpx/files-server/public/contracts/attachments-finance";
import {NativeOwnerWriteError,nativeOwnerWrite} from "./native-owner-write";
import {nativeManageGuardAssertion,nativeManageOwnerReadFirst} from "./native-owner-read";
export function FinanceAttachmentManageErpxFacts(db:SqlDatabase){return {
readOwner12:(facts:{companyId:string;targetId:string;targetType:string;purposeKey:string;})=>nativeManageOwnerReadFirst<Row>('manage_rd_company_provisioning_attachment_owner',[facts.targetId,facts.companyId],db),
versionGuard:(commandId:string,targetType:string,targetId:string,companyId:string,version:number,index:number)=>targetType==='company_provisioning'?nativeManageGuardAssertion(db,commandId,`attachment-owner-${index}`,'manage_guard_company_provisioning_version',[targetId,companyId,version]):null,
// The native Manage ERPX owner-write axum command executes this version step
// in Rust and commits its receipt/audit/outbox in the same unit. The returned
// statement is an inert placeholder; no write SQL remains in TypeScript.
versionStep:async(targetType:string,targetId:string,expectedVersion:number,now:number)=>{
  if(targetType!=='company_provisioning')return null;
  try{return await nativeOwnerWrite('me_attachment_version_step',[now,targetId,expectedVersion],`me-attach:${targetId}:${expectedVersion}`,{companyId:targetId,now},db);}
  catch(error){if(error instanceof NativeOwnerWriteError)throw new Error(`NATIVE_MANAGE_ERPX_OWNER_WRITE_UNAVAILABLE:${error.status??503}`);throw error;}
}
};}
