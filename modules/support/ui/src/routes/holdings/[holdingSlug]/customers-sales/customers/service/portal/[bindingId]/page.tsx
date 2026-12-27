import {SupportTicketPortalSetup} from '@erpx/support-ui/components/ticket-portal';
import {supportTicketPortalSelectionSchema} from '@erpx/support-server/public/ticket-portal';
import {createNativeSupportTicketPortal} from '@erpx/support-ui/lib/native-support-read';
import {currentSession,requireWorkContext,publicScope} from '@erpx/identity-access-server/public/authorization';
import {workspaceBase} from '@erpx/work-projection-ui/lib/workspace';
import {pageError} from '@erpx/work-projection-server/public/page-error';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
export const dynamic='force-dynamic';
export default async function Page({params}:{params:Promise<{holdingSlug:string;bindingId:string}>}){
 const {holdingSlug,bindingId}=await params,actor=await requireWorkContext(holdingSlug),selection=supportTicketPortalSelectionSchema.parse({bindingId}),config=process.env.ERPX_NATIVE_SUPPORT_READ_CONFIG;if(!config)throw new ApiError(503,'NATIVE_SUPPORT_READ_UNAVAILABLE','The native Support reader is unavailable.');const initial=await createNativeSupportTicketPortal(config).binding((await currentSession()).requestHeaders,holdingSlug,selection.bindingId??bindingId).catch(error=>pageError(error,holdingSlug));return <SupportTicketPortalSetup base={workspaceBase(publicScope(actor))} initial={initial} bindingId={bindingId}/>;
}
