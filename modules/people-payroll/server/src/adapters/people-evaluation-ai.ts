import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import { nativePpStatement, nativePpCommand, nativePpWriteOf, nativePpGuard } from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import { nativePeoplePayrollReadAll } from './native-people-payroll-read';
import {withPerformancePurchasedCommand,performanceJobEffects,performanceExecutionSourceImage,withPerformanceAiResult} from '@erpx/people-payroll-server/adapters/performance-purchases';
import "server-only";
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import type { BetaEnvironment } from "@erpx/manage-erpx-server/public/beta-config";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import {evaluationAuthority} from '@erpx/people-payroll-server/public/people-evaluation-read';
import {evaluationDetail,readEvaluationEvidence,evaluationQuerySchema,evaluationWorkspace,type EvaluationQuery} from '@erpx/people-payroll-server/public/people-evaluation';
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {workContextGuards,financialConstraintError} from "@erpx/workflow-server/public/command-guards";
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
import {prepareOwnerCommandStatements} from "@erpx/workflow-server/public/command-policies";
import {createWorkflowCommandGuards,workflowActiveContext,workflowActiveGrant} from "@erpx/identity-access-server/public/workflow-command-authority";
import { captureJobAuthority, requireJobAuthority } from "@erpx/identity-access-server/public/iam-jobs";
import { iamMutationGuards } from "@erpx/identity-access-server/public/iam-store";
import { resolveAiProvider, aiSnapshotGuard, aiUsageStatement } from "@erpx/agent-server/public/ai-providers";
import { generateProviderJson, withAiGatewayScope } from "@erpx/agent-server/public/ai-transport";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import { ApiError } from "@erpx/platform-runtime-server/public/http";import {evaluationAiResultSchema,validateEvaluationAiResult as validatePure,type Job,type EvaluationAiFacts} from '@erpx/people-payroll-server/domain/people-evaluation-ai';import {createPeopleEvaluationAiApplication,type PeopleEvaluationAiRepository} from '@erpx/people-payroll-server/application/people-evaluation-ai';import {BusinessRuleError} from '@erpx/platform-shared-server/index';import {peopleEvaluationAiWorkflowFacts} from '@erpx/workflow-server/public/people-evaluation-ai-facts';export {evaluationAiResultSchema};export type {EvaluationAiResult} from '@erpx/people-payroll-server/domain/people-evaluation-ai';const querySchema=z.object({query:evaluationQuerySchema,engagementIds:z.array(z.string().min(1)).min(1).max(30)}).strict();export function validateEvaluationAiResult(raw:unknown,facts:EvaluationAiFacts){try{return validatePure(raw,facts);}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}/**
 * Native evaluation-AI prepare commit. The single allow-listed queue statement
 * runs through the ledger-preserving people-payroll route with the workflow
 * receipt envelope; the AI snapshot guard stays on the caller unit. No TS
 * writer or fallback remains.
 */
async function nativeCommit<Result>(database:SqlDatabase,actor:WorkContext,key:string,operation:string,input:unknown,id:string,version:number,result:Result,effects:import("@erpx/platform-runtime-server/public/runtime/types").SqlStatement[],scope?:Pick<WorkContext,'companyId'|'branchId'|'departmentId'>):Promise<Result>{
 if(scope)actor={...actor,...scope};
 if(!/^[a-zA-Z0-9:_.-]{8,180}$/.test(key))throw new BusinessRuleError(422,'COMMAND_KEY_REQUIRED','Use a valid Idempotency-Key for this action.');
 const prior=await replayCommand<Result>(database,actor,key,operation,id,input);if(prior)return prior;
 const prepared=await prepareOwnerCommandStatements(database,actor,key,operation,input,id,version,effects);
 const writeIndex=prepared.findIndex(effect=>nativePpWriteOf(effect)!==null);
 if(writeIndex<0||prepared.filter(effect=>nativePpWriteOf(effect)!==null).length!==1)throw new ApiError(503,'NATIVE_PEOPLE_PAYROLL_WRITE_REQUIRED','One native payroll write is required for this command.');
 const write=nativePpWriteOf(prepared[writeIndex])!,before=prepared.slice(0,writeIndex),after=prepared.slice(writeIndex+1);
 const requestHash=await sha256(JSON.stringify({actor:actor.userId,assignment:actor.assignmentId,role:actor.role,authority:actor.authority,company:actor.companyId,branch:actor.branchId,department:actor.departmentId,operation,recordId:id,input}));
 const authority={role:actor.role,assignmentId:actor.assignmentId,iam:actor.iam,...actor.authority,companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId};
 const {workflowAssignmentGuard}=createWorkflowCommandGuards(assertion);
 try{
  await executeWithNativeEffects(database, [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),workflowAssignmentGuard(database,actor,key),...before], {db:database,companyId:actor.companyId,key,now:Date.now()});
 }catch(error){throw financialConstraintError(error)??error;}
 try{
  await nativePpCommand(actor,write.kind,write.values,key,Date.now(),{operation,recordId:id,requestHash,result,authority});
 }catch(error){
  if(['40001','40P01'].includes((error as {code?:unknown}).code as string))throw error;
  try{
   if(actor.authority){
    const active=await workflowActiveContext(database,actor);
    if(!active||active.revision!==actor.authority.revision||active.assignment_id!==actor.assignmentId||active.assignment_version!==actor.authority.assignmentVersion)throw new BusinessRuleError(409,'WORK_CONTEXT_CHANGED','Your work role changed. Reload and review before submitting.');
    if(!await workflowActiveGrant(database,actor,Date.now()))throw new BusinessRuleError(409,'WORK_ROLE_UNAVAILABLE','Your selected assignment is no longer valid. Choose a work role again.');
   }
   const committed=await replayCommand<Result>(database,actor,key,operation,id,input);if(committed)return committed;
  }catch(inspection){if((inspection as {code?:unknown}).code!=='25P02')throw inspection;}
  throw financialConstraintError(error)??error;
 }
 if(after.length)await database.batch(after);
 await clearWorkflowCommandAssertions(database,key).run();
 return result;
}
function application(provided?:SqlDatabase,generate=generateProviderJson){let database=provided!;const repository:PeopleEvaluationAiRepository<import("@erpx/platform-runtime-server/public/runtime/types").SqlStatement>={stageQueueEvaluationAiEffect(id:string,companyId:string,value:string,value2:string,hash:string,value3:string,userId:string,now:number,now2:number){return nativePpStatement('pp_people_evaluation_ai_stmt_1').bind(id, companyId, value, value2, hash, value3, userId, now, now2);},
readEvaluationAiStatusEffect(id:string,companyId:string,userId:string){return nativePeoplePayrollReadAll<Job>('people_payroll_rd_evaluation_ai_status',[id, companyId, userId],database).then(result=>result.results[0]??null);},
readRunEvaluationAiEffect(token:string,value:number,now:number,id:string,now2:number){return nativePpStatement('pp_people_evaluation_ai_stmt_2').bind(token, value, now, id, now2).first<Job>();},
stageRunEvaluationAiEffect(value:number,id:string,token:string){return nativePpStatement('pp_people_evaluation_ai_stmt_3').bind(value, id, token).run();},
guard5(key:string,value:"evaluation-ai-lease",id:string,token:string,now:number){return nativePpGuard("pp_guard_evaluation_ai_lease", key, value, [id, token, now]);},
stageRunEvaluationAiEffect2(value:string,now:number,id:string,token:string){return nativePpStatement('pp_people_evaluation_ai_stmt_4').bind(value, now, id, token);},
stageRunEvaluationAiEffect3(...args){return peopleEvaluationAiWorkflowFacts(database).stageRunEvaluationAiEffect3(...args);},
stageRunEvaluationAiEffect4(state:"failed" | "stale",value:string,now:number,id:string,token:string){return nativePpStatement('pp_people_evaluation_ai_stmt_5').bind(state, value, now, id, token).run();},
readDrainEvaluationAiEffect(now:number){return nativePeoplePayrollReadAll<{ id: string }>('people_payroll_rd_evaluation_ai_drain',[now],database);},
stageDrainEvaluationAiEffect(now:number,now2:number){return nativePpStatement('pp_people_evaluation_ai_stmt_6').bind(now, now2).run();}};return createPeopleEvaluationAiApplication({repository,clock:{now:Date.now},ids:{newId:()=>crypto.randomUUID()},prepare:async holding=>{if(!provided)database=(await holdingResources(holding)).write;},commands:{replay:(...args)=>replayCommand(database,...args),commit:(...args)=>nativeCommit(database,...args)},batch:(effects,context)=>executeWithNativeEffects(database,effects,{db:database,...context}),runEffect:effect=>effect.run(),renewLease:renew=>{const timer=setInterval(renew,30000);return()=>clearInterval(timer);},querySchema,generate,evaluationAuthority:(...args)=>fromNative(()=>evaluationAuthority(database,...args)),evaluationWorkspace:(actor,raw)=>fromNative(()=>evaluationWorkspace(actor,raw,database)),evaluationDetail:(actor,id)=>fromNative(()=>evaluationDetail(actor,id,database)),readEvaluationEvidence:(actor,id)=>fromNative(()=>readEvaluationEvidence(actor,id,database)),purchasedExecution:actor=>fromNative(()=>performanceJobEffects(database,actor)),executionSourceImage:actor=>performanceExecutionSourceImage(database,actor),completeExecution:(actor,image,run,after)=>fromNative(()=>withPerformanceAiResult(actor,database,image,async tx=>{const original=database;database=tx;try{await run();}finally{database=original;}},async tx=>{const original=database;database=tx;try{await after();}finally{database=original;}})),sha256:(...args)=>sha256(...args),captureJobAuthority:(...args)=>fromNative(()=>captureJobAuthority(database,...args)),requireJobAuthority:(...args)=>requireJobAuthority(...args),resolveAiProvider:(...args)=>fromNative(()=>resolveAiProvider(database,...args)),aiSnapshotGuard:(...args)=>aiSnapshotGuard(database,...args),aiUsageStatement:(...args)=>aiUsageStatement(database,...args),iamMutationGuards:(...args)=>iamMutationGuards(database,...args),withAiGatewayScope:(...args)=>withAiGatewayScope(...args)});}async function fromNative<Result>(run:()=>Promise<Result>|Result):Promise<Result>{try{return await run();}catch(error){if(error instanceof ApiError)throw new BusinessRuleError(error.status,error.code,error.message);throw error;}}async function invoke<Result>(run:()=>Promise<Result>){try{return await run();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}
export async function queueEvaluationAi(actor: WorkContext,env: BetaEnvironment,raw: unknown,key: string){return withPerformancePurchasedCommand(actor,{key,operation:'people.evaluation.ai.prepare',purpose:'new-work'},(database,current)=>invoke(()=>application(database).queueEvaluationAi(current,env,raw,key)));}
export async function evaluationAiStatus(actor: WorkContext,id: string){return invoke(()=>application().evaluationAiStatus(actor,id));}
export async function runEvaluationAi(db: SqlDatabase,env: BetaEnvironment,id: string,generate = generateProviderJson){return invoke(()=>application(db,generate).runEvaluationAi(env,id));}
export async function drainEvaluationAi(db: SqlDatabase,env: BetaEnvironment){return invoke(()=>application(db).drainEvaluationAi(env));}
