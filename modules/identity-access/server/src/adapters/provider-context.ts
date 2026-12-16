import {ssoAudienceForHost} from '@erpx/platform-runtime-ui/lib/product-hosts';
import {requestProductOrigin} from '@erpx/platform-runtime-ui/lib/product-hosts';
import 'server-only';
import {headers} from 'next/headers';
import {productHostForHost} from '@erpx/platform-runtime-ui/lib/product-hosts';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {currentSession} from '@erpx/identity-access-server/adapters/authorization';
import {cookieValue} from '@erpx/identity-access-server/domain/authorization';
import {nativeProviderContextRead} from '@erpx/identity-access-server/adapters/provider-context-native';
import type {ProviderContextSeed} from '@erpx/identity-access-ui/lib/provider-context';

function requireAdmin(requestHeaders:Headers){if(!requestProductOrigin('admin',requestHeaders)||productHostForHost(requestHeaders.get('host'))!=='admin')throw new ApiError(404,'NOT_FOUND','Not found.');}
/** SSR seed only. The public Axum `/api/v1/platform/context` route now owns the
 * browser GET/POST transport, Account session proof, selection and cookie. */
export async function currentProviderContext():Promise<ProviderContextSeed>{
 const requestHeaders=await headers();requireAdmin(requestHeaders);const {session}=await currentSession(),host=requestHeaders.get('host');
 return nativeProviderContextRead({userId:session.user.id,sessionId:session.session.id,publicHost:host??undefined,selectedCookie:cookieValue(requestHeaders.get('cookie'),'erpx_assignment_platform'),audience:ssoAudienceForHost(host)??undefined});
}
