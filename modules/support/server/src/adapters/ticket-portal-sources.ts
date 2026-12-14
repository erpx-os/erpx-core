import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeSupportReadAll} from '@erpx/support-server/adapters/native-support-read';
export async function supportTicketPortalInstalled(database:SqlDatabase){return Boolean((await nativeSupportReadAll<{installed:boolean}>('support_rd_ticket_portal_installed', [], database)).results[0]?.installed);}
export async function supportTicketPortalTicketImage(database:SqlDatabase,ticketId:string){return nativeSupportReadAll<{image:string}>('support_rd_ticket_portal_ticket_image',[ticketId],database).then(result => result.results[0]?.image ?? null);}
/** The selected-bindings CTE and the image aggregate are fixed native SQL; the
 * caller supplies only the binding-id collection as one scalar JSON bind. */
export async function supportTicketPortalImage(database:SqlDatabase,bindingIds:string[]){if(!bindingIds.length)return '[]';return nativeSupportReadAll<{image:string}>('support_rd_ticket_portal_image_full',[JSON.stringify(bindingIds)],database).then(result=>result.results[0]?.image??null);}
