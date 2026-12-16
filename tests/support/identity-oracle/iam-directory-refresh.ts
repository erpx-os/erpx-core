import { accountAuthoritySnapshot } from '@erpx/identity-access-server/adapters/account-authority-snapshot';
import 'server-only';import {ApiError} from '@erpx/platform-runtime-server/public/http';import type {PostgresDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';import type {ConnectionRow} from '@erpx/identity-access-server/public/directory-mapping';import {createRefreshDirectoryMember} from './application-directory-refresh';import { executeNativeFirst } from '@erpx/platform-runtime-server/public/native-plan';import { planIdentityControlRead } from '../../../modules/identity-access/server/src/adapters/native-control-read-plan';
const PC_ACCOUNT_DIRECTORY_GATE = 'pc_account_directory_gate';
const PC_DIRECTORY_REFRESH_MEMBER = 'pc_directory_refresh_member';
export async function refreshDirectoryMember(db:PostgresDatabase,companyId:string,userId:string){return createRefreshDirectoryMember({stale:async(companyId,userId,cutoff)=>{const plan=await planIdentityControlRead(PC_DIRECTORY_REFRESH_MEMBER,[companyId,userId,cutoff]);return executeNativeFirst<ConnectionRow>(db, plan);},synchronize:async()=>{},now:Date.now,error:(...args)=>new ApiError(...args)})(companyId,userId);}

/** Fresh readiness; optional grants remain unusable until directory refresh succeeds. */
export async function accountDirectoryGate(raw:PostgresDatabase,companyId:string,userId:string,sessionId:string,options:{includeAccountGrants?:boolean;observedNow?:number}={}) {
 const observedNow=options.observedNow??Date.now();
 let current=options.includeAccountGrants?await accountAuthoritySnapshot(raw,companyId,userId,observedNow,sessionId):undefined;
 const gate=current??await executeNativeFirst<{revoked:boolean;stale:ConnectionRow|string|null}>(raw, await planIdentityControlRead(PC_ACCOUNT_DIRECTORY_GATE,[companyId,userId,sessionId,companyId,userId,Date.now()-300000]));
 if(!gate)throw new ApiError(500,'ACCOUNT_ACCESS_UNAVAILABLE','Unable to read current account access.');
 const stale=typeof gate.stale==='string'?JSON.parse(gate.stale) as ConnectionRow:gate.stale;
 return {revoked:gate.revoked,get accountGrants(){return current?{rows:current.rows,roles:current.roles}:undefined;},refresh:async()=>{
   // Never initiate external directory work for a revoked session.
   if(gate.revoked)throw new ApiError(401,'SESSION_REVOKED','Sign in again to access this company.');
   await createRefreshDirectoryMember({stale:async()=>stale,synchronize:async(row:ConnectionRow)=>{
     await Promise.resolve();
   },now:Date.now,error:(...args)=>new ApiError(...args)})(companyId,userId);
   if(options.includeAccountGrants&&stale){
     // Provider work can change membership or revoke the original session.
     // Discard the pre-refresh projection and read fresh authority afterwards.
     current=await accountAuthoritySnapshot(raw,companyId,userId,observedNow,sessionId);
     if(current.revoked)throw new ApiError(401,'SESSION_REVOKED','Sign in again to access this company.');
     if(current.stale)throw new ApiError(403,'DIRECTORY_ACCESS_UNAVAILABLE','Directory verification failed. Dependent access is unavailable until a successful refresh.');
   }
 }};
}
