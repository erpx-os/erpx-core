import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {activeHoldingProfileMember} from "@erpx/identity-access-server/public/profile-membership";
import {memberProfileAccount} from "@erpx/identity-access-server/public/profile-account";
import {memberProfileWork} from "@erpx/people-payroll-server/public/profile-work";
import {memberProfilePostIds} from "@erpx/collaboration-server/public/profile-posts";
import {postViews} from '@erpx/collaboration-server/public/social-home';
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {BusinessRuleError} from "@erpx/platform-shared-server/index";
import {createMemberProfileApplication} from "@erpx/organization-server/application/member-profiles";
import type {ProfileRow} from "@erpx/organization-server/domain/member-profiles";
import { nativeOrgOne } from './native-organization-owner-write';
function application(actor:WorkContext){let resource:Promise<SqlDatabase>|null=null;const database=()=>resource??=holdingResources(actor.holdingId).then(x=>x.write);const app=createMemberProfileApplication({clock:{now:()=>Date.now()},actor,
 activeMember:async(id,now)=>activeHoldingProfileMember(await database(),id,now),account:memberProfileAccount,
 profile:async(id)=>nativeOrgOne<ProfileRow>(await database(),actor.companyId,'member_profile',[id]),
 work:async(id)=>memberProfileWork(await database(),id),postIds:async(id,before,beforeId)=>memberProfilePostIds(await database(),actor,id,before,beforeId),posts:async(ids,limit)=>postViews(await database(),actor,ids,limit),
 media:async(id,kind)=>nativeOrgOne<{key:string|null;media_type:string|null}>(await database(),actor.companyId,kind==='avatar'?'member_profile_media_avatar':'member_profile_media_cover',[id]),});return {app,database};}
async function invoke<T>(call:()=>Promise<T>):Promise<T>{try{return await call();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}
export const activeHoldingMember=(a:WorkContext,id:string)=>invoke(async()=>{const {app,database}=application(a);await app.active(id);return database();});
export const memberProfileView=(a:WorkContext,id:string,before?:number,beforeId?:string)=>invoke(()=>application(a).app.view(id,before,beforeId));
export const profileMediaRow=(a:WorkContext,id:string,kind:'avatar'|'cover')=>invoke(()=>application(a).app.media(id,kind));
