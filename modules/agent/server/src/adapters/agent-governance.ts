import "server-only";

import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
type Row=Record<string,unknown>;
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";

import {nativeAgentGuard,nativeAgentReadAll,nativeAgentReadFirst} from './native-agent-read';
import {AGENT_LOCK_APPROVED_ASSIGNMENT,AGENT_LOCK_ASSIGNED_POOL,AGENT_LOCK_PRIVATE_SESSION,nativeAgentLock} from './native-agent-lock';
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {sha256} from "@erpx/platform-runtime-server/public/crypto";



import {BusinessRuleError} from '@erpx/platform-shared-server/index';
import {nativeOwnerWrite} from './native-owner-write';
import {createAgentGovernanceApplication,createAssistantGovernanceGuards,type AgentGovernanceRepository} from '@erpx/agent-server/application/governance';
import type {AssistantGovernance} from '@erpx/agent-server/domain/governance';
async function exposed<T>(action:()=>Promise<T>){try{return await action();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}
function bindRepository(db:SqlDatabase):AgentGovernanceRepository<SqlStatement>{return {async policyCandidates(companyId:string,userId:string){return (await nativeAgentReadAll<Row>('ag_rd_policy_candidates',[companyId,userId,userId],db)).results;},
async activePrivateSession(sessionId:string,companyId:string,userId:string,assignmentId:string,now:number){return nativeAgentReadFirst('ag_rd_active_private_session',[sessionId,companyId,userId,assignmentId,now],db);},
lockSession(sessionId:string){return nativeAgentLock(AGENT_LOCK_PRIVATE_SESSION,[sessionId],db);},
guardPrivateSession(key:string,value:"private-session",sessionId:string,companyId:string,userId:string,assignmentId:string){return nativeAgentGuard('ag_guard_private_session',key,value,[sessionId,companyId,userId,assignmentId],db,companyId);},
guardDefaultPolicy(key:string,value:"agent-default",companyId:string,path:string,userId:string){return nativeAgentGuard('ag_guard_default_policy',key,value,[companyId,path,path,path,userId,userId],db,companyId);},
lockApprovedAssignment(assignmentId:string){return nativeAgentLock(AGENT_LOCK_APPROVED_ASSIGNMENT,[assignmentId],db);},
lockAssignedPool(poolId:string){return nativeAgentLock(AGENT_LOCK_ASSIGNED_POOL,[poolId],db);},
guardApprovedPolicy(key:string,value:"approved-agent",assignmentId:string,companyId:string,assignmentVersion:number | null,agentVersionId:string | null,agentVersionRevision:number | null,catalogVersion:number | null,userId:string,poolId:string | null,poolVersion:number | null){return nativeAgentGuard('ag_guard_approved_policy',key,value,[assignmentId,companyId,assignmentVersion,agentVersionId,agentVersionRevision,catalogVersion,userId,poolId,poolVersion,userId],db,companyId);},
/** The latest generation read is owned by the native Agent read registry. */
async latestPrivateSession(companyId:string,userId:string,assignmentId:string,scopeKey:string,conversationKey:string){return nativeAgentReadFirst<{id:string;generation:number;status:string;expires_at:number}>('ag_rd_latest_private_session',[companyId,userId,assignmentId,scopeKey,conversationKey],db);},
async preparePrivateSession(id:string,companyId:string,userId:string,assignmentId:string,scopeKey:string,conversationKey:string,assignmentId2:string | null,now:number,generation:number){return nativeOwnerWrite('ag_private_session_insert',[id,companyId,userId,assignmentId,scopeKey,conversationKey,assignmentId2,now,now,generation],`ag-session:${id}`,{companyId,now},db);},
async preparePrivateSessionControls(id:string,value:number,now:number){return nativeOwnerWrite('ag_session_controls_insert',[id,value,now,now],`ag-session-controls:${id}`,{now},db);},
async recordInvocation(value:string,sessionId:string,turnId:string,companyId:string,userId:string,agentVersionId:string | null,value2:string,value3:string,value4:string,value5:string,outcome:"succeeded" | "failed",value6:number | null,value7:number | null,value8:string | null,now:number,value9:string){
    await nativeOwnerWrite('ag_invocation_evidence_insert',[
      value,sessionId,turnId,companyId,userId,agentVersionId,value2,value3,value4,value5,
      outcome,value6,value7,value8,now,value9,
    ],`ag-invocation:${turnId}`,{companyId,now},db);
  },
async batch(effects){await db.batch(effects);}};}
function application(db?:SqlDatabase){const repositories=new Map<string,Promise<AgentGovernanceRepository<SqlStatement>>>();return createAgentGovernanceApplication({repository:async actor=>{if(db)return bindRepository(db);if(!repositories.has(actor.holdingId))repositories.set(actor.holdingId,holdingResources(actor.holdingId).then(resources=>bindRepository(resources.write)));return repositories.get(actor.holdingId)!;},clock:{now:()=>Date.now()},hash:sha256,authorize:requirePermission});}
export async function validateAssistantGovernance(db:SqlDatabase,a:WorkContext,path:string,governance:AssistantGovernance){return exposed(()=>application(db).validateAssistantGovernance(a,path,governance));}
export async function assistantGovernanceContext(db: SqlDatabase,a: WorkContext,conversationKey: string,scopeKey: string,path: string){return exposed(()=>application(db).assistantGovernanceContext(a,conversationKey,scopeKey,path));}
export async function recordAssistantInvocation(db: SqlDatabase,a: WorkContext,input: {
    sessionId: string;
    agentVersionId: string | null;
    assignmentId?: string | null;
    assignmentVersion?: number | null;
    agentVersionRevision?: number | null;
    catalogVersion?: number | null;
    poolId?: string | null;
    poolVersion?: number | null;
    prompt?: string | null;
    allowedSources?: string[];
    turnId: string;
    question: string;
    sources: unknown;
    provider: unknown;
    outcome: "succeeded" | "failed";
    inputTokens?: number;
    outputTokens?: number;
    error?: string;
  }){return exposed(()=>application(db).recordAssistantInvocation(a,input));}
export function assistantGovernanceGuards(db:SqlDatabase,a:WorkContext,key:string,path:string,governance:AssistantGovernance):SqlStatement[]{return createAssistantGovernanceGuards(bindRepository(db))(a,key,path,governance);}
