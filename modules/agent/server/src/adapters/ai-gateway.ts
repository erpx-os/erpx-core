import 'server-only';
import {isTransactionalSqlDatabase,type SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {BusinessRuleError} from '@erpx/platform-shared-server/index';
import {createAiGatewayApplication,type AiGatewayRepository,type AiGatewayReservationRepository} from '@erpx/agent-server/application/gateway';
import type {AiGatewayFacts,AiPolicyFacts} from '@erpx/agent-server/domain/gateway';
import {NativeQuotaError,nativeFinishQuota,nativeReserveQuota} from './native-quota-command';
import {nativeAgentReadFirst} from './native-agent-read';
import {AGENT_LOCK_GATEWAY_HOLDING,nativeAgentLock} from './native-agent-lock';
export type AiGatewayScope=AiGatewayFacts&{db:SqlDatabase};

/**
 * Retained reservation/finish fence for the live `ai-transport` consumer.
 * Policy, statement, cost and reconciliation writes are already native. The
 * `ai_gateway_requests` reservation/completion writes are now owned by the
 * native Agent axum command: this adapter keeps only the in-process policy
 * reads and the reservation-allowed decision, then calls the owner route.
 * No TypeScript SQL writer and no fallback remain for these two writes.
 */
function repository(db:SqlDatabase):AiGatewayRepository{
  const policyQuery=(start:number,end:number)=>nativeAgentReadFirst<AiPolicyFacts>('ag_rd_ai_gateway_policy',[start,end,start,end,start,end],db);
  const repo:AiGatewayRepository={
    policy:policyQuery,
    async reserve(scope:AiGatewayFacts,provider:string,model:string,now:number,start:number,end:number){
      // Native axum command owns the reservation row and the per-Company lock.
      // No reservation write statement remains in TypeScript.
      const policy=await policyQuery(start,end);
      if(!policy)return false;
      await nativeReserveQuota(scope,{
        provider,model,now,windowStart:start,windowEnd:end,
        monthlyRequestLimit:Number(policy.monthly_request_limit),
        reservationSatang:policy.reservation_satang,
      },`ai-quota:${scope.requestId}`);
      return true;
    },
    async finish(scope:AiGatewayFacts,status:'succeeded'|'failed',inputTokens:number,outputTokens:number,units:Record<string,number>,now:number){
      // Native axum command owns the completion transition. No completion
      // write statement remains in TypeScript.
      await nativeFinishQuota(scope,{
        outcome:status,inputTokens,outputTokens,units,now,
      },`ai-quota-finish:${scope.requestId}`);
      return true;
    },
    async lockHolding(holdingId:string){await nativeAgentLock(AGENT_LOCK_GATEWAY_HOLDING,['ai-gateway:'+holdingId],db).run();},
    async reservationFacts(scope:AiGatewayFacts){const row=await nativeAgentReadFirst<{scope_valid:boolean;already_reserved:boolean}>('ag_rd_gateway_reservation_facts',[scope.holdingId,scope.companyId,scope.companyId,scope.requestId],db);return {scopeValid:row!.scope_valid,alreadyReserved:row!.already_reserved};},
  };
  return repo;
}
function application(db:SqlDatabase){return createAiGatewayApplication({repository:repository(db),clock:{now:()=>Date.now()},identifiers:{next:()=>crypto.randomUUID()},reservations:{run:<Result>(action:(r:AiGatewayReservationRepository)=>Promise<Result>)=>isTransactionalSqlDatabase(db)?db.transaction(tx=>action(repository(tx))):action(repository(db))}});}
async function exposed<T>(action:()=>Promise<T>){try{return await action();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);if(error instanceof NativeQuotaError)throw new ApiError(error.status??503,"NATIVE_AGENT_QUOTA_UNAVAILABLE","The native Agent quota service is unavailable.");throw error;}}
export async function readAiGatewayPolicy(db: SqlDatabase,now=Date.now()){return exposed(()=>application(db).readAiGatewayPolicy(now));}
export async function reserveAiGatewayRequest(scope: AiGatewayScope,provider: string,model: string){return exposed(()=>application(scope.db).reserveAiGatewayRequest(scope,provider,model));}
export async function finishAiGatewayRequest(scope: AiGatewayScope,status: "succeeded" | "failed",inputTokens: number,outputTokens: number,units: Record<string, number>){return exposed(()=>application(scope.db).finishAiGatewayRequest(scope,status,inputTokens,outputTokens,units));}
