import {nativeFinanceReadAll,nativeFinanceReadFirst,nativeFinanceReadScalarFirst} from './native-finance-read';
import {executeWithNativeEffects} from "@erpx/workflow-server/public/native-workflow-evidence";
import 'server-only';
import {nativeFinanceLock} from './native-finance-lock';
import {isDeepStrictEqual} from 'node:util';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {requirePermission} from '@erpx/identity-access-server/public/iam-permissions';
import {lockQueuedCommandAuthority,requireQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {holdingResources} from '../../../../../platform/runtime/server/src/public/runtime';
import {isTransactionalSqlDatabase,type SqlDatabase,type SqlStatement} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {lockPackageSettlementSources} from '@erpx/commercial-server/public/package-locks';
import {readPurchasedAccesses, checkPurchasedCapability, purchaseCommandFailure} from '@erpx/commercial-server/public/purchase-command-boundary';
import {financePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import {commerceFinanceRecordSources} from '@erpx/commerce-server/public/finance-record-sources';
import {financialConstraintError} from '@erpx/workflow-server/public/command-guards';
import {replayCommand} from '@erpx/workflow-server/public/commands';
import {supplierPaymentOriginalSources} from '@erpx/finance-server/adapters/supplier-payment-correction-sources';
import {financeSourceDocumentReadLeases} from '@erpx/finance-server/adapters/document-purchases';
import {snapshotMoney,snapshotMoneyReversal} from '@erpx/finance-server/adapters/company-money';
import {requireFinanceMoneyScale} from '@erpx/finance-server/adapters/finance-money-policy';
import {flushFinanceDeferredEffects} from '@erpx/finance-server/adapters/finance-transactions';
type Row=Record<string,unknown>;
type ReverseInput={expectedVersion:number;periodId:string;entryDate:string;reason:string};
type Command={paymentId:string;key:string;input:ReverseInput};
type Money=Row&{source_type:string;source_id:string;amount_kind:string;currency:string;currency_scale:number;amount_units:string;usd_units:string;fx_rate_id:string|null;used_latest_fallback:boolean};
type Image={batch:Row|null;instructions:Row[];invoice:Row|null;payment:Row|null;bank:Row|null;statement:Row|null;journals:Row[];lines:Row[];events:Row[];books:Row[];allocations:Row[];reversals:Row[];money:Money[];sourceReceipts:Row[];receipt:Row|null;purchaseOwned:boolean;native:boolean};
type Plan={at:number;paymentId:string;journalId:string;money:Partial<Money>};
type Unit={actorImage:string;command:Command;before:Image;plan?:Plan};
const units=new WeakMap<SqlDatabase,Unit>();
const parse=(row:{source:string})=>JSON.parse(row.source) as Row;
const changed=()=>new ApiError(409,'SUPPLIER_MONEY_SOURCE_CHANGED','The original Supplier instruction, bank, accounting source or immutable Money evidence changed.');
function equal(a:unknown,b:unknown){if(!isDeepStrictEqual(a,b))throw changed();}
function matches(row:Row|undefined|null,fields:Row){if(!row||Object.entries(fields).some(([key,value])=>!isDeepStrictEqual(row[key],value)))throw changed();}
function requireReceiptCompany(receipt:Row|null,companyId:string){
 if(!receipt||typeof receipt.authority_json!=='string')throw changed();
 let authority:unknown;try{authority=JSON.parse(receipt.authority_json);}catch{throw changed();}
 if(!authority||typeof authority!=='object'||Array.isArray(authority)||!('companyId' in authority)||authority.companyId!==companyId)throw changed();
}
async function nativeRows(database:SqlDatabase,kind:string,args:(string|number|null)[]=[]){return (await nativeFinanceReadAll<{source:string}>(kind,args,database)).results.map(parse);}
async function nativeOne(database:SqlDatabase,kind:string,args:(string|number|null)[]=[]){const row=await nativeFinanceReadFirst<{source:string}>(kind,args,database);return row?parse(row):null;}
async function authority(database:SqlDatabase,actor:WorkContext){
 try{
  const current=await requireQueuedCommandAuthority(database,actor,'finance.write');
  requirePermission(current,'finance.read');requirePermission(current,'finance.approve');
  return current;
 }catch(error){if(error instanceof ApiError&&error.code==='QUEUED_AUTHORITY_CHANGED')throw new ApiError(403,'FINANCE_ACCESS_CHANGED','The original Finance assignment or Work context changed.');throw error;}
}
async function references(database:SqlDatabase,companyId:string){
 // Keep exact NUMERIC text: parsing a 38-digit quote into a JS number would
 // lose low-order decimal changes in the final source comparison.
 const kinds=['finance_rd_supplier_money_ref_company_money_settings','finance_rd_supplier_money_ref_company_currency_scales','finance_rd_supplier_money_ref_company_fx_rates','finance_rd_supplier_money_ref_finance_charts','finance_rd_supplier_money_ref_finance_accounts','finance_rd_supplier_money_ref_finance_periods','finance_rd_supplier_money_ref_finance_book_rules','finance_rd_supplier_money_ref_book_account_mappings'];
 return Promise.all(kinds.map(async kind=>(await nativeFinanceReadAll<{source:string}>(kind,[companyId],database)).results.map(row=>row.source)));
}
async function image(database:SqlDatabase,actor:WorkContext,command:Command):Promise<Image>{
 const instruction=await nativeOne(database,'finance_rd_supplier_instruction_payment',[command.paymentId,actor.companyId]);
 const batchId=typeof instruction?.batch_id==='string'?instruction.batch_id:'',invoiceId=typeof instruction?.invoice_id==='string'?instruction.invoice_id:'',paymentId=command.paymentId,bankId=typeof instruction?.bank_transaction_id==='string'?instruction.bank_transaction_id:'';
 const [batch,instructions,invoice,payment,bank]=await Promise.all([
  nativeOne(database,'finance_rd_supplier_money_source_batch',[batchId,actor.companyId]),
  nativeRows(database,'finance_rd_supplier_instruction_batch',[batchId]),
  nativeOne(database,'finance_rd_supplier_money_source_invoice',[invoiceId,actor.companyId]),
  nativeOne(database,'finance_rd_supplier_money_source_payment',[paymentId,actor.companyId]),
  nativeOne(database,'finance_rd_supplier_money_source_bank',[bankId,actor.companyId]),
 ]);
 const journalIds=[...new Set([invoice?.journal_id,payment?.journal_id,`payment-reversal-${command.key}`].filter((id):id is string=>typeof id==='string'))],recordIds=[...new Set([batchId,invoiceId,paymentId,...instructions.map(row=>String(row.id))])],journalIdList=journalIds.join(','),recordIdList=recordIds.join(','),journalArgs=[actor.companyId,journalIdList,journalIdList];
 const [statement,journals,lines,events,books,allocations,reversals,money,sourceReceipts,receipt,purchaseOwned,native]=await Promise.all([
  nativeOne(database,'finance_rd_supplier_money_source_statement',[typeof bank?.statement_id==='string'?bank.statement_id:'',actor.companyId]),
  nativeRows(database,'finance_rd_supplier_money_journals',journalArgs),
  nativeRows(database,'finance_rd_supplier_money_journal_lines',journalArgs),
  nativeRows(database,'finance_rd_supplier_money_events',journalArgs),
  nativeRows(database,'finance_rd_supplier_money_books',[actor.companyId,journalIdList]),
  nativeRows(database,'finance_rd_payment_allocations',[actor.companyId,paymentId]),
  nativeRows(database,'finance_rd_payment_reversals',[paymentId]),
  nativeRows(database,'finance_rd_supplier_money_snapshots',[actor.companyId,typeof instruction?.id==='string'?instruction.id:'',paymentId,`payment-reversal-${command.key}`]),
  nativeRows(database,'finance_rd_supplier_money_receipts',[command.key,recordIdList,actor.companyId]),
  nativeOne(database,'finance_rd_supplier_money_receipt',[command.key]),
  nativeFinanceReadScalarFirst<boolean>('finance_rd_supplier_purchase_owned',[batchId,batchId,actor.companyId],database,'owned'),
  nativeFinanceReadScalarFirst<boolean>('finance_rd_supplier_payment_native',[paymentId,actor.companyId],database,'native'),
 ]);
 return {batch,instructions,invoice,payment,bank,statement,journals,lines,events,books,allocations,reversals,money:money as Money[],sourceReceipts,receipt,purchaseOwned:!!purchaseOwned,native:!!native};
}
function unitFor(database:SqlDatabase,actor:WorkContext,key:string){
 const unit=units.get(database);if(!unit||unit.actorImage!==JSON.stringify(actor)||unit.command.key!==key)throw new ApiError(503,'SUPPLIER_MONEY_TRANSACTION_REQUIRED','Use the original complete Supplier reversal transaction.');return unit;
}
/** Only an actual independently confirmed native Supplier source can enter.
 * Captured sources keep their exact quote; an uncaptured historical source
 * receives Money ONLY for the genuinely new reversal, at its own business date. */
export async function prepareSupplierReversalMoney(database:SqlDatabase,actor:WorkContext,facts:{key:string;paymentId:string;journalId:string;amount:number;currency:string;entryDate:string;at:number}):Promise<SqlStatement|null>{
 if(!units.has(database))return null;
 const unit=unitFor(database,actor,facts.key),command=unit.command;if(command.paymentId!==facts.paymentId||facts.journalId!==`payment-reversal-${facts.key}`||facts.entryDate!==command.input.entryDate)throw changed();
 const before=unit.before,item=before.instructions.find(row=>row.payment_id===facts.paymentId);if(!item||!before.native)throw changed();matches(before.payment,{id:facts.paymentId,currency:facts.currency,amount_minor:facts.amount});
 const captured=before.money.find(row=>row.source_type==='finance_supplier_instruction'&&row.source_id===item.id&&row.amount_kind==='settled')??before.money.find(row=>row.source_type==='finance_payment'&&row.source_id===facts.paymentId&&row.amount_kind==='settled');
 const identity={sourceType:'finance_payment_reversal',sourceId:facts.journalId,amountKind:'gross',transactionDate:facts.entryDate};
 let statement:SqlStatement,money:Partial<Money>;
 if(captured){
  matches(captured,{currency:facts.currency,currency_scale:2,amount_units:String(facts.amount),transaction_date:before.payment!.payment_date,original_source_type:null});
  if(BigInt(captured.usd_units)<BigInt(0)||facts.currency==='USD'&&(captured.usd_units!==captured.amount_units||captured.fx_rate_id!==null)||facts.currency!=='USD'&&typeof captured.fx_rate_id!=='string')throw changed();
  const original={sourceType:captured.source_type,sourceId:captured.source_id,amountKind:captured.amount_kind};
  const prepared=await snapshotMoneyReversal(database,actor,{...identity,amountUnits:String(facts.amount),original});statement=prepared.statement;
  money={currency:captured.currency,currency_scale:captured.currency_scale,amount_units:String(-BigInt(captured.amount_units)),usd_units:String(-BigInt(captured.usd_units)),fx_rate_id:captured.fx_rate_id,used_latest_fallback:captured.used_latest_fallback,original_source_type:original.sourceType,original_source_id:original.sourceId,original_amount_kind:original.amountKind};
 }else{
  await requireFinanceMoneyScale(database,actor.companyId,facts.currency);
  const prepared=await snapshotMoney(database,actor,{...identity,currency:facts.currency,currencyScale:2,amountUnits:String(-facts.amount)});statement=prepared.statement;
  money={currency:facts.currency,currency_scale:prepared.currencyScale,amount_units:prepared.amountUnits,usd_units:prepared.usdUnits,fx_rate_id:prepared.rateId,used_latest_fallback:prepared.usedLatestFallback,original_source_type:null,original_source_id:null,original_amount_kind:null};
 }
 unit.plan={at:facts.at,paymentId:facts.paymentId,journalId:facts.journalId,money:{...money,carried_source_type:null,carried_source_id:null,carried_amount_kind:null,carried_allocation_offset_units:null,source_type:identity.sourceType,source_id:identity.sourceId,amount_kind:identity.amountKind,transaction_date:identity.transactionDate}};return statement;
}
function validateExisting(unit:Unit){
 const {command,before}=unit,actor=JSON.parse(unit.actorImage) as WorkContext;
 if(!before.receipt||!before.native||!before.payment)throw changed();
 requireReceiptCompany(before.receipt,actor.companyId);
 matches(before.receipt,{operation:'finance.payment.reverse',actor_id:actor.userId,record_id:command.paymentId});
 const result=JSON.parse(String(before.receipt.result_json)) as Row;
 equal(result,{id:command.paymentId,status:'voided',version:command.input.expectedVersion+1,reversalJournalId:`payment-reversal-${command.key}`});
 matches(before.payment,{status:'voided'});
 const id=String(result.reversalJournalId),reversal=before.reversals.find(row=>row.id===`payment-correction-${command.key}`),original=before.journals.find(row=>row.id===before.payment!.journal_id),journal=before.journals.find(row=>row.id===id);
 matches(reversal,{payment_id:command.paymentId,reversal_journal_id:id,fx_reversal_journal_id:null,reason:command.input.reason,reversed_by:actor.userId});matches(original,{status:'reversed',reversed_by:actor.userId,reversed_at:reversal!.reversed_at});
 matches(journal,{company_id:actor.companyId,chart_id:original!.chart_id,currency:original!.currency,period_id:command.input.periodId,entry_date:command.input.entryDate,source_type:'payment_reversal',source_id:command.paymentId,status:'posted',posted_by:actor.userId});
 const sourceLines=before.lines.filter(row=>row.journal_id===original!.id),lines=before.lines.filter(row=>row.journal_id===id);if(sourceLines.length<2||lines.length!==sourceLines.length)throw changed();
 for(const row of sourceLines)equal({...row,id:`${id}-${row.ordinal}`,journal_id:id,debit_minor:row.credit_minor,credit_minor:row.debit_minor,base_debit_minor:row.base_credit_minor,base_credit_minor:row.base_debit_minor},lines.find(line=>line.ordinal===row.ordinal));
 for(const selected of [original!,journal!]){const event=before.events.find(row=>row.journal_id===selected.id);if(!event)throw changed();equal(JSON.parse(String(event.evidence_json)).lines,before.lines.filter(row=>row.journal_id===selected.id));}
}
function validate(unit:Unit,after:Image,flushed:boolean){
 const before=unit.before,plan=unit.plan,command=unit.command;
 if(!plan){validateExisting(unit);equal(before,after);return;}
 const originalItem=before.instructions.find(row=>row.payment_id===command.paymentId);
 if(!originalItem||!before.batch||!before.invoice||!before.bank||!after.native)throw changed();
 const invoice=before.invoice,at=plan.at;
 equal(before.statement,after.statement);equal(before.sourceReceipts,after.sourceReceipts);equal(before.purchaseOwned,after.purchaseOwned);
 equal(before.instructions,after.instructions);
 equal(before.batch,after.batch);
 const invoiceAmount=Number(originalItem.amount_minor),remaining=Number(invoice.outstanding_minor)+invoiceAmount;
 equal({...invoice,outstanding_minor:remaining,base_outstanding_minor:Number(invoice.base_outstanding_minor)+invoiceAmount,status:remaining===Number(invoice.total_minor)?'posted':'partially_paid',version:Number(invoice.version)+1,updated_at:at},after.invoice);
 equal({...before.bank,match_status:'unmatched',matched_type:null,matched_id:null,version:Number(before.bank.version)+1},after.bank);
 if(!before.payment)throw changed();equal({...before.payment,status:'voided',version:Number(before.payment.version)+1,updated_at:at},after.payment);equal(before.allocations,after.allocations);
 equal(after.reversals,[{id:`payment-correction-${command.key}`,payment_id:plan.paymentId,reversal_journal_id:plan.journalId,fx_reversal_journal_id:null,reason:command.input.reason,reversed_by:JSON.parse(unit.actorImage).userId,reversed_at:at}]);
 for(const row of before.journals){const primary=row.id===before.payment?.journal_id,secondary=before.books.some(book=>book.primary_journal_id===before.payment?.journal_id&&book.secondary_journal_id===row.id),expected=primary||secondary?{...row,status:'reversed',version:Number(row.version)+1,reversed_by:JSON.parse(unit.actorImage).userId,reversed_at:at,updated_at:at}:row,actual=after.journals.find(value=>value.id===row.id);if(!flushed&&secondary&&isDeepStrictEqual(row,actual))continue;equal(expected,actual);}
 for(const row of before.lines)equal(row,after.lines.find(value=>value.id===row.id));for(const row of before.events)equal(row,after.events.find(value=>value.journal_id===row.journal_id));for(const row of before.books)equal(row,after.books.find(value=>value.primary_journal_id===row.primary_journal_id&&value.rule_id===row.rule_id));
 const journal=after.journals.find(row=>row.id===plan.journalId),source=before.journals.find(row=>row.id===invoice.journal_id),actor=JSON.parse(unit.actorImage) as WorkContext;
 matches(journal,{company_id:actor.companyId,chart_id:source?.chart_id,period_id:command.input.periodId,entry_date:command.input.entryDate,currency:before.batch.currency,fx_rate_micros:1000000,memo:command.input.reason,source_type:'payment_reversal',source_id:command.paymentId,status:'posted',created_by:actor.userId,posted_by:actor.userId,version:1});
 const lines=after.lines.filter(row=>row.journal_id===plan.journalId);
 const original=before.lines.filter(row=>row.journal_id===before.payment!.journal_id);if(lines.length!==original.length)throw changed();for(const row of original)equal({...row,id:`${plan.journalId}-${row.ordinal}`,journal_id:plan.journalId,debit_minor:row.credit_minor,credit_minor:row.debit_minor,base_debit_minor:row.base_credit_minor,base_credit_minor:row.base_debit_minor},lines.find(value=>value.ordinal===row.ordinal));
 const money=after.money.filter(row=>row.source_type===plan.money.source_type&&row.source_id===plan.money.source_id&&row.amount_kind===plan.money.amount_kind);if(money.length!==1)throw changed();matches(money[0],plan.money);equal(before.money,after.money.filter(row=>row!==money[0]));
 requireReceiptCompany(after.receipt,actor.companyId);
 matches(after.receipt,{operation:'finance.payment.reverse',actor_id:actor.userId,record_id:command.paymentId});
 equal(JSON.parse(String(after.receipt!.result_json)),{id:command.paymentId,status:'voided',version:command.input.expectedVersion+1,reversalJournalId:plan.journalId});
 matches(journal,{journal_number:`PAY-REV-${command.key}`,posted_at:at,created_at:at,updated_at:at});
 if(flushed){const event=after.events.find(row=>row.journal_id===plan.journalId);matches(event,{company_id:actor.companyId,journal_id:plan.journalId,source_type:journal!.source_type,source_id:journal!.source_id,legacy_snapshot:0});equal(JSON.parse(String(event!.evidence_json)).lines,lines);}
}
async function finalPurchase(database:SqlDatabase,actor:WorkContext,before:Image,current:Image){
 const mode=await financePackageEnforcementMode(),purpose=before.receipt?'history' as const:'settle-existing' as const,access=await readPurchasedAccesses(database,mode,actor.companyId,['finance.banking','finance.inventory-valuation']);
 const capability=access['finance.banking'].codes[purpose]==='GRANTED'?'finance.banking':current.purchaseOwned?'finance.inventory-valuation':'finance.banking';
 await checkPurchasedCapability(database,mode,{companyId:actor.companyId,capability,purpose});
}
async function owned<Result>(actor:WorkContext,command:Command,run:(database:SqlDatabase)=>Promise<Result>):Promise<{handled:true;result:Result}|{handled:false}>{
 const owner=(await holdingResources(actor.holdingId)).write;if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,'SUPPLIER_MONEY_TRANSACTION_REQUIRED','Supplier Money requires its original Holding transaction.');
 try{return await owner.transaction(async database=>{
  await lockPackageSettlementSources(database);
  await database.batch(await nativeFinanceLock('finance_lock_active_work_contexts_excl', [], database));
  // Receipt-first legacy reference writers must finish before any Finance
  // reference/source lease. Selected Work is leased before the receipt fence.
  await database.batch(await nativeFinanceLock('finance_lock_command_receipts_sre', [], database));
  await executeWithNativeEffects(database,await financeSourceDocumentReadLeases(database,actor.companyId,true,'supplier-correction'),{db:database,companyId:actor.companyId});
  await database.batch(await nativeFinanceLock('finance_lock_supplier_batches_sre', [], database));
  await database.batch(await nativeFinanceLock('finance_lock_company_money_settings_share', [], database));
  await lockQueuedCommandAuthority(database);
  const before=await image(database,actor,command);
  if(!before.instructions.some(row=>row.payment_id===command.paymentId))return {handled:false as const};
  if(!before.native)throw changed();
  const current=await authority(database,actor),refs=await references(database,actor.companyId),unit:Unit={actorImage:JSON.stringify(actor),command,before};units.set(database,unit);
  try{
   const result=await run(database),after=await image(database,actor,command);validate(unit,after,false);
   // Validate the original request hash/actor/receipt BEFORE its assertion
   // cleanup can produce deferred work. Final guards below are read-only.
   const replay=await replayCommand(database,actor,command.key,'finance.payment.reverse',command.paymentId,command.input);equal(result,replay);const receipt=await nativeOne(database,'finance_rd_supplier_money_receipt',[command.key]);
   await flushFinanceDeferredEffects(database);
   const final=await image(database,actor,command);validate(unit,final,true);equal(receipt,final.receipt);equal(refs,await references(database,actor.companyId));equal(current,await authority(database,actor));
   await finalPurchase(database,actor,before,final);equal(unit.actorImage,JSON.stringify(actor));equal(final,await image(database,actor,command));
   return {handled:true as const,result};
  }finally{units.delete(database);}
 });}catch(error){throw purchaseCommandFailure(error)??financialConstraintError(error)??error;}
}
/** Rare complete Supplier units serialize Commercial writers across Companies.
 * This is a source-finality fence, not a demonstrated performance guarantee. */
export async function withSupplierReversalMoney<Result>(actor:WorkContext,paymentId:string,input:ReverseInput,key:string,run:(database:SqlDatabase)=>Promise<Result>,fallback:()=>Promise<Result>){const result=await owned(actor,{paymentId,input,key},run);return result.handled?result.result:fallback();}
