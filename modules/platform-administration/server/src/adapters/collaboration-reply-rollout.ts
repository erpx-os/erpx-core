import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativePlatformLock} from './native-platform-lock';
/** The owner-native reply-guard read owns this statement. The caller's batch
 *  executes the native lock-plan kind on its already-open unit, so the share
 *  lock keeps covering the reply transaction. */
export function socialReplyEngineeringLock(db:SqlDatabase,company:string){return nativePlatformLock(db,'pl_lock_engineering_reply',[company]);}
