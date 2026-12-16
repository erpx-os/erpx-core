import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeOwnerWriteSystemUnscoped} from "@erpx/collaboration-server/adapters/native-owner-write";
import {nativeCollaborationGuard} from './native-owner-read';
export function portalAttachmentCollaborationFacts(db:SqlDatabase){return {
versionGuard:(commandId:string,targetType:string,targetId:string,companyId:string,version:number,index:number)=>targetType==="social_post"?nativeCollaborationGuard(db,'system','attachment_social_post_version_guard',commandId,`attachment-owner-${index}`,[targetId,companyId,version]):null,
versionStep:async(targetType:string,targetId:string,expectedVersion:number,now:number)=>targetType==="social_post"?nativeOwnerWriteSystemUnscoped(db,'social_post_version_step',[now,targetId,expectedVersion],`attachment-version:${targetId}`,now):null
};}
