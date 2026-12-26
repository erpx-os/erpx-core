import { canonicalGuestAccount, legacyGuestAccount, legacyGuestAccountOperation } from "@erpx/identity-access-ui/lib/guest-account-compat";
import {BusinessRuleError,type IdentifierSource} from '@erpx/platform-shared-server/index';
import type {CommandActor} from '@erpx/workflow-server/domain/commands';
export interface CommandRepository<Effect> {
  receipt(id:string):Promise<{request_hash:string;result_json:string;operation?:string;actor_id?:string;record_id?:string;authority_json?:string|null}|null>;
  clearAssertions(id:string,companyId:string):Promise<Effect>;
}
interface CommandPorts<Effect> {
  repository:CommandRepository<Effect>;
  identifiers:IdentifierSource;
  digest(value:unknown):Promise<string>;
  workContextGuards(actor:CommandActor,id:string):Effect[];
  iamMutationGuards(actor:CommandActor,id:string):Effect[];
  batch(effects:Effect[],actor?:CommandActor):Promise<unknown>;
}
export function createCommandApplication<Effect>(ports:CommandPorts<Effect>) {
  const repository=ports.repository;
  function fingerprint(actor:CommandActor,operation:string,recordId:string,input:unknown){return ports.digest({actor:actor.userId,assignment:actor.assignmentId,role:actor.role,authority:actor.authority,company:actor.companyId,branch:actor.branchId,department:actor.departmentId,operation,recordId,input});}
  async function validateReplayAuthority(actor:CommandActor){
    if(!actor.authority&&actor.iam?.queuedAssignmentVersion===undefined)return;
    const key=ports.identifiers.next();
    try{await ports.batch([...ports.workContextGuards(actor,key),...ports.iamMutationGuards(actor,key),await repository.clearAssertions(key, actor.companyId)],actor);}
    catch(error){if((error as {code?:string}).code==='23514')throw new BusinessRuleError(409,'WORK_CONTEXT_CHANGED','Your access changed. Reload and review before retrying.');throw error;}
  }
  async function replayCommand<Result=Record<string,unknown>>(actor:CommandActor,id:string,operation:string,recordId:string,input:unknown):Promise<Result|null>{
    const row=await repository.receipt(id);if(!row)return null;
    const historicalOperation=legacyGuestAccountOperation(operation),historicalInput=legacyGuestAccount(input);
    let matches=row.request_hash===await fingerprint(actor,operation,recordId,input) || row.request_hash===await fingerprint(actor,historicalOperation,recordId,historicalInput);
    // A terminology migration invalidates active context revisions. Reconstruct only
    // the saved fingerprint of a legacy receipt; current authority is checked below.
    if(!matches && historicalOperation!==operation && row.operation===historicalOperation && row.actor_id===actor.userId && row.record_id===recordId && row.authority_json && actor.authority) {
      const saved=JSON.parse(row.authority_json) as Record<string,unknown>;
      if(saved.role===actor.role && saved.assignmentId===actor.assignmentId && saved.companyId===actor.companyId && saved.branchId===actor.branchId && saved.departmentId===actor.departmentId) {
        const keys=Object.keys(actor.authority) as Array<keyof NonNullable<CommandActor['authority']>>;
        if(keys.every(key=>typeof saved[key]===typeof actor.authority![key])) {
          const authority=Object.fromEntries(keys.map(key=>[key,saved[key]])) as NonNullable<CommandActor['authority']>;
          matches=row.request_hash===await fingerprint({...actor,authority},historicalOperation,recordId,historicalInput);
        }
      }
    }
    if(!matches)throw new BusinessRuleError(409,'IDEMPOTENCY_CONFLICT','This command key belongs to a different request.');
    await validateReplayAuthority(actor);return canonicalGuestAccount(JSON.parse(row.result_json)) as Result;
  }
  return {replayCommand};
}
