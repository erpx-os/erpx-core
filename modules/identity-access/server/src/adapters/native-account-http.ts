import 'server-only';
import type { AccountInvitationInfo } from '@erpx/platform-contracts/account-auth';
import {createNativeAccountHttpTransport,NativeSessionReadError} from '@erpx/platform-native-sdk/session';
import {ApiError,errorResponse} from '@erpx/platform-runtime-server/public/http';
import {nativeAccountConfiguration} from './native-session';

function accountConfiguration() {
  const raw = process.env.ERPX_NATIVE_ACCOUNT_SESSION_CONFIG;
  if (!raw) throw new ApiError(503, 'NATIVE_ACCOUNT_CONFIGURATION_REQUIRED', 'The native Account runtime is not configured.');
  return nativeAccountConfiguration(raw);
}

export async function nativeAccountHttp(request:Request):Promise<Response>{
 try{
  return await createNativeAccountHttpTransport(accountConfiguration())(request);
 }catch(error){
  if(error instanceof NativeSessionReadError)return errorResponse(new ApiError(error.status??503,error.code,'The native Account request could not be completed.'));
  return errorResponse(error);
 }
}

export async function nativeInspectAccountInvitation(token: string, host: string | null): Promise<AccountInvitationInfo> {
  const configuration = accountConfiguration();
  const url = new URL('/api/v1/account-invitations', configuration.accountOrigin);
  if (host !== url.host) throw new ApiError(404, 'NOT_FOUND', 'Not found.');
  url.searchParams.set('token', token);
  const transport = createNativeAccountHttpTransport(configuration);
  const response = await transport(new Request(url, { headers: { host } }));
  if (!response.ok) throw new ApiError(response.status, 'INVITATION_UNAVAILABLE', 'The invitation could not be inspected.');
  const payload = await response.json() as { data?: Partial<AccountInvitationInfo> } | null;
  const data = payload?.data;
  if (typeof data?.name !== 'string' || typeof data.email !== 'string' || typeof data.existingAccount !== 'boolean') {
    throw new ApiError(503, 'NATIVE_ACCOUNT_RESPONSE_INVALID', 'The native Account response did not match its contract.');
  }
  return { name: data.name, email: data.email, existingAccount: data.existingAccount };
}
