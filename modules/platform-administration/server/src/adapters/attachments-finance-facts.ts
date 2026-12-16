import "server-only";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import { nativeOwnerWrite } from "./native-owner-write";
import { nativeFinanceReleaseOwnerRow } from "./native-release-acceptance-read/client";
import { nativeReleaseGuard } from "./native-release-guard";
const target = "company_release_acceptance";
export function FinanceAttachmentPlatformAdministrationFacts(db:SqlDatabase){return {
 // Native axum owner read owns this statement; the version guard below
 // stays on the caller's unit by design.
 readOwner10:(facts:{companyId:string;targetId:string;targetType:string;purposeKey:string;})=>nativeFinanceReleaseOwnerRow(facts.companyId,facts.targetId),
 versionGuard:(commandId:string,targetType:string,targetId:string,companyId:string,version:number,index:number):SqlStatement|null=>targetType===target?nativeReleaseGuard(db,commandId,`attachment-owner-${index}`,'pl_guard_attachment_owner_version',[targetId,companyId,version]):null,
 // Native axum owner-write command owns this version step; the returned
 // statement is an inert placeholder. No write SQL remains in TypeScript.
 versionStep:async(targetType:string,targetId:string,expectedVersion:number,now:number):Promise<SqlStatement|null>=>targetType===target
   ? nativeOwnerWrite(db,'pl_attachment_version_step',[now,targetId,expectedVersion],`pl-attach:${targetId}:${expectedVersion}`,{now})
   : null,
};}
