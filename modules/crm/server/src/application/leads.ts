import type {Clock} from "@erpx/platform-shared-server/index";
import {BusinessRuleError} from "@erpx/platform-shared-server/index";
import type {Row} from '@erpx/commerce-server/public/commerce';
import {crmLeadSchema,crmLeadChangeSchema,crmOpportunitySchema,type CRMLeadInput,type CRMLeadChange,type CRMOpportunityChange} from "@erpx/crm-server/domain/leads";
type Common={id:string;key:string;operation:string;now:number};
export type CRMMutation=Common&({action:"create";input:CRMLeadInput;accountId:string;contactId:string}|{action:"lead";input:CRMLeadChange;record:Row}|{action:"opportunity";input:CRMOpportunityChange;record:Row;opportunityId:string;stage:string});
export interface CRMRepository{
 records(id?:string):Promise<Row[]>;evidence(id:string):Promise<Row|null>;
 replay<Result=Record<string,unknown>>(key:string,operation:string,id:string,input:unknown):Promise<Result|null>;
 commit<Result>(mutation:CRMMutation,result:Result):Promise<Result>;
}
export function createCRMApplication(ports:{actorId:string;canApprove:boolean;clock:Clock;authorize(permission:"commerce.read"|"commerce.sales"|"commerce.approve"):void;repository():Promise<CRMRepository>}){
 async function getLead(id:string){const repository=await ports.repository();ports.authorize("commerce.read");const row=(await repository.records(id))[0];if(!row)throw new BusinessRuleError(404,"CRM_LEAD_NOT_FOUND","Lead not found in this scope.");return row;}
 return {
  getLead,
  async evidence(id:string){ports.authorize("commerce.read");return (await ports.repository()).evidence(id);},
  async create(raw:unknown,key:string){
   const input=crmLeadSchema.parse(raw);ports.authorize("commerce.sales");ports.authorize("commerce.read");const repository=await ports.repository(),id=`lead-${key}`,operation="crm.lead.create",prior=await repository.replay<{id:string;version:number}>(key,operation,id,input);if(prior)return prior;
   if(input.contactId&&!input.accountId)throw new BusinessRuleError(422,"CRM_ACCOUNT_REQUIRED","Select the account for this contact.");
   return repository.commit({action:"create",input,id,key,operation,now:ports.clock.now(),accountId:input.accountId??`account-${key}`,contactId:input.contactId??`contact-${key}`},{id,version:1});
  },
  async changeLead(id:string,raw:unknown,key:string){
   const input=crmLeadChangeSchema.parse(raw);ports.authorize("commerce.sales");ports.authorize("commerce.read");const repository=await ports.repository(),operation=`crm.lead.${input.action}`,prior=await repository.replay(key,operation,id,input);if(prior)return prior;
   if(input.action==="qualify")throw new BusinessRuleError(503,"CRM_COMMAND_NOT_NATIVE","The CRM command is not native yet.");
   const record=await getLead(id),now=ports.clock.now();
   if(["reassign","reopen"].includes(input.action)&&!ports.canApprove)throw new BusinessRuleError(403,"CRM_MANAGER_REQUIRED","A sales manager must change ownership or reopen a closed lead.");
   if(input.action!=="reassign"&&input.action!=="reopen"&&record.owner_id!==ports.actorId)throw new BusinessRuleError(403,"CRM_OWNER_REQUIRED","The assigned salesperson must qualify this lead.");
   if(input.action==="reopen"?record.status!=="disqualified":input.action==="reassign"?record.stage==="won"||record.status==="disqualified":record.status!=="open")throw new BusinessRuleError(409,"CRM_STATE_CHANGED","Review the current lead or opportunity state.");
   return repository.commit({action:"lead",input,id,key,operation,now,record},{id,version:input.expectedVersion+1,opportunityId:null});
  },
  async changeOpportunity(id:string,raw:unknown,key:string){
   const input=crmOpportunitySchema.parse(raw);ports.authorize("commerce.sales");ports.authorize("commerce.read");const repository=await ports.repository(),operation=`crm.opportunity.${input.action}`,prior=await repository.replay(key,operation,id,input);if(prior)return prior;
   if(input.action==="win-pms")throw new BusinessRuleError(503,"CRM_COMMAND_NOT_NATIVE","The CRM command is not native yet.");
   const record=await getLead(id);if(!record.opportunity_id)throw new BusinessRuleError(409,"CRM_OPPORTUNITY_REQUIRED","Qualify the lead before managing a deal.");
   if(input.action==="reopen"){ports.authorize("commerce.approve");if(record.stage!=="lost")throw new BusinessRuleError(409,"CRM_STATE_CHANGED","Only a lost opportunity can be reopened.");}else if(record.owner_id!==ports.actorId)throw new BusinessRuleError(403,"CRM_OWNER_REQUIRED","The assigned salesperson must act on the opportunity.");
   if(input.action!=="reopen"&&!["discovery","proposal","negotiation"].includes(String(record.stage)))throw new BusinessRuleError(409,"CRM_STATE_CHANGED","This opportunity is closed.");
   const now=ports.clock.now(),opportunityId=String(record.opportunity_id),stage=input.action==="lose"?"lost":input.action==="reopen"?"discovery":input.action==="win"?"won":"negotiation";
   if(input.action==="win"&&!record.quote_id)throw new BusinessRuleError(409,"CRM_QUOTATION_REQUIRED","Link an approved quotation first.");
   if(input.action==="negotiate"&&!record.quote_id)throw new BusinessRuleError(409,"CRM_QUOTATION_REQUIRED","Link an approved quotation before negotiation.");
   return repository.commit({action:"opportunity",input,id,key,operation,now,record,opportunityId,stage},{id,version:input.expectedVersion+1,leadVersion:input.leadVersion+1,stage});
  },
 };
}
