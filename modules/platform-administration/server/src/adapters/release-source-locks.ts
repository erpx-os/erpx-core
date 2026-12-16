import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {runNativePlatformLock} from './native-platform-lock';
/** Native Holding acceptance/revision/engineering sources only. Configuration
 * owners retain their normal revision triggers and final release predicate;
 * this native lock-plan lease makes no claim about a separate Control database
 * or provider. */
export async function lockScheduledReleaseSources(database:SqlDatabase){await runNativePlatformLock(database,'pl_lock_scheduled_release_sources');}
