import {AssetAccounting} from '@erpx/assets-ui/components/asset-accounting';
import {requireWorkContext,publicScope,currentSession} from '@erpx/identity-access-server/public/authorization';
import {nativeFinancialAssetsView} from '@erpx/assets-ui/lib/native-financial-assets';
import {workspaceBase} from '@erpx/work-projection-ui/lib/workspace';
import {pageError} from '@erpx/work-projection-server/public/page-error';
export const dynamic='force-dynamic';
export default async function Page({params}:{params:Promise<{holdingSlug:string;id:string}>}){
 const {holdingSlug,id}=await params,actor=await requireWorkContext(holdingSlug);
 const initial=await nativeFinancialAssetsView((await currentSession()).requestHeaders,actor,holdingSlug,id).catch(error=>pageError(error,holdingSlug));
 return <AssetAccounting base={workspaceBase(publicScope(actor))} initial={initial}/>;
}
