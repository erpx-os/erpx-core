import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import { nativePpLock, nativePpStatement, nativePpCommand, nativePpWriteOf } from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import { PP_LOCK_PAYROLL_RUN_COMPANY_ROW } from './pp-lock-tail-r68-native';
import 'server-only';
import {readPurchasedAccess} from '@erpx/commercial-server/public/purchase-command-boundary';
import {hasPermission} from '@erpx/platform-contracts/permissions';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {runtimeEnv} from '../../../../../platform/runtime/server/src/public/runtime';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {sha256} from '@erpx/platform-runtime-server/public/crypto';
import {BusinessRuleError} from '@erpx/platform-shared-server/index';
import type {SqlDatabase,SqlStatement} from '@erpx/platform-runtime-server/public/runtime/types';
import {replayCommand} from '@erpx/workflow-server/public/commands';
import {workContextGuards,financialConstraintError} from '@erpx/workflow-server/public/command-guards';
import {clearWorkflowCommandAssertions} from '@erpx/workflow-server/public/command-assertion-effects';
import {prepareOwnerCommandStatements} from '@erpx/workflow-server/public/command-policies';
import {iamMutationGuards} from '@erpx/identity-access-server/public/iam-store';
import {createWorkflowCommandGuards,workflowActiveContext,workflowActiveGrant} from '@erpx/identity-access-server/public/workflow-command-authority';
import {assertion as workflowAssertion} from '@erpx/workflow-server/public/command-assertions';
import {assertStatutoryRunReady} from '@erpx/people-payroll-server/adapters/payroll-statutory';
import {payrollOtherFinanceState} from '@erpx/finance-server/public/payroll-other-remittance-facts';
import {payrollOtherLiabilityBalances,payrollOtherRetainedBankEvidence,preparePayrollOtherRemittance,retainPayrollOtherRemittance,validatePayrollOtherReadState} from '@erpx/finance-server/public/payroll-other-remittance';
import {importPayrollOtherBankEvidenceInOwnedUnit,ignorePayrollOtherBankEvidenceInOwnedUnit} from '@erpx/finance-server/public/payroll-other-bank-evidence';
import {withPayrollOtherRemittanceUnit,payrollOtherContext} from '@erpx/people-payroll-server/adapters/payroll-other-remittance-unit';
import {payrollOtherSchemaAvailable} from '@erpx/people-payroll-server/adapters/payroll-other-remittance-sources';
import {payrollOtherRemittanceSchema,payrollOtherBankEvidenceSchema,payrollOtherBankEvidenceIgnoreSchema,type PayrollOtherLiabilitiesView,type PayrollOtherRemittanceResult} from '@erpx/people-payroll-server/domain/payroll-other-remittance';
const missing=()=>new ApiError(503,'PAYROLL_REMITTANCE_SCHEMA_REQUIRED','Install the reviewed Payroll other-liability schema before recording new settlement.');
/**
 * Native remittance commit. The single allow-listed remittance statement runs
 * through the ledger-preserving people-payroll route with the full workflow
 * receipt envelope; the finance journal/money/bank guards stay on the caller
 * unit in their original order. No TypeScript writer or fallback remains.
 */
async function nativeCommit<Result>(database:SqlDatabase,actor:WorkContext,key:string,operation:string,input:unknown,id:string,version:number,result:Result,effects:SqlStatement[]):Promise<Result>{
 if(!/^[a-zA-Z0-9:_.-]{8,180}$/.test(key))throw new BusinessRuleError(422,'COMMAND_KEY_REQUIRED','Use a valid Idempotency-Key for this action.');
 const prior=await replayCommand<Result>(database,actor,key,operation,id,input);if(prior)return prior;
 const prepared=await prepareOwnerCommandStatements(database,actor,key,operation,input,id,version,effects);
 const writeIndex=prepared.findIndex(effect=>nativePpWriteOf(effect)!==null);
 if(writeIndex<0||prepared.filter(effect=>nativePpWriteOf(effect)!==null).length!==1)throw new ApiError(503,'NATIVE_PEOPLE_PAYROLL_WRITE_REQUIRED','One native payroll write is required for this command.');
 const write=nativePpWriteOf(prepared[writeIndex])!,before=prepared.slice(0,writeIndex),after=prepared.slice(writeIndex+1);
 const requestHash=await sha256(JSON.stringify({actor:actor.userId,assignment:actor.assignmentId,role:actor.role,authority:actor.authority,company:actor.companyId,branch:actor.branchId,department:actor.departmentId,operation,recordId:id,input}));
 const authority={role:actor.role,assignmentId:actor.assignmentId,iam:actor.iam,...actor.authority,companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId};
 const {workflowAssignmentGuard}=createWorkflowCommandGuards(workflowAssertion);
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
export async function getPayrollOtherLiabilities(actor:WorkContext,runId:string):Promise<PayrollOtherLiabilitiesView>{return withPayrollOtherRemittanceUnit(actor,runId,{kind:'read'},async(database,unit)=>{
 const state=await payrollOtherFinanceState(database,actor.companyId,unit.source),schemaAvailable=await payrollOtherSchemaAvailable(database),base={companyId:actor.companyId,runId,runVersion:unit.source.run.version,currency:unit.source.run.currency};
 if(!schemaAvailable)return {...base,schemaAvailable:false,contextKey:null,canRemit:false,canImportBankEvidence:false,obligations:[],bankAccounts:[],bankEvidence:[],unavailableReason:'schema-required'};
 const due=payrollOtherLiabilityBalances(state),access=await readPurchasedAccess(database,'enforced',{companyId:actor.companyId,capability:'people.payroll'}),settle=access.settleExisting,bankAccounts=state.references.accounts.filter(row=>row.status==='active'&&row.category==='asset'&&row.control_kind==='bank'&&row.currency===unit.source.run.currency).map(row=>({id:String(row.id),code:String(row.code),name:String(row.name),currency:String(row.currency)})),evidence=payrollOtherRetainedBankEvidence(state,unit.source);
 unit.guards.push(async()=>validatePayrollOtherReadState(state,await payrollOtherFinanceState(database,actor.companyId,unit.source)));
 return {...base,schemaAvailable:true,contextKey:payrollOtherContext(unit.current,unit.source,state.referenceImage,[state.remittances,state.evidence]),canRemit:settle,canImportBankEvidence:settle&&hasPermission(unit.current,'finance.write'),obligations:due.map(item=>{const account=state.references.accounts.find(row=>row.id===item.accountId);return {...item,accountCode:String(account?.code??item.accountId),accountName:String(account?.name??item.accountId)};}),bankAccounts,bankEvidence:evidence.map(item=>{const liability=due.find(row=>row.kind===item.marker.kind&&row.accountId===item.marker.liabilityAccountId);return {id:String(item.movement.id),version:Number(item.movement.version),kind:item.marker.kind as PayrollOtherLiabilitiesView['obligations'][number]['kind'],liabilityAccountId:String(item.marker.liabilityAccountId),bankAccountId:String(item.statement.bank_account),transactionDate:String(item.movement.transaction_date),reference:String(item.movement.external_id),amountMinor:Number(item.movement.amount_minor),currency:String(item.movement.currency),matchStatus:String(item.movement.match_status),canIgnore:settle&&hasPermission(unit.current,'finance.write')&&['unmatched','proposed'].includes(String(item.movement.match_status))&&!item.ignored,canRemit:settle&&!!liability&&bankAccounts.some(bank=>bank.id===item.statement.bank_account)&&state.references.periods.filter(period=>period.state==='open'&&String(period.start_date)<=String(item.movement.transaction_date)&&String(period.end_date)>=String(item.movement.transaction_date)).length===1&&['unmatched','proposed'].includes(String(item.movement.match_status))&&Number(item.movement.amount_minor)<0&&-Number(item.movement.amount_minor)<=liability.outstandingMinor};}),unavailableReason:null};
 });}
export async function remitPayrollOtherLiability(actor:WorkContext,runId:string,raw:unknown,key:string):Promise<PayrollOtherRemittanceResult>{const input=payrollOtherRemittanceSchema.parse(raw);return withPayrollOtherRemittanceUnit(actor,runId,{kind:'remit',key},async(database,unit)=>{
 if(!await payrollOtherSchemaAvailable(database))throw missing();
 const prior=await replayCommand<PayrollOtherRemittanceResult>(database,actor,key,'payroll.liability.remit',runId,input);
 if(prior){if(prior.id!==`payroll-remit-${key}`||prior.runId!==runId||prior.kind!==input.kind||prior.liabilityAccountId!==input.liabilityAccountId||prior.amountMinor!==input.amountMinor)throw new ApiError(409,'PAYROLL_REMITTANCE_SOURCE_CHANGED','The original remittance receipt does not match its native source.');await retainPayrollOtherRemittance(database,actor,runId,input,key);return prior;}
 const state=await payrollOtherFinanceState(database,actor.companyId,unit.source);if(input.expectedRunVersion!==unit.source.run.version||input.contextKey!==payrollOtherContext(unit.current,unit.source,state.referenceImage,[state.remittances,state.evidence]))throw new ApiError(409,'PAYROLL_REMITTANCE_CONTEXT_CHANGED','Refresh the current Payroll account and source evidence before settlement.');
 if((await runtimeEnv()).ERPX_ENVIRONMENT==='production')await assertStatutoryRunReady(database,runId);
 const plan=await preparePayrollOtherRemittance(database,actor,runId,input,key),result=await nativeCommit(database,actor,key,'payroll.liability.remit',input,runId,unit.source.run.version,plan.result,[nativePpLock(PP_LOCK_PAYROLL_RUN_COMPANY_ROW, [runId,actor.companyId]),...plan.effects,nativePpStatement('pp_payroll_other_remittance_stmt_1').bind(plan.result.id,actor.companyId,runId,input.kind,input.amountMinor,input.liabilityAccountId,input.bankAccountId,input.bankTransactionId,plan.result.journalId,input.bankReference,actor.userId,Date.now(),input.reason)]);
 await retainPayrollOtherRemittance(database,actor,runId,input,key,plan);return result;
 });}
export async function importPayrollOtherLiabilityBankEvidence(actor:WorkContext,runId:string,raw:unknown,key:string){const input=payrollOtherBankEvidenceSchema.parse(raw);return withPayrollOtherRemittanceUnit(actor,runId,{kind:'bank-import',key},async(database,unit)=>{
 if(!await payrollOtherSchemaAvailable(database))throw missing();const state=await payrollOtherFinanceState(database,actor.companyId,unit.source),context=payrollOtherContext(unit.current,unit.source,state.referenceImage,[state.remittances,state.evidence]);return importPayrollOtherBankEvidenceInOwnedUnit(database,actor,runId,input,key,context);
 });}

export async function ignorePayrollOtherLiabilityBankEvidence(actor:WorkContext,runId:string,raw:unknown,key:string){const input=payrollOtherBankEvidenceIgnoreSchema.parse(raw);return withPayrollOtherRemittanceUnit(actor,runId,{kind:'bank-ignore',key},async(database,unit)=>{
 if(!await payrollOtherSchemaAvailable(database))throw missing();const state=await payrollOtherFinanceState(database,actor.companyId,unit.source),context=payrollOtherContext(unit.current,unit.source,state.referenceImage,[state.remittances,state.evidence]);return ignorePayrollOtherBankEvidenceInOwnedUnit(database,actor,runId,input,key,context);
 });}
