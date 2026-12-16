import 'server-only';
import {nativeFinanceLock} from './native-finance-lock';
import {nativeFinanceReadAll,nativeFinanceReadFirst} from './native-finance-read';
import {createHash,randomUUID} from 'node:crypto';
import {hasPermission} from '@erpx/platform-contracts/permissions';
import {currencyScale,decimalUnits} from '@erpx/platform-contracts/company-money';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {requirePermission} from '@erpx/identity-access-server/public/iam-permissions';
import {effectiveWorkModules} from '@erpx/identity-access-server/public/rules/work-modules';
import {lockQueuedCommandAuthority,requireQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {loadIamAuthority} from '@erpx/identity-access-server/public/iam-store';
import {lockPackageSettlementSources} from '@erpx/commercial-server/public/package-locks';
import {companyPurchaseReadLocks,checkPurchasedCapability,readPurchasedAccesses,primePurchaseBoundary,runPurchaseBoundary,purchaseCommandFailure} from '@erpx/commercial-server/public/purchase-boundary-client';
import {lockScheduledFeatureSources} from '@erpx/pms-server/public/scheduled-feature-source-locks';
import { assertProductionModuleEnabled } from "@erpx/pms-server/public/feature-availability";
import {expensePostingPrerequisiteSourceLocks,expensePostingPrerequisiteSources} from '@erpx/commerce-server/public/expense-posting-prerequisite-sources';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {isTransactionalSqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {holdingResources} from '../../../../../platform/runtime/server/src/public/runtime';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {replayCommand} from '@erpx/workflow-server/public/commands';
import {executeWithNativeEffects} from "@erpx/workflow-server/public/native-workflow-evidence";
import {financialConstraintError} from '@erpx/workflow-server/public/command-guards';
import {flushFinanceDeferredEffects} from '@erpx/finance-server/adapters/finance-transactions';
import {commercePostingFinanceReferences} from '@erpx/finance-server/adapters/commerce-posting-setup';
import {requireFinanceMoneyScale} from '@erpx/finance-server/adapters/finance-money-policy';
import {expensePostingPrerequisiteConfirmationSchema,expensePostingPrerequisiteNativeStatusSchema,type ExpensePostingPrerequisitesView,type ExpensePostingPrerequisiteConfirmationResult} from '@erpx/finance-server/domain/expense-posting-prerequisites';
import {expensePostingPrerequisitesPresentationAllowed} from '@erpx/finance-server/domain/expense-posting-prerequisites-entry';
import { clearWorkflowCommandAssertions } from "@erpx/workflow-server/public/command-assertion-effects";

type Kind='chart'|'account'|'period'|'rate';
const operations={chart:'finance.chart.create',account:'finance.account.create',period:'finance.period.create',rate:'money.rate.confirm'} as const;
const writerLocks={chart:'finance_lock_writer_chart_sre',account:'finance_lock_writer_account_sre',period:'finance_lock_writer_period_sre',rate:'finance_lock_writer_rate_sre'} as const;
const capabilities=['people.directory','people.expenses'] as const;
type Request={expectedVersion:0;contextKey:string;input:unknown};
type Native={id:string;source:string};
type Period=Native&{name:string;start_date:string;end_date:string;state:string;version:number};
type Rate=Native&{currency:string;effective_date:string;currency_per_usd:string;confirmed_at:number};
async function owner(actor:WorkContext){const write=(await holdingResources(actor.holdingId)).write;if(!isTransactionalSqlDatabase(write))throw new ApiError(503,'TRANSACTION_REQUIRED','Expense prerequisites require their owned Holding transaction.');return write;}
async function authority(database:SqlDatabase,actor:WorkContext,permission:'finance.write'|'finance.approve'){
 requirePermission(actor,permission);if(permission==='finance.write')requirePermission(actor,'finance.read');
 if(actor.scope.kind!=='holding'||actor.branchId||actor.departmentId)throw new ApiError(403,'COMPANY_FINANCE_REQUIRED','Use a current Company Finance assignment for Expense prerequisites.');
 const current=await requireQueuedCommandAuthority(database,actor,permission);
 if(current.scope.kind!=='holding'||current.branchId||current.departmentId||current.companyId!==actor.companyId)throw new ApiError(403,'COMPANY_FINANCE_REQUIRED','Use the original Company Finance assignment.');
 if(permission==='finance.write')requirePermission(current,'finance.read');
 for(const feature of ['people_payroll','finance'])await assertProductionModuleEnabled(database,actor.companyId,feature);return current;
}
async function leases(database:SqlDatabase,companyId:string,kind?:Kind,confirmation=false){
 const purchase=companyPurchaseReadLocks(database,companyId);
 if(kind||confirmation){await lockPackageSettlementSources(database);await database.batch(await nativeFinanceLock('finance_lock_command_receipts_sre', [], database));if(kind)await database.batch(await nativeFinanceLock(writerLocks[kind], [], database));}else await database.batch([purchase[0]]);
 await executeWithNativeEffects(database,expensePostingPrerequisiteSourceLocks(database),{db:database,companyId});
 await database.batch(await nativeFinanceLock('finance_lock_charts_settings_share', [], database));
 await lockQueuedCommandAuthority(database);await lockScheduledFeatureSources(database);if(kind)await database.batch(purchase.slice(1));
}
async function references(database:SqlDatabase,actor:WorkContext){
 const [finance,periods,rates,money,expense]=await Promise.all([
  commercePostingFinanceReferences(database,actor),
  (await nativeFinanceReadAll<Period>('finance_rd_posting_prereq_periods',[actor.companyId],database)),
  (await nativeFinanceReadAll<Rate>('finance_rd_posting_prereq_fx_rates',[actor.companyId],database)),
  (await nativeFinanceReadAll<{kind:string;source:string}>('finance_rd_posting_prereq_money_image',[actor.companyId,actor.companyId],database)),
  expensePostingPrerequisiteSources(database,actor),
 ]);
 return {chart:finance.charts,account:finance.accounts,period:periods.results,rate:rates.results,money:money.results,expense};
}
type References=Awaited<ReturnType<typeof references>>;
const image=(rows:References)=>JSON.stringify([rows.chart,rows.account,rows.period,rows.rate,rows.money,rows.expense]);
const stamp=(actor:WorkContext)=>JSON.stringify([actor.holdingId,actor.companyId,actor.branchId,actor.departmentId,actor.userId,actor.assignmentId,actor.role,actor.authority??null,actor.iam]);
const contextKey=(actor:WorkContext,rows:References)=>createHash('sha256').update(JSON.stringify(['expense-posting-prerequisites',stamp(actor),image(rows)])).digest('hex');
const changed=()=>new ApiError(409,'EXPENSE_POSTING_SOURCE_CHANGED','The original Expense mapping, economic history, approved defaults, Finance reference or money source changed.');
const empty=(companyId:string,unavailableReason:ExpensePostingPrerequisitesView['unavailableReason']):ExpensePostingPrerequisitesView=>({companyId,available:false,configured:null,contextKey:null,defaultCurrency:null,currencies:[],canCreateChart:false,canCreateAccount:false,canCreatePeriod:false,canConfirmRate:false,charts:[],accounts:[],periods:[],rates:[],unavailableReason});
function defaultCurrency(rows:References){const row=rows.money.find(row=>row.kind==='settings');return row?String((JSON.parse(row.source) as {default_currency:string}).default_currency):'USD';}
function currencies(rows:References){
 const candidates=[defaultCurrency(rows),rows.expense.currency,...rows.chart.filter(row=>row.status==='active').map(row=>row.base_currency),...rows.account.filter(row=>row.status==='active').map(row=>row.currency)].filter((value):value is string=>typeof value==='string');
 return [...new Set(candidates)].filter(code=>{const raw=rows.money.find(row=>row.kind===`scale:${code}`),configured=raw?Number((JSON.parse(raw.source) as {scale:number}).scale):undefined;try{return currencyScale(code,configured)===2;}catch{return false;}}).sort();
}
function writable(rows:References){return rows.expense.configured?rows.expense.mappingValid:!rows.expense.history&&!rows.expense.defaultsRequired;}
export async function expensePostingPrerequisites(actor:WorkContext):Promise<ExpensePostingPrerequisitesView>{
 const permission=hasPermission(actor,'finance.write')?'finance.write':'finance.approve';
 if(actor.scope.kind!=='holding'||actor.branchId||actor.departmentId||!hasPermission(actor,'finance.read')||!hasPermission(actor,permission))return empty(actor.companyId,'authority-required');
 return (await owner(actor)).transaction(async database=>{
  await leases(database,actor.companyId);const current=await authority(database,actor,permission);requirePermission(current,'finance.read');
  const access=await readPurchasedAccesses(database,'enforced',actor.companyId,capabilities);if(!capabilities.every(capability=>access[capability].history))return empty(actor.companyId,'purchase-required');
  const rows=await references(database,actor),canWrite=hasPermission(current,'finance.write')&&hasPermission(current,'finance.read'),active=capabilities.every(capability=>access[capability].newWork),source=rows.expense,canWork=active&&writable(rows),choices=rows.chart.filter(row=>row.status==='active'&&(!source.chartId||row.id===source.chartId));
  const final=await authority(database,actor,permission);requirePermission(final,'finance.read');if(stamp(current)!==stamp(final))throw new ApiError(403,'QUEUED_AUTHORITY_CHANGED','The selected Company Finance authority changed.');
  if(image(rows)!==image(await references(database,actor)))throw changed();for(const capability of capabilities)await checkPurchasedCapability(database,'enforced',{companyId:actor.companyId,capability,purpose:'history'});
  return {...empty(actor.companyId,null),available:true,configured:source.configured,contextKey:contextKey(current,rows),defaultCurrency:defaultCurrency(rows),currencies:currencies(rows),canCreateChart:canWork&&canWrite&&!source.configured&&!source.chartId,canCreateAccount:canWork&&canWrite,canCreatePeriod:canWork&&canWrite,canConfirmRate:canWork&&hasPermission(current,'finance.approve')&&currencies(rows).some(code=>code!=='USD'),
   charts:choices.map(row=>({id:row.id,name:row.name,baseCurrency:row.base_currency})),accounts:rows.account.filter(row=>row.status==='active'&&typeof row.currency==='string'&&choices.some(chart=>chart.id===row.chart_id)&&['asset','liability','revenue','expense'].includes(row.category)).map(row=>({id:row.id,chartId:row.chart_id,code:row.code,name:row.name,category:row.category,currency:row.currency,controlKind:row.control_kind})),
   periods:rows.period.filter(row=>row.state==='open').map(row=>({id:row.id,name:row.name,startDate:String(row.start_date).slice(0,10),endDate:String(row.end_date).slice(0,10),state:row.state,version:Number(row.version)})),rates:rows.rate.filter(row=>currencies(rows).includes(row.currency)).map(row=>({id:row.id,currency:row.currency,effectiveDate:String(row.effective_date).slice(0,10),currencyPerUsd:row.currency_per_usd.includes(".")?row.currency_per_usd.replace(/0+$/,'').replace(/\.$/,''):row.currency_per_usd,confirmedAt:Number(row.confirmed_at)})),
   unavailableReason:source.configured&&!source.mappingValid?'invalid-existing-mapping':!source.configured&&source.history?'history-requires-review':!source.configured&&source.defaultsRequired?'sales-defaults-required':null};
 });
}
async function validateFresh(database:SqlDatabase,actor:WorkContext,rows:References,kind:Kind,request:Request){
 if(!writable(rows))throw new ApiError(409,'EXPENSE_POSTING_HISTORY_REQUIRES_REVIEW','Retain the existing mapping and reconcile its original economic source before creating new prerequisites.');
 if(!request.input||typeof request.input!=='object')throw new ApiError(422,'VALIDATION_FAILED','Use the original typed Finance input.');const input=request.input as Record<string,unknown>;
 if(kind==='chart'){
  if(rows.expense.configured||rows.expense.chartId)throw new ApiError(409,'COMMERCE_POSTING_ALREADY_CONFIGURED','Retain the actual Company or independently approved Sales chart.');
  await requireFinanceMoneyScale(database,actor.companyId,String(input.baseCurrency));
 }
 if(kind==='account'){
  const chart=rows.chart.find(row=>row.id===input.chartId&&row.status==='active'&&(!rows.expense.chartId||row.id===rows.expense.chartId));
  if(!chart||input.parentId&&!rows.account.some(row=>row.id===input.parentId&&row.chart_id===chart.id))throw new ApiError(422,'EXPENSE_POSTING_ACCOUNT_INVALID','Use the actual Company chart and same-chart parent.');
  await requireFinanceMoneyScale(database,actor.companyId,String(input.currency??chart.base_currency));
  if(rows.expense.configured&&![chart.base_currency,rows.expense.currency].includes(String(input.currency??chart.base_currency)))throw new ApiError(422,'EXPENSE_POSTING_ACCOUNT_INVALID','Retain the original mapped document or functional currency.');
 }
 if(kind==='rate'&&!currencies(rows).includes(String(input.currency)))throw new ApiError(422,'EXPENSE_POSTING_CURRENCY_INVALID','Confirm only a current Company Expense, chart or account currency.');
}
function unchangedBeforeCreation(before:References,after:References,kind:Kind,id:string){return (Object.keys(operations) as Kind[]).every(key=>JSON.stringify(after[key].filter(row=>key!==kind||row.id!==id))===JSON.stringify(before[key]))&&JSON.stringify(before.money)===JSON.stringify(after.money)&&JSON.stringify(before.expense)===JSON.stringify(after.expense);}
function createdReferenceMatches(rows:References,kind:Kind,id:string,actor:WorkContext,input:unknown){
 const row=rows[kind].find(item=>item.id===id);if(!row||!input||typeof input!=='object')return false;
 const source=JSON.parse(row.source) as Record<string,unknown>,value=input as Record<string,unknown>;if(source.company_id!==actor.companyId)return false;
 if(kind==='chart')return source.created_by===actor.userId&&source.name===value.name&&source.base_currency===value.baseCurrency&&source.accounting_basis===value.accountingBasis&&source.status==='active'&&source.version===1;
 if(kind==='account'){const chart=rows.chart.find(item=>item.id===value.chartId);return !!chart&&source.chart_id===value.chartId&&source.code===value.code&&source.name===value.name&&source.category===value.category&&source.parent_id===(value.parentId??null)&&source.currency===(value.currency??chart.base_currency)&&source.control_kind===value.controlKind&&Number(source.is_control)===(value.isControl||value.controlKind!=='none'?1:0)&&source.status==='active'&&source.version===1;}
 if(kind==='period')return source.name===value.name&&source.start_date===value.startDate&&source.end_date===value.endDate&&source.state==='open'&&source.close_version===0;
 const rate=rows.rate.find(item=>item.id===id);return !!rate&&source.confirmed_by===actor.userId&&source.currency===value.currency&&source.effective_date===value.effectiveDate&&source.note===value.note&&decimalUnits(rate.currency_per_usd,18)===decimalUnits(String(value.currencyPerUsd),18);
}

/** Fixed same-owner composition only. No public caller supplies a transaction,
 * callback, capability, authority or operation. Original Finance creates all rows. */
export async function withExpensePostingPrerequisiteCommand<Result extends {id:string}>(actor:WorkContext,kind:Kind,request:Request,key:string,run:(database:SqlDatabase)=>Promise<Result>):Promise<Result>{
 const operation=operations[kind],permission=kind==='rate'?'finance.approve':'finance.write';
 try{return await (await owner(actor)).transaction(async database=>{
  await leases(database,actor.companyId,kind);const current=await authority(database,actor,permission),receipt=await nativeFinanceReadFirst<{image:string;record_id:string}>('finance_rd_posting_receipt_image',[key,operation,actor.userId,actor.companyId],database),purpose=receipt?'history' as const:'new-work' as const,guard=`expense-posting-prerequisite:${randomUUID()}`;
  for(const capability of capabilities)await checkPurchasedCapability(database,'enforced',{companyId:actor.companyId,capability,purpose});const before=await references(database,actor);
  const boundaries=await Promise.all(capabilities.map(async (capability,index)=>({key:`${guard}:${index}`,boundary:(await primePurchaseBoundary(database,'enforced',`${guard}:${index}`,{companyId:actor.companyId,capability,purpose}))!})));await runPurchaseBoundary(database,boundaries.flatMap(item=>item.boundary.before));
  let result:Result;
  if(receipt){const replay=await replayCommand<Result>(database,actor,key,operation,receipt.record_id,request);if(!replay)throw new ApiError(409,'IDEMPOTENCY_CONFLICT','The original Expense prerequisite receipt is unavailable.');if(replay.id!==receipt.record_id||!before[kind].some(row=>row.id===receipt.record_id))throw changed();result=replay;}
  else{if(request.contextKey!==contextKey(current,before))throw new ApiError(409,'EXPENSE_POSTING_CONTEXT_CHANGED','Refresh the current Company Expense and Finance prerequisites.');await validateFresh(database,actor,before,kind,request);result=await run(database);}
  const created=await references(database,actor);if(receipt?image(created)!==image(before):!createdReferenceMatches(created,kind,result.id,actor,request.input)||!unchangedBeforeCreation(before,created,kind,result.id))throw changed();
  const expectedReceipt=await nativeFinanceReadFirst<string>('finance_rd_finance_receipt_image',[key],database);if(!expectedReceipt||receipt&&receipt.image!==expectedReceipt)throw changed();
  await runPurchaseBoundary(database,boundaries.flatMap(item=>[...item.boundary.after,clearWorkflowCommandAssertions(database,item.key)]));await flushFinanceDeferredEffects(database);
  if(image(created)!==image(await references(database,actor))||expectedReceipt!==await nativeFinanceReadFirst<string>('finance_rd_finance_receipt_image',[key],database))throw changed();
  const final=await authority(database,actor,permission);if(stamp(current)!==stamp(final))throw new ApiError(403,'QUEUED_AUTHORITY_CHANGED','The original Company Finance authority changed.');for(const capability of capabilities)await checkPurchasedCapability(database,'enforced',{companyId:actor.companyId,capability,purpose});return result;
 });}catch(error){throw purchaseCommandFailure(error)??financialConstraintError(error)??error;}
}

/** Original receipt validation can write transient Work assertions. Serialize
 * that exact operation before leased read observations, flush, then only read. */
export async function expensePostingPrerequisiteConfirmation(actor:WorkContext,raw:unknown,key:string):Promise<ExpensePostingPrerequisiteConfirmationResult>{
 const input=expensePostingPrerequisiteConfirmationSchema.parse(raw),kind=input.kind,permission=kind==='rate'?'finance.approve':'finance.write',operation=operations[kind];
 if(!/^[a-zA-Z0-9:_.-]{8,180}$/.test(key))throw new ApiError(422,'COMMAND_KEY_REQUIRED','Use the original Idempotency-Key.');
 try{return await (await owner(actor)).transaction(async database=>{
  await leases(database,actor.companyId,undefined,true);const current=await authority(database,actor,permission);for(const capability of capabilities)await checkPurchasedCapability(database,'enforced',{companyId:actor.companyId,capability,purpose:'history'});
  const before=await references(database,actor),receipt=await nativeFinanceReadFirst<{record_id:string;image:string}>('finance_rd_command_receipt_record_image',[key,operation,actor.userId,actor.companyId],database);
  if(!receipt)throw new ApiError(404,'EXPENSE_POSTING_CONFIRMATION_NOT_FOUND','The original Expense prerequisite receipt is unavailable.');
  const original=await replayCommand<{id:string}>(database,actor,key,operation,receipt.record_id,input.request),native=before[kind].find(row=>row.id===receipt.record_id);if(!original||original.id!==receipt.record_id||!native)throw changed();
  const source=JSON.parse(native.source) as Record<string,unknown>,state=expensePostingPrerequisiteNativeStatusSchema.safeParse(kind==='rate'?'confirmed':kind==='period'?source.state:source.status),allowed:Record<Kind,readonly string[]>={chart:['draft','active','archived'],account:['active','inactive'],period:['open','closing','closed'],rate:['confirmed']};if(!state.success||!allowed[kind].includes(state.data))throw changed();
  let version:number|null=null;if(kind!=='rate'){const value=kind==='period'?source.close_version:source.version;if(typeof value!=='number'||!Number.isSafeInteger(value)||value<(kind==='period'?0:1))throw changed();version=value;}
  await flushFinanceDeferredEffects(database);if(image(before)!==image(await references(database,actor))||receipt.image!==await nativeFinanceReadFirst<string>('finance_rd_finance_receipt_image',[key],database))throw changed();
  const final=await authority(database,actor,permission);if(stamp(current)!==stamp(final))throw new ApiError(403,'QUEUED_AUTHORITY_CHANGED','The original Company Finance authority changed.');for(const capability of capabilities)await checkPurchasedCapability(database,'enforced',{companyId:actor.companyId,capability,purpose:'history'});
  return {kind,commandId:key,companyId:actor.companyId,id:receipt.record_id,status:state.data,version};
 });}catch(error){throw purchaseCommandFailure(error)??financialConstraintError(error)??error;}
}

type ExpensePostingPrerequisitesProductScope={companyId:string;branchId:string|null;departmentId:string|null;userId:string;assignmentId:string;assignmentVersion:number;role:string;sessionId:string;beta?:boolean};
/** Exact setup entry retains current native Finance read plus write or approve. */
export async function expensePostingPrerequisitesProductEntry(database:SqlDatabase,scope:ExpensePostingPrerequisitesProductScope){
 if(scope.beta||scope.branchId||scope.departmentId||!scope.sessionId||!Number.isSafeInteger(scope.assignmentVersion)||scope.assignmentVersion<1)return null;
 let iam:Awaited<ReturnType<typeof loadIamAuthority>>;try{iam=await loadIamAuthority(database,scope.companyId,scope.userId,scope.role,scope.sessionId);}catch(error){if(error instanceof ApiError&&[401,403].includes(error.status))return null;throw error;}
 const access=await readPurchasedAccesses(database,'enforced',scope.companyId,capabilities);if(!capabilities.every(capability=>access[capability].history))return null;
 const values=[scope.companyId,scope.assignmentId,scope.userId,scope.role,scope.assignmentVersion,scope.assignmentId,scope.userId,scope.role,scope.sessionId];
 const row=await nativeFinanceReadFirst<{id:string;modules_json:string|string[]}>('finance_rd_expense_posting_prerequisites_product_entry',values,database);
if(!row)return null;
 const assigned=typeof row.modules_json==='string'?JSON.parse(row.modules_json) as string[]:row.modules_json,modules=effectiveWorkModules(scope.role,assigned,iam.permissions,!!scope.beta);
 if(!expensePostingPrerequisitesPresentationAllowed({scopeKind:'holding',beta:!!scope.beta,modules,permissions:iam.permissions}))return null;
 let finalIam:typeof iam;try{finalIam=await loadIamAuthority(database,scope.companyId,scope.userId,scope.role,scope.sessionId);}catch(error){if(error instanceof ApiError&&[401,403].includes(error.status))return null;throw error;}
 const finalAccess=await readPurchasedAccesses(database,'enforced',scope.companyId,capabilities);
 if(JSON.stringify([iam.identityVersion,iam.roleRevision,iam.hrAppointmentVersion,iam.emergencyUntil])!==JSON.stringify([finalIam.identityVersion,finalIam.roleRevision,finalIam.hrAppointmentVersion,finalIam.emergencyUntil])||!capabilities.every(capability=>finalAccess[capability].history&&finalAccess[capability].revision===access[capability].revision))return null;
 const finalRow=await nativeFinanceReadFirst<{id:string;modules_json:string|string[]}>('finance_rd_expense_posting_prerequisites_product_entry',values,database);if(!finalRow||JSON.stringify(finalRow.modules_json)!==JSON.stringify(row.modules_json))return null;
 return {revision:createHash('sha256').update(JSON.stringify([scope,modules,iam.identityVersion,iam.roleRevision,iam.hrAppointmentVersion,capabilities.map(capability=>access[capability].revision)])).digest('hex'),purchasePurpose:'history' as const};
}

