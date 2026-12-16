import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {planIdentityStatement} from './native-control-read-plan';
export async function activeHoldingProfileMember(write:SqlDatabase,userId:string,now:number){
  return !!await planIdentityStatement(write,'pc_active_holding_profile_member',[userId,now,now,now,now]).first();
}
