import 'server-only';
import {nativeAccountHttp} from '../../../modules/identity-access/server/src/adapters/native-account-http';
export {productSessionCookie,ssoOrigins} from '../../../modules/identity-access/server/src/adapters/product-sso-context';
// Existing Legal/SSO consumer tests retain this named HTTP port. It accepts
// only sign-out and delegates every decision/effect to the native endpoint.
export function productSignOut(request:Request){
 if(new URL(request.url).pathname!=='/api/auth/sign-out')return Promise.resolve(new Response(null,{status:404}));
 return nativeAccountHttp(request);
}
