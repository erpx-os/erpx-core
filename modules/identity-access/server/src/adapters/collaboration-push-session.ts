import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';import { executeNativeFirst } from '@erpx/platform-runtime-server/public/native-plan';
import { planIdentityControlRead } from './native-control-read-plan';export type PushSessionRef = Readonly<{session_id:string;user_id:string;company_id:string}>;export async function currentPushSession(control:SqlDatabase,db:SqlDatabase,
  s:PushSessionRef,now:number) {
  const session=await executeNativeFirst(control, await planIdentityControlRead('pc_push_session_exists', [s.session_id, s.user_id, new Date(now).toISOString()]));
  if(!session)return false;
  return Boolean(await executeNativeFirst(db, await planIdentityControlRead('pc_push_session_guard', [s.session_id, s.company_id, s.user_id, now, now, now])));
}
