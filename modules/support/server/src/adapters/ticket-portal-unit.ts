import 'server-only';
import {createHash} from 'node:crypto';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {requirePermission} from '@erpx/identity-access-server/public/iam-permissions';
import {lockQueuedCommandAuthority,requireQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {isTransactionalSqlDatabase,type SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {lockPackageSettlementSources} from '@erpx/commercial-server/public/package-locks';
import {checkPurchasedCapability,purchaseCommandFailure} from '@erpx/commercial-server/public/purchase-command-boundary';
import type {CapabilityPurpose} from '@erpx/commercial-server/public/packages';
import {commerceCompleteOwnerSourceReadLocks} from '@erpx/commerce-server/public/owner-source-locks';
import {attachmentPrivateReadSourceLocks} from '@erpx/files-server/public/private-attachment-reads';
import {lockScheduledFeatureSources} from '@erpx/pms-server/public/scheduled-feature-source-locks';
import { assertProductionModuleEnabled } from "@erpx/pms-server/public/feature-availability";
import {flushFinanceDeferredEffects} from '@erpx/finance-server/public/finance-transactions';
import {supportTicketPortalInstalled} from '@erpx/support-server/adapters/ticket-portal-sources';
import {nativeSupportLock} from '@erpx/support-server/adapters/native-support-read';
export const ticketPortalDigest=(value:unknown)=>createHash('sha256').update(JSON.stringify(value)).digest('hex');
export const ticketPortalChanged=()=>new ApiError(409,'SUPPORT_PORTAL_SOURCE_CHANGED','The original ticket, verified customer access or public response changed before completion.');
export async function ticketPortalCapability(database:SqlDatabase,companyId:string,purpose:CapabilityPurpose){for(const capability of ['support.tickets','support.portal'])await checkPurchasedCapability(database,'enforced',{companyId,capability,purpose});await assertProductionModuleEnabled(database,companyId,'support');}
export async function ticketPortalStaffAuthority(database:SqlDatabase,actor:WorkContext,manage=false){for(const permission of ['support.read',...(manage?['support.manage']:[])]){requirePermission(actor,permission);await requireQueuedCommandAuthority(database,actor,permission);}}
/** Package-first excludes enabled ordinary writers; receipt SRE precedes all
 * business leases for original disabled receipt-first Support/Files writers.
 * Every lease is query-free, before IAM/advisory or the first source snapshot. */
export async function withSupportTicketPortalUnit<Result>(owner:SqlDatabase,run:(database:SqlDatabase,final:(guard:()=>Promise<void>)=>void)=>Promise<Result>,staff?:WorkContext,assertCurrent?:()=>Promise<void>){
 if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,'SUPPORT_PORTAL_TRANSACTION_REQUIRED','Use the complete Support Portal owner transaction.');
 if(!await supportTicketPortalInstalled(owner))throw new ApiError(503,'SUPPORT_PORTAL_NOT_INSTALLED','Support Portal storage is not installed.');
 try{return await owner.transaction(async database=>{
  await lockPackageSettlementSources(database);
  await database.batch(await nativeSupportLock('support_lock_ticket_portal_unit', [], database));
  await database.batch(await commerceCompleteOwnerSourceReadLocks(database));
  await database.batch(await nativeSupportLock('support_lock_ticket_portal_sources', [], database));
  await database.batch([attachmentPrivateReadSourceLocks(database)]);
  if(staff)await lockQueuedCommandAuthority(database);await lockScheduledFeatureSources(database);
  if(staff)await database.batch(await nativeSupportLock('support_lock_ticket_portal_company', [`commercial.package:company:${staff.companyId}`], database));
  await assertCurrent?.();const guards:(()=>Promise<void>)[]=[],result=await run(database,guard=>guards.push(guard));
  // No owner writes follow this flush. All final source, purchase, native IAM
  // and Control session checks are read-only while the original leases remain.
  await flushFinanceDeferredEffects(database);for(const guard of guards)await guard();await assertCurrent?.();return result;
 });}catch(error){let cause=error;for(let depth=0;depth<6&&cause&&typeof cause==='object';depth++){const current=cause as {code?:string;message?:string;cause?:unknown};if(current.code==='23514'&&current.message?.includes('SUPPORT_PORTAL_SOURCE_CHANGED'))throw ticketPortalChanged();cause=current.cause;}throw purchaseCommandFailure(error)??error;}
}
