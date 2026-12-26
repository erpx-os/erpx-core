import 'server-only';
import {headers} from 'next/headers';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {createNativeWorkRoleTransport} from '@erpx/identity-access-server/public/native-work-role-transport';
import type {ActiveWorkSelection,SelectWorkRole} from '../domain/work-role-store';
type Identity={sessionId:string;userId:string;companyId:string;expiresAt?:number};
async function read(input:Identity,mode:'current'|'restore'|'initialize'|'select',body?:string,requestHeaders?:Headers){
 const raw=process.env.ERPX_NATIVE_FIELD_SERVICE_WORKSPACE_CONFIG;
 if(!raw)throw new ApiError(503,'NATIVE_WORK_ROLE_TARGET_UNAVAILABLE','The native work role selection is not configured.');
 let incoming=requestHeaders;
 if(!incoming){try{incoming=await headers();}catch{throw new ApiError(503,'NATIVE_WORK_ROLE_HEADERS_UNAVAILABLE','Request headers are unavailable outside a request scope; pass explicit request headers.');}}
 const state=await createNativeWorkRoleTransport(raw)(incoming,input,mode,body),s=state.selection;
 return s?{session_id:state.sessionId,user_id:state.userId,company_id:state.companyId,assignment_id:s.assignmentId,assignment_version:s.assignmentVersion,revision:s.revision,expires_at:s.expiresAt} satisfies ActiveWorkSelection:null;
}
// Existing non-Field callers retain the borrowed resource argument until their
// own transport boundaries move. It is never read, written or used as authority.
// Unconfigured hosts are explicitly unavailable; there is no legacy SQL path.
export function readWorkSelection(_db:SqlDatabase,sessionId:string,userId:string,companyId:string,requestHeaders?:Headers){return read({sessionId,userId,companyId},'current',undefined,requestHeaders);}
export function selectWorkRole(_db:SqlDatabase,input:SelectWorkRole,requestHeaders?:Headers){void _db;return selectNativeWorkRole(input,requestHeaders);}
async function selectNativeWorkRole(input:SelectWorkRole,requestHeaders?:Headers){
 if(input.restoring)throw new ApiError(409,'WORK_CONTEXT_CHANGED','Restore a saved role through the native initialization endpoint.');
 const result=await read(input,'select',JSON.stringify({assignmentId:input.assignmentId,assignmentVersion:input.assignmentVersion,revision:input.revision,remember:input.rememberPreference!==false}),requestHeaders);
 if(!result)throw new ApiError(409,'WORK_CONTEXT_CHANGED','Choose your current work role.');
 return result;
}
export function restoreWorkSelection(_db:SqlDatabase,input:Identity,_assignments:{id:string;version?:number}[],requestHeaders?:Headers){void _assignments;return read(input,'restore',undefined,requestHeaders);}
export function initializeWorkSelection(_db:SqlDatabase,input:Identity,_assignments:{id:string;version?:number}[],_eligible:{id:string;version?:number}[],requestHeaders?:Headers){void _assignments;void _eligible;return read(input,'initialize',undefined,requestHeaders);}
export type {ActiveWorkSelection,WorkAuthority} from '../domain/work-role-store';
