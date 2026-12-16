import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import {createAssignmentSeed,createCourseSeed,publishCourseSeed} from './learning-courses';
import { expenseDb as db, expenseFixture, key } from "./expense-fixture";
import {seedFinanceJournal} from './finance-journal-seed';
import {createLease,createLoan,createParty,createRevenueContract,importBankStatement,createInvoice,invoiceSchema,partySchema,postInvoice,createPayment,approvePayment,releasePayment,confirmPayment,reconcileBankTransaction} from '@erpx/finance-server/public/finance';
import { createAsset,assetSchema } from "@erpx/finance-server/public/finance-assets";
import { createAccrualSchedule,accrualScheduleSchema } from "@erpx/finance-server/public/finance-accruals";
import {assignFlowPrimary,resolveFlow} from '@erpx/workflow-server/public/flow-routing';
import {nativeWorkflowCommit} from '@erpx/workflow-server/public/commands';
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {BusinessRuleError} from "@erpx/platform-shared-server/index";
import {prepareAttachmentBinding} from '@erpx/files-server/public/attachments/service';
import { requestPayrollCorrection,payrollCorrectionRequestSchema,updateTimeEntry,timeEntryUpdateSchema } from "@erpx/people-payroll-server/public/people-payroll";
import {createOvertime,commandOvertime} from '@erpx/people-payroll-server/public/overtime';
import { overtimeDetailsSchema,overtimeCommandSchema } from "@erpx/people-payroll-ui/lib/overtime";
import { calendarCommand } from "@erpx/work-projection-server/public/calendar/commands";
import { approveRefund,prepareRefundInstruction,exportRefundInstructions,confirmRefundInstruction,refundInstructionSchema,refundConfirmationSchema } from "@erpx/finance-server/public/refunds";
import {prepareTaxIdentity,taxIdentitySchema} from "@erpx/finance-server/public/finance-tax-identities";
import {thaiFinanceTaxPack} from "@erpx/finance-ui/lib/thai-finance-tax-pack";

export type AttachmentOwnerTuple={id:string;targetType:string;purposeKey:string;componentKind:"record"|"action"};
export type AttachmentOwnerFixture={fixture:Awaited<ReturnType<typeof expenseFixture>>;actor:WorkContext;targetId:string;version:number;table:string;versionColumn:string;componentRef?:string;bindingType:string;bindAction?:(setId:string,commandId:string)=>Promise<unknown>};
const reason="Independently reviewed synthetic owner evidence for the engineering File Sources intake test.";
async function commitNative<Result>(run:()=>Promise<Result>){try{return await run();}catch(error){const code=(error as {code?:unknown})?.code;if(code==='23514'||/constraint|UNIQUE/i.test(String(error))){const conflict=new ApiError(409,'CONFLICT','The record changed, a reference is unavailable, or this value already exists. Refresh and review again.');conflict.cause=error;throw conflict;}if(error instanceof BusinessRuleError){const native=new ApiError(error.status,error.code,error.message);native.cause=error.cause;throw native;}throw error;}}

/** Owner prerequisites are explicit isolated fixtures. File Sources rows, bytes,
 * upload intents, scans and owner bindings are always made by real services. */
export async function financePeopleAttachmentOwner(tuple:AttachmentOwnerTuple):Promise<AttachmentOwnerFixture>{
 const f=await expenseFixture(),actor=f.owner;
 for(const work of [f.owner,f.tie,f.claimant,f.head,f.reviewer,f.manager,f.payer])work.modules=["finance","talent","learning","benefits","people_payroll"];
 await db.prepare("UPDATE assignments SET modules_json=? WHERE company_id=?").bind(JSON.stringify(["finance","talent","learning","benefits","people_payroll"]),f.company).run();
 const standard=(targetId:string,table:string,version=1):AttachmentOwnerFixture=>({fixture:f,actor,targetId,version,table,versionColumn:"version",bindingType:"record_document"});
 if(tuple.targetType==="hr_person")return standard(`person-${f.claimant.userId}`,"hr_people");
 if(tuple.targetType==="finance_tax_identity"){
  const prefix="099999999991",sum=[...prefix].reduce((total,digit,index)=>total+Number(digit)*(13-index),0),taxId=prefix+String((11-sum%11)%10);
  const identity=await prepareTaxIdentity(actor,taxIdentitySchema.parse({partyId:null,legalName:"Fictional Company payer",taxId,address:"99 Synthetic Road Bangkok 10000",branchCode:"00000",entityKind:"domestic_company",effectiveFrom:"2026-01-01",effectiveTo:"2026-12-31",signerName:"Synthetic authorized signer",signerAuthority:reason,rulePackVersion:thaiFinanceTaxPack.version,evidenceRef:"Fictional Company identity and scanned signature; no real taxpayer data."}),key());return standard(String(identity.id),"finance_tax_identities");
 }
 if(tuple.targetType==="finance_journal"){const created=await seedFinanceJournal(db,{companyId:f.company,chartId:f.chart,periodId:f.period,entryDate:"2026-09-01",currency:"THB",memo:reason,key:key(),createdBy:actor.userId,lines:[{accountId:f.accounts.expense,debit:"100",credit:"0"},{accountId:f.accounts.cash,debit:"0",credit:"100"}]});return standard(created.id,"finance_journals");}
 if(tuple.targetType==="finance_asset"){const created=await createAsset(actor,assetSchema.parse({assetNumber:key(),name:"Synthetic accounting asset",accountId:f.accounts.cash,currency:"THB",cost:"100",usefulLifeMonths:12,inServiceDate:"2026-09-01"}),key());return standard(String(created.id),"finance_assets");}
 if(tuple.targetType==="finance_accrual_schedule"){const created=await createAccrualSchedule(actor,accrualScheduleSchema.parse({description:reason,debitAccountId:f.accounts.expense,creditAccountId:f.accounts.payable,currency:"THB",total:"100",startDate:"2026-09-01",endDate:"2026-12-31"}),key());return standard(String(created.id),"finance_accrual_schedules");}
 if(tuple.targetType==="finance_lease"){const created=await createLease(actor,{leaseNumber:key(),counterparty:"Synthetic lessor",currency:"THB",commencementDate:"2026-09-01",endDate:"2027-09-01",payment:"100",discountRate:"0",paymentFrequency:"monthly"},key());return standard(String(created.id),"finance_leases");}
 if(tuple.targetType==="finance_loan"){const created=await createLoan(actor,{loanNumber:key(),lender:"Synthetic lender",currency:"THB",principal:"100",annualRate:"0",commencementDate:"2026-09-01",maturityDate:"2027-09-01"},key());return standard(String(created.id),"finance_loans");}
 if(tuple.targetType==="finance_revenue_contract"){const party=await createParty(actor,partySchema.parse({kind:"customer",code:key(),name:"Synthetic customer",currency:"THB"}),key()),created=await createRevenueContract(actor,{customerId:String(party.id),contractNumber:key(),currency:"THB",transactionPrice:"100"},key());return standard(String(created.id),"finance_revenue_contracts");}
 if(tuple.targetType==="finance_bank_statement"){const bank=await bankFixture(f,"100");return standard(bank.statementId,"finance_bank_statements");}
 if(tuple.targetType==="finance_period"){
  // Native period-close owns the closing transition and workpaper binding.
  // Seed the prepared close and execute only the real Files binding effects;
  // the native Rust period-close suite proves the complete close command.
  await db.prepare("UPDATE finance_periods SET state='closing',close_started_by=?,close_version=1 WHERE id=? AND company_id=? AND state='open'").bind(f.reviewer.userId,f.period,f.company).run();
  let bound:unknown;
  return {...standard(f.period,"finance_periods",1),actor:f.manager,versionColumn:"close_version",componentRef:"close-approval",bindingType:"finance_period_close",bindAction:async(setId,command)=>{
   if(bound)return bound;
   const write=db,prepared=await prepareAttachmentBinding(write,f.manager,{attachmentSetIds:[setId],bindingContract:{targetType:"finance_period",bindingType:"finance_period_close",contexts:[{purposeKey:"close_workpaper",componentKind:"action",componentRef:"close-approval"}]},targetId:f.period,expectedTargetVersion:1,commandId:command,bindingId:`${f.period}:2`});
   bound=await commitNative(()=>nativeWorkflowCommit(write,f.manager,command,"finance.period.close",{attachmentSetIds:[setId]},f.period,2,{id:f.period,state:"closed",version:2},[
    ...prepared.guards,...prepared.steps,
    write.prepare("UPDATE finance_periods SET state='closed',closed_by=?,closed_at=?,close_version=2 WHERE id=? AND company_id=? AND state='closing' AND close_version=1").bind(f.manager.userId,Date.now(),f.period,f.company),
   ]));
   return bound;
  }};
 }
 if(tuple.targetType==="finance_payment"){
  const invoice=await payableFixture(f),payment=await createPayment(f.reviewer,{partyId:invoice.partyId,kind:"payment",paymentNumber:key(),paymentDate:"2026-09-05",currency:"THB",amount:"100",bankAccount:f.accounts.cash},key());
  await approvePayment(f.manager,String(payment.id),{expectedVersion:1,proof:reason},key());await releasePayment(f.payer,String(payment.id),{expectedVersion:2,proof:reason},key());const bank=await bankFixture(f,"-100");
  return {...standard(String(payment.id),"finance_payments",3),actor:f.payer,componentRef:"bank-confirmation",bindingType:"finance_payment_confirmation",bindAction:(setId,command)=>confirmPayment(f.payer,String(payment.id),{expectedVersion:3,periodId:f.period,bankTransactionId:bank.transactionId,bankVersion:1,bankReference:"FIXTURE-OWNER-001",proof:reason,allocations:[{invoiceId:invoice.id,amount:"100"}],attachmentSetIds:[setId]},command)};
 }
 if(tuple.targetType==="finance_bank_transaction"){
  const bank=await bankFixture(f,"100"),journal=key(),payment=key();
  await db.batch([
   db.prepare("INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,memo,status,created_by,posted_by,posted_at,created_at,updated_at) VALUES(?,?,?,?,?,'2026-09-05','THB',?,'posted',?,?,1,1,1)").bind(journal,f.company,f.chart,f.period,journal,reason,f.reviewer.userId,f.manager.userId),
   db.prepare("INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor,ordinal) VALUES(?,?,?,10000,0,10000,0,0)").bind(key(),journal,f.accounts.cash),
   db.prepare("INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor,ordinal) VALUES(?,?,?,0,10000,0,10000,1)").bind(key(),journal,f.accounts.revenue),
   db.prepare("INSERT INTO finance_payments(id,company_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,bank_account,status,journal_id,created_by,approved_by,released_by,created_at,updated_at) VALUES(?,?,'receipt',?,'2026-09-05','THB',10000,0,?,'settled',?,?,?,?,1,1)").bind(payment,f.company,payment,f.accounts.cash,journal,f.reviewer.userId,f.manager.userId,f.payer.userId),
  ]);
  return {...standard(bank.transactionId,"finance_bank_transactions"),actor:f.manager,componentRef:"reconcile",bindingType:"finance_bank_reconciliation",bindAction:(setId,command)=>reconcileBankTransaction(f.manager,bank.transactionId,{expectedVersion:1,matchedType:"payment",matchedId:payment,proof:reason,attachmentSetIds:[setId]},command)};
 }
 if(tuple.targetType==="finance_supplier_batch"){
  const invoice=await payableFixture(f),batchId=`supplier-batch-${key()}`,instructionId=`${batchId}-0`,now=Date.now(),command=key();
  await db.batch([
   db.prepare("INSERT INTO finance_supplier_batches(id,company_id,currency,bank_account_id,planned_date,status,approved_by,approval_reason,exported_by,export_command_id,export_hash,version,created_by,created_at,updated_at) VALUES(?,?,'THB',?,?,'exported',?,'Independent synthetic Supplier review',?,?,?,3,?,?,?)").bind(batchId,f.company,f.accounts.cash,'2026-09-05',f.manager.userId,f.payer.userId,`${command}-export`,'0'.repeat(64),f.reviewer.userId,now,now),
   db.prepare("INSERT INTO finance_supplier_instructions(id,batch_id,invoice_id,invoice_version,amount_minor,beneficiary_name,beneficiary_account,status,version,created_at,updated_at) VALUES(?,?,?,2,10000,?,?,'exported',2,?,?)").bind(instructionId,batchId,invoice.id,'Synthetic supplier','FIXTURE-001',now,now),
   db.prepare("UPDATE finance_invoices SET version=version+1,updated_at=? WHERE id=?").bind(now,invoice.id),
  ]);
  if(tuple.componentKind==="record")return {...standard(batchId,"finance_supplier_batches",3),actor:f.reviewer};
  const bank=await bankFixture(f,"-100");let bound:unknown;
  return {...standard(batchId,"finance_supplier_batches",3),actor:f.payer,componentRef:`supplier-instruction:${instructionId}`,bindingType:"finance_supplier_payment_confirmation",bindAction:async(setId,bindingCommand)=>{
   if(bound)return bound;
   const prepared=await prepareAttachmentBinding(db,f.payer,{attachmentSetIds:[setId],bindingContract:{targetType:"finance_supplier_batch",bindingType:"finance_supplier_payment_confirmation",contexts:[{purposeKey:"payment_proof",componentKind:"action",componentRef:`supplier-instruction:${instructionId}`}]},targetId:batchId,expectedTargetVersion:3,commandId:bindingCommand,bindingId:instructionId});
   const paymentId=`supplier-payment-${bindingCommand}`,journalId=`journal-${bindingCommand}`,at=Date.now();
   bound=await commitNative(()=>nativeWorkflowCommit(db,f.payer,bindingCommand,"finance.supplier_batch.confirm",{attachmentSetIds:[setId]},instructionId,3,{id:instructionId,status:"confirmed",version:3,paymentId,journalId},[
    ...prepared.guards,...prepared.steps,
    db.prepare("INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,status,created_by,posted_by,posted_at,created_at,updated_at) SELECT ?,i.company_id,j.chart_id,?,'SB-'||?,?, ?,1000000,'supplier_batch',?,?,'posted',?,?,?,?,? FROM finance_invoices i JOIN finance_journals j ON j.id=i.journal_id WHERE i.id=?").bind(journalId,f.period,bindingCommand,'2026-09-05','THB',instructionId,'Synthetic supplier settlement',f.payer.userId,f.payer.userId,at,at,at,invoice.id),
    db.prepare("INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal) VALUES(?,?,?,'',10000,0,10000,0,'{}',0)").bind(`${journalId}-0`,journalId,f.accounts.payable),
    db.prepare("INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal) VALUES(?,?,?,'',0,10000,0,10000,'{}',1)").bind(`${journalId}-1`,journalId,f.accounts.cash),
    db.prepare("INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,bank_account,status,journal_id,fx_rate_micros,base_amount_minor,created_by,approved_by,released_by,created_at,updated_at) VALUES(?,?,?,'payment',?,'2026-09-05','THB',10000,0,?,'settled',?,1000000,10000,?,?,?,?,?)").bind(paymentId,f.company,invoice.partyId,`SB-${bindingCommand}`,f.accounts.cash,journalId,f.reviewer.userId,f.manager.userId,f.payer.userId,at,at),
    db.prepare("INSERT INTO finance_allocations(id,company_id,payment_id,invoice_id,amount_minor,base_invoice_minor,base_payment_minor,created_by,created_at) VALUES(?,?,?,?,10000,10000,10000,?,?)").bind(`allocation-${bindingCommand}`,f.company,paymentId,invoice.id,f.payer.userId,at),
    db.prepare("UPDATE finance_invoices SET outstanding_minor=0,base_outstanding_minor=0,status='paid',version=version+1,updated_at=? WHERE id=?").bind(at,invoice.id),
    db.prepare("UPDATE finance_bank_transactions SET match_status='matched',matched_type='payment',matched_id=?,version=version+1 WHERE id=?").bind(paymentId,bank.transactionId),
    db.prepare("UPDATE finance_supplier_instructions SET status='confirmed',evidence=?,resolved_by=?,bank_reference=?,payment_id=?,bank_transaction_id=?,version=version+1,updated_at=? WHERE id=?").bind(reason,f.payer.userId,'FIXTURE-001',paymentId,bank.transactionId,at,instructionId),
    db.prepare("UPDATE finance_supplier_batches SET version=version+1,updated_at=? WHERE id=?").bind(at,batchId),
   ]));
   return bound;
  }};
 }
 if(tuple.targetType==="finance_refund_obligation")return refundFixture(f,tuple);
 if(tuple.targetType==="talent_candidate"||tuple.targetType==="talent_offer"){
  const candidate=key(),requisition=key(),application=key(),offer=key();await db.batch([
   db.prepare("INSERT INTO talent_requisitions(id,company_id,branch_id,department_id,job_title,openings,target_start_date,description,status,created_by,created_at,updated_at) VALUES(?,?,?,?,'Synthetic role',1,'2026-11-01',?,'open',?,1,1)").bind(requisition,f.company,f.branch,f.department,reason,actor.userId),
   db.prepare("INSERT INTO talent_candidates(id,company_id,legal_name,email,consent_evidence,consented_at,retention_until,status,created_by,created_at,updated_at) VALUES(?,?,'Synthetic consenting candidate',?,?,1,'2027-12-31','active',?,1,1)").bind(candidate,f.company,`${candidate}@example.test`,reason,actor.userId),
   db.prepare("INSERT INTO talent_applications(id,company_id,requisition_id,requisition_version,candidate_id,status,owner_id,created_by,created_at,updated_at) VALUES(?,?,?,?,?,'selected',?,?,1,1)").bind(application,f.company,requisition,1,candidate,actor.userId,actor.userId),
   db.prepare("INSERT INTO talent_offers(id,company_id,application_id,application_version,currency,base_amount_minor,start_date,expires_on,terms,status,created_by,created_at,updated_at) VALUES(?,?,?,1,'THB',3000000,'2026-11-01','2026-11-15',?,'draft',?,1,1)").bind(offer,f.company,application,reason,actor.userId),
  ]);return standard(tuple.targetType==="talent_candidate"?candidate:offer,tuple.targetType==="talent_candidate"?"talent_candidates":"talent_offers");
 }
 if(tuple.targetType==="people_lifecycle_case"||tuple.targetType==="people_clearance_task"||tuple.targetType==="payroll_final_pay")return lifecycleFixture(f,tuple);
 if(tuple.targetType==="payroll_advance"){
  const advance=key();await db.prepare("INSERT INTO hr_payroll_advances(id,company_id,engagement_id,person_id,amount_minor,installment_count,first_deduction_period,currency,reason,requested_by,created_at,updated_at) VALUES(?,?,?,?,10000,1,'2026-10-01','THB',?,?,1,1)").bind(advance,f.company,`eng-${f.claimant.userId}`,`person-${f.claimant.userId}`,reason,f.claimant.userId).run();return standard(advance,"hr_payroll_advances");
 }
 if(tuple.targetType==="payroll_run"){
  const group=await payGroup(f),run=key();await db.prepare("INSERT INTO hr_payroll_runs(id,company_id,pay_group_id,period_start,period_end,pay_date,currency,status,input_digest,totals_json,created_by,approved_by,created_at,updated_at) VALUES(?,?,?,'2026-09-01','2026-09-30','2026-10-01','THB','approved',?,'{}',?,?,1,1)").bind(run,f.company,group,key(),actor.userId,f.manager.userId).run();
  return {...standard(run,"hr_payroll_runs"),componentRef:"correction-request",bindingType:"payroll_correction_request",bindAction:(setId,command)=>requestPayrollCorrection(actor,run,payrollCorrectionRequestSchema.parse({expectedVersion:1,reason,attachmentSetIds:[setId]}),command)};
 }
 if(tuple.targetType==="learning_course"||tuple.targetType==="learning_assignment"){
  const course=await createCourseSeed(db,actor,{title:"Synthetic training",description:reason,provider:"Fixture academy",durationMinutes:30,requiredFor:null},key());
  if(tuple.targetType==="learning_course")return standard(String(course.id),"learning_courses");
  await publishCourseSeed(db,String(course.id),f.tie.userId);const assignment=await createAssignmentSeed(db,actor,{courseId:String(course.id),courseVersion:2,learnerId:f.claimant.userId,dueDate:"2026-10-31",reason},key());
  if(tuple.componentKind==="record")return standard(String(assignment.id),"learning_assignments");
  const assignmentId=String(assignment.id),startedAt=Date.now();await db.batch([db.prepare("UPDATE learning_assignments SET status='in_progress',version=2,updated_at=? WHERE id=? AND version=1").bind(startedAt,assignmentId),db.prepare("INSERT INTO learning_assignment_events(id,assignment_id,version,action,actor_id,reason,status,created_at) VALUES(?,?,2,'start',?,?,'in_progress',?)").bind(`learning-assignment-event-${key()}`,assignmentId,f.claimant.userId,reason,startedAt)]);
  // The native Rust Learning route owns the assignment command. Seed the
  // started row above and execute only the retained Files binding effects
  // plus the completed owner row/event the intake assertions read.
  let bound:unknown;
  return {...standard(assignmentId,"learning_assignments",2),actor:f.claimant,componentRef:"completion",bindingType:"learning_completion",bindAction:async(setId,command)=>{
   if(bound)return bound;
   const prepared=await prepareAttachmentBinding(db,f.claimant,{attachmentSetIds:[setId],bindingContract:{targetType:"learning_assignment",bindingType:"learning_completion",contexts:[{purposeKey:tuple.purposeKey,componentKind:"action",componentRef:"completion"}]},targetId:assignmentId,expectedTargetVersion:2,commandId:command,bindingId:`${assignmentId}:complete:3`});
   const now=Date.now();
   bound=await commitNative(()=>nativeWorkflowCommit(db,f.claimant,command,"learning.assignment.complete",{action:"complete",expectedVersion:2,attachmentSetIds:[setId]},assignmentId,3,{id:assignmentId,status:"completed",version:3},[
    ...prepared.guards,
    db.prepare("UPDATE learning_assignments SET status='completed',attendance='attended',score_bps=9200,result_evidence=?,completion_reason=?,version=3,updated_at=? WHERE id=? AND version=2 AND status='in_progress'").bind(reason,reason,now,assignmentId),
    db.prepare("INSERT INTO learning_assignment_events(id,assignment_id,version,action,actor_id,reason,status,created_at) VALUES(?,?,3,'complete',?,?,'completed',?)").bind(`learning-assignment-event-${command}`,assignmentId,f.claimant.userId,reason,now),
    ...prepared.steps,
   ]));
   return bound;
  }};
 }
 if(tuple.targetType.startsWith("benefit_"))return benefitsFixture(f,tuple);
 if(tuple.targetType==="time_entry"){
  const entry=key();await db.prepare("INSERT INTO hr_time_entries(id,engagement_id,company_id,work_date,regular_hours,status,submitted_by,created_at,updated_at) VALUES(?,?,?,'2026-09-25',8,'rejected',?,1,1)").bind(entry,`eng-${f.claimant.userId}`,f.company,f.claimant.userId).run();
  return {...standard(entry,"hr_time_entries"),actor:f.claimant,componentRef:"correction-resubmission",bindingType:"time_entry_correction",bindAction:(setId,command)=>updateTimeEntry(f.claimant,entry,timeEntryUpdateSchema.parse({expectedVersion:1,workDate:"2026-09-25",regularHours:8,overtimeHours:0,note:reason,attachmentSetIds:[setId]}),command)};
 }
 if(tuple.targetType==="overtime_request"){
  await f.grant(f.it,"hr_admin");
  const planned=tuple.purposeKey==="planned_evidence",details=overtimeDetailsSchema.parse({mode:planned?"advance":"retrospective",startLocal:planned?"2026-12-10T18:00":"2026-09-25T18:00",endLocal:planned?"2026-12-10T20:00":"2026-09-25T20:00",timezone:"Asia/Bangkok",reason,lateExplanation:planned?"":"Synthetic manager requested retrospective entry."}),request=await createOvertime(f.claimant,details,key());
  return {...standard(String(request.id),"overtime_requests"),actor:f.claimant,componentRef:"request-submission",bindingType:"overtime_submission",bindAction:(setId,command)=>commandOvertime(f.claimant,String(request.id),overtimeCommandSchema.parse({action:"submit",expectedVersion:1,attachmentSetIds:[setId]}),command)};
 }
 throw new Error(`Finance/People owner fixture missing: ${tuple.id}`);
}

type Fixture=Awaited<ReturnType<typeof expenseFixture>>;
async function bankFixture(f:Fixture,amount:string){await db.prepare("UPDATE finance_accounts SET is_control=1,control_kind='bank' WHERE id=?").bind(f.accounts.cash).run();const imported=await importBankStatement(f.reviewer,{bankAccount:f.accounts.cash,statementNumber:key(),statementDate:"2026-09-05",opening:"0",closing:amount,sourceHash:key(),rows:[{externalId:key(),transactionDate:"2026-09-05",amount,currency:"THB"}]},key());return {statementId:String(imported.id),transactionId:String(await db.prepare("SELECT id FROM finance_bank_transactions WHERE statement_id=?").bind(imported.id).first("id"))};}
async function payableFixture(f:Fixture){
 await db.prepare("UPDATE finance_accounts SET is_control=1,control_kind='payable' WHERE id=?").bind(f.accounts.payable).run();await db.prepare("UPDATE finance_accounts SET is_control=1,control_kind='bank' WHERE id=?").bind(f.accounts.cash).run();
 const party=await createParty(f.reviewer,partySchema.parse({kind:"supplier",code:key(),name:"Synthetic supplier",currency:"THB"}),key()),invoice=await createInvoice(f.reviewer,invoiceSchema.parse({partyId:String(party.id),kind:"payable",invoiceNumber:key(),invoiceDate:"2026-09-01",dueDate:"2026-09-05",currency:"THB",subtotal:"100",debitAccountId:f.accounts.expense,creditAccountId:f.accounts.payable}),key());
 const flow=await resolveFlow(db,f.owner,"invoice",String(invoice.id));await assignFlowPrimary(db,f.owner,"invoice",String(invoice.id),{stepKey:"draft",userId:f.manager.userId,reason,saveDefault:false,expectedVersion:flow.version,recordVersion:flow.recordVersion},key());await postInvoice(f.manager,String(invoice.id),{expectedVersion:1,periodId:f.period,entryDate:"2026-09-01"},key());return {id:String(invoice.id),partyId:String(party.id)};
}
async function payGroup(f:Fixture){const id=key();await db.prepare("INSERT INTO hr_pay_groups(id,company_id,name,country_code,currency,frequency,timezone,overtime_multiplier_bps,proration_method,created_by,created_at,updated_at) VALUES(?,?,'Synthetic payroll intake','TH','THB','monthly','Asia/Bangkok',15000,'calendar_days',?,1,1)").bind(id,f.company,f.owner.userId).run();return id;}
async function lifecycleFixture(f:Fixture,tuple:AttachmentOwnerTuple):Promise<AttachmentOwnerFixture>{
 const lifecycle=key(),task=key(),kind=tuple.purposeKey==="offer_document"?"onboarding":tuple.purposeKey==="transfer_document"?"transfer":"offboarding",payroll=tuple.targetType==="payroll_final_pay",assignee=payroll?f.owner:f.claimant;
 await db.batch([
  db.prepare("INSERT INTO people_lifecycle_cases(id,company_id,person_id,engagement_id,kind,status,version,effective_at,definition,created_by,updated_at) VALUES(?,?,?,?,?,'scheduled',1,1,'{}'::jsonb,?,1)").bind(lifecycle,f.company,`person-${f.claimant.userId}`,`eng-${f.claimant.userId}`,kind,f.owner.userId),
  db.prepare("INSERT INTO people_preparation_tasks(id,company_id,case_id,kind,title,status,assignee_id,updated_at,responsibility,clearance_type) VALUES(?,?,?,'lifecycle','Synthetic clearance','pending',?,1,?,?)").bind(task,f.company,lifecycle,assignee.userId,payroll?"payroll":"equipment",payroll?"payroll":"equipment"),
 ]);
 const base={fixture:f,actor:f.owner,targetId:lifecycle,version:1,table:"people_lifecycle_cases",versionColumn:"version",bindingType:"record_document"};if(tuple.targetType==="people_lifecycle_case")return base;
 if(tuple.targetType==="people_clearance_task")return {...base,actor:f.claimant,targetId:task,table:"people_preparation_tasks",componentRef:"equipment",bindingType:"retirement_clearance_completion",bindAction:(setId,command)=>calendarCommand(db,f.claimant,{action:"task.complete",id:task,expectedVersion:1,status:"completed",reason,references:[],attachmentSetIds:[setId]},command)};
 const group=await payGroup(f),run=key(),preparation=key();await db.batch([
  db.prepare("INSERT INTO hr_payroll_runs(id,company_id,pay_group_id,period_start,period_end,pay_date,currency,mode,scope_engagement_id,created_by,created_at,updated_at) VALUES(?,?,?,'2026-09-01','2026-09-30','2026-10-01','THB','final_pay',?,?,1,1)").bind(run,f.company,group,`eng-${f.claimant.userId}`,f.owner.userId),
  db.prepare("INSERT INTO hr_payroll_final_pay_preparations(id,company_id,task_id,case_id,engagement_id,run_id,reason,prepared_by,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,1,1)").bind(preparation,f.company,task,lifecycle,`eng-${f.claimant.userId}`,run,reason,f.owner.userId),
 ]);return {...base,targetId:preparation,table:"hr_payroll_final_pay_preparations"};
}
async function benefitsFixture(f:Fixture,tuple:AttachmentOwnerTuple):Promise<AttachmentOwnerFixture>{
 const now=Date.now(),planId=`benefit-plan-${key()}`,dependentId=`benefit-dependent-${key()}`,windowId=`benefit-window-${key()}`,electionId=`benefit-election-${key()}`,personId=`person-${f.claimant.userId}`,engagementId=`eng-${f.claimant.userId}`;
 await db.batch([
  db.prepare("INSERT INTO benefit_plans(id,company_id,name,provider,coverage_type,currency,employee_deduction_minor,employer_cost_minor,effective_from,effective_to,status,created_by,reviewed_by,version,created_at,updated_at) VALUES(?,?,?,'Declared fixture provider','employee','THB',10000,20000,'2026-09-01',NULL,'published',?,?,2,?,?)").bind(planId,f.company,'Synthetic health',f.owner.userId,f.tie.userId,now,now),
  db.prepare("INSERT INTO benefit_plan_events(id,plan_id,version,action,actor_id,reason,status,created_at) VALUES(?,?,1,'create',?,?,'draft',?)").bind(`benefit-plan-event-${planId}-1`,planId,f.owner.userId,'Synthetic plan created',now),
  db.prepare("INSERT INTO benefit_plan_events(id,plan_id,version,action,actor_id,reason,status,created_at) VALUES(?,?,2,'publish',?,?,'published',?)").bind(`benefit-plan-event-${planId}-2`,planId,f.tie.userId,'Independent synthetic plan review',now),
  db.prepare("INSERT INTO benefit_dependents(id,company_id,person_id,name,relationship,birth_date,status,created_by,reviewed_by,version,created_at,updated_at) VALUES(?,?,?,'Synthetic dependent','child','2020-01-01','pending',?,NULL,1,?,?)").bind(dependentId,f.company,personId,f.claimant.userId,now,now),
  db.prepare("INSERT INTO benefit_dependent_events(id,dependent_id,version,action,actor_id,reason,status,created_at) VALUES(?,?,1,'create',?,?,'pending',?)").bind(`benefit-dependent-event-${dependentId}-1`,dependentId,f.claimant.userId,'Synthetic dependent submitted',now),
  db.prepare("INSERT INTO benefit_enrollment_windows(id,company_id,name,opens_on,closes_on,effective_on,status,created_by,reviewed_by,version,created_at,updated_at) VALUES(?,?,'Synthetic enrollment','2026-09-01','2026-12-31','2026-09-01','open',?,?,2,?,?)").bind(windowId,f.company,f.owner.userId,f.tie.userId,now,now),
  db.prepare("INSERT INTO benefit_window_events(id,window_id,version,action,actor_id,reason,status,created_at) VALUES(?,?,1,'create',?,?,'draft',?)").bind(`benefit-window-event-${windowId}-1`,windowId,f.owner.userId,'Synthetic window created',now),
  db.prepare("INSERT INTO benefit_window_events(id,window_id,version,action,actor_id,reason,status,created_at) VALUES(?,?,2,'open',?,?,'open',?)").bind(`benefit-window-event-${windowId}-2`,windowId,f.tie.userId,'Independent synthetic window review',now),
  db.prepare("INSERT INTO benefit_elections(id,company_id,person_id,engagement_id,plan_id,plan_version,window_id,window_version,coverage_type,dependent_ids_json,currency,employee_deduction_minor,employer_cost_minor,effective_from,effective_to,status,created_by,version,created_at,updated_at) VALUES(?,?,?,?,?,2,?,2,'employee','[]','THB',10000,20000,'2026-09-01',NULL,'elected',?,1,?,?)").bind(electionId,f.company,personId,engagementId,planId,windowId,f.claimant.userId,now,now),
  db.prepare("INSERT INTO benefit_election_events(id,election_id,version,action,actor_id,reason,status,created_at) VALUES(?,?,1,'elect',?,?,'elected',?)").bind(`benefit-election-event-${electionId}-1`,electionId,f.claimant.userId,'Synthetic employee election',now),
 ]);
 const base={fixture:f,actor:f.owner,targetId:planId,version:2,table:"benefit_plans",versionColumn:"version",bindingType:"record_document"};
 if(tuple.targetType==="benefit_plan")return base;
 if(tuple.targetType==="benefit_dependent")return {...base,targetId:dependentId,table:"benefit_dependents",version:1};
 return {...base,targetId:electionId,table:"benefit_elections",version:1};
}
async function refundFixture(f:Fixture,tuple:AttachmentOwnerTuple):Promise<AttachmentOwnerFixture>{
 const invoice=await payableFixture(f),warehouse=key(),order=key(),fulfillment=key(),returned=key(),obligation=key();
 // Retained Commerce handoff fixture: the Commerce lane independently proves
 // physical returns. This test exercises the real Finance cash confirmation.
 await db.batch([
  db.prepare("INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES(?,?,?,?, 'Synthetic refund intake warehouse')").bind(warehouse,f.company,f.branch,warehouse),
  db.prepare("INSERT INTO commerce_orders(id,company_id,branch_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,state,subtotal_minor,tax_minor,created_by,created_at,updated_at) VALUES(?,?,?,'purchase',?,?,?,'THB','2026-09-01','2026-09-05','fulfilled',10000,0,?,1,1)").bind(order,f.company,f.branch,order,invoice.partyId,warehouse,f.owner.userId),
  db.prepare("INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at,invoice_id) VALUES(?,?,?,'2026-09-01',?,1,?)").bind(fulfillment,order,fulfillment,f.owner.userId,invoice.id),
  db.prepare("INSERT INTO commerce_returns(id,company_id,branch_id,order_id,fulfillment_id,invoice_id,kind,number,return_date,reason,status,subtotal_minor,total_minor,credited_minor,refund_minor,base_credit_minor,base_credited_minor,base_refund_minor,requested_by,approved_by,created_at,updated_at) VALUES(?,?,?,?,?,?,'supplier_return',?,'2026-09-03',?,'posted',10000,10000,0,10000,10000,0,10000,?,?,1,1)").bind(returned,f.company,f.branch,order,fulfillment,invoice.id,returned,reason,f.owner.userId,f.manager.userId),
  db.prepare("INSERT INTO finance_refund_obligations(id,company_id,branch_id,return_id,invoice_id,party_id,direction,currency,chart_id,balance_account_id,amount_minor,outstanding_minor,base_amount_minor,base_outstanding_minor,created_by,created_at,updated_at) VALUES(?,?,?,?,?,?,'incoming','THB',?,?,10000,10000,10000,10000,?,1,1)").bind(obligation,f.company,f.branch,returned,invoice.id,invoice.partyId,f.chart,f.accounts.payable,f.reviewer.userId),
 ]);
 const base={fixture:f,actor:f.payer,targetId:obligation,version:1,table:"finance_refund_obligations",versionColumn:"version",bindingType:"record_document"};if(tuple.componentKind==="record")return base;
 await approveRefund(f.manager,obligation,{expectedVersion:1,reason,beneficiaryName:"Synthetic supplier",beneficiaryAccount:"FIXTURE-001"},key());const instruction=await prepareRefundInstruction(f.payer,obligation,refundInstructionSchema.parse({expectedVersion:2,amount:"100",plannedDate:"2026-09-05",bankAccount:f.accounts.cash,cashAccountId:f.accounts.cash}),key());await exportRefundInstructions(f.payer,{instructions:[{id:String(instruction.id),expectedVersion:1}]},key());const ownerVersion=Number(await db.prepare("SELECT version FROM finance_refund_obligations WHERE id=?").bind(obligation).first("version")),bank=await bankFixture(f,"100");
 return {...base,version:ownerVersion,componentRef:`refund-instruction:${instruction.id}`,bindingType:"finance_refund_confirmation",bindAction:(setId,command)=>confirmRefundInstruction(f.payer,String(instruction.id),refundConfirmationSchema.parse({expectedVersion:2,bankTransactionId:bank.transactionId,bankVersion:1,periodId:f.period,bankReference:"FIXTURE-001",evidence:reason,attachmentSetIds:[setId]}),command)};
}
