import 'server-only';
import {createHash,randomUUID} from 'node:crypto';
import {nativeBillingOwnerQuery} from '@erpx/billing-server/adapters/native-billing-owner-write';
import type {PoolClient} from 'pg';
import type {PostgresDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {billingHoldingFacts} from '@erpx/platform-runtime-server/public/billing-holding-facts';
import {createBillingService,type BillingRepository} from '@erpx/billing-server/application/billing';
import type {BillingActor,BillingInput} from '@erpx/billing-server/domain/billing';
import type {BillingStripe} from '@erpx/billing-server/domain/stripe';
import {calculateTargetBillingPeriod} from '@erpx/billing-server/adapters/billing-target';
function nativeBillingRepository(c:PoolClient):BillingRepository{return {
recordRatingRun:(value0,value1,value2,value3,value4,value5,value6,value7,value8,value9,value10,value11)=>nativeBillingOwnerQuery(c, 'record_rating_run', [value0,value1,value2,value3,value4,value5,value6,value7,value8,value9,value10,value11]),
retainRatedPeriod:(value0,value1,value2,value3,value4,value5,value6,value7,value8,value9,value10,value11,value12)=>nativeBillingOwnerQuery(c, 'retain_rated_period', [value0,value1,value2,value3,value4,value5,value6,value7,value8,value9,value10,value11,value12]),
activeEnrollmentForAdvance:(value0)=>nativeBillingOwnerQuery(c, 'billing_rd_active_enrollment_lock', [value0]),
latestEnrollmentPeriod:(value0)=>nativeBillingOwnerQuery(c, 'billing_rd_latest_enrollment_period', [value0]),
recordScheduledChange:(value0,value1,value2,value3,value4,value5,value6)=>nativeBillingOwnerQuery(c, 'record_scheduled_change', [value0,value1,value2,value3,value4,value5,value6]),
endEnrollment:(value0)=>nativeBillingOwnerQuery(c, 'end_enrollment', [value0]),
activatePendingPlan:(value0,value1)=>nativeBillingOwnerQuery(c, 'activate_pending_plan', [value0,value1]),
effectivePlan:(value0,value1)=>nativeBillingOwnerQuery(c, 'billing_rd_effective_plan', [value0,value1]),
createBillingPeriod:(value0,value1,value2,value3,value4,value5,value6,value7,value8)=>nativeBillingOwnerQuery(c, 'create_billing_period', [value0,value1,value2,value3,value4,value5,value6,value7,value8]),
closeElapsedPeriods:(value0,value1)=>nativeBillingOwnerQuery(c, 'close_elapsed_periods', [value0,value1]),
begin:()=>nativeBillingOwnerQuery(c,'billing_rd_tx_begin',[]),
lockHolding:(value0)=>nativeBillingOwnerQuery(c,'billing_rd_advisory_xact_lock',[value0]),
lockCommand:(value0)=>nativeBillingOwnerQuery(c,'billing_rd_advisory_xact_lock',[value0]),
receipt:(value0)=>nativeBillingOwnerQuery(c,'billing_rd_receipt',[value0]),
commitReplay:()=>nativeBillingOwnerQuery(c,'billing_rd_tx_commit',[]),
holdingExists:value0=>billingHoldingFacts(c).holdingExists(value0),
ensureAccount:(value0,value1)=>nativeBillingOwnerQuery(c, 'ensure_account', [value0,value1]),
lockedAccount:(value0)=>nativeBillingOwnerQuery(c,'billing_rd_locked_account',[value0]),
activeEnrollment:(value0)=>nativeBillingOwnerQuery(c,'billing_rd_active_enrollment',[value0]),
retainCustomer:(value0,value1)=>nativeBillingOwnerQuery(c, 'retain_customer', [value0,value1]),
enroll:(value0,value1,value2,value3)=>nativeBillingOwnerQuery(c, 'enroll', [value0,value1,value2,value3]),
retainConsentedCard:(value0,value1,value2,value3)=>nativeBillingOwnerQuery(c, 'retain_consented_card', [value0,value1,value2,value3]),
automaticOpenInvoices:(value0)=>nativeBillingOwnerQuery(c,'billing_rd_automatic_open_invoices',[value0]),
queueManualInvoice:(value0,value1,value2,value3)=>nativeBillingOwnerQuery(c, 'queue_manual_invoice', [value0,value1,value2,value3]),
withdrawConsent:(value0)=>nativeBillingOwnerQuery(c, 'withdraw_consent', [value0]),
setPaymentMode:(value0,value1)=>nativeBillingOwnerQuery(c, 'set_payment_mode', [value0,value1]),
lockTargetSnapshot:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_target_snapshot_lock',[value0,value1]),
targetRolloutEligible:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_target_rollout_eligible',[value0,value1]),
approvedTargetPeriod:(value0,value1)=>nativeBillingOwnerQuery(c, 'approved_rated_period', [value0,value1]),
legacyEnrollmentOverlap:(value0,value1,value2)=>nativeBillingOwnerQuery(c,'billing_rd_legacy_enrollment_overlap',[value0,value1,value2]),
monthInvoiceExists:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_month_invoice_exists',[value0,value1]),
activeTargetEnrollment:(value0)=>nativeBillingOwnerQuery(c, 'active_target_enrollment', [value0]),
enrollTarget:(value0,value1,value2)=>nativeBillingOwnerQuery(c, 'enroll_target', [value0,value1,value2]),
retainedTargetEnrollment:(value0)=>nativeBillingOwnerQuery(c, 'active_target_enrollment', [value0]),
targetPeriod:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_target_period',[value0,value1]),
insertTargetInvoice:(value0,value1,value2,value3,value4,value5,value6,value7)=>nativeBillingOwnerQuery(c, 'insert_target_invoice', [value0,value1,value2,value3,value4,value5,value6,value7]),
approveTargetRating:(value0,value1,value2,value3,value4,value5)=>nativeBillingOwnerQuery(c, 'approve_target_rating', [value0,value1,value2,value3,value4,value5]),
queueTargetIssue:(value0,value1,value2,value3)=>nativeBillingOwnerQuery(c, 'queue_target_issue', [value0,value1,value2,value3]),
incrementAccountVersion:(value0)=>nativeBillingOwnerQuery(c, 'increment_account_version', [value0]),
recordCommandAudit:(value0,value1,value2,value3,value4,value5,value6)=>nativeBillingOwnerQuery(c, 'record_command_audit', [value0,value1,value2,value3,value4,value5,value6]),
recordCommandReceipt:(value0,value1,value2,value3)=>nativeBillingOwnerQuery(c, 'record_command_receipt', [value0,value1,value2,value3]),
commit:()=>nativeBillingOwnerQuery(c,'billing_rd_tx_commit',[]),
rollback:()=>nativeBillingOwnerQuery(c,'billing_rd_tx_rollback',[]),release:()=>c.release(),calculateTarget:(...args)=>calculateTargetBillingPeriod(c,...args)}}
function nativeBilling(db?:PostgresDatabase){return createBillingService({error:(...args)=>new ApiError(...args),hash:value=>createHash('sha256').update(value).digest('hex'),id:randomUUID,now:Date.now,session:async()=>nativeBillingRepository(await db!.pool.connect()),view:async()=>{throw new ApiError(503,'NATIVE_BILLING_UNAVAILABLE','The native Billing view is authoritative.');}})}
export const advanceBilling=(c:PoolClient,holdingId:string,now:number)=>nativeBilling().advanceBilling(nativeBillingRepository(c),holdingId,now);
export const billingCommand=(db:PostgresDatabase,actor:BillingActor,holdingId:string,input:BillingInput,key:string,stripe:BillingStripe,returnUrl:string,now=Date.now())=>nativeBilling(db).billingCommand(actor,holdingId,input,key,stripe,returnUrl,now);
