import 'server-only';
import {currentSession} from '@erpx/identity-access-server/public/authorization';
import {productHostForHost} from '@erpx/platform-runtime-ui/lib/product-hosts';
import type {ProjectTaskProductPresentationOptions} from '@erpx/projects-server/adapters/product-entry';
/** Tighten actual Work-host source presentation; never select an acting role. */
export async function projectTaskProductPresentationOptions():Promise<ProjectTaskProductPresentationOptions>{
 return productHostForHost((await currentSession()).requestHeaders.get('host'))==='apps'?{strictProduct:true}:{};
}
