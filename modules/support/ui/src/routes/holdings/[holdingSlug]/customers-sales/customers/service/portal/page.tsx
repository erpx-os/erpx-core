import {SupportTicketPortalSetup} from '@erpx/support-ui/components/ticket-portal';
import {supportTicketPortalSelectionSchema} from '@erpx/support-server/public/ticket-portal';
import {createNativeSupportTicketPortal} from '@erpx/support-ui/lib/native-support-read';
import {currentSession,requireWorkContext,publicScope} from '@erpx/identity-access-server/public/authorization';
import {workspaceBase} from '@erpx/work-projection-ui/lib/workspace';
import {pageError} from '@erpx/work-projection-server/public/page-error';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
export const dynamic='force-dynamic';
export default async function Page({params,searchParams}:{params:Promise<{holdingSlug:string}>;searchParams:Promise<{ticketId?:string|string[]}>}){
 const {holdingSlug}=await params,query=await searchParams,actor=await requireWorkContext(holdingSlug),selection=supportTicketPortalSelectionSchema.parse(query.ticketId===undefined?{}:{ticketId:query.ticketId}),config=process.env.ERPX_NATIVE_SUPPORT_READ_CONFIG;if(!config)throw new ApiError(503,'NATIVE_SUPPORT_READ_UNAVAILABLE','The native Support reader is unavailable.');const initial=await createNativeSupportTicketPortal(config).workspace((await currentSession()).requestHeaders,holdingSlug,selection.ticketId?`?ticketId=${encodeURIComponent(selection.ticketId)}`:'').catch(error=>pageError(error,holdingSlug));return <SupportTicketPortalSetup base={workspaceBase(publicScope(actor))} initial={initial}/>;
}
