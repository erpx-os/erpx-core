import 'server-only';
import {randomUUID} from 'node:crypto';
import type {SqlDatabase,FileStore} from '@erpx/platform-runtime-server/public/runtime/types';
import type {CustomerPortalSessionActor} from '@erpx/customer-360-server/public/portal-session';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
import {nativeSupportReadFirst} from '@erpx/support-server/adapters/native-support-read';
import {supportTicketPortalPreviewSource,supportTicketPortalFileAccessImage} from '@erpx/files-server/public/support-ticket-portal-files';
import {bufferedAttachmentRead} from '@erpx/files-server/public/private-attachment-reads';
import {supportTicketPortalImage} from '@erpx/support-server/adapters/ticket-portal-sources';
import {ticketPortalCapability,ticketPortalChanged,ticketPortalDigest,withSupportTicketPortalUnit} from '@erpx/support-server/adapters/ticket-portal-unit';
import { supportTicketPortalFileAccess } from '@erpx/collaboration-server/public/native/native-attachment-access-event';
type CustomerActor=Pick<CustomerPortalSessionActor,'userId'|'email'|'holdingId'>;
type TicketPortalRow={id:string;company_id:string;ticket_id:string;ticket_version:number;customer_name:string;email:string;subject:string;summary:string;expires_at:number;status:'draft'|'approved'|'rejected'|'revoked';version:number;prepared_by:string;source_identity:unknown};
const normalized=(actor:CustomerActor)=>({...actor,email:actor.email.toLowerCase()});
const identityKey=(actor:CustomerActor)=>ticketPortalDigest({userId:actor.userId,email:actor.email.toLowerCase(),holdingId:actor.holdingId??null});
const missing=()=>new ApiError(404,'SUPPORT_PORTAL_NOT_FOUND','This verified customer ticket is unavailable.');
/** Scheduled-feature dispatch mirrors the Projects audience gate: `TRUE`
 * selects the open kind, production `FALSE` the `_PROD` kind, and any other
 * (engineering) render the `_ENG` template with the exact predicate string
 * trailing; the native planner strictly validates it. */
function customerBindingKind(scheduled:string){return scheduled==='FALSE'?'support_rd_ticket_portal_customer_binding_prod':scheduled==='TRUE'?'support_rd_ticket_portal_customer_binding':'support_rd_ticket_portal_customer_binding_eng';}
async function customerBinding(database:SqlDatabase,actor:CustomerActor,id:string){const scheduled=scheduledFeaturePredicate('binding.company_id','support'),binds=[actor.userId,id,actor.email.toLowerCase(),Date.now()],row=await nativeSupportReadFirst<TicketPortalRow>(customerBindingKind(scheduled),scheduled==='TRUE'||scheduled==='FALSE'?binds:[...binds,scheduled],database);if(!row)throw missing();await ticketPortalCapability(database,row.company_id,'history');return row;}
export async function supportTicketPortalPreview(owner:SqlDatabase,files:FileStore,actor:CustomerActor,id:string,linkId:string,assertCurrent?:()=>Promise<void>){const context=identityKey(actor);return withSupportTicketPortalUnit(owner,async(database,register)=>{const binding=await customerBinding(database,actor,id),before=await supportTicketPortalImage(database,[id]),preview=await supportTicketPortalPreviewSource(database,binding.company_id,binding.ticket_id,linkId);if(!preview)throw new ApiError(404,'SUPPORT_PORTAL_FILE_NOT_FOUND','This sanitized Support preview is unavailable.');const object=await files.get(preview.objectKey);if(!object)throw new ApiError(503,'FILE_UNAVAILABLE','The shared preview is temporarily unavailable.');const bytes=await object.arrayBuffer(),eventId=`support-portal-file-${randomUUID()}`;await (await supportTicketPortalFileAccess(database,{id:eventId,companyId:binding.company_id,attachmentId:preview.attachmentId,linkId,userId:actor.userId,now:Date.now()})).run();const event=await supportTicketPortalFileAccessImage(database,eventId);register(async()=>{await customerBinding(database,actor,id);const current=await supportTicketPortalPreviewSource(database,binding.company_id,binding.ticket_id,linkId);if(context!==identityKey(actor)||before!==await supportTicketPortalImage(database,[id])||current?.witness!==preview.witness||!event||event!==await supportTicketPortalFileAccessImage(database,eventId))throw ticketPortalChanged();});return bufferedAttachmentRead({object,mediaType:preview.mediaType},bytes);},undefined,assertCurrent);}
