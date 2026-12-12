import { lastAuditOwnerProjectionSources as customer_authorityLastAuditProjectionSources } from "@erpx/customer-authority-server/public/last-audit-owner-projection-sources";
import { hospitalityOwnerProjectionSources as commerceProjectionSources } from "@erpx/commerce-server/public/hospitality-owner-projection-sources";
import { hospitalityOwnerProjectionSources as supportProjectionSources } from "@erpx/support-server/public/hospitality-owner-projection-sources";
import "server-only";
import {createHash} from 'node:crypto';
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {CustomerPortalSessionActor} from "@erpx/customer-360-server/public/portal-session";
import {customerPortalPurchaseAllowed} from '@erpx/customer-authority-server/public/portal-read-purchases';
import { recordCustomerPortalFileAccess as nativeRecordCustomerPortalFileAccess } from '@erpx/collaboration-server/public/native/native-attachment-access-event';
import {nativeFilesRead,nativeFilesReadAll} from './native-files-command';
/** Preview reads never upgrade these source leases to attachment writes. The
 * verified binding owner takes them before its first document/file snapshot. */
export async function customerPortalFileTarget(db:SqlDatabase,kind:"set"|"link"|"upload",id:string) {
  const readKind=kind==='set'?'RD_FILES_PORTAL_TARGET_SET':kind==='link'?'RD_FILES_PORTAL_TARGET_LINK':'RD_FILES_PORTAL_TARGET_UPLOAD';
  const row=await nativeFilesRead<{target_id:string;target_type:string;purpose_key:string}>(readKind,[id],db);
  return row?.target_id??null;
}
export async function customerPortalSharedFileRows(db:SqlDatabase,actor:Pick<CustomerPortalSessionActor,"userId"|"email">,bindingIds:string[],now:number) {
  if(!bindingIds.length)return [];
  const rows=(await nativeFilesReadAll<{company_id:string;binding_id:string;link_id:string;label:string}>('RD_FILES_PORTAL_SHARED_FILE_ROWS',[actor.userId,actor.email.toLowerCase(),JSON.stringify(bindingIds),actor.email.toLowerCase(),now],db)).results;
  const allowed=new Map<string,boolean>();
  for(const company of new Set(rows.map(row=>row.company_id)))allowed.set(company,await customerPortalPurchaseAllowed(db,company,'history'));
  return rows.filter(row=>allowed.get(row.company_id)).map(({company_id:_company,...row})=>row);
}
export async function customerPortalPreviewRow(db:SqlDatabase,actor:Pick<CustomerPortalSessionActor,"userId"|"email">,linkId:string,now:number) {
  const row=await nativeFilesRead<{company_id:string;link_id:string;attachment_id:string;preview_object_key:string;preview_media_type:string}>('RD_FILES_PORTAL_PREVIEW_ROW',[actor.email.toLowerCase(),now,actor.userId,actor.email.toLowerCase(),linkId],db);
  return row&&await customerPortalPurchaseAllowed(db,row.company_id,'history')?row:null;
}
export async function recordCustomerPortalFileAccess(db:SqlDatabase,event:{id:string;companyId:string;attachmentId:string;linkId:string;userId:string;now:number}) {
  const statement = await nativeRecordCustomerPortalFileAccess(db, event);
  await statement.run();
}
/** Private, unfiltered native relation witness. Authorization stays in the
 * original preview row: this image also observes later revocation/withdrawal. */
export async function customerPortalSharedPreviewSource(db:SqlDatabase,actor:Pick<CustomerPortalSessionActor,'userId'|'email'>,linkId:string){
 const source=await nativeFilesRead<{company_id:string;ticket_id:string;order_id:string;image:string}>('RD_FILES_PORTAL_SHARED_PREVIEW_SOURCE',[actor.email.toLowerCase(),actor.userId,actor.email.toLowerCase(),linkId],db);
 if(!source)return null;return {companyId:source.company_id,ticketId:source.ticket_id,orderId:source.order_id,witness:createHash('sha256').update(source.image).digest('hex')};
}
/** Only an actual event inserted by the original public preview may be
 * committed. Never synthesize/copy an allowed audit after a failed read. */
export async function customerPortalPreviewReadAudits(db:SqlDatabase,actor:Pick<CustomerPortalSessionActor,'userId'>,linkId:string){
 const rows=await nativeFilesReadAll<{id:string;image:string}>('RD_FILES_PORTAL_PREVIEW_AUDITS',[linkId,actor.userId],db);return rows.results.map(row=>({id:row.id,witness:createHash('sha256').update(row.image).digest('hex')}));
}
