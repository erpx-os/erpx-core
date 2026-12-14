import "server-only";
import {runtimeEnv} from "../../../../../platform/runtime/server/src/public/runtime";
import {transactionDatabase,type PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {assertAccountPreferenceSession} from "@erpx/identity-access-server/adapters/account-preference-session";
import {executeNativeFirst,executeNativeQuery} from "@erpx/platform-runtime-server/public/native-plan";
import { planIdentityControlRead } from "./native-control-read-plan";

type PrivateSessionActor={userId:string;sessionId:string;email:string;audience:string|null};
/** Normal authentication must precede this lease. Control is read-only and is
 * acquired before a Holding unit. Its assertion must run inside that unit's
 * final checks, never as a fallible check after the Holding audit commits.
 * A completed read may precede a queued family revocation; this is not a
 * distributed transaction or a guarantee about later network delivery. */
async function currentSessionLease<Result>(actor:PrivateSessionActor,run:(assertCurrent:()=>Promise<void>)=>Promise<Result>,verified:boolean){
 const owner=(await runtimeEnv()).CONTROL_DB as PostgresDatabase;
 if(!owner.pool)throw new ApiError(503,"SESSION_READ_TRANSACTION_REQUIRED","Private reads require the native current-session owner.");
 const client=await owner.pool.connect();let active=false;let rollback:Awaited<ReturnType<typeof planIdentityControlRead>>|undefined;
 try{
  const [begin,timeout,sessionLock,bindingLock,commit,rb]=await Promise.all([planIdentityControlRead('pc_begin_read_committed',[]),planIdentityControlRead('pc_set_lock_timeout',[]),planIdentityControlRead('pc_lock_session_exclusive',[]),planIdentityControlRead('pc_lock_sso_bindings_share',[]),planIdentityControlRead("pc_commit",[]),planIdentityControlRead("pc_rollback",[])]);
  rollback=rb;
  await executeNativeQuery(client,begin);await executeNativeQuery(client,timeout);
  // EXCLUSIVE precedes every snapshot and row lock. A family writer takes a
  // parent row lock before removal; SHARE here could deadlock its upgrade.
  await executeNativeQuery(client,sessionLock);
  await executeNativeQuery(client,bindingLock);
  const database=transactionDatabase(client);active=true;
  const assertCurrent=async()=>{
   if(!active)throw new Error("PRIVATE_SESSION_READ_CLOSED");
   try{await assertAccountPreferenceSession(database,actor);}catch(error){if(error instanceof ApiError&&error.code==="SESSION_REVOKED")throw new ApiError(401,"SESSION_REVOKED","Sign in again to open this private document.");throw error;}
   const user=await executeNativeFirst<{email:string;verified:number}>(database, await planIdentityControlRead('pc_private_start_session_email',[actor.userId]));
   if(!user||verified&&!Number(user.verified)||user.email.toLowerCase()!==actor.email.toLowerCase())throw new ApiError(401,"SESSION_REVOKED","Sign in again to open this private document.");
  };
  await assertCurrent();const result=await run(assertCurrent);await executeNativeQuery(client,commit);return result;
 }catch(error){if(rollback)await executeNativeQuery(client,rollback).catch(()=>{});if(["55P03","40P01"].includes((error as {code?:string}).code??""))throw new ApiError(409,"SESSION_AUTHORITY_BUSY","Your sign-in is changing. Reload and try again.");throw error;
 }finally{active=false;client.release();}
}
export const withCurrentPrivateSessionRead=<Result>(actor:PrivateSessionActor,run:(assertCurrent:()=>Promise<void>)=>Promise<Result>)=>currentSessionLease(actor,run,true);

