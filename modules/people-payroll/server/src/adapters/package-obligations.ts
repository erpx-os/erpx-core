import { PP_LOCK_TABLE_PACKAGE_OBLIGATION, ppLockRows } from './pp-lock-tail-r68-native';
import {finalPayCancellationTerminalSourceReadLocks} from '@erpx/people-payroll-server/adapters/final-pay-cancellation-terminal-sources';
import "server-only";
import {createHash} from "node:crypto";
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import type {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {packageSettlementSource,type PackageSettlementSourceLock} from "@erpx/commercial-server/public/package-settlement-sources";
import {peoplePackageReviewSources as reviews,peoplePackageReviewSourceReadLocks} from "@erpx/identity-access-server/public/people-package-obligation-sources";
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};
const sources=new WeakMap<SqlDatabase,string>();
export async function lockPeoplePackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){
 const {database,companyId}=packageSettlementSource(owner,lock);
 await finalPayCancellationTerminalSourceReadLocks(database);
 await ppLockRows(PP_LOCK_TABLE_PACKAGE_OBLIGATION, [], database, companyId);
 for(const lock of peoplePackageReviewSourceReadLocks(database))await lock.run();sources.set(database,companyId);
}
export function assertPeoplePackageObligationSources(owner:PostgresDatabase,database:SqlDatabase,companyId:string){owner.assertActiveTransaction(database);if(sources.get(database)!==companyId)throw Error("PEOPLE_PACKAGE_OBLIGATION_SOURCE_REQUIRED");}
/** Employment, standing identity, reviewed compensation and past shifts are
 * retained property. Withdrawal counts unfinished source duties, not workers.
 * Future approved absence and recurring accrual remain conservative duties. */
export async function peoplePackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 assertPeoplePackageObligationSources(owner,database,input.companyId);
 if(input.moduleId!=="people_payroll"||!["people","people-workforce"].includes(input.packageId)||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error("PEOPLE_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
 const facts=(await nativePeoplePayrollReadAll<{kind:string;id:string;version:number;state:string;image:unknown;pending:boolean}>('people_payroll_rd_package_obligation_facts',[input.companyId,input.packageId==='people',input.now],database)).results;
 // An ended assignment can still have missed original accrual periods. Read
 // the raw schedule and immutable keys, without rollout or purchase filtering.
 const today=new Date(input.now).toISOString().slice(0,10),due=(await nativePeoplePayrollReadAll<{company_id:string;engagement_id:string;leave_type_id:string;assignment_id:string;policy_version_id:string;grant_kind:string;grant_units:number;accrual_units:number;accrual_period:string|null;carryover_limit:number|null;first_day:string;last_day:string}>('people_payroll_rd_package_obligation_due',[today,today,today,today,input.companyId,today],database)).results,
 ledger=(await nativePeoplePayrollReadAll<{id:string;engagement_id:string;leave_type_id:string;kind:string;units:number;effective_date:string;entitlement_year:number;command_key:string}>('people_payroll_rd_package_obligation_ledger',[input.companyId],database)).results;
 for(const item of due){
  if(item.first_day>item.last_day)continue;
  const expected=(kind:string,units:number,date:string)=>{if(!units)return;const key=`leave:${item.grant_kind==='period'?item.assignment_id:item.engagement_id}:${kind}:${kind==='grant'||kind==='carryover'?date.slice(0,4):date}`,actual=ledger.find(row=>row.command_key===key&&row.kind===kind&&row.leave_type_id===item.leave_type_id),pending=!actual||actual.engagement_id!==item.engagement_id||actual.effective_date!==date||actual.entitlement_year!==Number(date.slice(0,4));facts.push({kind:'leave-accrual-due',id:`${key}:${item.leave_type_id}`,version:1,state:actual?'issued':'due',image:{source:item,key,kind,units,date,actual},pending});};
  if(item.grant_kind==='period')expected('grant',item.grant_units,item.first_day);
  for(let year=Number(item.first_day.slice(0,4));year<=Number(item.last_day.slice(0,4));year++){
   const yearStart=`${year}-01-01`,first=yearStart<item.first_day?item.first_day:yearStart;
   if(item.grant_kind==='annual')expected('grant',item.grant_units,first);
   if(yearStart>=item.first_day&&item.carryover_limit!==null){const previous=ledger.filter(row=>row.engagement_id===item.engagement_id&&row.leave_type_id===item.leave_type_id&&row.entitlement_year===year-1).reduce((sum,row)=>sum+Number(row.units),0);expected('carryover',Math.min(item.carryover_limit,Math.max(0,previous)),yearStart);}
   if(item.grant_kind==='accrual')for(let month=1;month<=12;month++){const date=`${year}-${String(month).padStart(2,'0')}-01`;if(date>=item.first_day&&date<=item.last_day&&(item.accrual_period==='monthly'||item.accrual_period==='quarterly'&&[1,4,7,10].includes(month)||item.accrual_period==='annual'&&month===1))expected('accrual',item.accrual_units,date);}
  }
 }
 return {companyId:input.companyId,packageId:input.packageId,moduleId:"people_payroll",observedAt:input.now,revision:createHash("sha256").update(JSON.stringify({companyId:input.companyId,packageId:input.packageId,packageVersion:input.packageVersion,facts})).digest("hex"),outstanding:facts.filter(fact=>fact.pending).length};
}
