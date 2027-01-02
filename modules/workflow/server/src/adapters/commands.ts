import type {SqlDatabase,SqlStatement,SqlResult} from '@erpx/platform-runtime-server/public/runtime/types';
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/public/native/native-command-assertions';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {iamMutationGuards} from '@erpx/identity-access-server/public/iam-store';
import {createWorkflowCommandGuards} from '@erpx/identity-access-server/public/workflow-command-authority';
import {assertion} from '@erpx/workflow-server/public/command-assertions';
import {createCommandApplication,type CommandRepository} from '@erpx/workflow-server/application/commands';
import type {CommandActor} from '@erpx/workflow-server/domain/commands';
import {BusinessRuleError} from '@erpx/platform-shared-server/index';
import {resolveNativeEffects} from './native-workflow-write';
import {nativeWorkflowReadFirst} from './native-workflow-read';
const {workflowWorkContextGuards}=createWorkflowCommandGuards(assertion);
function application(db:SqlDatabase,companyId:string){
 const repository:CommandRepository<SqlStatement>={
  receipt:id=>nativeWorkflowReadFirst<{request_hash:string;result_json:string;operation:string;actor_id:string;record_id:string;authority_json:string|null}>('wf_native_command_receipt_replay',[id],companyId,db),
  clearAssertions:(id:string,scopedCompanyId:string)=>nativeClearCommandAssertions(db,scopedCompanyId,id),
 };
 return createCommandApplication({repository,identifiers:{next:()=>crypto.randomUUID()},digest:async value=>{const bytes=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(JSON.stringify(value)));return Array.from(new Uint8Array(bytes),b=>b.toString(16).padStart(2,'0')).join('');},workContextGuards:(actor,id)=>workflowWorkContextGuards(db,actor,id),iamMutationGuards:(actor,id)=>iamMutationGuards(db,actor,id),batch:async (effects,actor)=>{const results:SqlResult[]=[];const resolved=await resolveNativeEffects(effects,{now:Date.now(),db,companyId,userId:actor?.userId,assignmentId:actor?.assignmentId});const sql:SqlStatement[]=[];for(const entry of resolved.statements){const statement=(entry&&typeof (entry as {then?:unknown}).then==='function'?await entry:entry) as SqlStatement;if(!statement)continue;const candidate=statement as SqlStatement&{sql?:unknown};if(typeof candidate.run==='function'&&typeof candidate.sql!=='string'){await candidate.run();continue;}sql.push(statement);}if(sql.length)results.push(...await db.batch(sql));return results;}});
}
async function invoke<Result>(run:()=>Promise<Result>){try{return await run();}catch(error){if(error instanceof BusinessRuleError){const native=new ApiError(error.status,error.code,error.message);native.cause=error.cause;throw native;}throw error;}}
export function replayCommand<Result=Record<string,unknown>>(db:SqlDatabase,actor:CommandActor,id:string,operation:string,recordId:string,input:unknown):Promise<Result|null>{return invoke(()=>application(db,actor.companyId).replayCommand<Result>(actor,id,operation,recordId,input));}
