import "server-only";
import type { PoolClient } from "pg";
import type { PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";

import { advanceBilling } from "@erpx/billing-server/adapters/billing";
import {billingStripe,type BillingStripe} from "@erpx/billing-server/adapters/billing-stripe";
import type { BetaEnvironment } from "@erpx/manage-erpx-server/public/beta-config";
import { applyLegacyStripeEvent } from "@erpx/billing-server/adapters/beta-billing";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";

import { syncBillingTestFinance } from "@erpx/commerce-server/public/billing-test-finance";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
export type BillingJobEnv = BetaEnvironment & {
  CONTROL_DB: SqlDatabase;
  BETTER_AUTH_URL: string;
  ERPX_BILLING_PROMPTPAY_SANDBOX?: string;
};
import {createBillingJobs,type BillingJobRepository} from '@erpx/billing-server/application/jobs';
import {nativeBillingOwnerQuery,nativeBillingOwnerBind} from '@erpx/billing-server/adapters/native-billing-owner-write';
import {billingTestFinanceReady} from '@erpx/commerce-server/public/billing-test-finance-ready';
function nativeJobRepository(c:PoolClient):BillingJobRepository{return {invoice:(v0)=>nativeBillingOwnerQuery(c,'billing_rd_invoice_by_id',[v0]),
mirrorInvoiceState:(v0,v1,v2,v3,v4,v5,v6)=>nativeBillingOwnerQuery(c, 'mirror_invoice_state', [v0,v1,v2,v3,v4,v5,v6]),
releaseVoidedCosts:(v0)=>nativeBillingOwnerQuery(c, 'release_voided_costs', [v0]),
markVoidedPeriodIncomplete:(v0)=>nativeBillingOwnerQuery(c, 'mark_voided_period_incomplete', [v0]),
retainTestFinanceProjection:(v0,v1,v2,v3,v4,v5,v6,v7,v8,v9,v10)=>nativeBillingOwnerQuery(c, 'retain_test_finance_projection', [v0,v1,v2,v3,v4,v5,v6,v7,v8,v9,v10]),
jobInvoice:(v0)=>nativeBillingOwnerQuery(c,'billing_rd_invoice_by_id',[v0]),
jobAccount:(v0)=>nativeBillingOwnerQuery(c,'billing_rd_account',[v0]),
retainJobProgress:(v0,v1)=>nativeBillingOwnerQuery(c, 'retain_job_progress', [v0,v1]),
retainStripeInvoice:(v0,v1)=>nativeBillingOwnerQuery(c, 'retain_stripe_invoice', [v0,v1]),
retainInvoiceMode:(v0,v1)=>nativeBillingOwnerQuery(c, 'retain_invoice_mode', [v0,v1]),
completeJob:(v0)=>nativeBillingOwnerQuery(c, 'complete_job', [v0]),
tryHoldingLock:(v0)=>nativeBillingOwnerQuery(c,'billing_rd_advisory_try_lock',[v0]),
begin:()=>nativeBillingOwnerQuery(c,'billing_rd_tx_begin',[]),
commit:()=>nativeBillingOwnerQuery(c,'billing_rd_tx_commit',[]),
currentAccount:(v0)=>nativeBillingOwnerQuery(c,'billing_rd_account',[v0]),
retainCurrentCard:(v0,v1)=>nativeBillingOwnerQuery(c, 'retain_current_card', [v0,v1]),
pendingJobs:(v0,v1)=>nativeBillingOwnerQuery(c,'billing_rd_pending_jobs',[v0,v1]),
rescheduleJob:(v0,v1,v2,v3)=>nativeBillingOwnerQuery(c, 'reschedule_job', [v0,v1,v2,v3]),
pendingEvents:(v0,v1)=>nativeBillingOwnerQuery(c,'billing_rd_pending_events',[v0,v1]),
eventInvoices:(v0,v1)=>nativeBillingOwnerQuery(c,'billing_rd_event_invoices',[v0,v1]),
setupCustomer:(v0)=>nativeBillingOwnerQuery(c,'billing_rd_account_customer',[v0]),
retainSetupState:(v0,v1)=>nativeBillingOwnerQuery(c, 'retain_setup_state', [v0,v1]),
verifiedSetupCustomer:(v0)=>nativeBillingOwnerQuery(c,'billing_rd_account_customer',[v0]),
retainSetupCard:(v0,v1)=>nativeBillingOwnerQuery(c, 'retain_setup_card', [v0,v1]),
applyEvent:(v0,v1)=>nativeBillingOwnerQuery(c, 'apply_stripe_event', [v0,v1]),
rescheduleEvent:(v0,v1,v2)=>nativeBillingOwnerQuery(c, 'reschedule_stripe_event', [v0,v1,v2]),
staleInvoices:(v0,v1)=>nativeBillingOwnerQuery(c,'billing_rd_stale_invoices',[v0,v1]),
paidTargetInvoices:(v0,v1)=>nativeBillingOwnerQuery(c,'billing_rd_paid_target_invoices',[v0,v1]),
rollback:()=>nativeBillingOwnerQuery(c,'billing_rd_tx_rollback',[]),
unlockHolding:(v0)=>nativeBillingOwnerQuery(c,'billing_rd_advisory_unlock',[v0]),release:()=>c.release(),advance:(id,now)=>advanceBilling(c,id,now)}}
function nativeBillingJobs(env?:BillingJobEnv,stripe:BillingStripe=env?billingStripe(env):async()=>{throw new Error('BILLING_PROVIDER_REQUIRED')}){const db=env?.CONTROL_DB as PostgresDatabase|undefined;return createBillingJobs({accountHoldings:()=>nativeBillingOwnerQuery(db!.pool,'billing_rd_account_holdings',[]),
legacyEvents:(v0)=>nativeBillingOwnerQuery(db!.pool,'billing_rd_legacy_events',[v0]),now:Date.now,stripe,promptpay:(env?.ERPX_BILLING_PROMPTPAY_SANDBOX??process.env.ERPX_BILLING_PROMPTPAY_SANDBOX)==='true',session:async()=>nativeJobRepository(await db!.pool.connect()),errorCode:error=>error instanceof ApiError?error.code:error instanceof Error?error.message:'STRIPE_UNAVAILABLE',financeReady:()=>billingTestFinanceReady(env!),syncFinance:(local,s,notes,now)=>syncBillingTestFinance(env!,local,s,notes,now),applyLegacyEvent:event=>applyLegacyStripeEvent(env!,event),retryLegacy:async(id,nextAt,code)=>nativeBillingOwnerBind(db!,'jobs_retry_legacy_event',[nextAt,code,id])})}
export const drainBilling=(env:BillingJobEnv,now=Date.now(),stripe:BillingStripe=billingStripe(env))=>nativeBillingJobs(env,stripe).drainBilling(now,stripe);
