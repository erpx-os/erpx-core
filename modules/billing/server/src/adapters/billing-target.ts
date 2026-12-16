import 'server-only';
import type {PoolClient} from 'pg';
import type {PostgresDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';
import {calculateTargetBillingPeriod as calculate,type TargetBillingRepository} from '@erpx/billing-server/application/target';
import {nativeBillingOwnerQuery} from '@erpx/billing-server/adapters/native-billing-owner-write';
import type * as D from '@erpx/billing-server/domain/target';
function nativeTargetBillingRepository(c:PoolClient):TargetBillingRepository{return {operatingCosts:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_target_operating_costs',[value0,value1]),
measuredSnapshot:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_usage_snapshot_identity',[value0,value1]),
currentSeats:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_usage_snapshot_seats',[value0,value1]),
measuredMeters:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_usage_measured_meters',[value0,value1]),
measuredSeatIntervals:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_usage_measured_seat_intervals',[value0,value1]),
assignment:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_target_assignment',[value0,value1]),
assignedPrice:(value0,value1)=>nativeBillingOwnerQuery(c,'selected_target_price',[value0,value1]) as Promise<{rows:D.AssignedPriceRow[];rowCount:number|null}>,
approvedRating:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_target_approved_rating',[value0,value1]),
approvedInvoice:(value0)=>nativeBillingOwnerQuery(c,'billing_rd_target_approved_invoice',[value0]),
approvedStatements:async(value0,value1)=>(await nativeBillingOwnerQuery(c,'target_statements',[value0,value1])) as {rows:D.ApprovedStatementsRow[];rowCount:number|null},
rolloutEligibility:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_target_rollout_eligible',[value0,value1]),
legacyEnrollmentOverlap:(value0,value1,value2)=>nativeBillingOwnerQuery(c,'billing_rd_legacy_enrollment_overlap',[value0,value1,value2]),
monthInvoices:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_month_invoice_exists',[value0,value1]),
paymentConsent:(value0)=>nativeBillingOwnerQuery(c,'billing_rd_target_payment_consent',[value0]),
ratingSnapshot:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_usage_rating_snapshot',[value0,value1]),
ratingMeters:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_usage_rating_meters',[value0,value1]),
providerCosts:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_target_provider_costs',[value0,value1]),
providerStatements:async(value0,value1)=>(await nativeBillingOwnerQuery(c,'target_statements',[value0,value1])) as {rows:D.ProviderStatementsRow[];rowCount:number|null},
approvedExtras:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_target_approved_extras',[value0,value1]),
ratingSeatIntervals:(value0,value1)=>nativeBillingOwnerQuery(c,'billing_rd_usage_rating_seat_intervals',[value0,value1])}}
export const calculateTargetBillingPeriod=(c:PoolClient,holdingId:string,month:string,now:number)=>calculate(nativeTargetBillingRepository(c),holdingId,month,now);
export async function readTargetBillingPeriod(db:PostgresDatabase,holdingId:string,month:string,now=Date.now()){const c=await db.pool.connect();try{return await calculateTargetBillingPeriod(c,holdingId,month,now)}finally{c.release()}}
